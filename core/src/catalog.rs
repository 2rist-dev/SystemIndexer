use crate::R;
use rusqlite::{params, Connection};
use std::{
    collections::{HashMap, VecDeque},
    time::Instant,
};

pub const DERIVED: &str = include_str!("upgrade.sql");
pub const STATS: &str = include_str!("stats.sql");
pub const LIVE: &str = include_str!("live.sql");
#[derive(Default)]
struct Folder {
    volume: i64,
    parent: Option<i64>,
    bytes: i64,
    children: usize,
}

/// One pass over the entries, then a bottom-up walk of directories only.
/// The order of IDs need not match the ancestry (moves and restored indexes).
pub fn totals(db: &Connection) -> R<()> {
    let mut dirs = HashMap::new();
    let mut q = db.prepare("SELECT id,parent,volume FROM entries WHERE kind=1")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        dirs.insert(
            r.get::<_, i64>(0)?,
            Folder {
                parent: r.get(1)?,
                volume: r.get(2)?,
                ..Default::default()
            },
        );
    }
    drop(rows);
    drop(q);
    let mut q =
        db.prepare("SELECT parent,volume,kind,bytes FROM entries WHERE parent IS NOT NULL")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let p: i64 = r.get(0)?;
        let parent = dirs.get_mut(&p).ok_or("Родительская папка не найдена")?;
        if parent.volume != r.get::<_, i64>(1)? {
            return Err("Родитель на другом томе".into());
        }
        match r.get::<_, i64>(2)? {
            1 => parent.children += 1,
            0 => parent.bytes = parent.bytes.checked_add(r.get(3)?).ok_or("Size overflow")?,
            _ => (),
        }
    }
    drop(rows);
    drop(q);
    let mut queue: VecDeque<_> = dirs
        .iter()
        .filter_map(|(&id, d)| (d.children == 0).then_some(id))
        .collect();
    db.execute_batch("DROP TABLE IF EXISTS directory_totals; CREATE TABLE directory_totals(id INTEGER PRIMARY KEY,total INTEGER NOT NULL);")?;
    let mut add = db.prepare("INSERT INTO directory_totals VALUES(?,?)")?;
    while let Some(id) = queue.pop_front() {
        let folder = dirs.remove(&id).ok_or("Invalid folder reference")?;
        add.execute(params![id, folder.bytes])?;
        if let Some(p) = folder.parent {
            let parent = dirs.get_mut(&p).ok_or("Invalid folder parent")?;
            parent.bytes = parent
                .bytes
                .checked_add(folder.bytes)
                .ok_or("Size overflow")?;
            parent.children -= 1;
            if parent.children == 0 {
                queue.push_back(p)
            }
        }
    }
    if !dirs.is_empty() {
        return Err("Цикл в дереве папок".into());
    }
    Ok(())
}

pub fn rebuild(db: &Connection) -> R<()> {
    rebuild_timed(db, |_, _| {})
}

/// SQLite appends the rowid (entries.id) to secondary index keys. The
/// directory order therefore has a stable final tie-breaker for free.
/// Keep the parent prefix for lookups and recursive joins on old clients.
pub(crate) fn children_index(db: &Connection) -> R<()> {
    db.execute_batch("CREATE INDEX IF NOT EXISTS si_children ON entries(parent,(kind=1) DESC,name COLLATE NOCASE)")?;
    let old:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='parent_idx' AND sql='CREATE INDEX parent_idx ON entries(parent)')", [], |r| r.get(0))?;
    if old {
        db.execute_batch("DROP INDEX parent_idx")?;
    }
    Ok(())
}

