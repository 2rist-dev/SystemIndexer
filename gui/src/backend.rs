use crate::queries;
use cxx_qt::CxxQtType;
use cxx_qt_lib::{QString, QUrl};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Instant,
};
use system_indexer::{
    monitor::{Request, Task, Watcher},
    scan::Settings,
    storage, R,
};

#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        type Backend = super::BackendRust;
        #[qinvokable]
        fn start(self: Pin<&mut Backend>, mode: QString, term: QString, offset: i32, limit: i32);
        #[qinvokable]
        fn poll(self: Pin<&mut Backend>) -> QString;
        #[qinvokable]
        fn setup(self: Pin<&mut Backend>, config: QString) -> QString;
        #[qinvokable]
        fn progress(self: Pin<&mut Backend>) -> QString;
        #[qinvokable]
        fn control(self: Pin<&mut Backend>, action: QString, config: QString) -> QString;
        #[qinvokable]
        fn version(self: Pin<&mut Backend>) -> QString;
        #[qinvokable]
        fn settings(self: Pin<&mut Backend>) -> QString;
        #[qinvokable]
        fn memory(self: Pin<&mut Backend>, trim: bool) -> f64;
        #[qinvokable]
        fn background(self: Pin<&mut Backend>, action: i32, watching: bool) -> i32;
        #[qinvokable]
        fn log(self: Pin<&mut Backend>, message: QString);
        #[qinvokable]
        #[cxx_name = "openNative"]
        fn open_native(self: Pin<&mut Backend>, path: QString, directory: bool) -> QString;
        #[qinvokable]
        #[cxx_name = "cancelRead"]
        fn cancel_read(self: Pin<&mut Backend>);
        #[qinvokable]
        #[cxx_name = "exportRows"]
        fn export_rows(self: Pin<&mut Backend>, payload: QString, path: QString) -> QString;
    }
}
pub(crate) fn data_dir() -> std::io::Result<PathBuf> {
    let path = storage::data_dir()?;
    std::fs::create_dir_all(&path)?;
    Ok(path)
}

type Job = Box<dyn FnOnce() + Send + 'static>;
fn submit(worker: usize, job: Job) -> bool {
    static LANES: std::sync::OnceLock<Vec<mpsc::SyncSender<Job>>> = std::sync::OnceLock::new();
    let lanes = LANES.get_or_init(|| {
        (0..6)
            .map(|_| {
                let (tx, rx) = mpsc::sync_channel::<Job>(8);
                std::thread::spawn(move || {
                    while let Ok(job) = rx.recv() {
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                    }
                });
                tx
            })
            .collect()
    });
    lanes[worker].try_send(job).is_ok()
}
#[derive(Default)]
pub struct BackendRust {
    receiver: Option<mpsc::Receiver<String>>,
    cancel: Option<Arc<AtomicBool>>,
    watcher: Option<Watcher>,
}
impl Drop for BackendRust {
    fn drop(&mut self) {
        if let Some(c) = &self.cancel {
            c.store(true, Ordering::Release)
        }
    }
}

fn scan_settings(v: &Value) -> Settings {
    let base = Settings::default();
    Settings {
        workers: v["workers"]
            .as_u64()
            .unwrap_or(base.workers as u64)
            .clamp(1, 64) as usize,
        batch: v["batch"]
            .as_u64()
            .unwrap_or(base.batch as u64)
            .clamp(128, 65536) as usize,
        rules: String::new(),
        target: None,
        layout: v["layout"].as_str().unwrap_or("single").into(),
        profile: v["profile"].as_str().unwrap_or("auto").into(),
        engine: v["engine"].as_str().unwrap_or("auto").into(),
    }
}

