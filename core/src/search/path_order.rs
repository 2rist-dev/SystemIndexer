//! Best-first traversal for broad, path-ordered file listings. A folder
//! named "a" does not imply its files come before "a.log" or "a-z". All
//! its descendants fall within the half-open UTF-8 interval [a\, a]).
use super::{join, normalized, Filter};
use crate::R;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

type Key = (String, i64);

pub(super) fn page(
    c: &Connection,
    f: &Filter,
    after: Option<&Key>,
    offset: usize,
    limit: usize,
    scope: Option<&str>,
    explain: bool,
    indexed: bool,
) -> R<Option<Vec<Value>>> {
    if f.sort != "path"
        || !f.name.is_empty()
        || f.kind.is_some_and(|k| k != 0)
        || !matches!(f.mode.as_str(), "contains" | "prefix")
        || (f.extension.is_empty() && f.kind != Some(0))
    {
        return Ok(None);
    }
    // Selective extensions are cheaper through the inverted index. Do not
    // spend time walking empty trees when only a few files match.
    if indexed {
        let n: i64 = c.query_row(
            "SELECT count(*) FROM (SELECT rowid FROM name_search WHERE name_search MATCH ? LIMIT 512)",
            [format!("\"{}\"", f.extension.replace('"', "\"\""))], |r| r.get(0))?;
        if n < 512 {
            return Ok(None);
        }
    }
    let mut pending = BTreeMap::<Key, String>::new();
    let mut best = BTreeMap::<Key, Value>::new();
    let mut visited = HashSet::new();
    let capacity = offset.saturating_add(limit).saturating_add(1);
    let desc = f.descending;
    let mut folder = Some((None, String::new()));
    let mut inspected = 0usize;
    let mut q = c.prepare_cached(
        "SELECT id,name,kind,bytes,mtime,volume FROM entries WHERE parent IS ? AND kind IN (0,1)",
    )?;
    while let Some((parent, base)) = folder.take() {
        let mut rows = q.query([parent])?;
        while let Some(r) = rows.next()? {
            inspected += 1;
            if inspected > 200_000 || pending.len() > 20_000 {
                // Extremely wide or sparse: defer to the bounded SQL scan.
                return Ok(None);
            }
            let volume: i64 = r.get(5)?;
            if f.volume.is_some_and(|v| v != volume)
                || (!f.volumes.is_empty() && !f.volumes.contains(&volume))
            {
                continue;
            }
            let id: i64 = r.get(0)?;
            let name = r.get_ref(1)?.as_str()?;
            if r.get::<_, i64>(2)? == 1 {
                let path = join(&base, name);
                let prefix = normalized(&path);
                let low = format!("{prefix}\\");
                let high = format!("{prefix}]");
                if after.is_some_and(|(k, _)| if desc { low > *k } else { high <= *k }) {
                    continue;
                }
                let overlaps = |p: &str| low.starts_with(p) || p.starts_with(&low);
                if scope.is_some_and(|s| !overlaps(s))
                    || (!f.roots.is_empty() && !f.roots.iter().any(|s| overlaps(s)))
                {
                    continue;
                }
                pending.insert((if desc { high } else { low }, id), path);
                continue;
            }
            let bytes: i64 = r.get(3)?;
            let mtime: Option<i64> = r.get(4)?;
            if (f.min > 0 && bytes < f.min)
                || f.max.is_some_and(|n| bytes > n)
                || f.modified_after
                    .is_some_and(|n| mtime.is_none_or(|m| m < n))
                || !name.to_lowercase().ends_with(&f.extension)
            {
                continue;
            }
            let path = join(&base, name);
            let n = normalized(&path);
            if !n.contains(&f.path)
                || scope.is_some_and(|s| !n.starts_with(s))
                || (!f.roots.is_empty() && !f.roots.iter().any(|r| n.starts_with(r)))
            {
                continue;
            }
            let key = (n, id);
            if after.is_some_and(|p| if desc { key >= *p } else { key <= *p }) {
                continue;
            }
            if best.len() == capacity {
                let edge = if desc {
                    best.first_key_value()
                } else {
                    best.last_key_value()
                };
                if edge.is_some_and(|(k, _)| if desc { key <= *k } else { key >= *k }) {
                    continue;
                }
            }
            let mut row = json!({"id":id,"parent":parent,"name":name,"kind":0,"bytes":bytes,
                "mtime":mtime,"volume":volume,"path":path});
            if explain {
                row["score"] = json!(0);
            }
            best.insert(key, row);
            if best.len() > capacity {
                if desc {
                    best.pop_first();
                } else {
                    best.pop_last();
                }
            }
        }
        let head = if desc {
            pending.pop_last()
        } else {
            pending.pop_first()
        };
        let Some(((bound, id), path)) = head else {
            break;
        };
        if best.len() == capacity {
            let edge = if desc {
                best.first_key_value()
            } else {
                best.last_key_value()
            };
            if edge.is_some_and(|((k, _), _)| if desc { bound <= *k } else { bound > *k }) {
                break;
            }
        }
        if !visited.insert(id) {
            return Err("Цикл в дереве папок".into());
        }
        folder = Some((Some(id), path));
    }
    let rows = if desc {
        best.into_values().rev().skip(offset).collect()
    } else {
        best.into_values().skip(offset).collect()
    };
    Ok(Some(rows))
}
