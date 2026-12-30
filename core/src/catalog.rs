use crate::R;
use rusqlite::{params, Connection};
use std::collections::{HashMap, VecDeque};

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
    db.execute_batch("CREATE INDEX IF NOT EXISTS parent_idx ON entries(parent);
        CREATE INDEX IF NOT EXISTS name_idx ON entries(name COLLATE NOCASE);
        CREATE INDEX IF NOT EXISTS identity_idx ON entries(volume,file_id) WHERE file_id IS NOT NULL;")?;
    totals(db)?;
    db.execute_batch(DERIVED)?;
    db.execute_batch(STATS)?;
    db.execute_batch(LIVE)?;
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
    let mut q=c.prepare("SELECT volume,file_id,min(id) FROM entries WHERE kind=0 AND file_id IS NOT NULL AND file_id<>'' GROUP BY volume,file_id HAVING count(*)>1 AND (min(bytes)<>max(bytes) OR min(mtime)<>max(mtime) OR min(allocated)<>max(allocated))")?;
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
