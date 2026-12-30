//! Single background worker with live progress, cancellation and writer leases.
//! GUI and headless clients can coexist. Only one subscription needs to poll.
use crate::{
    events::{Changes, Events},
    scan::{self, Control, Settings, Stats},
    storage, sync, R,
};
use crossbeam_channel::{unbounded, Receiver, Sender};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn checkpoint(db: &Path) -> PathBuf {
    db.with_extension("checkpoint.sqlite")
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Task {
    Refresh,
    Full,
    Scan,
    Resume,
}
#[derive(Clone)]
pub struct Request {
    pub task: Task,
    pub roots: Vec<String>,
    pub settings: Settings,
}
impl Request {
    pub fn refresh(settings: Settings, force: bool) -> Self {
        Self {
            task: if force { Task::Full } else { Task::Refresh },
            roots: vec![],
            settings,
        }
    }
}

fn rescan(db: &Path, req: &Request, control: &Control) -> R<Stats> {
    let _lock = storage::Lease::writer(db)?;
    let stage = checkpoint(db);
    let mut s = req.settings.clone();
    s.target = Some(db.to_owned());
    let resume = req.task == Task::Resume;
    if stage.exists() && !resume {
        return Err("Осталась контрольная точка. Продолжите её или сохраните отдельно перед новой индексацией.".into());
    }
    let complete = resume
        && storage::read(&stage)
            .and_then(|c| storage::validate(&c))
            .is_ok();
    let mut stats = if complete {
        Stats::default()
    } else {
        let result = scan::build(&stage, &req.roots, resume, &s, control);
        if result.is_err()
            && !resume
            && stage.exists()
            && !storage::read(&stage)
                .and_then(|c| Ok(storage::exists(&c, "scan_dirs")?))
                .unwrap_or(true)
        {
            // This run reserved the file but failed before committing any queue.
            let _ = fs::remove_file(&stage);
        }
        result?
    };
    control.checkpoint()?;
    stats.phase = "publish".into();
    let start = Instant::now() - Duration::from_millis(stats.elapsed_ms);
    control.report(&mut stats, start);
    // No rename race with open GUI or MCP readers. Backup API rolls back
    // destination pages on error; keep the complete checkpoint for retry.
    let previous = storage::publish(&stage, db)?;
    if previous.is_some() {
        fs::remove_file(&stage)?;
    }
    stats.phase = "complete".into();
    control.report(&mut stats, start);
    Ok(stats)
}

fn inspect(db: &Path) -> Value {
    let stage = checkpoint(db);
    let saved = stage.is_file();
    let mut result =
        json!({"exists":db.is_file(),"checkpoint":saved,"revision":0,"revision_time":0});
    if let Ok(c) = storage::read(db) {
        if let Ok((revision, time)) =
            c.query_row("SELECT revision,prepared_at FROM index_meta", [], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })
        {
            result["revision"] = json!(revision);
            result["revision_time"] = json!(time);
            if let Ok(id) = c.query_row("SELECT id FROM si_index_generation", [], |r| {
                r.get::<_, String>(0)
            }) {
                result["generation"] = json!(id);
            }
        }
    }
    result
}