pub fn rebuild_timed(db: &Connection, mut report: impl FnMut(&str, u64)) -> R<()> {
    let phase = Instant::now();
    db.execute_batch("CREATE INDEX IF NOT EXISTS identity_idx ON entries(volume,file_id) WHERE file_id IS NOT NULL;")?;
    report("indexes", phase.elapsed().as_millis() as u64);
    let phase = Instant::now();
    totals(db)?;
    report("totals", phase.elapsed().as_millis() as u64);
    let phase = Instant::now();
    // If name_idx exists, FTS5's "rebuild" may choose it as a covering
    // index. Rowids then jump backwards, flushing tiny segments continually.
    // Feed a new table in rowid order before creating that index. Force the
    // same order during upgrades even if old or custom indexes are present.
    let indexed: bool=db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND tbl_name='entries' AND sql LIKE '%name%')",[],|r|r.get(0))?;
    db.execute_batch(DERIVED)?;
    if indexed {
        db.execute_batch("INSERT INTO name_search(rowid,name) SELECT id,name FROM entries NOT INDEXED ORDER BY id;")?;
    } else {
        db.execute_batch("INSERT INTO name_search(name_search) VALUES('rebuild');")?;
    }
    db.execute_batch("INSERT INTO name_search(name_search,rank) VALUES('automerge',4),('crisismerge',16),('hashsize',1048576);
        CREATE INDEX IF NOT EXISTS file_size_idx ON entries(bytes,id) WHERE kind=0;
        CREATE INDEX IF NOT EXISTS si_modified_idx ON entries(coalesce(mtime,-1),id);
        CREATE INDEX IF NOT EXISTS name_idx ON entries(name COLLATE NOCASE);")?;
    children_index(db)?;
    report("search", phase.elapsed().as_millis() as u64);
    let phase = Instant::now();
    db.execute_batch(STATS)?;
    db.execute_batch(LIVE)?;
    #[cfg(windows)]
    crate::roots::device::remember(db)?;
    report("statistics", phase.elapsed().as_millis() as u64);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nonmonotonic_cycle_orphan_and_volume() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,volume INTEGER,kind INTEGER,bytes INTEGER);
        INSERT INTO entries VALUES(1,NULL,1,1,0),(2,9,1,1,0),(3,2,1,0,100),(9,1,1,1,0),(10,9,1,0,100);").unwrap();
        totals(&c).unwrap();
        let values = c
            .prepare("SELECT total FROM directory_totals ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get::<_, i64>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(values, [200, 100, 200]);
        c.execute("UPDATE entries SET parent=2 WHERE id=9", [])
            .unwrap();
        assert!(totals(&c).is_err());
        c.execute("UPDATE entries SET parent=999 WHERE id=9", [])
            .unwrap();
        assert!(totals(&c).is_err());
        c.execute("UPDATE entries SET parent=1, volume=2 WHERE id=9", [])
            .unwrap();
        assert!(totals(&c).is_err());
    }
}

pub fn check_links(c: &Connection) -> R<()> {
    let mut q = c.prepare(
        "WITH aliases AS (
        SELECT volume,file_id FROM entries WHERE file_id IS NOT NULL AND file_id<>''
        GROUP BY volume,file_id HAVING count(*)>1
    ) SELECT a.volume,a.file_id,min(e.id) FROM aliases a CROSS JOIN entries e
    ON e.volume=a.volume AND e.file_id=a.file_id AND e.kind=0
    GROUP BY a.volume,a.file_id HAVING min(e.bytes)<>max(e.bytes) OR min(e.mtime)<>max(e.mtime)
        OR min(e.allocated)<>max(e.allocated) OR count(e.allocated) BETWEEN 1 AND count(*)-1",
    )?;
    let rows = q
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(q);
    let mut paths = crate::search::Paths::default();
    for (volume, fid, id) in rows {
        let path = paths.path(c, id)?;
        if let Ok((size, mtime, allocated)) =
            crate::listing::actual_file(std::path::Path::new(&path), &fid)
        {
            c.prepare_cached("UPDATE entries SET bytes=?,mtime=?,allocated=? WHERE volume=? AND file_id=? AND kind=0")?
              .execute(params![size,mtime,allocated,volume,fid])?;
        }
    }
    Ok(())
}
