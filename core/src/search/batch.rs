//! Resolve a batch one level at a time. A shared parent is listed once
//! regardless of how many requests have the same prefix.
use super::{entry, generation, index_spellings, normalized, volume_state};
use crate::{storage, R};
use rusqlite::{params_from_iter, types::Value as Sql, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};

type Wanted = HashMap<String, Vec<usize>>;
struct Item {
    rest: VecDeque<String>,
    id: Option<i64>,
    response: Value,
}
fn children(c: &Connection, parent: i64, wanted: &Wanted) -> R<HashMap<String, Option<i64>>> {
    let mut hits = HashMap::new();
    let mut args = vec![Sql::Integer(parent)];
    let mut sql = "SELECT id,name FROM entries WHERE parent=?".to_owned();
    // For non-ASCII names with no complete case expansion, scan only this
    // parent, never the whole database or one folder per requested path.
    let keys: Vec<_> = wanted.keys().map(|s| index_spellings(s)).collect();
    if keys.iter().all(|v| !v.is_empty()) && wanted.keys().all(|s| !s.contains('k')) {
        args.extend(keys.into_iter().flatten().map(Sql::Text));
        sql.push_str(" AND (kind=1) IN (0,1) AND name COLLATE NOCASE IN (");
        sql.push_str(&vec!["?"; args.len() - 1].join(","));
        sql.push(')');
    }
    let mut stmt = c.prepare_cached(&sql)?;
    let mut rows = stmt.query(params_from_iter(args))?;
    while let Some(r) = rows.next()? {
        let key = r.get_ref(1)?.as_str()?.to_lowercase();
        if wanted.contains_key(&key) {
            hits.entry(key)
                .and_modify(|v| *v = None)
                .or_insert(Some(r.get(0)?));
        }
    }
    Ok(hits)
}
pub fn get_entries(c: &Connection, args: &Value) -> R<Value> {
    let mut roots = Vec::new();
    let has_checks = storage::exists(c, "si_root_checks")?;
    let mut stmt =
        c.prepare("SELECT id,volume,name FROM entries WHERE parent IS NULL AND kind=1")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let volume: i64 = r.get(1)?;
        let key = normalized(r.get_ref(2)?.as_str()?);
        let state = volume_state(c, volume).unwrap_or("unknown");
        let checked: Option<i64> = if has_checks {
            c.query_row(
                "SELECT checked_at FROM si_root_checks WHERE volume=?",
                [volume],
                |r| r.get(0),
            )
            .optional()?
            .flatten()
        } else {
            None
        };
        roots.push((key, id, volume, state, checked));
    }
    roots.sort_by_key(|r| std::cmp::Reverse(r.0.len()));
    let mut items = Vec::new();
    let paths = args["paths"].as_array().ok_or("Укажите пути")?;
    let start = args["offset"].as_u64().unwrap_or(0) as usize;
    if start >= paths.len() {
        return Err("Смещение за пределами списка".into());
    }
    let revision = generation(c)?;
    if args["generation"].as_str().is_some_and(|s| s != revision) {
        return Err("Индекс обновился. Повторите пакет с первой страницы.".into());
    }
    for (index, path) in paths.iter().enumerate().skip(start) {
        let key = normalized(path.as_str().ok_or("Укажите путь")?);
        let mut item = Item {
            rest: VecDeque::new(),
            id: None,
            response: json!({
            "index":index,"requested_path":path,"state":"outside_index","indexed":false,
            "volume_state":"unknown","volume_id":null,"checked_at":null}),
        };
        if key.split('\\').any(|s| s == ".." || s == ".") {
            item.response["state"] = json!("invalid_path");
        } else if let Some((root, id, v, state, checked)) = roots
            .iter()
            .find(|(r, ..)| key == *r || key.strip_prefix(r).is_some_and(|s| s.starts_with('\\')))
        {
            item.response["volume_state"] = json!(state);
            item.response["volume_id"] = json!(v);
            item.response["checked_at"] = json!(checked);
            item.response["state"] = json!(match *state {
                "unavailable" => "unavailable",
                "replaced" => "replaced",
                _ => "not_indexed",
            });
            item.rest = key[root.len()..]
                .split('\\')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            item.id = Some(*id);
        }
        items.push(item);
    }
    loop {
        let mut parents = HashMap::<i64, Wanted>::new();
        for (n, item) in items.iter_mut().enumerate() {
            if let (Some(parent), Some(part)) = (item.id, item.rest.pop_front()) {
                parents
                    .entry(parent)
                    .or_default()
                    .entry(part)
                    .or_default()
                    .push(n);
            }
        }
        if parents.is_empty() {
            break;
        }
        for (parent, wanted) in parents {
            let hits = children(c, parent, &wanted)?;
            for (part, indices) in wanted {
                for i in indices {
                    items[i].id = hits.get(&part).copied().flatten();
                    if hits.get(&part) == Some(&None) {
                        items[i].response["state"] = json!("ambiguous");
                    }
                }
            }
        }
    }
    let mut out = vec![];
    let mut bytes = 0usize;
    for mut item in items {
        if let Some(id) = item.id {
            item.response["indexed"] = json!(true);
            if item.response["state"] == "not_indexed" {
                item.response["state"] = json!("indexed");
            }
            item.response["entry"] = entry(c, id)?;
        }
        bytes += item.response.to_string().len() + 1;
        if bytes > 440 * 1024 {
            if out.is_empty() {
                return Err("Слишком длинный путь для ответа".into());
            }
            break;
        }
        out.push(item.response);
    }
    let next = start + out.len();
    Ok(
        json!({"generation":revision,"offset":start,"rows":out,"has_more":next<paths.len(),
        "next_offset": (next<paths.len()).then_some(next)}),
    )
}