fn dispatch(watcher: &Watcher, action: &str, config: &str) -> R<()> {
    let config: Value = serde_json::from_str(config)?;
    let mut settings = scan_settings(&config);
    let task = match action {
        "auto" => {
            watcher.configure(
                config["auto"].as_bool().unwrap_or(false),
                config["interval"].as_u64().unwrap_or(3).clamp(1, 300),
                settings,
            );
            return Ok(());
        }
        "observe" => return watcher.observe(),
        "resume-control" => return watcher.control("resume"),
        "scan" => Task::Scan,
        "resume" => Task::Resume,
        "refresh" => Task::Refresh,
        "subtree" => Task::Subtree,
        "full" => Task::Full,
        _ => return watcher.control(action),
    };
    let roots = config["roots"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    if matches!(task, Task::Scan | Task::Resume) {
        settings.rules = config["exclude"].as_str().unwrap_or_default().to_owned();
    }
    watcher.request(Request {
        task,
        roots,
        settings,
    })
}

fn init(state: &mut BackendRust, config: &str) -> R<Value> {
    let v: Value = serde_json::from_str(config)?;
    let dir = data_dir()?;
    let db = dir.join("index.sqlite");
    if !db.exists() && db.with_extension("previous.tmp").is_file() {
        let _lease = storage::Lease::writer(&db)?;
        let old = storage::read(&db.with_extension("previous.tmp"))?;
        storage::validate(&old)?;
        storage::snapshot(&old, &db)?;
    }
    // Import legacy timestamped snapshots only when the primary index is absent.
    if !db.exists() {
        let mut candidates = vec![];
        for e in std::fs::read_dir(&dir)?.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|s| s == "sqlite")
                && e.file_name().to_string_lossy().starts_with("system-")
            {
                if let Ok(c) = storage::read(&p) {
                    if storage::validate(&c).is_ok() {
                        candidates.push(p)
                    }
                }
            }
        }
        candidates.sort_by_key(|p| {
            std::cmp::Reverse(std::fs::metadata(p).and_then(|m| m.modified()).ok())
        });
        if let Some(p) = candidates.first() {
            let _lease = storage::Lease::writer(&db)?;
            storage::snapshot(&storage::read(p)?, &db)?;
        }
    }
    let exe = std::env::current_exe()?.with_file_name("system-indexer.exe");
    let mut drives = Vec::new();
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLogicalDrives() -> u32;
            fn GetDriveTypeW(root: *const u16) -> u32;
        }
        let mask = unsafe { GetLogicalDrives() };
        for n in 0..26 {
            if mask & (1 << n) == 0 {
                continue;
            }
            let name = format!("{}:\\", (b'A' + n) as char);
            let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
            // Both removable and fixed disks are listed; only fixed disks are selected on first run.
            let t = unsafe { GetDriveTypeW(wide.as_ptr()) };
            if matches!(t, 2 | 3) {
                drives.push(json!({"name":name,"fixed":t==3}));
            }
        }
    }
    #[cfg(not(windows))]
    drives.push(json!({"name":"/","fixed":false}));
    let auto = v["auto"].as_bool().unwrap_or(true);
    let interval = v["interval"].as_u64().unwrap_or(3).clamp(1, 300);
    let mut roots = vec![];
    let mut rules = String::new();
    if let Ok(c) = storage::read(&db) {
        let mut q = c.prepare("SELECT root FROM volumes ORDER BY root COLLATE NOCASE")?;
        roots = q
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if storage::exists(&c, "scan_config")? {
            rules = c.query_row("SELECT rules FROM scan_config", [], |r| r.get(0))?;
        }
    }
    if !db.exists() && roots.is_empty() {
        roots = drives
            .iter()
            .filter(|x| x["fixed"] == true)
            .filter_map(|x| x["name"].as_str().map(String::from))
            .collect();
    }
    let checkpoint = system_indexer::monitor::checkpoint(&db);
    if checkpoint.exists() {
        if let Ok(c) = storage::read(&checkpoint) {
            if let Ok(mut q) = c.prepare("SELECT root FROM volumes ORDER BY id") {
                if let Ok(items) = q.query_map([], |r| r.get::<_, String>(0)) {
                    if let Ok(saved) = items.collect::<rusqlite::Result<Vec<_>>>() {
                        if !saved.is_empty() {
                            roots = saved;
                        }
                    }
                }
            }
            if let Ok(s) = c.query_row("SELECT rules FROM scan_config", [], |r| {
                r.get::<_, String>(0)
            }) {
                rules = s;
            }
        }
    }
    state.watcher = Some(Watcher::new(db.clone(), scan_settings(&v), auto, interval));
    #[cfg(windows)]
    let elevated = system_indexer::ntfs::win::elevated();
    #[cfg(not(windows))]
    let elevated = false;
    Ok(
        json!({"database":db,"exists":db.is_file(),"checkpoint":checkpoint.is_file(),
        "drives":drives,"roots":roots,"exclude":rules,"exe":exe,"data":dir,"elevated":elevated,
        "background":std::env::args_os().any(|a| a == "--background")}),
    )
}

fn native(path: &Path, dir: bool) -> R<()> {
    if !path.is_absolute() || !path.exists() {
        return Err("Объект больше не существует или недоступен".into());
    }
    #[cfg(windows)]
    {
        let mut command = std::process::Command::new("explorer.exe");
        if dir && path.is_dir() {
            command.arg(path);
        } else {
            command.arg(format!("/select,{}", path.display()));
        }
        command.spawn()?;
    }
    #[cfg(not(windows))]
    std::process::Command::new("xdg-open")
        .arg(if dir {
            path
        } else {
            path.parent().unwrap_or(path)
        })
        .spawn()?;
    Ok(())
}

fn message(result: R<()>) -> QString {
    QString::from(
        result
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default()
            .as_str(),
    )
}
fn response(result: R<Value>) -> QString {
    QString::from(
        result
            .unwrap_or_else(|e| json!({"error":e.to_string()}))
            .to_string()
            .as_str(),
    )
}

