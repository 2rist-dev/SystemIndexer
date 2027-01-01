use crate::{catalog, scan::Control, R};
use rusqlite::{
    backup::{Backup, StepResult},
    Connection, OpenFlags,
};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const VERSION: i64 = 3;
pub fn data_dir() -> std::io::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("SI_DATA_DIR").filter(|s| !s.is_empty()) {
        return std::path::absolute(dir);
    }
    let exe = std::env::current_exe()?;
    let dir = exe.parent().unwrap_or(Path::new("."));
    let root = if dir.ends_with("build/portable") {
        dir.parent().and_then(Path::parent).unwrap_or(dir)
    } else if dir.ends_with("dist") {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    };
    Ok(root.join("Data"))
}

pub fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// OS-owned lock, released even if the process terminates. A leftover empty
/// file is not a stale lock. The watcher and writer have independent leases.
pub struct Lease {
    _lock: File,
    _reservation: Option<File>,
}
impl Lease {
    fn acquire(path: &Path, suffix: &str) -> R<Option<Self>> {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(sibling(path, suffix))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self {
                _lock: file,
                _reservation: None,
            })),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }
    pub fn writer(path: &Path) -> R<Self> {
        let reservation = Self::reserve(path)?;
        let mut writer = Self::try_writer(path)?.ok_or("База уже обновляется другим процессом")?;
        writer._reservation = Some(reservation._lock);
        Ok(writer)
    }
    /// A staged rebuild excludes competing rebuilds, SQL writes and maintenance.
    /// Folder refreshes can keep writing the old, searchable index until publish.
    pub fn reserve(path: &Path) -> R<Self> {
        Self::acquire(path, ".rebuild.lock")?
            .ok_or_else(|| "База уже обновляется другим процессом".into())
    }
    pub(crate) fn try_writer(path: &Path) -> R<Option<Self>> {
        Self::acquire(path, ".writer.lock")
    }
    pub fn monitor(path: &Path) -> R<Self> {
        Self::acquire(path, ".watch.lock")?
            .ok_or_else(|| "База уже обновляется другим процессом".into())
    }
}

pub fn exists(c: &Connection, name: &str) -> rusqlite::Result<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?)",
        [name],
        |r| r.get(0),
    )
}

