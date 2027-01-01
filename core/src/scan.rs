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
    pub layout: String,
    pub profile: String,
    pub engine: String,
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
            layout: "single".into(),
            profile: "auto".into(),
            engine: "auto".into(),
        }
    }
}
impl Settings {
    pub fn validate(&self) -> R<()> {
        if !matches!(self.layout.as_str(), "single" | "per-volume") {
            return Err("Неизвестная схема хранения".into());
        }
        if !matches!(
            self.profile.as_str(),
            "auto" | "ssd" | "hdd" | "network" | "manual"
        ) {
            return Err("Неизвестный профиль".into());
        }
        if !matches!(self.engine.as_str(), "auto" | "directory" | "mft") {
            return Err("Неизвестный режим чтения".into());
        }
        Ok(())
    }
    pub(crate) fn tuning(&self, roots: &[String]) -> (String, usize) {
        let n = self.workers.clamp(1, 64);
        let profile = if self.profile == "auto" {
            let mut kinds = roots.iter().map(|r| crate::ntfs::profile(r));
            let first = kinds.next().unwrap_or("ssd");
            if kinds.all(|k| k == first) {
                first
            } else {
                "mixed"
            }
        } else {
            self.profile.as_str()
        };
        let limit = match profile {
            "hdd" if self.profile == "auto" => 2 * roots.len().max(1),
            "hdd" => 2,
            "network" => 4,
            "manual" => 64,
            _ => thread::available_parallelism()
                .map(|v| v.get())
                .unwrap_or(4)
                .clamp(2, 16),
        };
        (profile.into(), n.min(limit))
    }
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
        if let Ok(profile) = std::env::var("SI_PROFILE") {
            s.profile = profile;
        }
        if let Ok(engine) = std::env::var("SI_ENGINE") {
            s.engine = engine;
        }
        if let Ok(layout) = std::env::var("SI_DATABASE_LAYOUT") {
            s.layout = layout;
        }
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
    pub workers: usize,
    pub parts: usize,
    pub profile: String,
    pub engine: String,
    pub fallback: Vec<String>,
    pub timings: std::collections::BTreeMap<String, u64>,
}
impl Stats {
    pub fn value(&self) -> Value {
        json!({"files":self.files,"dirs":self.dirs,"errors":self.errors,"bytes":self.bytes,
        "visited":self.visited,"changed":self.changed,"removed":self.removed,"journal":self.journal,"full":self.full,
        "elapsed_ms":self.elapsed_ms,"phase":self.phase,"current":self.current,"workers":self.workers,
        "layout":if self.parts>0{"per-volume"}else{"single"},"parts":self.parts,"profile":self.profile,"engine":self.engine,"fallback":self.fallback,"timings":self.timings})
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
    pub fn with_cancel(flag: Arc<AtomicBool>) -> Self {
        Self {
            stop: flag,
            ..Default::default()
        }
    }
    pub fn from_env() -> Self {
        Self {
            directory: std::env::var_os("SI_CONTROL").map(PathBuf::from),
            ..Default::default()
        }
    }
    pub(crate) fn child(&self) -> Self {
        Self {
            stop: self.stop.clone(),
            pause: self.pause.clone(),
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
    pub fn install(&self, db: &mut Connection) -> R<()> {
        let current = self.clone();
        db.progress_handler(50000, Some(move || current.checkpoint().is_err()))?;
        Ok(())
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
    Stream(Receiver<io::Result<Option<Vec<Entry>>>>),
}
pub(crate) struct Readers {
    input: Option<Sender<Job>>,
    output: Option<Receiver<(Job, io::Result<Page>)>>,
    workers: Vec<thread::JoinHandle<()>>,
    stopping: Arc<AtomicBool>,
    pub width: usize,
}

type Gate = (Sender<()>, Receiver<()>);
struct Permit<'a>(&'a Gate);
impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let _ = self.0 .1.try_recv();
    }
}

fn device_limits(
    c: &Connection,
    profile: &str,
    n: usize,
) -> R<std::collections::HashMap<i64, Gate>> {
    use std::collections::HashMap;
    let mut limits = HashMap::new();
    if n <= 2 || !matches!(profile, "mixed" | "hdd" | "network") {
        return Ok(limits);
    }
    let mut groups = HashMap::new();
    let mut q = c.prepare("SELECT id,root FROM volumes")?;
    for row in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (v, path) = row?;
        let media = if profile == "mixed" {
            crate::ntfs::profile(&path)
        } else {
            profile
        };
        let limit = match media {
            "hdd" => 2,
            "network" => 4,
            _ => continue,
        };
        if n <= limit {
            continue;
        }
        #[cfg(windows)]
        let drive = crate::ntfs::win::disk_number(&path).map(|d| format!("disk-{d}"));
        #[cfg(not(windows))]
        let drive = None::<String>;
        let device = drive.unwrap_or_else(|| {
            path.split(['\\', '/'])
                .find(|s| !s.is_empty())
                .unwrap_or(&path)
                .to_lowercase()
        });
        let gate = groups.entry(device).or_insert_with(|| bounded::<()>(limit));
        limits.insert(v, gate.clone());
    }
    Ok(limits)
}
impl Drop for Readers {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.input.take();
        // Drain outstanding pages (including any stream receivers) before
        // joining, so a producer blocked on a large directory can finish.
        if let Some(rx) = self.output.take() {
            for page in rx {
                drop(page)
            }
        }

