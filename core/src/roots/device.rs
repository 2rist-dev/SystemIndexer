//! Bind a drive-letter root to the Windows volume GUID and the NTFS file
//! identity of the root directory. A drive letter alone is never evidence.
use super::*;
use rusqlite::params;
use std::collections::HashSet;

fn drive(root: &str) -> Option<&str> {
    let d = root.get(..3)?;
    (d.as_bytes()[0].is_ascii_alphabetic() && &d.as_bytes()[1..] == b":\\").then_some(d)
}

fn guid(mount: &str) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetDriveTypeW, GetVolumeNameForVolumeMountPointW,
    };
    let wide: Vec<u16> = mount.encode_utf16().chain(Some(0)).collect();
    let mut out = [0u16; 128];
    // SAFETY: both buffers are live and terminated for these synchronous calls.
    if !matches!(unsafe { GetDriveTypeW(wide.as_ptr()) }, 2 | 3)
        || unsafe {
            GetVolumeNameForVolumeMountPointW(wide.as_ptr(), out.as_mut_ptr(), out.len() as u32)
        } == 0
    {
        return None;
    }
    String::from_utf16(&out[..out.iter().position(|v| *v == 0)?]).ok()
}

const DEVICE_TABLES: &str =
    "CREATE TABLE IF NOT EXISTS si_devices(volume INTEGER PRIMARY KEY,guid TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS si_previous_roots(path TEXT PRIMARY KEY, volume INTEGER NOT NULL);";

pub(crate) fn remember(c: &Connection) -> R<()> {
    c.execute_batch(DEVICE_TABLES)?;
    let mut q=c.prepare("SELECT volume,name,file_id FROM entries WHERE parent IS NULL AND kind=1 AND file_id IS NOT NULL AND volume NOT IN (SELECT volume FROM si_devices)")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let v: i64 = r.get(0)?;
        let path: String = r.get(1)?;
        let Some(mount) = drive(&path) else {
            continue;
        };
        let fid: String = r.get(2)?;
        if crate::ntfs::win::file_id(Path::new(&path)).as_ref() != Some(&fid) {
            continue;
        }
        if let Some(id) = guid(mount) {
            c.execute(
                "INSERT OR IGNORE INTO si_devices(volume,guid) VALUES(?,?)",
                params![v, id],
            )?;
        }
    }
    Ok(())
}

pub(crate) fn reconnect(c: &Connection) -> R<HashSet<i64>> {
    if !storage::exists(c, "si_devices")? {
        remember(c)?;
    }
    let roots=c.prepare("SELECT e.volume,e.name,e.file_id,d.guid FROM entries e JOIN si_devices d ON d.volume=e.volume WHERE e.parent IS NULL AND e.file_id IS NOT NULL")?
        .query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut moved = HashSet::new();
    for (v, old, identity, id) in roots {
        if drive(&old).is_none()
            || crate::ntfs::win::file_id(Path::new(&old)).as_ref() == Some(&identity)
        {
            continue;
        }
        if !id.starts_with(r"\\?\Volume{") || !id.ends_with(r"}\") || id.len() != 49 {
            continue;
        }
        let mut candidates = Vec::new();
        for mount in crate::win::mounts(&id) {
            if mount.len() != 3
                || drive(&mount).is_none()
                || !guid(&mount).is_some_and(|g| g.eq_ignore_ascii_case(&id))
            {
                continue;
            }
            let new = format!("{mount}{}", &old[3..]);
            if paths::key(&new) == paths::key(&old) {
                continue;
            }
            if crate::ntfs::win::file_id(Path::new(&new)).as_ref() == Some(&identity) {
                candidates.push(new);
            }
        }
        if let [new] = candidates.as_slice() {
            if rebind(c, v, &old, new, &identity)? {
                moved.insert(v);
            }
        }
    }
    if !moved.is_empty() {
        // Invalidate path cursors, folder anchors and stale clients in one
        // transaction. The journal keeps its seq for audit, with a new epoch.
        if storage::exists(c, "si_index_generation")? {
            c.execute(
                "UPDATE si_index_generation SET id=lower(hex(randomblob(16)))",
                [],
            )?;
        }
        c.execute(
            "UPDATE index_meta SET revision=revision+1,changed_at=unixepoch()",
            [],
        )?;
    }
    Ok(moved)
}

fn rebind(c: &Connection, v: i64, old: &str, new: &str, identity: &str) -> R<bool> {
    let Some(mount) = drive(new) else {
        return Ok(false);
    };
    if drive(old).is_none()
        || old[3..] != new[3..]
        || crate::ntfs::win::file_id(Path::new(new)).as_deref() != Some(identity)
    {
        return Ok(false);
    }
    let oldkey = paths::key(old);
    let newkey = paths::key(new);
    let mut other = c.prepare("SELECT root FROM volumes WHERE id<>?")?;
    for root in other.query_map([v], |r| r.get::<_, String>(0))? {
        let other = paths::key(&root?);
        if paths::inside(&other, &newkey) || paths::inside(&newkey, &other) {
            return Ok(false);
        }
    }
    let rules: String = c.query_row("SELECT rules FROM scan_config", [], |r| r.get(0))?;
    let mut next = vec![];
    for line in rules.lines() {
        let path = line.trim();
        let key = paths::key(path);
        if paths::inside(&newkey, &key) {
            return Ok(false);
        }
        if paths::inside(&key, &oldkey) {
            if drive(path).is_none() {
                return Ok(false);
            }
            next.push(format!("{mount}{}", &path[3..]));
        } else {
            next.push(line.to_string());
        }
    }
    if c.execute(
        "UPDATE entries SET name=? WHERE volume=? AND parent IS NULL AND name=? AND file_id=?",
        params![new, v, old, identity],
    )? != 1
    {
        return Err("Неоднозначный идентификатор папки".into());
    }
    c.execute("UPDATE volumes SET root=? WHERE id=?", params![new, v])?;
    c.execute("UPDATE scan_config SET rules=?", [next.join("\n")])?;
    c.execute(
        "UPDATE errors SET path=?1||substr(path,4) WHERE volume=?2 AND substr(path,2,1)=':'",
        params![mount, v],
    )?;
    c.execute("DELETE FROM mounts WHERE volume=?", [v])?;
    if let Some(g) = guid(mount) {
        for alias in crate::win::mounts(&g) {
            c.execute(
                "INSERT INTO mounts(volume,path) VALUES(?,?)",
                params![v, alias],
            )?;
        }
    }
    c.execute(
        "INSERT OR REPLACE INTO si_previous_roots(path,volume) VALUES(?,?)",
        params![oldkey, v],
    )?;
    c.execute("DELETE FROM si_previous_roots WHERE path=?", [newkey])?;
    c.execute("DELETE FROM journal_checkpoint WHERE volume=?", [v])?;
    c.execute("INSERT INTO change_log(at,action,path,previous_path,kind,bytes) VALUES(unixepoch(),'renamed',?,?,1,0)",params![new,old])?;
    Ok(true)
}
