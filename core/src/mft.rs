//! Read-only NTFS metadata for whole local volumes. No raw volume reads or
//! writes. File records are supplied by Windows via FSCTL_GET_NTFS_FILE_RECORD.
//! Never turn a partial record, missing extent or interrupted pass into an index.
use crate::{
    listing::Entry,
    ntfs,
    paths::{self, Exclusions},
    scan::{Control, Settings, Stats, INSERT},
    R,
};
use rusqlite::{params, Connection};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::{Duration, Instant},
};

const MASK: u64 = 0x0000_ffff_ffff_ffff;
const BUDGET: usize = 384 * 1024 * 1024;

fn field<const N: usize>(b: &[u8], off: usize) -> R<[u8; N]> {
    Ok(b.get(off..off + N)
        .ok_or("Truncated NTFS field")?
        .try_into()?)
}
fn word(b: &[u8], i: usize) -> R<u16> {
    Ok(u16::from_le_bytes(field(b, i)?))
}
fn dword(b: &[u8], i: usize) -> R<u32> {
    Ok(u32::from_le_bytes(field(b, i)?))
}
fn qword(b: &[u8], i: usize) -> R<u64> {
    Ok(u64::from_le_bytes(field(b, i)?))
}

#[derive(Default, Debug)]
struct Record {
    reference: u64,
    base: u64,
    directory: bool,
    links: u16,
    names: Vec<(u64, String)>,
    short_names: u16,
    attrs: Option<u32>,
    stamp: Option<i64>,
    data: Option<(i64, i64)>,
    extended: bool,
}
impl Record {
    fn merge(&mut self, other: Self) -> R<()> {
        if other.base != self.reference {
            return Err("Dangling NTFS extent".into());
        }
        self.names.extend(other.names);
        self.short_names = self
            .short_names
            .checked_add(other.short_names)
            .ok_or("NTFS alias overflow")?;
        if let Some(d) = other.data {
            if self.data.replace(d).is_some() {
                return Err("Ambiguous NTFS stream".into());
            }
        }
        Ok(())
    }
}

/// Returned records have already passed through the NTFS driver. Values are
/// relative to the start of their own attribute. Reject malformed offsets and
/// never retain resident data (only its length is part of the file index).
fn parse(id: u64, b: &[u8]) -> R<Record> {
    if b.get(..4) != Some(b"FILE") || word(b, 22)? & 1 == 0 {
        return Err("Invalid NTFS record".into());
    }
    let used = dword(b, 24)? as usize;
    let mut at = word(b, 20)? as usize;
    if used > b.len() || at < 42 || at % 8 != 0 {
        return Err("Invalid NTFS boundaries".into());
    }
    let mut rec = Record {
        reference: id | ((word(b, 16)? as u64) << 48),
        base: qword(b, 32)?,
        directory: word(b, 22)? & 2 != 0,
        links: word(b, 18)?,
        ..Default::default()
    };
    loop {
        let code = dword(&b[..used], at)?;
        if code == 0xffff_ffff {
            break;
        }
        let len = dword(b, at + 4)? as usize;
        if len < 24 || len % 8 != 0 || at + len > used {
            return Err("Invalid NTFS attribute length".into());
        }
        let a = &b[at..at + len];
        at += len;
        let resident = match a[8] {
            0 => true,
            1 => false,
            _ => return Err("Unknown NTFS residency".into()),
        };
        let value = if resident {
            let off = word(a, 20)? as usize;
            if off < 24 {
                return Err("Invalid resident offset".into());
            }
            a.get(off..off + dword(a, 16)? as usize)
                .ok_or("Invalid resident length")?
        } else {
            &[]
        };
        match code {
            0x10 => {
                let time = i64::try_from(qword(value, 8)?)?;
                rec.stamp = (time >= 116444736000000000).then(|| time / 10_000_000 - 11644473600);
                rec.attrs = Some(dword(value, 32)?);
            }
            0x20 => rec.extended = true,
            0x30 => {
                let parent = qword(value, 0)?;
                let chars = *value.get(64).ok_or("Missing NTFS file name")? as usize;
                match value.get(65) {
                    Some(2) => {
                        rec.short_names = rec
                            .short_names
                            .checked_add(1)
                            .ok_or("Invalid alias count")?;
                        continue;
                    }
                    Some(0 | 1 | 3) => (),
                    _ => return Err("Invalid NTFS namespace".into()),
                }
                let bytes = value
                    .get(66..66 + chars * 2)
                    .ok_or("Truncated NTFS file name")?;
                let name = char::decode_utf16(
                    bytes
                        .chunks_exact(2)
                        .map(|p| u16::from_le_bytes([p[0], p[1]])),
                )
                .collect::<Result<String, _>>()?;
                if name.is_empty()
                    || name == "."
                    || name == ".."
                    || name.contains(['\\', '/', ':', '\0'])
                {
                    return Err("Unsafe NTFS component".into());
                }
                rec.names.push((parent, name));
            }
            0x80 if a[9] == 0 => {
                let sizes = if resident {
                    // FILE_ID_BOTH_DIR_INFO reports an eight-byte aligned
                    // size for resident data, even though it lives in the MFT.
                    (value.len() as i64, value.len().next_multiple_of(8) as i64)
                } else {
                    if qword(a, 16)? != 0 {
                        continue;
                    }
                    // Compressed and sparse streams have a separate physical length.
                    let physical = if word(a, 12)? & 0x8001 != 0 { 64 } else { 40 };
                    (
                        i64::try_from(qword(a, 48)?)?,
                        i64::try_from(qword(a, physical)?)?,
                    )
                };
                if rec.data.replace(sizes).is_some() {
                    return Err("Multiple default data streams".into());
                }
            }
            _ => (),
        }
    }
    Ok(rec)
}

