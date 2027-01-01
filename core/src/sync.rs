//! In-place, transactional changes. Keep the last useful snapshot if a directory
//! is inaccessible. A USN cursor is advanced only in the same commit as the data.
use crate::{
    journal::{self, Cursor, Plan},
    listing::Entry,
    paths::Exclusions,
    scan::{self, Control, Job, Page, Readers, Settings, Stats},
    search::Paths,
    storage, R,
};
use rusqlite::{params, Connection, OptionalExtension};
use std::{
    cell::OnceCell,
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Default)]
pub struct Memory {
    // Unrelated USN changes must not cause the index itself to be written every tick.
    // A crash may replay such events, but never loses a committed file change.
    pub(crate) seen: HashMap<i64, Cursor>,
    revision: Option<String>,
}
#[derive(Default, Clone, Copy)]
struct Metrics {
    files: i64,
    dirs: i64,
    bytes: i64,
    identities: i64,
    allocation: i64,
    unknown: i64,
}

#[derive(Default)]
struct Delta {
    volumes: HashMap<i64, Metrics>,
    touched: HashSet<(i64, String)>,
    errors_changed: bool,
    recompute: bool,
}
fn physical(c: &Connection, vol: i64, fid: &str) -> R<(i64, i64, i64)> {
    Ok(c.prepare_cached("SELECT count(*),CASE WHEN count(allocated)=count(*) AND min(allocated)=max(allocated) THEN max(allocated) END
        FROM entries WHERE volume=? AND file_id=? AND kind=0")?
        .query_row(params![vol,fid],|r|{
            let n:i64=r.get(0)?;let allocation:Option<i64>=r.get(1)?;
            Ok((i64::from(n>0),allocation.unwrap_or(0),i64::from(n>0&&allocation.is_none())))
        })?)
}
impl Delta {
    fn account(&mut self, db: &Connection, vol: i64, e: &Entry, sign: i64) -> R<()> {
        let d = self.volumes.entry(vol).or_default();
        if e.kind == 1 {
            d.dirs += sign;
            return Ok(());
        }
        if e.kind != 0 {
            return Ok(());
        }
        d.files += sign;
        d.bytes += sign * e.bytes;
        if let Some(fid) = e.fid.as_deref().filter(|s| !s.is_empty()) {
            // Charge a group of hard links once. Subtract the old contribution
            // before its first mutation; add the final contribution at commit.
            if self.touched.len() >= 8192 {
                self.recompute = true;
                self.touched.clear();
            }
            if !self.recompute && self.touched.insert((vol, fid.to_owned())) {
                let (n, bytes, unknown) = physical(db, vol, fid)?;
                d.identities -= n;
                d.allocation -= bytes;
                d.unknown -= unknown;
            }
        } else {
            d.identities += sign;
            d.allocation += sign * e.allocated.unwrap_or(0);
            d.unknown += sign * i64::from(e.allocated.is_none());
        }
        Ok(())
    }
    fn apply(self, c: &Connection) -> R<()> {
        if self.recompute {
            crate::catalog::check_links(c)?;
            crate::catalog::totals(c)?;
            c.execute_batch(crate::catalog::STATS)?;
            return Ok(());
        }
        let mut volumes = self.volumes;
        for (vol, fid) in self.touched {
            // Refresh non-unique IDs from one real handle. A directory enumeration
            // may lag a write made to the same file via another name.
            let mut query=c.prepare_cached("SELECT id,parent,bytes,mtime,allocated FROM entries WHERE volume=? AND file_id=? AND kind=0")?;
            let links = query
                .query_map(params![vol, fid], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, Option<i64>>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if links.len() > 1 {
                let mut paths = Paths::default();
                let actual = links.iter().find_map(|l| {
                    crate::listing::actual_file(Path::new(&paths.path(c, l.0).ok()?), &fid).ok()
                });
                if let Some((size, mtime, allocated)) = actual {
                    for (id, parent, old, time, alloc) in links {
                        if (old, time, alloc) == (size, mtime, allocated) {
                            continue;
                        }
                        c.prepare_cached(
                            "UPDATE entries SET bytes=?,mtime=?,allocated=? WHERE id=?",
                        )?
                        .execute(params![size, mtime, allocated, id])?;
                        volumes.entry(vol).or_default().bytes += size - old;
                        update_ancestors(c, parent, size - old)?;
                    }
                }
            }
            let (n, bytes, unknown) = physical(c, vol, &fid)?;
            let d = volumes.entry(vol).or_default();
            d.identities += n;
            d.allocation += bytes;
            d.unknown += unknown;
        }
        for (v, d) in volumes {
            c.execute("UPDATE volume_stats SET files=files+?1,dirs=dirs+?2,bytes=bytes+?3 WHERE volume=?4",
                params![d.files,d.dirs,d.bytes,v])?;
            c.execute("INSERT INTO volume_physical_stats(volume,identities,allocated_known,unknown) VALUES(?1,?2,?3,?4)
                ON CONFLICT(volume) DO UPDATE SET identities=identities+?2,allocated_known=allocated_known+?3,unknown=unknown+?4",
                params![v,d.identities,d.allocation,d.unknown])?;
        }
        Ok(())
    }
}
fn update_ancestors(c: &Connection, parent: i64, delta: i64) -> R<()> {
    if delta != 0 {
        c.prepare_cached("WITH RECURSIVE ancestors(id) AS (SELECT ?1 UNION SELECT e.parent FROM entries e JOIN ancestors a ON e.id=a.id WHERE e.parent IS NOT NULL)
                UPDATE directory_totals SET total=total+?2 WHERE id IN (SELECT id FROM ancestors)")?.execute(params![parent,delta])?;
    }
    Ok(())
}
struct Batch<'a> {
    tx: &'a Connection,
    delta: Delta,
    stats: &'a mut Stats,
    control: &'a Control,
    queue: VecDeque<Job>,
    queued: HashSet<i64>,
    start: Instant,
    last: Instant,
}
fn read_entry(r: &rusqlite::Row<'_>) -> rusqlite::Result<(i64, Entry)> {
    Ok((
        r.get(0)?,
        Entry {
            name: r.get(1)?,
            kind: r.get(2)?,
            bytes: r.get(3)?,
            mtime: r.get(4)?,
            attrs: r.get::<_, Option<i64>>(5)?.unwrap_or(0),
            fid: r.get(6)?,
            allocated: r.get(7)?,
        },
    ))
}
impl Batch<'_> {
    fn schedule(&mut self, job: Job) {
        if self.queued.insert(job.id) {
            self.queue.push_back(job)
        }
    }

    fn change(&self, action: &str, path: &Path, old: Option<&Path>, e: &Entry) -> R<()> {
        self.tx.prepare_cached("INSERT INTO change_log(at,action,path,previous_path,kind,bytes) VALUES(unixepoch(),?,?,?,?,?)")?
            .execute(params![action,path.to_string_lossy(),old.map(Path::to_string_lossy),e.kind,e.bytes])?;
        Ok(())
    }
    fn remove(&mut self, job: &Job, id: i64, item: &Entry) -> R<i64> {
        let c = self.tx;
        let path = job.path.join(&item.name);
        let mut bytes = 0;
        if item.kind == 1 {
            let mut query=c.prepare_cached("WITH RECURSIVE subtree(id) AS
                (SELECT ?1 UNION ALL SELECT x.id FROM entries x JOIN subtree s ON x.parent=s.id)
                SELECT id,name,kind,bytes,mtime,attrs,file_id,allocated FROM entries WHERE id IN (SELECT id FROM subtree)")?;
            for r in query.query_map([id], read_entry)? {
                let (child, e) = r?;
                self.delta.account(c, job.volume, &e, -1)?;
                if e.kind == 0 {
                    bytes += e.bytes
                }
                if e.kind == 1 {
                    c.prepare_cached("DELETE FROM directory_totals WHERE id=?")?
                        .execute([child])?;
                }
            }
            drop(query);
            self.stats.removed += c
                .prepare_cached(
                    "WITH RECURSIVE subtree(id) AS (
                SELECT ?1 UNION ALL SELECT e.id FROM entries e JOIN subtree s ON e.parent=s.id)
                DELETE FROM entries WHERE id IN (SELECT id FROM subtree)",
                )?
                .execute([id])? as u64;
            let s = path.to_string_lossy();
            c.execute(
                "DELETE FROM errors WHERE volume=?1 AND (path=?2 OR substr(path,1,length(?3))=?3)",
                params![job.volume, s, format!("{}{}", s, std::path::MAIN_SEPARATOR)],
            )?;
        } else {
            self.delta.account(c, job.volume, item, -1)?;
            if item.kind == 0 {
                bytes = item.bytes
            }
            self.stats.removed += c
                .prepare_cached("DELETE FROM entries WHERE id=?")?
                .execute([id])? as u64;
        }
        self.change("removed", &path, None, item)?;
        Ok(bytes)
    }
    fn reconcile(&mut self, job: &Job, readers: &Readers, page: Page) -> R<()> {
        let c = self.tx;
        let vol = job.volume;
        let mut children = HashMap::new();
        {
            let mut stmt=c.prepare_cached("SELECT id,name,kind,bytes,mtime,attrs,file_id,allocated FROM entries WHERE parent=?")?;
            for result in stmt.query_map([job.id], read_entry)? {
                let (id, e) = result?;
                if children.insert(e.name.clone(), (id, e)).is_some() {
                    return Err("Повторяющиеся имена в индексе. Перестройте индекс.".into());
                }
            }
        }
        let mut total = 0i64;
        let mut additions = vec![];
        let mut seen = 0u32;
        readers.visit(page,|e|{
            seen+=1;
            if seen%512==0 {self.control.checkpoint()?;}
            match e.kind {0=>{self.stats.files+=1;self.stats.bytes+=e.bytes as u64},1=>self.stats.dirs+=1,_=>()}
            let Some((id,old))=children.remove(&e.name) else {
                additions.push(e);return Ok(())
            };
            // A replaced folder needs enumeration even if the visible name is unchanged.
            let mut e=e;
            if e.kind==0 && e!=old && e.fid.is_some() && e.fid==old.fid {
                let fid=e.fid.as_ref().unwrap();
                let multiple:bool=c.prepare_cached("SELECT EXISTS(SELECT 1 FROM entries WHERE volume=? AND file_id=? AND id<>?)")?
                    .query_row(params![vol,fid,id],|r|r.get(0))?;
                if multiple{
                    if let Ok((bytes,mtime,allocated))=crate::listing::actual_file(&job.path.join(&e.name),fid){
                        e.bytes=bytes;e.mtime=mtime;e.allocated=allocated;
                    }
                }
            }
            let replaced=e.kind==1 && e.fid.is_some() && old.fid.is_some() && old.fid!=e.fid;
            if e.kind!=old.kind || replaced{
                total-=self.remove(job,id,&old)?;
                additions.push(e);
            }else{
                if e!=old {
                    let logical=e.bytes-old.bytes;
                    let alloc_only=logical==0&&old.mtime==e.mtime&&old.attrs==e.attrs&&old.fid==e.fid;
                    if e.kind==0{
                        self.delta.account(c,vol,&old,-1)?;
                        self.delta.account(c,vol,&e,1)?;
                        total+=logical;
                    }
                    c.prepare_cached("UPDATE entries SET bytes=?,mtime=?,attrs=?,file_id=?,allocated=? WHERE id=?")?
                        .execute(params![e.bytes,e.mtime,e.attrs,e.fid,e.allocated,id])?;
                    if !alloc_only{
                        self.change("modified",&job.path.join(&e.name),None,&e)?;
                        self.stats.changed+=1;
                    }
                }
                if e.kind==1 && job.recursive{
                    self.schedule(Job{id,volume:vol,path:job.path.join(e.name),recursive:true});
                }
            }
            Ok(())
        })?;
        // Pair only unambiguous renames in the same folder. A hard link is not a move.
        let mut removed_ids = HashMap::<String, Option<String>>::new();
        for (_, item) in children.values() {
            if let Some(fid) = &item.fid {
                removed_ids
                    .entry(fid.clone())
                    .and_modify(|v| *v = None)
                    .or_insert_with(|| Some(item.name.clone()));
            }
        }
        let mut counts = HashMap::new();
        for item in &additions {
            if let Some(fid) = &item.fid {
                *counts.entry(fid.clone()).or_insert(0usize) += 1;
            }
        }
        for e in additions {
            let path = job.path.join(&e.name);
            if let Some(old_name) = e
                .fid
                .as_ref()
                .filter(|fid| counts.get(*fid) == Some(&1))
                .and_then(|fid| removed_ids.get(fid))
                .and_then(Option::as_ref)
            {
                if let Some((id, old)) =
                    children.get(old_name).filter(|(_, old)| old.kind == e.kind)
                {
                    let id = *id;
                    if e.kind == 0 {
                        self.delta.account(c, vol, old, -1)?;
                        self.delta.account(c, vol, &e, 1)?;
                        total += e.bytes - old.bytes;
                    }
                    c.prepare_cached("UPDATE entries SET name=?,bytes=?,mtime=?,attrs=?,file_id=?,allocated=? WHERE id=?")?
                        .execute(params![e.name,e.bytes,e.mtime,e.attrs,e.fid,e.allocated,id])?;
                    self.change("renamed", &path, Some(&job.path.join(old_name)), &e)?;
                    children.remove(old_name);
                    self.stats.changed += 1;
                    if e.kind == 1 {
                        self.schedule(Job {
                            id,
                            volume: vol,
                            path,
                            recursive: true,
                        });
                    }
                    continue;
                }
            }
            self.delta.account(c, vol, &e, 1)?;
            let id = scan::add(c, vol, Some(job.id), &e)?;
            self.stats.changed += 1;
            self.change("created", &path, None, &e)?;
            if e.kind == 0 {
                total += e.bytes;
            }
            if e.kind == 1 {
                c.prepare_cached("INSERT INTO directory_totals VALUES(?,0)")?
                    .execute([id])?;
                self.schedule(Job {
                    id,
                    volume: vol,
                    path,
                    recursive: true,
                });
            }
        }
        for (_, (id, e)) in children {
            total -= self.remove(job, id, &e)?;
        }
        update_ancestors(c, job.id, total)?;
        Ok(())
    }

    fn process(&mut self, readers: &Readers) -> R<()> {
        while !self.queue.is_empty() {
            self.control.checkpoint()?;
            let take = readers.width.min(self.queue.len());
            for job in self.queue.drain(..take) {
                readers.send(job)?;
            }
            for _ in 0..take {
                let (job, page) = readers.recv()?;
                self.queued.remove(&job.id);
                // An ancestor processed in this batch may have been moved or removed.
                if !job.recursive {
                    let Some((p, name)) = self
                        .tx
                        .prepare_cached("SELECT parent,name FROM entries WHERE id=? AND kind=1")?
                        .query_row([job.id], |r| {
                            Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, String>(1)?))
                        })
                        .optional()?
                    else {
                        continue;
                    };
                    let current = if let Some(parent) = p {
                        PathBuf::from(Paths::default().path(self.tx, parent)?).join(name)
                    } else {
                        PathBuf::from(name)
                    };
                    if current != job.path {
                        self.schedule(Job {
                            path: current,
                            recursive: true,
                            ..job
                        });
                        continue;
                    }
                }
                let path = job.path.to_string_lossy();
                self.stats.visited += 1;
                match page {
                    Ok(entries) => {
                        self.reconcile(&job, readers, entries)?;
                        let removed = self
                            .tx
                            .prepare_cached("DELETE FROM errors WHERE volume=? AND path=?")?
                            .execute(params![job.volume, path])?;
                        self.delta.errors_changed |= removed > 0;
                    }
                    Err(e) => {
                        // Never infer a deletion from a directory listing failure.
                        self.stats.errors += 1;
                        let old = self
                            .tx
                            .prepare_cached(
                                "SELECT message FROM errors WHERE volume=? AND path=? LIMIT 1",
                            )?
                            .query_row(params![job.volume, path], |r| r.get::<_, String>(0))
                            .optional()?;
                        let message = e.to_string();
                        if old.as_deref() != Some(&message) {
                            self.tx.execute(
                                "DELETE FROM errors WHERE volume=? AND path=?",
                                params![job.volume, path],
                            )?;
                            self.tx.execute(
                                "INSERT INTO errors VALUES(?,?,?)",
                                params![job.volume, path, message],
                            )?;
                            self.delta.errors_changed = true;
                        }
                    }
                }
                if self.last.elapsed().as_millis() >= 200 {
                    self.stats.current = path.to_string();
                    self.control.report(self.stats, self.start);
                    self.last = Instant::now();
                    self.control.checkpoint()?;
                }
            }
        }
        Ok(())
    }
}