struct State {
    active: Option<Control>,
    auto: bool,
    task: String,
    queued: bool,
    serial: u64,
    enabled: bool,
    error: String,
    last: Stats,
    completed: u64,
    external: bool,
    live_roots: usize,
    pending_files: bool,
    info: Value,
    cancelled: bool,
}
impl State {
    fn new(db: &Path, enabled: bool) -> Self {
        Self {
            active: None,
            auto: false,
            task: String::new(),
            queued: false,
            serial: 0,
            enabled,
            error: String::new(),
            last: Stats::default(),
            completed: 0,
            external: false,
            live_roots: 0,
            pending_files: false,
            info: inspect(db),
            cancelled: false,
        }
    }
    fn value(&self) -> Value {
        let stats = if let Some(ref active) = self.active {
            active.status()
        } else {
            self.last.clone()
        };
        json!({"busy":self.queued||self.active.is_some(),"auto":self.auto,"enabled":self.enabled,"live_roots":self.live_roots,"pending_files":self.pending_files,
          "task":self.task,"error":self.error,"serial":self.serial,"completed":self.completed,"external":self.external,
          "paused":self.active.as_ref().is_some_and(Control::paused),"cancelled":self.cancelled,"info":self.info,"stats":stats.value()})
    }
}
enum Command {
    Configure(bool, u64, Settings),
    Run(Request),
    Observe,
    Shutdown,
}
pub struct Watcher {
    state: Arc<Mutex<State>>,
    command: Sender<Command>,
    worker: Option<thread::JoinHandle<()>>,
    stopped: Arc<AtomicBool>,
}
impl Watcher {
    pub fn new(db: PathBuf, settings: Settings, enabled: bool, interval: u64) -> Self {
        let state = Arc::new(Mutex::new(State::new(&db, enabled)));
        let view = state.clone();
        let (command, requests) = unbounded();
        let stopped = Arc::new(AtomicBool::new(false));
        let exit = stopped.clone();
        let worker =
            thread::spawn(move || run(db, settings, enabled, interval, requests, view, exit));
        Self {
            state,
            command,
            worker: Some(worker),
            stopped,
        }
    }
    pub fn configure(&self, yes: bool, interval: u64, settings: Settings) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.enabled = yes;
        if !yes && state.auto {
            if let Some(ref op) = state.active {
                op.cancel()
            }
        }
        let _ = self
            .command
            .send(Command::Configure(yes, interval, settings));
    }
    /// Re-read committed metadata (also when automatic monitoring is off).
    /// Unlike request(), this never cancels or conflicts with a running scan.
    pub fn observe(&self) -> R<()> {
        self.command.send(Command::Observe)?;
        Ok(())
    }
    pub fn request(&self, req: Request) -> R<()> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.queued || (s.active.is_some() && !s.auto) {
            return Err("Операция уже выполняется".into());
        }
        if let Some(ref auto) = s.active {
            auto.cancel()
        }
        s.queued = true;
        s.error.clear();
        s.cancelled = false;
        self.command.send(Command::Run(req))?;
        Ok(())
    }
    pub fn control(&self, action: &str) -> R<()> {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let ctl = s.active.as_ref().ok_or("Нет выполняемой операции")?;
        match action {
            "pause" => ctl.set_paused(true),
            "resume" => ctl.set_paused(false),
            "cancel" => ctl.cancel(),
            _ => return Err("Неизвестное действие".into()),
        }
        Ok(())
    }
    pub fn status(&self) -> Value {
        let mut v = self.state.lock().unwrap_or_else(|e| e.into_inner()).value();
        if self.worker.as_ref().is_some_and(|h| h.is_finished()) {
            v["error"] = json!("Фоновый поток завершился");
            v["busy"] = json!(false);
        }
        v
    }
}
impl Drop for Watcher {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let _ = self.control("cancel");
        let _ = self.command.send(Command::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn run(
    db: PathBuf,
    mut settings: Settings,
    mut enabled: bool,
    mut interval: u64,
    rx: Receiver<Command>,
    state: Arc<Mutex<State>>,
    exit: Arc<AtomicBool>,
) {
    let mut memory = sync::Memory::default();
    let mut lease = None;
    let mut next = Instant::now();
    let mut poll = next;
    let mut flush = next;
    let mut events = Events::default();
    let mut changes = Changes::default();
    let mut retry = next;
    let mut observer = next;
    let mut validate_events = next;
    let mut external = false;
    let mut pending = false;
    let mut next_batch = next;
    let mut update_error = String::new();
    let mut commit_check = next;
    loop {
        if exit.load(Ordering::Acquire) {
            break;
        }
        let tick = Instant::now();
        let mut wake = if enabled {
            next
        } else {
            tick + Duration::from_secs(5)
        };
        // Poll already-submitted I/O without blocking control messages. A
        // second GUI/MCP client observes the shared revision, never double-scans.
        if events.roots > 0 {
            wake = wake.min(tick + Duration::from_millis(90));
        }
        if external {
            wake = wake.min(observer);
        }
        if enabled {
            wake = wake.min(commit_check);
        }
        let timeout = wake.min(retry).saturating_duration_since(tick);
        let (req, auto) = match rx.recv_timeout(timeout) {
            Ok(Command::Shutdown) | Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
            Ok(Command::Observe) => {
                retry = Instant::now();
                let info = inspect(&db);
                state.lock().unwrap_or_else(|e| e.into_inner()).info = info;
                continue;
            }
            Ok(Command::Configure(yes, delay, config)) => {
                enabled = yes;
                interval = delay;
                settings = config;
                if !yes {
                    events = Events::default();
                    changes = Changes::default();
                    external = false;
                    lease = None;
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    s.live_roots = 0;
                    s.external = false;
                } else {
                    next = Instant::now();
                }
                continue;
            }
            Ok(Command::Run(req)) => (req, false),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                let time = Instant::now();
                let mut inspect_now = false;
                let mut quick = None;
                if retry <= time {
                    let control = Control::with_cancel(exit.clone());
                    let result = sync::retry_pending(&db, &control);
                    let was_pending = pending;
                    pending = !matches!(result, Ok(false));
                    retry = time
                        + if result.is_err() {
                            Duration::from_secs(4)
                        } else if pending {
                            Duration::from_millis(180)
                        } else {
                            Duration::from_secs(1)
                        };
                    inspect_now = pending || was_pending;
                    if let Err(e) = result {
                        update_error = e.to_string();
                    } else if was_pending && !pending {
                        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                        if s.error == update_error {
                            s.error.clear();
                        }
                        update_error.clear()
                    }
                }
                if enabled && lease.is_some() && events.roots > 0 {
                    events.collect(&mut changes);
                    if changes.overflow {
                        // A missing or malformed notification is not evidence
                        // of a deletion. Replay USN or reconcile the disk.
                        changes = Changes::default();
                        next = time;
                        poll = time;
                        validate_events = time;
                    } else if time >= next_batch && !changes.folders.is_empty() && time < next {
                        let dirs = changes.folders.iter().cloned().collect::<Vec<_>>();
                        match sync::refresh_folders(&db, &dirs, &Control::with_cancel(exit.clone()))
                        {
                            Ok(Some(stats)) => {
                                changes.folders.clear();
                                quick = Some(stats);
                                inspect_now = true;
                                next_batch = Instant::now() + Duration::from_millis(40);
                            }
                            Ok(None) => {
                                next_batch = time + Duration::from_millis(180);
                            }
                            Err(_) => {
                                next = time;
                                poll = time;
                                changes = Changes::default();
                            }
                        }
                    }
                }
                // Changes committed directly by a GUI/MCP worker need not
                // trigger a filesystem event, especially on another share.
                if inspect_now || external && time >= observer || enabled && time >= commit_check {
                    commit_check = time + Duration::from_secs(1);
                    observer = time + Duration::from_millis(350);
                    let info = inspect(&db);
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    s.info = info;
                    s.pending_files = pending;
                    if !update_error.is_empty() {
                        s.error = update_error.clone()
                    }
                    if let Some(stats) = quick {
                        s.last = stats;
                        s.completed = now();
                        s.auto = true;
                        s.task = "folders".into();
                        s.serial += 1;
                        s.cancelled = false;
                    }
                }
                if external && time < next {
                    // Take over promptly if the original monitoring client exits.
                    next = next.min(time + Duration::from_secs(2));
                }
                if time < next || !enabled {
                    continue;
                }
                next = Instant::now() + Duration::from_secs(interval.clamp(1, 300));
                if !db.is_file() {
                    events = Events::default();
                    changes = Changes::default();
                    lease = None;
                    external = false;
                    let info = inspect(&db);
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    s.info = info;
                    s.live_roots = 0;
                    s.external = false;
                    continue;
                }
                if lease.is_none() {
                    match storage::Lease::monitor(&db) {
                        Ok(l) => {
                            external = false;
                            lease = Some(l);
                            memory = sync::Memory::default();
                            poll = Instant::now();
                        }
                        Err(e) => {
                            let info = inspect(&db);
                            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                            s.external = e.to_string().contains("другим процессом");
                            external = s.external;
                            if !s.external {
                                s.error = e.to_string();
                            }
                            s.info = info;
                            continue;
                        }
                    }
                }
                if time >= validate_events {
                    let info = inspect(&db);
                    if let Some(gen) = info["generation"].as_str() {
                        let _ = events.ensure(&db, gen);
                    }
                    validate_events = time + Duration::from_secs(10);
                }
                (Request::refresh(settings.clone(), false), true)
            }
        };
        let control = Control::default();
        {
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            if exit.load(Ordering::Acquire) {
                break;
            }
            if auto && (!s.enabled || s.queued) {
                continue;
            }
            s.queued = false;
            s.active = Some(control.clone());
            s.external = false;
            s.auto = auto;
            s.task = match req.task {
                Task::Full => "full",
                Task::Refresh => "refresh",
                Task::Scan => "scan",
                Task::Resume => "resume",
            }
            .into();
            s.cancelled = false;
        }
        let result = match req.task {
            Task::Scan | Task::Resume => rescan(&db, &req, &control),
            Task::Full | Task::Refresh => {
                let persist = !auto || flush <= Instant::now();
                let fallback = !auto || poll <= Instant::now();
                let r = sync::reconcile(
                    &db,
                    &req.settings,
                    req.task == Task::Full,
                    &control,
                    &mut memory,
                    persist,
                    fallback,
                );
                if r.is_ok() {
                    if persist {
                        flush = Instant::now() + Duration::from_secs(120);
                    }
                    if fallback {
                        poll = Instant::now() + Duration::from_secs(60);
                    }
                }
                r
            }
        };
        let info = inspect(&db);
        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
        s.active = None;
        retry = Instant::now();
        s.live_roots = events.roots;
        s.info = info;
        s.cancelled = control.cancelled() && result.is_err();
        s.error.clone_from(&update_error);
        match result {
            Ok(stats) => {
                if req.task == Task::Scan || req.task == Task::Resume {
                    memory = sync::Memory::default();
                    events = Events::default();
                    changes = Changes::default();
                    validate_events = Instant::now();
                    poll = Instant::now();
                    next = Instant::now();
                }
                s.completed = now();
                s.last = stats;
            }
            Err(err) => {
                s.last = control.status();
                if !s.cancelled {
                    if auto && err.to_string().contains("другим процессом") {
                        next = Instant::now() + Duration::from_millis(350);
                        s.serial += 1;
                        continue;
                    }
                    s.error = err.to_string();
                }
                if auto {
                    next = Instant::now() + Duration::from_secs(15);
                }
            }
        }
        s.serial += 1;
    }
}