#[derive(Default)]
struct Tree {
    children: HashMap<u64, Vec<Entry>>,
    directories: HashMap<u64, u64>,
    deferred: HashMap<u64, Record>,
    extents: Vec<Record>,
    estimated: usize,
}
impl Tree {
    fn push(&mut self, rec: Record, serial: &str) -> R<()> {
        self.estimated += 160
            + rec
                .names
                .iter()
                .map(|(_, n)| 96 + n.capacity())
                .sum::<usize>();
        if self.estimated > BUDGET {
            return Err("Лимит памяти MFT, продолжение по папкам".into());
        }
        if rec.base != 0 {
            if !rec.names.is_empty() || rec.data.is_some() || rec.short_names > 0 {
                self.extents.push(rec)
            }
        } else if rec.extended {
            self.deferred.insert(rec.reference, rec);
        } else {
            self.add(rec, serial)?
        }
        Ok(())
    }
    fn add(&mut self, rec: Record, serial: &str) -> R<()> {
        if rec.links == 0 && rec.names.is_empty() {
            return Ok(());
        }
        // Children of reserved metadata directories (e.g. $Extend) are
        // not part of the user-visible file tree and can have named streams only.
        if !rec.directory
            && !rec.names.is_empty()
            && rec
                .names
                .iter()
                .all(|(p, _)| p & MASK < 16 && p & MASK != 5)
        {
            return Ok(());
        }
        let count = rec.names.len();
        if count == 0
            || (count != rec.links as usize
                && count + rec.short_names as usize != rec.links as usize)
        {
            return Err("Неполный список жёстких ссылок NTFS".into());
        }
        let mut attrs = rec.attrs.ok_or("Missing standard information")?;
        if rec.directory {
            attrs |= 0x10;
        }
        if attrs & 0x400 == 0 {
            attrs &= !0x40000;
        } // NTFS internal EA flag
        if attrs == 0 {
            attrs = 0x80;
        }
        let kind = if attrs & 0x400 != 0 {
            2
        } else if rec.directory {
            1
        } else {
            0
        };
        if kind == 1
            && (count != 1
                || self
                    .directories
                    .insert(rec.reference, rec.names[0].0)
                    .is_some())
        {
            return Err("Invalid folder identity".into());
        }
        let (bytes, allocated) = if kind == 0 {
            let (size, physical) = rec.data.ok_or("Missing NTFS data length")?;
            (size, Some(physical))
        } else {
            (0, None)
        };
        for (parent, name) in rec.names {
            self.children.entry(parent).or_default().push(Entry {
                name,
                kind,
                bytes,
                allocated,
                mtime: rec.stamp,
                attrs: attrs.into(),
                fid: Some(format!("{serial}:{:016x}", rec.reference)),
            });
        }
        Ok(())
    }
    fn finish(&mut self, serial: &str, root: u64) -> R<()> {
        for extent in self.extents.drain(..) {
            self.deferred
                .get_mut(&extent.base)
                .ok_or("Missing base NTFS record")?
                .merge(extent)?;
        }
        for rec in std::mem::take(&mut self.deferred).into_values() {
            self.add(rec, serial)?;
        }
        if root & MASK != 5
            || self.children.keys().any(|v| {
                *v != root && v & MASK >= 16 && !self.directories.contains_key(v)
                    || v & MASK == 5 && *v != root
            })
        {
            return Err("Изменилось дерево NTFS".into());
        }
        // No unreferenced directory components or cycles may silently disappear.
        let mut verified = HashSet::new();
        for &id in self.directories.keys() {
            let mut current = id;
            let mut chain = Vec::new();
            while current & MASK >= 16 && !verified.contains(&current) {
                if chain.len() >= 4096 || chain.contains(&current) {
                    return Err("Цикл каталогов NTFS".into());
                }
                chain.push(current);
                current = *self
                    .directories
                    .get(&current)
                    .ok_or("Потеряна родительская папка")?;
            }
            verified.extend(chain);
        }
        Ok(())
    }
}