impl ffi::Backend {
    fn background(self: Pin<&mut Self>, action: i32, watching: bool) -> i32 {
        extern "C" {
            fn si_background(action: i32, watching: bool) -> i32;
        }
        // Only invoked by the Qt GUI thread. No borrowed data crosses FFI.
        unsafe { si_background(action, watching) }
    }
    fn memory(self: Pin<&mut Self>, trim: bool) -> f64 {
        extern "C" {
            fn si_working_set(trim: bool) -> u64;
        }
        // Called on the Qt GUI thread by QML.
        unsafe { si_working_set(trim) as f64 }
    }
    fn settings(self: Pin<&mut Self>) -> QString {
        let Ok(dir) = data_dir() else {
            return QString::default();
        };
        let url = QUrl::from_local_file(&QString::from(
            dir.join("settings.ini").to_string_lossy().as_ref(),
        ));
        QString::from(url.to_string().as_str())
    }
    fn setup(mut self: Pin<&mut Self>, config: QString) -> QString {
        let binding = self.as_mut();
        let mut state = binding.rust_mut();
        response(init(&mut state, &config.to_string()))
    }
    fn progress(self: Pin<&mut Self>) -> QString {
        let state = self.as_ref();
        let value = state
            .rust()
            .watcher
            .as_ref()
            .map(Watcher::status)
            .unwrap_or_else(|| json!({}));
        QString::from(value.to_string().as_str())
    }
    fn control(self: Pin<&mut Self>, action: QString, config: QString) -> QString {
        let binding = self.as_ref();
        let Some(w) = binding.rust().watcher.as_ref() else {
            return QString::from("Индексация недоступна");
        };
        message(dispatch(w, &action.to_string(), &config.to_string()))
    }
    fn start(mut self: Pin<&mut Self>, mode: QString, term: QString, offset: i32, limit: i32) {
        self.as_mut().cancel_read();
        let (tx, rx) = mpsc::channel();
        let flag = Arc::new(AtomicBool::new(false));
        self.as_mut().rust_mut().cancel = Some(flag.clone());
        self.as_mut().rust_mut().receiver = Some(rx);
        let mode = mode.to_string();
        let term = term.to_string();
        let worker = match mode.as_str() {
            "treemap" => 1,
            "file_operation" => 4,
            "registry" => 5,
            "overview" | "summary" => 2,
            op if op.starts_with("cleaner_") || op.starts_with("maintenance_") => 3,
            _ => 0,
        };
        let fail = tx.clone();
        if !submit(
            worker,
            Box::new(move || {
                if flag.load(Ordering::Acquire) {
                    return;
                }
                let start = Instant::now();
                let task = || {
                    let dir = data_dir()?;
                    let db = dir.join("index.sqlite");
                    queries::run(
                        &db,
                        &mode,
                        &term,
                        offset.max(0) as usize,
                        limit.clamp(1, 1200) as usize,
                        flag.clone(),
                    )
                };
                let mut v = task().unwrap_or_else(|e| json!({"error":e.to_string()}));
                if !flag.load(Ordering::Acquire) {
                    let latency = start.elapsed().as_millis();
                    if latency > 250 || v.get("error").is_some() {
                        crate::logger::event(
                            "QUERY",
                            &format!(
                                "{mode} {latency}ms {}",
                                v["error"].as_str().unwrap_or_default()
                            ),
                        );
                    }
                    v["elapsed"] = json!(latency);
                    let _ = tx.send(v.to_string());
                }
            }),
        ) {
            let _ = fail.send(json!({"error":"Очередь занята. Обновите результаты."}).to_string());
        }
    }
    fn cancel_read(mut self: Pin<&mut Self>) {
        let binding = self.as_mut();
        let mut state = binding.rust_mut();
        if let Some(cancel) = state.cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        state.receiver.take();
    }
    fn poll(mut self: Pin<&mut Self>) -> QString {
        let binding = self.as_mut();
        let mut state = binding.rust_mut();
        let result = state.receiver.as_ref().map(|rx| rx.try_recv());
        let value = match result {
            Some(Ok(value)) => value,
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                json!({"error":"Рабочий поток завершился"}).to_string()
            }
            _ => return QString::default(),
        };
        state.receiver = None;
        state.cancel = None;
        QString::from(value.as_str())
    }
    fn open_native(self: Pin<&mut Self>, path: QString, directory: bool) -> QString {
        message(native(Path::new(&path.to_string()), directory))
    }
    fn export_rows(self: Pin<&mut Self>, payload: QString, path: QString) -> QString {
        message(crate::export::export_data(
            &payload.to_string(),
            &path.to_string(),
        ))
    }
    fn version(self: Pin<&mut Self>) -> QString {
        QString::from(env!("CARGO_PKG_VERSION"))
    }
    fn log(self: Pin<&mut Self>, message: QString) {
        crate::logger::event("GUI", &message.to_string());
    }
}
