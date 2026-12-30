//! A bounded directory pipeline. The persistent queue contains only directories,
//! never millions of file jobs. Each batch and its queue transition commit together.
use crate::{
    catalog, journal,
    listing::{self, Entry},
    paths::{self, Exclusions},
    storage, R, SCHEMA,
};
use crossbeam_channel::{bounded, Receiver, Sender};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct Settings {
    pub workers: usize,
    pub batch: usize,
    pub rules: String,
    pub target: Option<PathBuf>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            workers: thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4)
                .clamp(2, 12),
            batch: 8192,
            rules: String::new(),
            target: None,
        }
    }
}
impl Settings {
    pub fn from_env() -> Self {
        let mut s = Self::default();
        s.workers = std::env::var("SI_WORKERS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(s.workers)
            .clamp(1, 64);
        s.batch = std::env::var("SI_BATCH")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(s.batch)
            .clamp(128, 65536);
        s.rules = std::env::var("SI_EXCLUDE").unwrap_or_default();
        s.target = std::env::var_os("SI_TARGET_DB").map(PathBuf::from);
        s
    }
}
#[derive(Default, Debug, Clone)]
pub struct Stats {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub errors: u64,
    pub visited: u64,
    pub changed: u64,
    pub removed: u64,
    pub journal: u64,
    pub full: u64,
    pub elapsed_ms: u64,
    pub phase: String,
    pub current: String,
}
impl Stats {
    pub fn value(&self) -> Value {
        json!({"files":self.files,"dirs":self.dirs,"errors":self.errors,"bytes":self.bytes,
        "visited":self.visited,"changed":self.changed,"removed":self.removed,"journal":self.journal,"full":self.full,
        "elapsed_ms":self.elapsed_ms,"phase":self.phase,"current":self.current})
    }
}

#[derive(Default, Clone)]
pub struct Control {
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    progress: Arc<Mutex<Stats>>,
    directory: Option<PathBuf>,
}
impl Control {
    pub fn from_env() -> Self {
        Self {
            directory: std::env::var_os("SI_CONTROL").map(PathBuf::from),
            ..Default::default()
        }
    }
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
    }
    pub fn paused(&self) -> bool {
        self.pause.load(Ordering::Acquire)
    }
    pub fn set_paused(&self, yes: bool) {
        self.pause.store(yes, Ordering::Release)
    }
    pub fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    pub fn status(&self) -> Stats {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    pub fn checkpoint(&self) -> R<()> {
        loop {
            if let Some(path) = &self.directory {
                if path.join("cancel").exists() {
                    self.cancel()
                }
                self.set_paused(path.join("pause").exists());
            }
            if self.cancelled() {
                return Err("Отменено".into());
            }
            if !self.paused() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(60));
        }
    }
    pub fn report(&self, stats: &mut Stats, start: Instant) {
        stats.elapsed_ms = start.elapsed().as_millis() as u64;
        if let Some(dir) = &self.directory {
            let _ = fs::write(
                dir.join("progress"),
                format!(
                    "{},{},{},{},{}",
                    stats.files,
                    stats.dirs,
                    stats.errors,
                    stats.bytes,
                    stats.elapsed_ms / 1000
                ),
            );
        }
        *self.progress.lock().unwrap_or_else(|e| e.into_inner()) = stats.clone();
    }
    /// Interrupt lengthy SQLite sorts too, not only directory reads.
    pub fn install(&self, db: &Connection) {
        let current = self.clone();
        db.progress_handler(50000, Some(move || current.checkpoint().is_err()));
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Job {
    pub id: i64,
    pub volume: i64,
    pub path: PathBuf,
    pub recursive: bool,
}
pub(crate) enum Page {
    Buffered(Vec<Entry>),
    Stream,
}
pub(crate) struct Readers {
    input: Option<Sender<Job>>,
    output: Option<Receiver<(Job, io::Result<Page>)>>,
    workers: Vec<thread::JoinHandle<()>>,
    pub width: usize,
    pub exclusions: Arc<Exclusions>,
}
impl Drop for Readers {
    fn drop(&mut self) {
        self.input.take();
        self.output.take();
        for h in self.workers.drain(..) {
            let _ = h.join();
        }
    }
}
impl Readers {
    pub fn new(n: usize, exclusions: Exclusions) -> Self {
        let n = n.clamp(1, 64);
        let width = (n * 4).min(128);
        let (tx, requests) = bounded::<Job>(width);
        let (results, rx) = bounded(width);
        let exclusions = Arc::new(exclusions);
        let mut workers = Vec::new();
        for _ in 0..n {
            let rx = requests.clone();
            let output = results.clone();
            let rules = exclusions.clone();
            workers.push(thread::spawn(move || {
                while let Ok(job) = rx.recv() {
                    let mut v = Vec::new();
                    let result = listing::entries(&job.path, &rules, |e| {
                        if v.len() == 4096 {
                            return Err(io::Error::other("stream"));
                        }
                        v.push(e);
                        Ok(())
                    });
                    let page = match result {
                        Ok(()) => Ok(Page::Buffered(v)),
                        Err(_) if v.len() == 4096 => Ok(Page::Stream),
                        Err(e) => Err(e),
                    };
                    if output.send((job, page)).is_err() {
                        break;
                    }
                }
            }));
        }
        Self {
            input: Some(tx),
            output: Some(rx),
            workers,
            width,
            exclusions,
        }
    }
    pub fn send(&self, job: Job) -> R<()> {
        self.input.as_ref().unwrap().send(job)?;
        Ok(())
    }
    pub fn recv(&self) -> R<(Job, io::Result<Page>)> {
        Ok(self.output.as_ref().unwrap().recv()?)
    }
    pub fn visit(&self, job: &Job, page: Page, mut process: impl FnMut(Entry) -> R<()>) -> R<()> {
        match page {
            Page::Buffered(entries) => {
                for e in entries {
                    process(e)?
                }
                Ok(())
            }
            Page::Stream => {
                let mut failure = None;
                let read = listing::entries(&job.path, &self.exclusions, |e| {
                    process(e).map_err(|err| {
                        failure = Some(err);
                        io::Error::other("stream interrupted")
                    })
                });
                if let Some(err) = failure {
                    return Err(err);
                }
                read?;
                Ok(())
            }
        }
    }
}

pub(crate) fn add(db: &Connection, volume: i64, parent: Option<i64>, e: &Entry) -> R<i64> {
    db.prepare_cached("INSERT INTO entries(volume,parent,name,kind,bytes,mtime,attrs,file_id,allocated) VALUES(?,?,?,?,?,?,?,?,?)")?
        .execute(params![volume,parent,e.name,e.kind,e.bytes,e.mtime,e.attrs,e.fid,e.allocated])?;
    Ok(db.last_insert_rowid())
}

fn initialize(
    c: &mut Connection,
    roots: &[String],
    settings: &Settings,
    exclusions: &Exclusions,
) -> R<()> {
    let roots = paths::normalized_roots(roots, exclusions)?;
    let tx = c.transaction()?;
    tx.execute_batch(SCHEMA)?;
    tx.execute_batch("CREATE TABLE scan_dirs(id INTEGER PRIMARY KEY,volume INTEGER,path TEXT);
        CREATE TABLE scan_config(rules TEXT);CREATE TABLE journal_checkpoint(volume INTEGER PRIMARY KEY,journal_id TEXT NOT NULL,start_usn INTEGER NOT NULL);")?;
    tx.execute("INSERT INTO scan_config VALUES(?)", [&settings.rules])?;
    for root in roots {
        let path = Path::new(&root);
        let entry = Entry::stat(path, root.clone())
            .map_err(|e| format!("Не удалось открыть {root}: {e}"))?;
        if entry.kind != 1 {
            return Err(format!("Нужна папка без перенаправления: {root}").into());
        }
        tx.execute("INSERT INTO volumes(root) VALUES(?)", [&root])?;
        let v = tx.last_insert_rowid();
        #[cfg(windows)]
        for mount in crate::win::mounts(&root) {
            tx.execute("INSERT INTO mounts VALUES(?,?)", params![v, mount])?;
        }
        let id = add(&tx, v, None, &entry)?;
        journal::store(&tx, v, journal::query(&root).map(|p| p.0))?;
        tx.execute("INSERT INTO scan_dirs VALUES(?,?,?)", params![id, v, root])?;
    }
    tx.commit()?;
    Ok(())
}

pub fn build(
    db: &Path,
    roots: &[String],
    resume: bool,
    settings: &Settings,
    control: &Control,
) -> R<Stats> {
    let exclusions = Exclusions::new(db, &settings.rules, settings.target.as_deref())?;
    if !resume {
        paths::normalized_roots(roots, &exclusions)?;
    }
    let _guard = storage::Lease::writer(db)?;
    let mut c = if resume {
        storage::write(db)?
    } else {
        storage::create(db)?
    };
    storage::wal(&c)?;
    if resume {
        let status: String = c.query_row("SELECT status FROM scan_state", [], |r| r.get(0))?;
        if status == "complete" {
            return Err("Индекс уже завершён".into());
        }
        let saved: String = c.query_row("SELECT rules FROM scan_config", [], |r| r.get(0))?;
        if saved != settings.rules {
            return Err("Для продолжения нужны прежние исключения".into());
        }
        if !storage::exists(&c, "scan_dirs")? {
            return Err(
                "Снимок создан версией R7. Продолжите его в R7 или начните новое сканирование."
                    .into(),
            );
        }
        c.execute("UPDATE scan_state SET status='running'", [])?;
    } else {
        initialize(&mut c, roots, settings, &exclusions)?;
    }
    control.install(&c);
    let result = run(&mut c, settings, exclusions, control);
    c.progress_handler(0, None::<fn() -> bool>);
    if result.is_err() && control.cancelled() {
        c.execute("UPDATE scan_state SET status='cancelled'", [])?;
    }
    result
}

fn run(
    c: &mut Connection,
    settings: &Settings,
    exclusions: Exclusions,
    control: &Control,
) -> R<Stats> {
    let start = Instant::now();
    let mut stats=c.query_row("SELECT count(CASE WHEN kind=0 THEN 1 END),count(CASE WHEN kind=1 THEN 1 END),coalesce(sum(bytes),0),(SELECT count(*) FROM errors) FROM entries",[],
        |r|Ok(Stats{files:r.get(0)?,dirs:r.get(1)?,bytes:r.get(2)?,errors:r.get(3)?,phase:"scan".into(),..Default::default()}))?;
    let readers = Readers::new(settings.workers, exclusions);
    let mut last = start;
    control.report(&mut stats, start);
    loop {
        control.checkpoint()?;
        let tx = c.transaction()?;
        let mut written = 0;
        let mut done = false;
        loop {
            let jobs = tx
                .prepare_cached("SELECT id,volume,path FROM scan_dirs ORDER BY id LIMIT ?")?
                .query_map([readers.width], |r| {
                    Ok(Job {
                        id: r.get(0)?,
                        volume: r.get(1)?,
                        path: PathBuf::from(r.get::<_, String>(2)?),
                        recursive: true,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let pending = jobs.len();
            if pending == 0 {
                done = true;
                break;
            }
            for job in jobs {
                readers.send(job)?;
            }
            for _ in 0..pending {
                let (job, result) = readers.recv()?;
                let v = job.volume;
                match result {
                    Ok(page) => {
                        readers.visit(&job, page, |e| {
                            if written % 512 == 0 {
                                control.checkpoint()?;
                            }
                            let id = add(&tx, v, Some(job.id), &e)?;
                            written += 1;
                            match e.kind {
                                0 => {
                                    stats.files += 1;
                                    stats.bytes += e.bytes as u64
                                }
                                1 => {
                                    stats.dirs += 1;
                                    let path = job.path.join(&e.name);
                                    tx.prepare_cached("INSERT INTO scan_dirs VALUES(?,?,?)")?
                                        .execute(params![id, v, path.to_string_lossy()])?;
                                }
                                _ => (),
                            }
                            Ok(())
                        })?;
                    }
                    Err(err) => {
                        let path = job.path.to_string_lossy();
                        let root: bool = tx.query_row(
                            "SELECT parent IS NULL FROM entries WHERE id=?",
                            [job.id],
                            |r| r.get(0),
                        )?;
                        if root {
                            return Err(format!("{path}: {err}").into());
                        }
                        tx.execute(
                            "INSERT INTO errors VALUES(?,?,?)",
                            params![v, path, err.to_string()],
                        )?;
                        stats.errors += 1;
                    }
                }
                stats.visited += 1;
                tx.prepare_cached("DELETE FROM scan_dirs WHERE id=?")?
                    .execute([job.id])?;
                if last.elapsed() >= Duration::from_millis(200) {
                    stats.current = job.path.to_string_lossy().into_owned();
                    control.report(&mut stats, start);
                }
            }
            if written >= settings.batch || last.elapsed() >= Duration::from_millis(200) {
                break;
            }
            control.checkpoint()?;
        }
        tx.commit()?;
        control.report(&mut stats, start);
        last = Instant::now();
        if done {
            break;
        }
    }
    drop(readers);
    control.checkpoint()?;
    stats.phase = "prepare".into();
    stats.current.clear();
    control.report(&mut stats, start);
    let tx = c.transaction()?;
    tx.execute_batch("CREATE INDEX IF NOT EXISTS identity_idx ON entries(volume,file_id) WHERE file_id IS NOT NULL;")?;
    catalog::check_links(&tx)?;
    catalog::rebuild(&tx)?;
    control.checkpoint()?;
    tx.execute_batch("DROP TABLE scan_dirs;UPDATE index_meta SET checked_at=unixepoch();UPDATE scan_state SET status='complete';")?;
    tx.commit()?;
    stats.phase = "complete".into();
    control.report(&mut stats, start);
    Ok(stats)
}