fn apply_jobs(
    tx: &Connection,
    mut first_jobs: Vec<Job>,
    exclusions: Exclusions,
    workers: usize,
    stats: &mut Stats,
    control: &Control,
    start: Instant,
) -> R<bool> {
    // Process parents before journal jobs for descendants. If an ancestor
    // changes, each subsequent job is checked again before applying results.
    first_jobs.sort_by_key(|j| (j.recursive, j.path.components().count()));
    let have_jobs = !first_jobs.is_empty();
    let mut batch = Batch {
        tx,
        delta: Delta::default(),
        stats,
        control,
        queue: VecDeque::new(),
        queued: HashSet::new(),
        start,
        last: start,
    };
    for job in first_jobs {
        batch.schedule(job)
    }
    if have_jobs {
        let workers = if batch.stats.full == 0 {
            workers.min(batch.queue.len().max(1))
        } else {
            workers
        };
        batch.stats.workers = workers;
        let readers = Readers::new(workers, exclusions, tx, &batch.stats.profile)?;
        batch.process(&readers)?;
    }
    let changed = batch.stats.changed + batch.stats.removed > 0
        || batch.delta.errors_changed
        || !batch.delta.volumes.is_empty();
    batch.delta.apply(tx)?;
    if changed {
        tx.execute_batch(
            "DELETE FROM change_log WHERE seq<=(SELECT max(seq)-10000 FROM change_log);
            UPDATE index_meta SET revision=revision+1,changed_at=unixepoch() WHERE singleton=1;",
        )?;
    }
    Ok(changed)
}

