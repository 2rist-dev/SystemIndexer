//! Optional per-volume staging. Each physical volume builds an independent,
//! resumable metadata snapshot. Only the unified database owns live search,
//! directory totals and the change log. Never fan a live write out to N files.
use crate::{
    listing::Entry,
    paths::{self, Exclusions},
    scan::{self, Control, Settings, Stats},
    storage, R, SCHEMA,
};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MANIFEST: &str = "
CREATE TABLE si_generation(id TEXT PRIMARY KEY, created_at INTEGER NOT NULL);
CREATE TABLE si_parts(part_key TEXT PRIMARY KEY, roots TEXT NOT NULL, state TEXT NOT NULL,
    entries INTEGER, db_bytes INTEGER, journals INTEGER, error TEXT, updated_at INTEGER,
    schema_version INTEGER, engine TEXT, fallbacks TEXT, errors INTEGER);
CREATE TABLE si_sources(volume INTEGER PRIMARY KEY,part_key TEXT NOT NULL,source_volume INTEGER NOT NULL);
";
const INIT: &str="
CREATE TABLE scan_config(rules TEXT);
CREATE TABLE scan_dirs(id INTEGER PRIMARY KEY,volume INTEGER,path TEXT);
CREATE TABLE journal_checkpoint(volume INTEGER PRIMARY KEY,journal_id TEXT NOT NULL,start_usn INTEGER NOT NULL);";
#[derive(Clone)]
struct Part {
    key: String,
    roots: Vec<String>,
    merged: bool,
}
#[derive(Debug)]
pub struct DatabaseCatalog {
    pub database: PathBuf,
    pub generation: Option<String>,
}
fn checked_key(key: &str) -> R<&str> {
    if key.is_empty() || key.len() > 64 || !key.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    {
        return Err("Недопустимый идентификатор набора".into());
    }
    Ok(key)
}
fn checked_dir(path: &Path) -> R<()> {
    let info = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if info.file_attributes() & 1024 != 0 {
            return Err("Каталог снимков перенаправлен".into());
        }
    }
    if !info.is_dir() || info.is_symlink() {
        return Err("Недопустимый каталог снимков".into());
    }
    Ok(())
}

fn identifier(root: &str) -> R<String> {
    let e = Entry::stat(Path::new(root), root.into())?;
    if e.kind != 1 {
        return Err("Выберите папку без перенаправления".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
        };
        let name = Path::new(root)
            .as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let mut mount = vec![0u16; 32768];
        let mut guid = [0u16; 128];
        // SAFETY: input is NUL-terminated. The output arrays are sized in WCHARs.
        if unsafe {
            GetVolumePathNameW(name.as_ptr(), mount.as_mut_ptr(), mount.len() as u32) != 0
                && GetVolumeNameForVolumeMountPointW(
                    mount.as_ptr(),
                    guid.as_mut_ptr(),
                    guid.len() as u32,
                ) != 0
        } {
            let label = String::from_utf16_lossy(
                &guid[..guid.iter().position(|u| *u == 0).unwrap_or(guid.len())],
            );
            if let Some((_, tail)) = label.split_once('{') {
                if let Some((key, _)) = tail.split_once('}') {
                    return Ok(checked_key(key)?.to_ascii_lowercase());
                }
            }
        }
    }
    let serial = e
        .fid
        .as_deref()
        .and_then(|s| s.split_once(':'))
        .map(|p| p.0)
        .ok_or("У тома нет постоянного идентификатора. Выберите единую базу.")?;
    Ok(checked_key(serial)?.to_string())
}
fn group(roots: &[String]) -> R<Vec<Part>> {
    let mut groups = BTreeMap::<String, Vec<String>>::new();
    for root in roots {
        groups
            .entry(identifier(root)?)
            .or_default()
            .push(root.clone());
    }
    Ok(groups
        .into_iter()
        .map(|(key, roots)| Part {
            key,
            roots,
            merged: false,
        })
        .collect())
}
fn parts(db: &Connection) -> R<Vec<Part>> {
    let mut q = db.prepare("SELECT part_key,roots,state FROM si_parts ORDER BY part_key")?;
    let mut rows = q.query([])?;
    let mut list = Vec::new();
    while let Some(r) = rows.next()? {
        let key: String = r.get(0)?;
        checked_key(&key)?;
        let roots: Vec<String> = serde_json::from_str(&r.get::<_, String>(1)?)?;
        if roots.is_empty() {
            return Err("Нет корней тома".into());
        }
        list.push(Part {
            key,
            roots,
            merged: r.get::<_, String>(2)? == "merged",
        });
    }
    if list.is_empty() {
        return Err("Нет томов".into());
    }
    Ok(list)
}

