//! Native registry editor. Requests run on a dedicated non-UI worker.
mod history;
mod key;
mod programs;
#[cfg(test)]
mod tests;
use history::stamp;
use key::{canonical, label, Key, Raw};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use system_indexer::R;
use windows_sys::Win32::System::Registry::*;
const READ: u32 = KEY_QUERY_VALUE | KEY_ENUMERATE_SUB_KEYS;

fn cancelled(stop: &AtomicBool) -> R<()> {
    if stop.load(Ordering::Acquire) {
        Err("Чтение остановлено".into())
    } else {
        Ok(())
    }
}

fn excerpt(s: &str, n: usize) -> String {
    let mut chars = s.chars();
    let mut out: String = chars.by_ref().take(n).collect();
    if chars.next().is_some() {
        out.push('…')
    }
    out
}

fn row(key: &Key, name: &str, kind: u32, size: u32, full: bool) -> R<Value> {
    let mut row = json!({"name":name,"kind":kind,"type":label(kind),"size":size,"editable":false});
    if size > 1024 * 1024 {
        row["text"] = json!("Больше 1 МиБ · откройте системный редактор");
        return Ok(row);
    }
    let raw = key
        .read(name)?
        .ok_or("Параметр уже удалён. Обновите раздел.")?;
    let text = if full && raw.data.len() <= 65536 {
        raw.text().unwrap_or_else(|| raw.display())
    } else {
        raw.display()
    };
    row["text"] = json!(if full { text } else { excerpt(&text, 280) });
    row["type"] = json!(label(raw.kind));
    row["kind"] = json!(raw.kind);
    row["size"] = json!(raw.data.len());
    row["stamp"] = json!(stamp(&raw));
    row["editable"] = json!(raw.editable());
    Ok(row)
}

fn browse(path: &str, stop: &AtomicBool) -> R<Value> {
    let current = Key::open(path, READ)?;
    let (children, mut truncated) = current.children(stop, 16384)?;
    let (names, more) = current.names(stop, 4096)?;
    truncated |= more;
    let mut rows = vec![];
    let mut skipped = 0;
    let mut total = 0;
    for (name, kind, size) in names {
        cancelled(stop)?;
        total += size as u64;
        if total > 32 * 1024 * 1024 {
            truncated = true;
            break;
        }
        match row(&current, &name, kind, size, false) {
            Ok(v) => rows.push(v),
            Err(_) => skipped += 1,
        }
    }
    let mut levels = vec![];
    let mut crumbs = path.split('\\');
    let mut here = crumbs.next().unwrap().to_owned();
    levels.push(json!({"parent":"","names":key::ROOTS}));
    for child in crumbs {
        cancelled(stop)?;
        let mut siblings = vec![];
        if let Ok(parent) = Key::open(&here, KEY_ENUMERATE_SUB_KEYS) {
            if let Ok((names, more)) = parent.children(stop, 16384) {
                siblings = names;
                truncated |= more;
            }
        }
        if !siblings
            .iter()
            .any(|x| x.to_lowercase() == child.to_lowercase())
        {
            siblings.insert(0, child.to_owned())
        }
        levels.push(json!({"parent":here,"names":siblings}));
        here = format!("{here}\\{child}");
    }
    levels.push(json!({"parent":path,"names":children}));
    Ok(
        json!({"path":path,"levels":levels,"rows":rows,"children":children.len(),"truncated":truncated,
        "skipped":skipped,"can_write":path.contains('\\') && !path.starts_with("HKEY_CLASSES_ROOT\\")}),
    )
}

fn search(path: &str, term: &str, stop: &AtomicBool) -> R<Value> {
    let needle = term.trim().to_lowercase();
    if needle.is_empty() {
        return Err("Введите фрагмент имени или значения".into());
    }
    let mut pending = std::collections::VecDeque::from([path.to_owned()]);
    let mut rows = Vec::new();
    let mut skipped = 0;
    let mut visited = 0;
    let mut truncated = false;
    let start = Instant::now();
    let limit = Duration::from_secs(7);
    'outer: while let Some(here) = pending.pop_front() {
        cancelled(stop)?;
        if start.elapsed() > limit || visited >= 12000 || rows.len() >= 250 {
            truncated = true;
            break;
        }
        visited += 1;
        let Ok(k) = Key::open(&here, READ) else {
            skipped += 1;
            continue;
        };
        let Ok((kids, more)) = k.children(stop, 16384) else {
            skipped += 1;
            continue;
        };
        truncated |= more;
        for name in kids {
            let child = format!("{here}\\{name}");
            if name.to_lowercase().contains(&needle) {
                rows.push(
                    json!({"name":name,"type":"Раздел","path":child,"branch":true,"text":child}),
                );
                if rows.len() >= 250 {
                    truncated = true;
                    break 'outer;
                }
            }
            if pending.len() < 24000 && child.len() < 4096 {
                pending.push_back(child)
            } else {
                truncated = true;
            }
        }
        let Ok((names, more)) = k.names(stop, 4096) else {
            skipped += 1;
            continue;
        };
        truncated |= more;
        for (name, kind, size) in names {
            cancelled(stop)?;
            if start.elapsed() > limit {
                truncated = true;
                break 'outer;
            }
            let by_name = name.to_lowercase().contains(&needle);
            let value = if size <= 65536
                && (by_name
                    || matches!(
                        kind,
                        REG_SZ | REG_EXPAND_SZ | REG_MULTI_SZ | REG_DWORD | REG_QWORD
                    )) {
                k.read(&name)
                    .ok()
                    .flatten()
                    .and_then(|v| v.text())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            if by_name || value.to_lowercase().contains(&needle) {
                rows.push(
                    json!({"path":here,"name":name,"type":label(kind),"text":excerpt(&value,240)}),
                );
                if rows.len() >= 250 {
                    truncated = true;
                    break 'outer;
                }
            }
        }
    }
    Ok(json!({"path":path,"visited":visited,"skipped":skipped,"rows":rows,"truncated":truncated}))
}

pub(super) fn run(args: &Value, stop: &AtomicBool) -> R<Value> {
    let op = args["op"].as_str().unwrap_or_default();
    match op {
        "history" | "preview" | "apply" => {
            let local = std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .ok_or("Нет локального профиля Windows")?;
            return history::dispatch(&local.join(r"SystemIndexer\Registry"), args);
        }
        "startup" | "programs" => return programs::list(op == "startup", stop),
        _ => (),
    }
    let path = canonical(args["path"].as_str().unwrap_or(""))?;
    match op {
        "browse" => browse(&path, stop),
        "search" => search(&path, args["term"].as_str().unwrap_or_default(), stop),
        "value" => {
            let key = Key::open(&path, KEY_QUERY_VALUE)?;
            let name = args["name"].as_str().ok_or("Выберите параметр")?;
            let value = row(&key, name, 0, 0, true)?;
            if value["stamp"] != args["stamp"] {
                return Err("Параметр изменился. Обновите раздел.".into());
            }
            Ok(value)
        }
        _ => Err("Неизвестное действие в реестре".into()),
    }
}