fn import(
    c: &mut Connection,
    tree: &mut Tree,
    root: &Root,
    excluded: &Exclusions,
    control: &Control,
    stats: &mut Stats,
    start: Instant,
) -> R<()> {
    let tx = c.transaction()?;
    let mut paths = vec![(root.reference, root.id, PathBuf::from(&root.path))];
    let mut progress = Instant::now();
    {
        let mut insert = tx.prepare_cached(INSERT)?;
        while let Some((reference, id, path)) = paths.pop() {
            control.checkpoint()?;
            stats.visited += 1;
            let omitted = excluded.names(&path);
            if let Some(children) = tree.children.remove(&reference) {
                for (i, e) in children.into_iter().enumerate() {
                    if i % 512 == 0 {
                        control.checkpoint()?;
                    }
                    if !omitted.is_empty() && omitted.contains(&paths::key(&e.name)) {
                        continue;
                    }
                    insert.execute(params![
                        root.volume,
                        id,
                        e.name,
                        e.kind,
                        e.bytes,
                        e.mtime,
                        e.attrs,
                        e.fid,
                        e.allocated
                    ])?;
                    if e.kind == 1 {
                        let (_, frn) = e
                            .fid
                            .as_deref()
                            .and_then(|s| s.split_once(':'))
                            .ok_or("Missing NTFS ID")?;
                        paths.push((
                            u64::from_str_radix(frn, 16)?,
                            tx.last_insert_rowid(),
                            path.join(&e.name),
                        ));
                        stats.dirs += 1;
                    } else if e.kind == 0 {
                        stats.files += 1;
                        stats.bytes += e.bytes as u64;
                    }
                }
            }
            if progress.elapsed() >= Duration::from_millis(200) {
                control.report(stats, start);
                progress = Instant::now();
            }
        }
    }
    control.checkpoint()?;
    tx.execute("DELETE FROM scan_dirs WHERE id=?", [root.id])?;
    tx.commit()?;
    Ok(())
}

struct Root {
    id: i64,
    volume: i64,
    path: String,
    reference: u64,
}