        for h in self.workers.drain(..) {
            let _ = h.join();
        }
    }
}
impl Readers {
    pub fn new(n: usize, exclusions: Exclusions, c: &Connection, profile: &str) -> R<Self> {
        let n = n.clamp(1, 64);
        let limits = Arc::new(device_limits(c, profile, n)?);
        let width = (n * 4).min(128);
        let (tx, requests) = bounded::<Job>(width);
        let (results, rx) = bounded(width);
        let exclusions = Arc::new(exclusions);
        let mut workers = Vec::new();
        let stopping = Arc::new(AtomicBool::new(false));
        for _ in 0..n {
            let rx = requests.clone();
            let output = results.clone();
            let rules = exclusions.clone();
            let stop = stopping.clone();
            let devices = limits.clone();
            workers.push(thread::spawn(move || {
                while let Ok(job) = rx.recv() {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let _permit = if let Some(gate) = devices.get(&job.volume) {
                        if gate.0.send(()).is_err() {
                            break;
                        }
                        Some(Permit(gate))
                    } else {
                        None
                    };
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let mut v = Vec::new();
                    let mut stream = None;
                    let result = listing::entries(&job.path, &rules, |e| {
                        if v.len() == 4096 {
                            if stream.is_none() {
                                // Deliver the first page before waiting for capacity on
                                // later pages. The writer drains one directory at a time.
                                let (tx, rx) = bounded(1);
                                output
                                    .send((job.clone(), Ok(Page::Stream(rx))))
                                    .map_err(|_| io::ErrorKind::BrokenPipe)?;
                                stream = Some(tx);
                            }
                            if let Some(tx) = &stream {
                                tx.send(Ok(Some(std::mem::take(&mut v))))
                                    .map_err(|_| io::ErrorKind::BrokenPipe)?;
                            }
                        }
                        v.push(e);
                        Ok(())
                    });
                    if let Some(tx) = stream {
                        if result.is_ok() && tx.send(Ok(Some(v))).is_err() {
                            continue;
                        }
                        let _ = tx.send(result.map(|_| None));
                    } else if output
                        .send((job, result.map(|_| Page::Buffered(v))))
                        .is_err()
                    {
                        break;
                    }
                }
            }));
        }
        Ok(Self {
            input: Some(tx),
            output: Some(rx),
            workers,
            stopping,
            width,
        })
    }
    pub fn send(&self, job: Job) -> R<()> {
        self.input.as_ref().unwrap().send(job)?;
        Ok(())
    }
    pub fn recv(&self) -> R<(Job, io::Result<Page>)> {
        Ok(self.output.as_ref().unwrap().recv()?)
    }
    pub fn visit(&self, page: Page, mut process: impl FnMut(Entry) -> R<()>) -> R<()> {
        match page {
            Page::Buffered(entries) => {
                for entry in entries {
                    process(entry)?;
                }
            }
            Page::Stream(rx) => {
                // EOF is explicit. A worker failure must roll back, not commit
                // a truncated directory. Dropping rx wakes a blocked producer.
                while let Some(entries) = rx.recv()?? {
                    for entry in entries {
                        process(entry)?;
                    }
                }
            }
        }
        Ok(())
    }
}