pub fn read(path: &Path) -> R<Connection> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    c.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; PRAGMA cache_size=-16384; PRAGMA busy_timeout=2500; PRAGMA mmap_size=268435456;")?;
    Ok(c)
}
pub fn write(path: &Path) -> R<Connection> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    c.execute_batch("PRAGMA busy_timeout=4000;PRAGMA cache_size=-65536;PRAGMA temp_store=MEMORY;PRAGMA mmap_size=268435456;")?;
    Ok(c)
}
pub fn wal(c: &Connection) -> R<()> {
    c.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA wal_autocheckpoint=4096;",
    )?;
    Ok(())
}
pub fn create(path: &Path) -> R<Connection> {
    // Atomic reservation: never commandeer a file another process just created.
    File::create_new(path)?;
    write(path)
}
pub fn validate(c: &Connection) -> R<i64> {
    let version: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version > VERSION {
        return Err(format!("Версия схемы {version} новее поддерживаемой").into());
    }
    let status: String = c.query_row("SELECT status FROM scan_state", [], |r| r.get(0))?;
    if status != "complete" {
        return Err(format!("Неполный индекс ({status})").into());
    }
    c.prepare(
        "SELECT id,volume,parent,name,kind,bytes,mtime,attrs,file_id,allocated FROM entries",
    )?;
    Ok(version)
}
pub fn check(c: &Connection, full: bool) -> R<()> {
    let check = if full {
        "PRAGMA integrity_check"
    } else {
        "PRAGMA quick_check"
    };
    let answer: String = c.query_row(check, [], |r| r.get(0))?;
    if answer != "ok" {
        return Err(answer.into());
    }
    Ok(())
}
/// Copy a consistent SQLite snapshot, including any committed WAL frames. The
/// destination is updated in one transaction. Readers can keep their handles.
pub fn copy_into(src: &Connection, dst: &mut Connection) -> R<()> {
    copy_controlled(src, dst, &Control::default())
}
fn copy_controlled(src: &Connection, dst: &mut Connection, ctl: &Control) -> R<()> {
    let job = Backup::new(src, dst)?;
    let mut last = Instant::now();
    loop {
        ctl.checkpoint()?;
        match job.step(1024)? {
            StepResult::Done => return Ok(()),
            StepResult::More => last = Instant::now(),
            StepResult::Busy | StepResult::Locked if last.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(30))
            }
            _ => return Err("База занята. Повторите операцию позже.".into()),
        }
    }
}
pub fn snapshot(c: &Connection, dst: &Path) -> R<()> {
    snapshot_controlled(c, dst, &Control::default())
}
fn staged_copy(c: &Connection, dst: &Path, control: &Control, migrate: bool) -> R<()> {
    if dst.exists() {
        return Err("Файл назначения уже существует".into());
    }
    let destination = std::path::absolute(dst)?;
    let parent = destination.parent().ok_or("Нет каталога назначения")?;
    let staging = tempfile::Builder::new()
        .prefix(".si-copy-")
        .suffix(".tmp")
        .tempfile_in(parent)?
        .into_temp_path();
    {
        let mut dest = write(&staging)?;
        control.install(&mut dest)?;
        copy_controlled(c, &mut dest, control)?;
        dest.execute_batch("PRAGMA journal_mode=DELETE;")?;
        if migrate {
            let tx = dest.transaction()?;
            catalog::rebuild(&tx)?;
            // A standalone migrated DB has no adjacent snapshot set.
            tx.execute_batch("DROP TABLE IF EXISTS si_generation;DROP TABLE IF EXISTS si_sources;DROP TABLE IF EXISTS si_parts;")?;
            tx.commit()?;
        }
        check(&dest, migrate)?;
    }
    control.checkpoint()?;
    staging.persist_noclobber(destination)?;
    Ok(())
}
pub(crate) fn snapshot_controlled(c: &Connection, dst: &Path, control: &Control) -> R<()> {
    staged_copy(c, dst, control, false)
}
pub fn backup(c: &Connection, db: &Path, why: &str) -> R<PathBuf> {
    let path = backup_path(db, why)?;
    snapshot(c, &path)?;
    Ok(path)
}
pub(crate) fn backup_path(db: &Path, why: &str) -> R<PathBuf> {
    let dir = sibling(db, ".backups");
    fs::create_dir_all(&dir)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    Ok(dir.join(format!("{why}-{now}.sqlite")))
}

/// Called under the writer lease. Pre-v3 databases retain a standalone backup.
/// All derived objects are created atomically, so interruption is retryable.
pub fn prepare(c: &mut Connection, db: &Path) -> R<bool> {
    let v = validate(c)?;
    if v == VERSION {
        if !exists(c, "si_root_checks")? {
            c.execute_batch("CREATE TABLE IF NOT EXISTS si_root_checks(volume INTEGER PRIMARY KEY,checked_at INTEGER,updated_at INTEGER,method TEXT)")?;
        }
        // Compatible with v3 readers. Build once, inside the writer's lease,
        // and keep the old ordering index on cancellation or disk-full.
        if !c.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name='si_children')",
            [],
            |r| r.get::<_, bool>(0),
        )? {
            let tx = c.transaction()?;
            catalog::children_index(&tx)?;
            tx.commit()?;
        }
        return Ok(false);
    }
    backup(c, db, "before-upgrade")?;
    wal(c)?;
    let tx = c.transaction()?;
    catalog::rebuild(&tx)?;
    tx.commit()?;
    Ok(true)
}
pub fn migrate(source: &Path, dest: &Path) -> R<()> {
    migrate_controlled(source, dest, &Control::default())
}
pub(crate) fn migrate_controlled(source: &Path, dest: &Path, control: &Control) -> R<()> {
    let src = read(source)?;
    validate(&src)?;
    staged_copy(&src, dest, control, true)
}
pub fn publish(stage: &Path, db: &Path) -> R<Option<PathBuf>> {
    let new = read(stage)?;
    validate(&new)?;
    check(&new, false)?;
    if db.exists() {
        let mut target = write(db)?;
        validate(&target)?;
        let previous = backup(&target, db, "before-scan")?;
        copy_into(&new, &mut target)?;
        Ok(Some(previous))
    } else {
        // A completed staging file must be self-contained before it can be renamed.
        drop(new);
        let c = write(stage)?;
        c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);PRAGMA journal_mode=DELETE;")?;
        drop(c);
        if db.exists() {
            return Err("Файл назначения уже существует".into());
        }
        fs::rename(stage, db)?;
        Ok(None)
    }
}