pub(crate) fn try_volumes(
    c: &mut Connection,
    excluded: &Exclusions,
    settings: &Settings,
    control: &Control,
    stats: &mut Stats,
    start: Instant,
) -> R<()> {
    let roots=c.prepare("SELECT d.id,d.volume,d.path,e.file_id FROM scan_dirs d JOIN entries e ON e.id=d.id WHERE e.parent IS NULL")?
        .query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut used = 0;
    for (id, volume, path, identity) in roots {
        control.checkpoint()?;
        if ntfs::device(&path).is_none() {
            if settings.engine == "mft" {
                stats
                    .fallback
                    .push(format!("{path} — MFT доступна только для тома целиком"))
            }
            continue;
        }
        let Some((serial, frn)) = identity.as_deref().and_then(|v| v.split_once(':')) else {
            continue;
        };
        let reference = u64::from_str_radix(frn, 16)?;
        let root = Root {
            id,
            volume,
            path,
            reference,
        };
        stats.phase = "mft".into();
        stats.current = root.path.clone();
        control.report(stats, start);
        let mut tree = Tree::default();
        let mut count = 0;
        let mut report = Instant::now();
        let result = ntfs::win::records(&root.path, |id, record| {
            count += 1;
            if count % 512 == 0 {
                control.checkpoint()?;
                if report.elapsed() >= Duration::from_millis(200) {
                    stats.current = format!("{} · {count}", root.path);
                    control.report(stats, start);
                    report = Instant::now();
                }
            }
            tree.push(parse(id, record)?, serial)
        })
        .and_then(|_| tree.finish(serial, reference));
        control.checkpoint()?;
        if let Err(e) = result {
            stats.fallback.push(format!("{} — {e}", root.path));
            continue;
        }
        if ntfs::win::file_id(std::path::Path::new(&root.path)) != identity {
            return Err("Том изменился во время чтения MFT".into());
        }
        import(c, &mut tree, &root, excluded, control, stats, start)?;
        used += 1;
    }
    stats.phase = "scan".into();
    if used > 0 {
        let pending: bool =
            c.query_row("SELECT EXISTS(SELECT 1 FROM scan_dirs)", [], |r| r.get(0))?;
        stats.engine = if pending { "mixed" } else { "mft" }.into();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROOT: u64 = (5 << 48) | 5;
    const DIR: u64 = (1 << 48) | 24;
    fn put16(b: &mut [u8], at: usize, v: u16) {
        b[at..at + 2].copy_from_slice(&v.to_le_bytes())
    }
    fn put32(b: &mut [u8], at: usize, v: u32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes())
    }
    fn put64(b: &mut [u8], at: usize, v: u64) {
        b[at..at + 8].copy_from_slice(&v.to_le_bytes())
    }
    fn attr(b: &mut Vec<u8>, kind: u32, body: &[u8]) {
        let i = b.len();
        let len = (24 + body.len()).next_multiple_of(8);
        b.resize(i + len, 0);
        put32(b, i, kind);
        put32(b, i + 4, len as u32);
        put32(b, i + 16, body.len() as u32);
        put16(b, i + 20, 24);
        b[i + 24..i + 24 + body.len()].copy_from_slice(body);
    }
    fn record(dir: bool, names: &[(u64, &str, u8)], compressed: bool) -> Vec<u8> {
        let mut b = vec![0u8; 56];
        b[..4].copy_from_slice(b"FILE");
        put16(&mut b, 16, 1);
        put16(&mut b, 18, names.len() as u16);
        put16(&mut b, 20, 56);
        put16(&mut b, 22, if dir { 3 } else { 1 });
        let mut info = [0u8; 48];
        put64(&mut info, 8, 116444736000000000 + 123_000_0000);
        put32(&mut info, 32, if dir { 0x10 } else { 0x20 });
        attr(&mut b, 16, &info);
        for &(parent, name, ns) in names {
            let mut v = vec![0; 66];
            put64(&mut v, 0, parent);
            v[64] = name.encode_utf16().count() as u8;
            v[65] = ns;
            v.extend(name.encode_utf16().flat_map(|u| u.to_le_bytes()));
            attr(&mut b, 0x30, &v);
        }
        if !dir {
            if compressed {
                let p = b.len();
                b.resize(p + 80, 0);
                put32(&mut b, p, 128);
                put32(&mut b, p + 4, 80);
                b[p + 8] = 1;
                put16(&mut b, p + 12, 1);
                put64(&mut b, p + 40, 65536);
                put64(&mut b, p + 48, 22222);
                put64(&mut b, p + 64, 4096);
            } else {
                attr(&mut b, 0x80, &[1, 2, 3, 4]);
            }
        }
        b.extend([255u8; 4]);
        let n = b.len() as u32;
        put32(&mut b, 24, n);
        b.resize(1024, 0);
        b
    }
    #[test]
    fn resident_nonresident_names_and_bounds() -> R<()> {
        let b = record(
            false,
            &[
                (DIR, "Отчёт 🚀.txt", 1),
                (DIR, "OTCHET~1.TXT", 2),
                (ROOT, "alias", 3),
            ],
            false,
        );
        let r = parse(32, &b)?;
        assert_eq!(r.reference, (1 << 48) | 32);
        assert_eq!(r.stamp, Some(123));
        assert_eq!(r.data, Some((4, 8)));
        assert_eq!(
            r.names,
            [(DIR, "Отчёт 🚀.txt".into()), (ROOT, "alias".into())]
        );
        assert_eq!(r.short_names, 1);
        let other = record(false, &[(DIR, "x", 3)], true);
        assert_eq!(parse(33, &other)?.data, Some((22222, 4096)));
        for n in 0..(dword(&b, 24)? as usize) {
            assert!(parse(32, &b[..n]).is_err());
        }
        for (offset, v) in [(60, 0), (60, u32::MAX), (72, 1024), (24, 1025)] {
            let mut invalid = b.clone();
            put32(&mut invalid, offset, v);
            assert!(parse(32, &invalid).is_err());
        }
        assert!(parse(32, &record(false, &[(DIR, "..", 3)], false)).is_err());
        Ok(())
    }
    #[test]
    fn atomic_tree_filtering_and_aliases() -> R<()> {
        let mut tree = Tree::default();
        for (id, b) in [
            (33, record(false, &[(ROOT, "skip", 3)], false)),
            (
                32,
                record(
                    false,
                    &[(DIR, "report", 1), (DIR, "REPORT~1", 2), (ROOT, "alias", 3)],
                    true,
                ),
            ),
            (24, record(true, &[(ROOT, "data", 3)], false)),
        ] {
            tree.push(parse(id, &b)?, "0a0b0c0d")?
        }
        tree.finish("0a0b0c0d", ROOT)?;
        let mut c = Connection::open_in_memory()?;
        c.execute_batch(crate::SCHEMA)?;
        c.execute_batch(
            "CREATE TABLE scan_dirs(id INTEGER PRIMARY KEY); INSERT INTO scan_dirs VALUES(1);
            INSERT INTO entries(id,volume,name,kind,bytes) VALUES(1,1,'X:',1,0);",
        )?;
        let root = Root {
            reference: ROOT,
            volume: 1,
            id: 1,
            path: r"X:\".into(),
        };
        let ignored = Exclusions::new(std::path::Path::new(r"C:\dummy.sqlite"), r"X:\skip", None)?;
        let mut stats = Stats::default();
        import(
            &mut c,
            &mut tree,
            &root,
            &ignored,
            &Control::default(),
            &mut stats,
            Instant::now(),
        )?;
        assert_eq!((stats.files, stats.dirs, stats.bytes), (2, 1, 44444));
        crate::catalog::rebuild(&c)?;
        let p: (i64, i64) = c.query_row(
            "SELECT identities,allocated_known FROM volume_physical_stats",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        assert_eq!(p, (1, 4096));
        assert_eq!(
            c.query_row("SELECT count(*) FROM scan_dirs", [], |r| r.get::<_, i64>(0))?,
            0
        );
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM name_search WHERE name_search MATCH 'report'",
                [],
                |r| r.get::<_, i64>(0)
            )?,
            1
        );
        Ok(())
    }
    #[test]
    fn internal_subtree_does_not_hide_user_data() -> R<()> {
        let mut tree = Tree::default();
        let reserved = 11 | (11 << 48);
        tree.push(
            parse(24, &record(true, &[(reserved, "internal", 1)], false))?,
            "abcd",
        )?;
        tree.push(
            parse(28, &record(false, &[(DIR, "sub", 1)], false))?,
            "abcd",
        )?;
        tree.push(
            parse(29, &record(false, &[(ROOT, "visible", 1)], false))?,
            "abcd",
        )?;
        tree.finish("abcd", ROOT)?;
        assert_eq!(tree.children[&ROOT].len(), 1);
        Ok(())
    }
    #[test]
    fn incomplete_trees_must_fall_back() -> R<()> {
        let mut t = Tree::default();
        t.push(
            parse(32, &record(false, &[(DIR, "lost", 1)], false))?,
            "abcd",
        )?;
        assert!(t.finish("abcd", ROOT).is_err());
        let mut cycle = Tree::default();
        cycle.push(
            parse(24, &record(true, &[(DIR, "loop", 1)], false))?,
            "abcd",
        )?;
        assert!(cycle.finish("abcd", ROOT).is_err());
        let mut bad = parse(32, &record(false, &[(ROOT, "missingalias", 1)], false))?;
        bad.links = 2;
        assert!(t.push(bad, "abcd").is_err());
        Ok(())
    }
}