struct FolderRoot {
    id: i64,
    volume: i64,
    path: String,
    key: String,
    identity: Option<String>,
    // An unplugged device can have thousands of waiting operations. Probe
    // each root at most once per pass, including unsuccessful probes.
    available: OnceCell<Result<(), String>>,
}
impl FolderRoot {
    fn check(&self) -> R<()> {
        let result = self.available.get_or_init(|| {
            let actual = Entry::stat(Path::new(&self.path), self.path.clone())
                .map_err(|e| format!("Недоступна папка {}. {e}", self.path))?;
            if actual.kind != 1 || self.identity.is_some() && actual.fid != self.identity {
                return Err("Корневая папка изменилась. Проверьте подключение диска.".into());
            }
            Ok(())
        });
        result.clone().map_err(Into::into)
    }
}

/// The writer lease keeps the current roots and exclusions stable until
/// commit. No root availability information survives this refresh pass.
struct FolderRefresh {
    connection: Connection,
    _lock: storage::Lease,
    scope: FolderScope,
}

struct FolderScope {
    roots: Vec<FolderRoot>,
    exclusions: Exclusions,
}

impl FolderRefresh {
    fn open(db: &Path, control: &Control, target: Option<&Path>) -> R<Option<Self>> {
        let Some(lock) = storage::Lease::try_writer(db)? else {
            return Ok(None);
        };
        let mut connection = storage::write(db)?;
        control.install(&mut connection)?;
        storage::prepare(&mut connection, db)?;
        storage::wal(&connection)?;
        let rules: String =
            connection.query_row("SELECT rules FROM scan_config", [], |r| r.get(0))?;
        let exclusions = Exclusions::new(db, &rules, target)?;
        let roots = connection
            .prepare("SELECT id,volume,name,file_id FROM entries WHERE parent IS NULL AND kind=1")?
            .query_map([], |r| {
                let path: String = r.get(2)?;
                Ok(FolderRoot {
                    id: r.get(0)?,
                    volume: r.get(1)?,
                    key: crate::paths::key(&path),
                    path,
                    identity: r.get(3)?,
                    available: OnceCell::new(),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Some(Self {
            connection,
            _lock: lock,
            scope: FolderScope { roots, exclusions },
        }))
    }
}

impl FolderScope {
    fn root(&self, folder: &Path) -> R<Option<&FolderRoot>> {
        if !folder.is_absolute()
            || folder
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            || self.exclusions.contains(folder)
        {
            return Ok(None);
        }
        let key = crate::paths::key(&folder.to_string_lossy());
        let root = self
            .roots
            .iter()
            .find(|r| crate::paths::inside(&key, &r.key));
        if let Some(root) = root {
            root.check()?;
        }
        Ok(root)
    }
}

/// Update only the parents affected by a file operation. A busy writer is
/// distinguishable from an I/O error so a caller can retain and retry its work.
/// Never advance a USN cursor here: other changes may still need replaying.
pub fn refresh_folders(db: &Path, folders: &[PathBuf], control: &Control) -> R<Option<Stats>> {
    refresh_scoped(db, folders, control, None)
}

/// Notification paths are hints, not atomic requests. An unavailable root
/// is reconciled when its handle can be opened again. It must not prevent
/// other roots in the same notification batch from updating.
pub(crate) fn refresh_notifications(
    db: &Path,
    folders: &[PathBuf],
    control: &Control,
) -> R<Option<Stats>> {
    let start = Instant::now();
    let Some(refresh) = FolderRefresh::open(db, control, None)? else {
        return Ok(None);
    };
    let ready: Vec<_> = folders
        .iter()
        .filter(|path| matches!(refresh.scope.root(path), Ok(Some(_))))
        .cloned()
        .collect();
    refresh_selected(refresh, &ready, control, start, false).map(Some)
}

pub(crate) fn refresh_scoped(
    db: &Path,
    folders: &[PathBuf],
    control: &Control,
    target: Option<&Path>,
) -> R<Option<Stats>> {
    let start = Instant::now();
    if folders.is_empty() {
        return Ok(Some(Stats::default()));
    }
    let Some(refresh) = FolderRefresh::open(db, control, target)? else {
        return Ok(None);
    };
    refresh_selected(refresh, folders, control, start, false).map(Some)
}

/// Reconcile exactly one existing indexed directory and its descendants.
/// Never broaden a vanished directory to its parent or consume volume USN.
pub fn refresh_subtree(db: &Path, folder: &Path, control: &Control) -> R<Stats> {
    let start = Instant::now();
    let pass =
        FolderRefresh::open(db, control, None)?.ok_or("База занята. Повторите сверку позже.")?;
    refresh_selected(pass, &[folder.to_owned()], control, start, true)
}

fn refresh_selected(
    mut refresh: FolderRefresh,
    folders: &[PathBuf],
    control: &Control,
    start: Instant,
    subtree: bool,
) -> R<Stats> {
    let mut stats = Stats {
        phase: "refresh".into(),
        engine: "folders".into(),
        ..Stats::default()
    };
    let tx = refresh.connection.transaction()?;
    let mut jobs = vec![];
    let mut unique = HashSet::new();
    for folder in folders {
        control.checkpoint()?;
        let Some(root) = refresh.scope.root(folder)? else {
            continue;
        };
        // Directory trees can be created, replaced or removed faster than we
        // consume events. Start at the closest *existing* indexed ancestor.
        for path in folder.ancestors() {
            if subtree && path != folder {
                break;
            }
            let key = crate::paths::key(&path.to_string_lossy());
            let (id, existing) = if key == root.key {
                (root.id, PathBuf::from(&root.path))
            } else {
                let Ok(actual) = Entry::stat(path, String::new()) else {
                    continue;
                };
                if actual.kind != 1 {
                    continue;
                }
                let id = if let Some(fid) = actual.fid.as_ref() {
                    tx.prepare_cached(
                        "SELECT id FROM entries WHERE volume=? AND file_id=? AND kind=1",
                    )?
                    .query_row(params![root.volume, fid], |r| r.get(0))
                    .optional()?
                } else {
                    crate::search::resolve(&tx, &path.to_string_lossy()).ok()
                };
                let Some(id) = id else { continue };
                let existing = Paths::default().path(&tx, id)?;
                if crate::paths::key(&existing) != key {
                    continue;
                }
                if actual.fid.is_none()
                    && !tx.query_row(
                        "SELECT kind=1 AND file_id IS NULL FROM entries WHERE id=?",
                        [id],
                        |r| r.get::<_, bool>(0),
                    )?
                {
                    continue;
                }
                (id, PathBuf::from(existing))
            };
            if unique.insert(id) {
                jobs.push(Job {
                    id,
                    volume: root.volume,
                    path: existing,
                    recursive: subtree,
                });
            }
            break;
        }
    }
    if subtree && jobs.is_empty() {
        return Err("Выберите существующую папку из индекса. Для изменившегося пути сверьте родительскую папку.".into());
    }
    let root_scan = if subtree {
        refresh
            .scope
            .roots
            .iter()
            .find(|r| r.id == jobs[0].id)
            .map(|r| r.volume)
    } else {
        None
    };
    let updated: HashSet<i64> = jobs.iter().map(|j| j.volume).collect();
    let workers = if subtree {
        stats.full = 1;
        let (profile, n) = Settings::default().tuning(&[jobs[0].path.display().to_string()]);
        stats.profile = profile;
        n
    } else {
        jobs.len().clamp(1, 6)
    };
    apply_jobs(
        &tx,
        jobs,
        refresh.scope.exclusions,
        workers,
        &mut stats,
        control,
        start,
    )?;
    if stats.errors == 0 && (stats.changed > 0 || stats.removed > 0) {
        for v in updated {
            tx.execute(
                "INSERT INTO si_root_checks(volume,updated_at) VALUES(?,unixepoch())
                ON CONFLICT(volume) DO UPDATE SET updated_at=excluded.updated_at",
                [v],
            )?;
        }
    }
    if let Some(v) = root_scan.filter(|_| stats.errors == 0) {
        tx.execute("INSERT INTO si_root_checks(volume,checked_at,method) VALUES(?,unixepoch(),'directory')
            ON CONFLICT(volume) DO UPDATE SET checked_at=excluded.checked_at,method=excluded.method",[v])?;
    }
    control.checkpoint()?;
    tx.commit()?;
    stats.current.clear();
    stats.phase = "complete".into();
    control.report(&mut stats, start);
    Ok(stats)
}

/// Called from the file worker before it reports completion. The OS change is
/// already committed, so keep its result separate from any index failure.
pub fn after_files(db: &Path, folders: HashSet<PathBuf>, result: &mut serde_json::Value) {
    use serde_json::json;
    if folders.is_empty() {
        return;
    }
    let folders: Vec<_> = folders.into_iter().collect();
    match refresh_folders(db, &folders, &Control::default()) {
        Ok(Some(stats)) if stats.errors == 0 => {
            result["index_updated"] = json!(true);
            result["index_elapsed_ms"] = json!(stats.elapsed_ms);
            result["index_folders"] = json!(stats.visited);
            result["refresh_recommended"] = json!(false);
            return;
        }
        Ok(Some(_)) => result["index_error"] = json!("Часть папок недоступна для сверки."),
        Ok(None) => (),
        Err(e) => result["index_error"] = json!(e.to_string()),
    }
    // A scan may hold the writer for minutes. Persist the parents beside
    // the DB so that even closing the application cannot lose the update.
    let persist = || -> R<()> {
        let dir = storage::sibling(db, ".updates");
        fs::create_dir_all(&dir)?;
        let mut tmp = tempfile::Builder::new()
            .prefix("folders-")
            .tempfile_in(&dir)?;
        serde_json::to_writer(&mut tmp, &folders)?;
        tmp.as_file().sync_all()?;
        let name = tmp.path().with_extension("json");
        tmp.persist_noclobber(name)?;
        Ok(())
    };
    result["index_updated"] = json!(false);
    result["refresh_recommended"] = json!(true);
    match persist() {
        Ok(()) => result["index_pending"] = json!(true),
        Err(e) => {
            result["index_error"] = json!(format!("Не удалось сохранить очередь изменений. {e}"))
        }
    }
}

/// Retire a request only after commit. Another process may have already
/// handled it; replay is harmless because the source of truth is the disk.
pub(crate) fn retry_pending(db: &Path, control: &Control) -> R<bool> {
    let dir = storage::sibling(db, ".updates");
    if !dir.is_dir() {
        return Ok(false);
    }
    let mut pending = vec![];
    let start = Instant::now();
    let mut refresh = None;
    let mut folders = HashSet::new();
    let mut error = None;
    for file in fs::read_dir(&dir)? {
        control.checkpoint()?;
        let file = file?;
        if !file.file_name().to_string_lossy().starts_with("folders-")
            || file.path().extension().is_none_or(|x| x != "json")
            || !file.file_type()?.is_file()
        {
            continue;
        }
        let file = file.path();
        let bytes = match fs::read(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => {
                error = Some(format!("Не удалось прочитать очередь сверки. {e}"));
                continue;
            }
            Ok(bytes) => bytes,
        };
        let Ok(batch) = serde_json::from_slice::<Vec<PathBuf>>(&bytes) else {
            // Never let one damaged request block newer commits. Preserve
            // the original bytes for diagnosis, without replacing any file.
            let invalid = file.with_extension(format!("invalid-{}", std::process::id()));
            if !invalid.exists() {
                let _ = fs::rename(&file, &invalid);
            }
            error = Some(
                "Повреждена запись очереди изменений. Выполните полную сверку индекса.".to_owned(),
            );
            continue;
        };
        // A single request can describe both sides of a move. Select it as
        // a unit, then coalesce only the ready requests for one transaction.
        // Offline requests must not consume the ready batch's 128 slots.
        let pass = match &mut refresh {
            Some(pass) => pass,
            None => {
                let Some(pass) = FolderRefresh::open(db, control, None)? else {
                    return Ok(true);
                };
                refresh.insert(pass)
            }
        };
        if let Err(e) = batch
            .iter()
            .try_for_each(|p| pass.scope.root(p).map(|_| ()))
        {
            error = Some(e.to_string());
            continue;
        }
        folders.extend(batch);
        pending.push(file);
        if pending.len() >= 128 || folders.len() >= 4096 {
            break;
        }
    }
    let Some(refresh) = refresh.filter(|_| !pending.is_empty()) else {
        return match error {
            Some(e) => Err(e.into()),
            None => Ok(false),
        };
    };
    let folders: Vec<_> = folders.into_iter().collect();
    let stats = refresh_selected(refresh, &folders, control, start, false)?;
    if stats.errors != 0 {
        return Err("Не удалось прочитать изменённую папку.".into());
    }
    for file in pending {
        if let Err(e) = fs::remove_file(file) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return Err(e.into());
            }
        }
    }
    if let Some(e) = error {
        return Err(e.into());
    }
    Ok(true)
}

pub fn refresh(db: &Path, settings: &Settings, force: bool, control: &Control) -> R<Stats> {
    reconcile(
        db,
        settings,
        force,
        control,
        &mut Memory::default(),
        true,
        true,
    )
}
/// A background pass only writes a checkpoint if data changed or the caller
/// requests a periodic flush. Unsupported filesystems use a separate timer.
pub(crate) fn reconcile(
    db: &Path,
    settings: &Settings,
    force: bool,
    control: &Control,
    memory: &mut Memory,
    flush: bool,
    poll: bool,
) -> R<Stats> {
    let start = Instant::now();
    let _lock = storage::Lease::writer(db)?;
    let mut c = storage::write(db)?;
    let mut stats = Stats {
        phase: if storage::validate(&c)? < storage::VERSION {
            "prepare"
        } else {
            "refresh"
        }
        .to_owned(),
        ..Default::default()
    };
    control.report(&mut stats, start);
    control.install(&mut c)?;
    storage::prepare(&mut c, db)?;
    storage::wal(&c)?;
    let rules: String = c.query_row("SELECT rules FROM scan_config", [], |r| r.get(0))?;
    if !settings.rules.is_empty() && settings.rules != rules {
        return Err("Изменены исключения. Нужна новая индексация.".into());
    }
    let tx = c.transaction()?;
    #[cfg(windows)]
    let moved = crate::roots::device::reconnect(&tx)?;
    #[cfg(not(windows))]
    let moved = HashSet::<i64>::new();
    let rules = if moved.is_empty() {
        rules
    } else {
        tx.query_row("SELECT rules FROM scan_config", [], |r| r.get(0))?
    };
    let exclusions = Exclusions::new(db, &rules, settings.target.as_deref())?;
    let meta = crate::search::generation(&tx)?;
    if memory.revision.as_ref() != Some(&meta) {
        memory.seen.clear()
    }
    let roots=tx.prepare("SELECT v.id,v.root,e.id,e.file_id FROM volumes v LEFT JOIN entries e ON e.volume=v.id AND e.parent IS NULL AND e.kind=1 ORDER BY v.id")?
        .query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<i64>>(2)?,r.get::<_,Option<String>>(3)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if storage::exists(&tx, "si_parts")? {
        stats.parts = tx.query_row("SELECT count(*) FROM si_parts", [], |r| r.get(0))?;
    }
    let mut positions = BTreeMap::new();
    let mut checked = Vec::new();
    let mut inaccessible = 0u64;
    let (profile, workers) =
        settings.tuning(&roots.iter().map(|v| v.1.clone()).collect::<Vec<_>>());
    stats.profile = profile;
    let mut first_jobs = Vec::new();
    let mut paths = Paths::default();
    stats.phase = "refresh".into();
    for (v, root, id, identity) in roots {
        control.checkpoint()?;
        let id = id.ok_or("В индексе отсутствует корневая папка")?;
        let path = PathBuf::from(&root);
        let actual = match Entry::stat(&path, root.clone()) {
            Ok(e) if e.kind == 1 => e,
            _ => {
                stats.errors += 1;
                inaccessible += 1;
                continue;
            }
        };
        if identity.is_some() && identity != actual.fid {
            // Do not treat a different disk mounted at the same drive letter as deletions.
            stats.errors += 1;
            inaccessible += 1;
            continue;
        }
        let captured = journal::query(&root);
        let previous = memory.seen.get(&v).copied().or(journal::saved(&tx, v)?);
        let force = force || moved.contains(&v);
        let plan = match (captured, previous, identity.as_deref()) {
            (Some((end, first)), Some(start), Some(fid)) if !force => {
                journal::plan(&tx, v, &root, fid, start, end, first).unwrap_or(Plan::Full)
            }
            (None, _, _) if !force && !poll => continue,
            _ => Plan::Full,
        };
        positions.insert(v, captured.map(|(cur, _)| cur));
        checked.push((
            v,
            if matches!(&plan, Plan::Full) {
                "directory"
            } else {
                "usn"
            },
        ));
        match plan {
            Plan::Full => {
                stats.full += 1;
                first_jobs.push(Job {
                    id,
                    volume: v,
                    path,
                    recursive: true,
                });
            }
            Plan::Changed(ids) => {
                stats.journal += 1;
                for id in ids {
                    let path = PathBuf::from(paths.path(&tx, id)?);
                    if !exclusions.contains(&path) {
                        first_jobs.push(Job {
                            id,
                            volume: v,
                            path,
                            recursive: false,
                        });
                    }
                }
            }
        }
    }
    if !memory.seen.is_empty() {
        // In-memory USN positions are only valid for accessible volumes.
        // Returning disks can replay from the last committed checkpoint.
        memory
            .seen
            .retain(|volume, _| positions.contains_key(volume));
    }
    if positions.is_empty() && inaccessible > 0 && (force || poll) {
        return Err(
            "Нет доступных папок для обновления. Проверьте подключение дисков и права.".into(),
        );
    }
    let changed = apply_jobs(
        &tx, first_jobs, exclusions, workers, &mut stats, control, start,
    )?;
    if changed || stats.full > 0 || flush {
        for (&v, &pos) in &positions {
            journal::store(&tx, v, pos)?;
        }
        for (v, method) in checked {
            tx.execute("INSERT INTO si_root_checks(volume,checked_at,method)
                SELECT ?1,unixepoch(),?2 WHERE NOT EXISTS(SELECT 1 FROM errors WHERE volume=?1)
                ON CONFLICT(volume) DO UPDATE SET checked_at=excluded.checked_at, method=excluded.method",params![v,method])?;
        }
        tx.execute(
            "UPDATE index_meta SET checked_at=unixepoch() WHERE singleton=1",
            [],
        )?;
    }
    control.checkpoint()?;
    let committed = if changed {
        crate::search::generation(&tx)?
    } else {
        meta
    };
    tx.commit()?;
    memory.revision = Some(committed);
    for (vol, cur) in positions {
        if let Some(cur) = cur {
            memory.seen.insert(vol, cur);
        } else {
            memory.seen.remove(&vol);
        }
    }
    stats.current.clear();
    stats.phase = "complete".into();
    control.report(&mut stats, start);
    Ok(stats)
}

/// Preserve the CLI contract: a separate, resumable destination; no source writes.
pub fn incremental(source: &Path, dest: &Path, settings: &Settings, control: &Control) -> R<Stats> {
    let src = storage::read(source)?;
    storage::validate(&src)?;
    let canonical = std::fs::canonicalize(source)?
        .to_string_lossy()
        .into_owned();
    if !dest.exists() {
        let mut c = storage::create(dest)?;
        storage::copy_into(&src, &mut c)?;
        c.execute_batch("CREATE TABLE si_pending(source TEXT NOT NULL)")?;
        c.execute("INSERT INTO si_pending VALUES(?)", [&canonical])?;
    } else {
        if std::fs::canonicalize(dest)? == std::fs::canonicalize(source)? {
            return Err("Нужен отдельный файл".into());
        }
        let dst = storage::read(dest)?;
        let saved = dst
            .query_row("SELECT source FROM si_pending", [], |r| {
                r.get::<_, String>(0)
            })
            .map_err(|_| "Файл назначения уже существует и не является контрольной точкой")?;
        if saved != canonical {
            return Err("Не совпадает исходная база".into());
        }
    }
    drop(src);
    let mut s = settings.clone();
    s.target = Some(source.to_owned());
    let stats = refresh(dest, &s, false, control)?;
    storage::write(dest)?.execute("DROP TABLE si_pending", [])?;
    Ok(stats)
}
