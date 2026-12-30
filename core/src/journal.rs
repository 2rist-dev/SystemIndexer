//! Catch-up without an administrator token. NTFS returns file references even
//! when names are redacted. Resolve parents with an indexed equality lookup,
//! then list *those directories* to discover current names, renames and links.
use crate::R;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub journal: u64,
    pub next: i64,
}
#[derive(Debug)]
pub enum Plan {
    Full,
    Changed(BTreeSet<i64>),
}

pub fn query(root: &str) -> Option<(Cursor, i64)> {
    #[cfg(windows)]
    {
        crate::ntfs::win::journal(root)
            .ok()
            .map(|(journal, first, next)| (Cursor { journal, next }, first))
    }
    #[cfg(not(windows))]
    {
        let _ = root;
        None
    }
}

pub fn saved(c: &Connection, volume: i64) -> R<Option<Cursor>> {
    let row: Option<(String, i64)> = c
        .query_row(
            "SELECT journal_id,start_usn FROM journal_checkpoint WHERE volume=?",
            [volume],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(id, next)| {
        Some(Cursor {
            journal: id.parse().ok()?,
            next,
        })
    }))
}
pub fn store(c: &Connection, volume: i64, cur: Option<Cursor>) -> R<()> {
    if let Some(pos) = cur {
        c.execute(
            "INSERT OR REPLACE INTO journal_checkpoint(volume,journal_id,start_usn) VALUES(?,?,?)",
            params![volume, pos.journal.to_string(), pos.next],
        )?;
    } else {
        c.execute("DELETE FROM journal_checkpoint WHERE volume=?", [volume])?;
    }
    Ok(())
}
pub fn valid(start: Cursor, end: Cursor, first: i64) -> bool {
    start.journal == end.journal && (first..=end.next).contains(&start.next)
}
#[cfg(windows)]
pub fn plan(
    c: &Connection,
    volume: i64,
    root: &str,
    identity: &str,
    start: Cursor,
    end: Cursor,
    first: i64,
) -> R<Plan> {
    if !valid(start, end, first) {
        return Ok(Plan::Full);
    }
    let Some((serial, _)) = identity.split_once(':') else {
        return Ok(Plan::Full);
    };
    let mut before = start.next;
    let mut parents = BTreeSet::new();
    let mut files = BTreeSet::new();
    let mut moves = BTreeSet::new();
    while before < end.next {
        let (cursor, records) = crate::ntfs::win::changes(root, start.journal, before)?;
        if cursor <= before {
            return Ok(Plan::Full);
        }
        for event in records {
            if event.usn >= end.next {
                continue;
            }
            parents.insert(event.parent);
            if event.attrs & 0x10 == 0 {
                // A write through one hard link can affect another indexed alias.
                if event.reason & 0x8001_ffff != 0 {
                    files.insert(event.id);
                }
            } else if event.reason & 0x3000 != 0 {
                moves.insert(event.id);
            }
            if parents.len() > 16_384 || files.len() > 65_536 {
                return Ok(Plan::Full);
            }
        }
        before = cursor;
    }
    let Some((after, oldest)) = query(root) else {
        return Ok(Plan::Full);
    };
    if !valid(start, after, oldest) {
        return Ok(Plan::Full);
    }
    let mut dirs = BTreeSet::new();
    let mut find_parent =
        c.prepare_cached("SELECT id FROM entries WHERE volume=? AND file_id=? AND kind=1")?;
    let mut aliases = c.prepare_cached(
        "SELECT parent FROM entries WHERE volume=? AND file_id=? AND parent IS NOT NULL",
    )?;
    for frn in parents {
        let key = format!("{serial}:{frn:016x}");
        for id in find_parent.query_map(params![volume, key], |r| r.get::<_, i64>(0))? {
            dirs.insert(id?);
        }
    }
    for frn in files.into_iter().chain(moves) {
        let key = format!("{serial}:{frn:016x}");
        for id in aliases.query_map(params![volume, key], |r| r.get::<_, i64>(0))? {
            dirs.insert(id?);
        }
    }
    // Unknown parents are outside this scan scope, excluded, protected or
    // newly created. The latter are expanded from their nearest known parent.
    Ok(Plan::Changed(dirs))
}
#[cfg(not(windows))]
pub fn plan(_: &Connection, _: i64, _: &str, _: &str, _: Cursor, _: Cursor, _: i64) -> R<Plan> {
    Ok(Plan::Full)
}

#[test]
fn expired_reset_and_future_cursor_require_reconciliation() {
    let pos = Cursor {
        journal: 12,
        next: 50,
    };
    assert!(valid(pos, pos, 5));
    assert!(!valid(
        pos,
        Cursor {
            journal: 13,
            next: 55
        },
        5
    ));
    assert!(!valid(
        pos,
        Cursor {
            journal: 12,
            next: 80
        },
        51
    ));
    assert!(!valid(
        pos,
        Cursor {
            journal: 12,
            next: 49
        },
        5
    ));
}