impl DatabaseCatalog {
    pub fn open(path: &Path) -> R<Self> {
        let c = storage::read(path)?;
        Self::from_connection(path, &c)
    }
    pub fn from_connection(path: &Path, c: &Connection) -> R<Self> {
        let generation = if storage::exists(c, "si_generation")? {
            let id: String = c.query_row("SELECT id FROM si_generation", [], |r| r.get(0))?;
            Some(checked_key(&id)?.to_string())
        } else {
            None
        };
        Ok(Self {
            database: paths::absolute(path)?,
            generation,
        })
    }
    fn home(&self) -> R<PathBuf> {
        let gen = self
            .generation
            .as_deref()
            .ok_or("Эта база собрана без раздельных снимков")?;
        let dir = storage::sibling(&self.database, ".volumes");
        checked_dir(&dir)?;
        let home = dir.join(checked_key(gen)?);
        checked_dir(&home)?;
        checked_dir(&home.join("volumes"))?;
        Ok(home)
    }
    fn create_set(&self) -> R<()> {
        let dir = storage::sibling(&self.database, ".volumes");
        if !dir.exists() {
            fs::create_dir(&dir)?;
        }
        checked_dir(&dir)?;
        let home = dir.join(checked_key(
            self.generation.as_deref().ok_or("Missing generation")?,
        )?);
        fs::create_dir(&home)?;
        fs::create_dir(home.join("volumes"))?;
        Ok(())
    }
    fn part_path(&self, key: &str) -> R<PathBuf> {
        Ok(self
            .home()?
            .join("volumes")
            .join(format!("{}.sqlite", checked_key(key)?)))
    }
    pub fn describe(&self) -> R<Value> {
        let c = storage::read(&self.database)?;
        if self.generation.is_none() {
            return Ok(json!({"layout":"single","database":self.database}));
        }
        let mut rows = Vec::new();
        for p in parts(&c)? {
            let path = self.part_path(&p.key).ok();
            let mut row=c.query_row("SELECT state,entries,db_bytes,journals,error,updated_at,schema_version,engine,errors FROM si_parts WHERE part_key=?",
                [&p.key],|r|Ok(json!({"key":p.key,"roots":p.roots,"state":r.get::<_,String>(0)?,"entries":r.get::<_,Option<i64>>(1)?,
                "db_bytes":r.get::<_,Option<i64>>(2)?,"journals":r.get::<_,Option<i64>>(3)?,"error":r.get::<_,Option<String>>(4)?,
                "updated_at":r.get::<_,Option<i64>>(5)?,"schema_version":r.get::<_,Option<i64>>(6)?,"engine":r.get::<_,Option<String>>(7)?,"errors":r.get::<_,Option<i64>>(8)?})))?;
            row["available"] = json!(path.as_ref().is_some_and(|s| s.is_file()));
            row["path"] = json!(path);
            rows.push(row);
        }
        Ok(
            json!({"layout":"per-volume","database":self.database,"generation":self.generation,
            "catalog":self.home().ok().map(|p|p.join("catalog.sqlite")),"snapshots":"initial_scan","parts":rows}),
        )
    }
}

fn ensure_regular(file: &Path) -> R<()> {
    let meta = fs::symlink_metadata(file)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 1024 != 0 {
            return Err("Снимок перенаправлен".into());
        }
    }
    if !meta.is_file() || meta.is_symlink() {
        return Err("Неверный тип файла снимка".into());
    }
    Ok(())
}