pub(crate) const INSERT:&str="INSERT INTO entries(volume,parent,name,kind,bytes,mtime,attrs,file_id,allocated) VALUES(?,?,?,?,?,?,?,?,?)";
pub(crate) fn add(db: &Connection, volume: i64, parent: Option<i64>, e: &Entry) -> R<i64> {
    db.prepare_cached(INSERT)?.execute(params![
        volume,
        parent,
        e.name,
        e.kind,
        e.bytes,
        e.mtime,
        e.attrs,
        e.fid,
        e.allocated
    ])?;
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
    settings.validate()?;
    let separate = if resume {
        storage::exists(&storage::read(db)?, "si_generation")?
    } else {
        settings.layout == "per-volume"
    };
    if separate {
        return crate::volumes::build(db, roots, resume, settings, control);
    }
    build_single(db, roots, resume, settings, control, false)
}

pub(crate) fn build_single(
    db: &Path,
    roots: &[String],
    resume: bool,
    settings: &Settings,
    control: &Control,
    raw: bool,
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
        let mut query =
            c.prepare("SELECT name,file_id FROM entries WHERE parent IS NULL AND kind=1")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let root: String = row.get(0)?;
            let expected: Option<String> = row.get(1)?;
            let actual = Entry::stat(Path::new(&root), root.clone())?;
            if actual.kind != 1 || (expected.is_some() && actual.fid != expected) {
                return Err(format!("Папка или том изменились с момента остановки: {root}").into());
            }
        }
        drop(rows);
        drop(query);
        c.execute("UPDATE scan_state SET status='running'", [])?;
    } else {
        initialize(&mut c, roots, settings, &exclusions)?;
    }
    control.install(&mut c)?;
    let result = run(&mut c, settings, exclusions, control, raw);
    c.progress_handler(0, None::<fn() -> bool>)?;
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
    raw: bool,
) -> R<Stats> {
    let start = Instant::now();
    let mut stats=c.query_row("SELECT count(CASE WHEN kind=0 THEN 1 END),count(CASE WHEN kind=1 THEN 1 END),coalesce(sum(bytes),0),(SELECT count(*) FROM errors) FROM entries",[],
        |r|Ok(Stats{files:r.get(0)?,dirs:r.get(1)?,bytes:r.get(2)?,errors:r.get(3)?,phase:"scan".into(),..Default::default()}))?;
    let roots = c
        .prepare("SELECT root FROM volumes ORDER BY id")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    (stats.profile, stats.workers) = settings.tuning(&roots);
    stats.engine = "directory".into();
    control.report(&mut stats, start);
    // Each MFT attempt is atomic. On an unsupported volume the original queue
    // remains intact, so even a cancelled attempt can resume by directory.
    #[cfg(windows)]
    if settings.engine == "mft" || (settings.engine == "auto" && crate::ntfs::win::elevated()) {
        crate::mft::try_volumes(c, &exclusions, settings, control, &mut stats, start)?;
    }
    let readers = Readers::new(stats.workers, exclusions, c, &stats.profile)?;
    let mut last = Instant::now();
    let mut cursor = 0i64;
    let mut pending = 0usize;
    let mut more = true;
    // Keep workers busy without waiting for the slowest directory of a wave.
    // Only remove a directory after all its children are durable in this
    // transaction. A resumed run starts its cursor at zero, including in-flight work.
    loop {
        control.checkpoint()?;
        let tx = c.transaction()?;
        let mut written = 0;
        let mut completed = 0;
        let batch_start = Instant::now();
        {
            let mut insert = tx.prepare_cached(INSERT)?;
            let mut schedule = tx.prepare_cached("INSERT INTO scan_dirs VALUES(?,?,?)")?;
            let mut finish = tx.prepare_cached("DELETE FROM scan_dirs WHERE id=?")?;
            let mut fetch = tx.prepare_cached(
                "SELECT id,volume,path FROM scan_dirs WHERE id>? ORDER BY id LIMIT ?",
            )?;
            loop {
                if more && pending <= readers.width * 3 / 4 {
                    let room = readers.width - pending;
                    let mut rows = fetch.query(params![cursor, room])?;
                    while let Some(row) = rows.next()? {
                        cursor = row.get(0)?;
                        readers.send(Job {
                            id: cursor,
                            volume: row.get(1)?,
                            path: PathBuf::from(row.get::<_, String>(2)?),
                            recursive: true,
                        })?;
                        pending += 1;
                    }
                    more = pending == readers.width;
                }
                if pending == 0 {
                    break;
                }
                let (job, result) = readers.recv()?;
                pending -= 1;
                let v = job.volume;
                match result {
                    Ok(page) => {
                        readers.visit(page, |e| {
                            if written % 512 == 0 {
                                control.checkpoint()?;
                            }
                            insert.execute(params![
                                v,
                                job.id,
                                e.name,
                                e.kind,
                                e.bytes,
                                e.mtime,
                                e.attrs,
                                e.fid,
                                e.allocated
                            ])?;
                            written += 1;
                            match e.kind {
                                0 => {
                                    stats.files += 1;
                                    stats.bytes += e.bytes as u64;
                                }
                                1 => {
                                    stats.dirs += 1;
                                    let path = job.path.join(&e.name);
                                    schedule.execute(params![
                                        tx.last_insert_rowid(),
                                        v,
                                        path.to_string_lossy()
                                    ])?;
                                    more = true;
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
                completed += 1;
                finish.execute([job.id])?;
                if last.elapsed() >= Duration::from_millis(200) {
                    stats.current = job.path.to_string_lossy().into_owned();
                    control.report(&mut stats, start);
                    last = Instant::now();
                    control.checkpoint()?;
                }
                if written >= settings.batch
                    || completed >= settings.batch
                    || batch_start.elapsed() >= Duration::from_millis(500)
                {
                    break;
                }
            }
        }
        tx.commit()?;
        if pending == 0 && !more {
            break;
        }
    }
    drop(readers);
    stats
        .timings
        .insert("enumerate_write".into(), start.elapsed().as_millis() as u64);
    if raw {
        control.checkpoint()?;
        let tx = c.transaction()?;
        tx.execute_batch("DROP TABLE scan_dirs; UPDATE scan_state SET status='complete';")?;
        tx.commit()?;
        stats.phase = "complete".into();
        control.report(&mut stats, start);
        return Ok(stats);
    }
    finish(c, stats, control, start)
}

pub(crate) fn finish(
    c: &mut Connection,
    mut stats: Stats,
    control: &Control,
    start: Instant,
) -> R<Stats> {
    control.checkpoint()?;
    stats.phase = "prepare".into();
    stats.current.clear();
    control.report(&mut stats, start);
    let tx = c.transaction()?;
    let phase = Instant::now();
    tx.execute_batch("CREATE INDEX IF NOT EXISTS identity_idx ON entries(volume,file_id) WHERE file_id IS NOT NULL;")?;
    catalog::check_links(&tx)?;
    stats
        .timings
        .insert("identity".into(), phase.elapsed().as_millis() as u64);
    catalog::rebuild_timed(&tx, |phase, elapsed| {
        stats.timings.insert(phase.into(), elapsed);
        control.report(&mut stats, start);
    })?;
    let (files, dirs, bytes) = tx.query_row(
        "SELECT sum(files),sum(dirs),sum(bytes) FROM volume_stats",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    stats.files = files;
    stats.dirs = dirs;
    stats.bytes = bytes;
    let phase = Instant::now();
    control.checkpoint()?;
    tx.execute_batch("DROP TABLE scan_dirs;UPDATE index_meta SET checked_at=unixepoch();
        INSERT OR REPLACE INTO si_root_checks(volume,checked_at,method)
        SELECT id,unixepoch(),'scan' FROM volumes WHERE NOT EXISTS(SELECT 1 FROM errors WHERE volume=volumes.id);
        UPDATE scan_state SET status='complete';")?;
    tx.commit()?;
    stats
        .timings
        .insert("commit".into(), phase.elapsed().as_millis() as u64);
    stats.phase = "complete".into();
    control.report(&mut stats, start);
    Ok(stats)
}