fn manifest(db: &Connection, cat: &DatabaseCatalog) -> R<()> {
    let path = cat.home()?.join("catalog.sqlite");
    if !path.exists() {
        let m = storage::create(&path)?;
        m.execute_batch(MANIFEST)?;
    }
    ensure_regular(&path)?;
    db.execute(
        "ATTACH DATABASE ? AS manifest",
        [path.to_string_lossy().as_ref()],
    )?;
    let tx = db.unchecked_transaction()?;
    tx.execute_batch("DELETE FROM manifest.si_generation; DELETE FROM manifest.si_parts; DELETE FROM manifest.si_sources;
        INSERT INTO manifest.si_generation SELECT * FROM main.si_generation;
        INSERT INTO manifest.si_parts SELECT * FROM main.si_parts;
        INSERT INTO manifest.si_sources SELECT * FROM main.si_sources;")?;
    tx.commit()?;
    db.execute_batch("DETACH DATABASE manifest;")?;
    Ok(())
}

fn verify_part(c: &Connection, part: &Part) -> R<()> {
    storage::validate(c)?;
    let roots = c
        .prepare("SELECT root FROM volumes ORDER BY id")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if roots != part.roots {
        return Err("Корни снимка не совпадают с каталогом".into());
    }
    let ok:bool=c.query_row("SELECT count(*)=(SELECT count(*) FROM volumes) AND count(*)>0 FROM entries WHERE parent IS NULL AND kind=1",[],|r|r.get(0))?;
    if !ok {
        return Err("Повреждены корни снимка".into());
    }
    Ok(())
}

fn stage(part: &Part, path: &Path, settings: &Settings, ctl: &Control) -> R<Stats> {
    ctl.checkpoint()?;
    let resume = path.exists();
    if !resume && part.merged {
        return Err("Нет снимка ранее объединённого тома".into());
    }
    if resume {
        ensure_regular(path)?;
        let src = storage::read(path)?;
        let status: String = src.query_row("SELECT status FROM scan_state", [], |r| r.get(0))?;
        let existing = src
            .prepare("SELECT root FROM volumes ORDER BY id")?
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if existing != part.roots {
            return Err("Изменились корни снимка".into());
        }
        if status == "complete" {
            verify_part(&src, part)?;
            let stats=src.query_row("SELECT count(CASE WHEN kind=0 THEN 1 END),count(CASE WHEN kind=1 THEN 1 END),coalesce(sum(bytes),0),(SELECT count(*) FROM errors) FROM entries",[],
                |r|Ok(Stats{files:r.get(0)?,dirs:r.get(1)?,bytes:r.get(2)?,errors:r.get(3)?,engine:"snapshot".into(),..Default::default()}))?;
            return Ok(stats);
        }
    }
    for root in &part.roots {
        if identifier(root)? != part.key {
            return Err(format!("Сменился том {root}").into());
        }
    }
    scan::build_single(path, &part.roots, resume, settings, ctl, true)
}

fn accumulate(all: &mut Stats, local: &Stats) {
    all.files += local.files;
    all.dirs += local.dirs;
    all.bytes += local.bytes;
    all.visited += local.visited;
    all.errors += local.errors;
}

fn stage_all(
    c: &Connection,
    cat: &DatabaseCatalog,
    jobs: &[Part],
    settings: &Settings,
    control: &Control,
    stats: &mut Stats,
    start: Instant,
) -> R<()> {
    // Small volumes must not form a barrier between two large drives.
    // Two independent writers keep memory bounded and leave enough readers
    // per SSD even when more than four volumes are present.
    let concurrency = jobs.len().min(settings.workers.clamp(1, 2));
    let mut config = settings.clone();
    // A shard lives under its own generation. Keep both the real database
    // and the output checkpoint excluded from the trees it scans.
    if let Some(target) = &settings.target {
        if paths::absolute(target)? != cat.database {
            config.rules.push('\n');
            config
                .rules
                .push_str(&paths::absolute(target)?.to_string_lossy());
        }
    }
    config.target = Some(cat.database.clone());
    config.layout = "single".into();
    config.workers = (settings.workers / concurrency).max(1);
    stats.phase = "volumes".into();
    stats.parts = jobs.len();
    stats.workers = config.workers * concurrency;
    stats.profile = settings.profile.clone();
    control.report(stats, start);
    let queue = jobs
        .iter()
        .map(|p| Ok((p, cat.part_path(&p.key)?)))
        .collect::<R<Vec<_>>>()?;
    let reports = thread::scope(|scope| -> R<Vec<_>> {
        let (tx, rx) = crossbeam_channel::unbounded();
        let (send, results) = crossbeam_channel::unbounded();
        for item in queue {
            tx.send(item).map_err(|_| "Очередь томов закрыта")?;
        }
        drop(tx);
        let mut controls = Vec::new();
        for _ in 0..concurrency {
            let worker = control.child();
            controls.push(worker.clone());
            let cfg = &config;
            let rx = rx.clone();
            let send = send.clone();
            scope.spawn(move || {
                for (part, path) in rx {
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        stage(part, &path, cfg, &worker).map_err(|e| e.to_string())
                    }))
                    .unwrap_or_else(|_| Err("Прервался поток тома".into()));
                    if send.send((part, outcome)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(send);
        let mut reports = Vec::new();
        let mut finished = stats.clone();
        while reports.len() < jobs.len() {
            control.checkpoint()?;
            match results.recv_timeout(Duration::from_millis(60)) {
                Ok((part, result)) => {
                    if let Ok(local) = &result {
                        accumulate(&mut finished, local)
                    }
                    reports.push((part, result));
                }
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => (),
                Err(_) => return Err("Прервалась очередь томов".into()),
            }
            let mut total = finished.clone();
            for ctl in &controls {
                let current = ctl.status();
                if current.phase != "complete" {
                    accumulate(&mut total, &current);
                    if !current.current.is_empty() {
                        total.current = current.current;
                    }
                }
            }
            control.report(&mut total, start);
        }
        Ok(reports)
    })?;
    {
        let mut error = None;
        for (part, result) in reports {
            match result {
                Ok(local) => {
                    accumulate(stats, &local);
                    if stats.engine.is_empty() {
                        stats.engine = local.engine.clone();
                    } else if stats.engine != local.engine {
                        stats.engine = "mixed".into();
                    }
                    stats.fallback.extend(local.fallback.iter().cloned());
                    let path = cat.part_path(&part.key)?;
                    let shard = storage::read(&path)?;
                    verify_part(&shard, part)?;
                    let (count, journals): (i64, i64) = shard.query_row(
                        "SELECT count(*),(SELECT count(*) FROM journal_checkpoint) FROM entries",
                        [],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    c.execute("UPDATE si_parts SET state=CASE WHEN state='merged' THEN state ELSE 'ready' END,
                        entries=?,db_bytes=?,journals=?,error=NULL,updated_at=unixepoch(),schema_version=?,engine=?,fallbacks=?,errors=? WHERE part_key=?",
                        params![count,fs::metadata(path)?.len(),journals,storage::validate(&shard)?,local.engine,serde_json::to_string(&local.fallback)?,local.errors,part.key])?;
                }
                Err(e) => {
                    c.execute("UPDATE si_parts SET state='error',error=?,updated_at=unixepoch() WHERE part_key=?",params![e,part.key])?;
                    error = Some(e);
                }
            }
        }
        control.checkpoint()?;
        manifest(c, cat)?;
        if let Some(e) = error {
            return Err(e.into());
        }
        control.report(stats, start);
    }
    Ok(())
}

// Merge one completed snapshot per transaction. A crash can leave a whole
// volume pending or merged, never a partial tree with rebased parent IDs.
fn merge(c: &mut Connection, cat: &DatabaseCatalog, part: &Part, control: &Control) -> R<()> {
    let path = cat.part_path(&part.key)?;
    ensure_regular(&path)?;
    c.execute(
        "ATTACH DATABASE ? AS source",
        [path.to_string_lossy().as_ref()],
    )?;
    let tx = c.transaction()?;
    let last: i64 = tx.query_row("SELECT coalesce(max(id),0) FROM main.entries", [], |r| {
        r.get(0)
    })?;
    let v: i64 = tx.query_row("SELECT coalesce(max(id),0) FROM main.volumes", [], |r| {
        r.get(0)
    })?;
    tx.execute(
        "INSERT INTO main.volumes SELECT id+?,root FROM source.volumes",
        [v],
    )?;
    tx.execute(
        "INSERT INTO main.si_sources SELECT id+?, ?,id FROM source.volumes",
        params![v, part.key],
    )?;
    let rows=tx.execute("INSERT INTO main.entries(id,volume,parent,name,kind,bytes,mtime,attrs,file_id,allocated)
        SELECT id+?1,volume+?2,parent+?1,name,kind,bytes,mtime,attrs,file_id,allocated FROM source.entries ORDER BY id",params![last,v])?;
    tx.execute(
        "INSERT INTO main.mounts SELECT volume+?,path FROM source.mounts",
        [v],
    )?;
    tx.execute(
        "INSERT INTO main.errors SELECT volume+?,path,message FROM source.errors",
        [v],
    )?;
    tx.execute("INSERT INTO main.journal_checkpoint SELECT volume+?,journal_id,start_usn FROM source.journal_checkpoint",[v])?;
    if tx.execute("UPDATE main.si_parts SET state='merged',updated_at=unixepoch() WHERE part_key=? AND entries=? AND state='ready'",params![part.key,rows])?!=1 {
        return Err("Снимок изменился до объединения".into())
    }
    control.checkpoint()?;
    tx.commit()?;
    c.execute_batch("DETACH DATABASE source")?;
    Ok(())
}

pub(crate) fn build(
    db: &Path,
    roots: &[String],
    resume: bool,
    settings: &Settings,
    control: &Control,
) -> R<Stats> {
    let start = Instant::now();
    let _lease = storage::Lease::writer(db)?;
    let owner = settings
        .target
        .as_deref()
        .filter(|p| crate::monitor::checkpoint(p) == db)
        .unwrap_or(db);
    let excluded = Exclusions::new(db, &settings.rules, settings.target.as_deref())?;
    let mut c;
    let cat;
    if resume {
        c = storage::write(db)?;
        if !storage::exists(&c, "scan_dirs")? {
            return Err("Индекс уже собран".into());
        }
        let saved: String = c.query_row("SELECT rules FROM scan_config", [], |r| r.get(0))?;
        if saved != settings.rules {
            return Err("Для продолжения нужны прежние исключения".into());
        }
        cat = DatabaseCatalog::from_connection(owner, &c)?;
        cat.home()?;
        c.execute("UPDATE scan_state SET status='running'", [])?;
    } else {
        let roots = paths::normalized_roots(roots, &excluded)?;
        let list = group(&roots)?;
        c = storage::create(db)?;
        let id = format!(
            "{:x}-{:x}",
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
            std::process::id()
        );
        cat = DatabaseCatalog {
            database: paths::absolute(owner)?,
            generation: Some(id.clone()),
        };
        cat.create_set()?;
        let tx = c.transaction()?;
        tx.execute_batch(SCHEMA)?;
        tx.execute_batch(INIT)?;
        tx.execute_batch(MANIFEST)?;
        tx.execute("INSERT INTO scan_config VALUES(?)", [&settings.rules])?;
        tx.execute("INSERT INTO si_generation VALUES(?,unixepoch())", [&id])?;
        for part in list {
            tx.execute("INSERT INTO si_parts(part_key,roots,state,updated_at) VALUES(?,?,'pending',unixepoch())",params![part.key,serde_json::to_string(&part.roots)?])?;
        }
        tx.commit()?;
    }
    storage::wal(&c)?;
    manifest(&c, &cat)?;
    let jobs = parts(&c)?;
    control.install(&mut c)?;
    let result = (|| -> R<Stats> {
        let mut stats = Stats::default();
        stage_all(&c, &cat, &jobs, settings, control, &mut stats, start)?;
        stats
            .timings
            .insert("parallel_scan".into(), start.elapsed().as_millis() as u64);
        stats.phase = "merge".into();
        let at = Instant::now();
        for part in &jobs {
            control.checkpoint()?;
            if part.merged {
                continue;
            }
            stats.current = part.roots.join(" · ");
            control.report(&mut stats, start);
            merge(&mut c, &cat, part, control)?;
        }
        manifest(&c, &cat)?;
        stats
            .timings
            .insert("merge".into(), at.elapsed().as_millis() as u64);
        scan::finish(&mut c, stats, control, start)
    })();
    c.progress_handler(0, None::<fn() -> bool>)?;
    if result.is_err() {
        c.execute(
            "UPDATE scan_state SET status=?",
            [if control.cancelled() {
                "cancelled"
            } else {
                "interrupted"
            }],
        )?;
    }
    result
}

impl DatabaseCatalog {
    pub fn check(&self, control: &Control) -> R<Value> {
        let mut main = storage::read(&self.database)?;
        control.install(&mut main)?;
        main.execute_batch("BEGIN")?;
        let version = storage::validate(&main)?;
        storage::check(&main, true)?;
        let mut n = 0;
        if let Some(id) = &self.generation {
            let catalog = self.home()?.join("catalog.sqlite");
            ensure_regular(&catalog)?;
            let manifest = storage::read(&catalog)?;
            storage::check(&manifest, true)?;
            let saved: String =
                manifest.query_row("SELECT id FROM si_generation", [], |r| r.get(0))?;
            if &saved != id {
                return Err("Неверное поколение каталога".into());
            }
            let list = parts(&main)?;
            if parts(&manifest)?.len() != list.len() {
                return Err("Не совпадает список томов".into());
            }
            for part in list {
                control.checkpoint()?;
                let path = self.part_path(&part.key)?;
                ensure_regular(&path)?;
                let mut src = storage::read(&path)?;
                control.install(&mut src)?;
                verify_part(&src, &part)?;
                storage::check(&src, true)?;
                let count: i64 = src.query_row("SELECT count(*) FROM entries", [], |r| r.get(0))?;
                for c in [&main, &manifest] {
                    let valid:bool=c.query_row("SELECT state='merged' AND entries=? AND roots=? FROM si_parts WHERE part_key=?",
                        params![count,serde_json::to_string(&part.roots)?,part.key],|r|r.get(0))?;
                    if !valid {
                        return Err("Снимок не совпадает с каталогом".into());
                    }
                }
                n += 1;
            }
        }
        Ok(json!({"integrity":"ok","parts":n,"schema":version,"generation":self.generation}))
    }
    pub fn backup_set(&self, destination: &Path, control: &Control) -> R<Value> {
        if destination.exists() {
            return Err("Укажите новое имя базы для копии".into());
        }
        let _guard = storage::Lease::writer(destination)?;
        let target = Self {
            database: paths::absolute(destination)?,
            generation: self.generation.clone(),
        };
        let src = storage::read(&self.database)?;
        src.execute_batch("BEGIN")?;
        storage::validate(&src)?;
        if Self::from_connection(&self.database, &src)?.generation != self.generation {
            return Err("Сменилось поколение базы".into());
        }
        let mut count = 0;
        if self.generation.is_some() {
            target.create_set()?;
            for part in parts(&src)? {
                control.checkpoint()?;
                let file = self.part_path(&part.key)?;
                ensure_regular(&file)?;
                let shard = storage::read(&file)?;
                verify_part(&shard, &part)?;
                storage::snapshot_controlled(&shard, &target.part_path(&part.key)?, control)?;
                count += 1;
            }
            let metadata = self.home()?.join("catalog.sqlite");
            ensure_regular(&metadata)?;
            storage::snapshot(
                &storage::read(&metadata)?,
                &target.home()?.join("catalog.sqlite"),
            )?;
        }
        control.checkpoint()?;
        storage::snapshot_controlled(&src, destination, control)?;
        Ok(json!({"path":target.database,"parts":count,"generation":self.generation}))
    }
    /// Extract a standalone, searchable index into a new file. Do not replace
    /// the live data or replay stale rows over changes recorded since scanning.
    pub fn restore(&self, key: &str, destination: &Path, control: &Control) -> R<Value> {
        let c = storage::read(&self.database)?;
        let part = parts(&c)?
            .into_iter()
            .find(|p| p.key == key)
            .ok_or("Неизвестный том")?;
        let src = self.part_path(key)?;
        ensure_regular(&src)?;
        verify_part(&storage::read(&src)?, &part)?;
        let _guard = storage::Lease::writer(destination)?;
        control.checkpoint()?;
        storage::migrate_controlled(&src, destination, control)?;
        Ok(json!({"path":destination,"key":key,"roots":part.roots,"source":"initial_scan"}))
    }
}
