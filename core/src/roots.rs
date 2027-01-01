//! Identity, availability and persisted reconciliation information per root.
use crate::{paths, search, storage, R};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{fs, path::Path};
#[cfg(windows)]
pub(crate) mod device;

/// Guard pending user actions against a letter now occupied by another
/// device. External clipboard sources need not be in the catalog.
pub fn check_path(c: &Connection, path: &Path) -> R<()> {
    let k = paths::key(&path.to_string_lossy());
    let mut q = c.prepare("SELECT id,root FROM volumes")?;
    for r in q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (id, root) = r?;
        if paths::inside(&k, &paths::key(&root)) {
            match search::volume_state(c, id)? {
                "unavailable" | "replaced" => {
                    return Err("Диск отключён или заменён. Сверьте индекс перед операцией.".into())
                }
                _ => return Ok(()),
            }
        }
    }
    if storage::exists(c, "si_previous_roots")? {
        let mut q = c.prepare("SELECT path FROM si_previous_roots")?;
        for old in q.query_map([], |r| r.get::<_, String>(0))? {
            if paths::inside(&k, &old?) {
                return Err("Буква тома изменилась. Выберите объект заново.".into());
            }
        }
    }
    Ok(())
}

/// A queued move belongs to both affected roots, once each. Count only
/// complete requests and report a lower bound on a very large queue.
fn pending(db: &Path, rows: &mut [Value]) -> bool {
    let dir = storage::sibling(db, ".updates");
    let files = match fs::read_dir(&dir) {
        Ok(f) => f,
        Err(e) => return e.kind() != std::io::ErrorKind::NotFound,
    };
    let roots: Vec<_> = rows
        .iter()
        .map(|r| paths::key(r["path"].as_str().unwrap_or_default()))
        .collect();
    let mut partial = false;
    for (i, file) in files.enumerate() {
        if i >= 4096 {
            return true;
        }
        let Ok(file) = file else {
            partial = true;
            continue;
        };
        let path = file.path();
        if !file.file_name().to_string_lossy().starts_with("folders-")
            || path.extension().is_none_or(|s| s != "json")
        {
            continue;
        }
        if !file.file_type().is_ok_and(|t| t.is_file())
            || !file.metadata().is_ok_and(|m| m.len() < 4 * 1024 * 1024)
        {
            partial = true;
            continue;
        }
        let Some(batch) = fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok())
        else {
            partial = true;
            continue;
        };
        let keys: Vec<_> = batch.iter().map(|s| paths::key(s)).collect();
        for (root, row) in roots.iter().zip(rows.iter_mut()) {
            if keys.iter().any(|p| paths::inside(p, root)) {
                row["pending"] = json!(row["pending"].as_u64().unwrap_or_default() + 1);
                if row["delay_reason"].is_null() {
                    row["delay_reason"] = json!("Ожидает сверки с диском");
                }
            }
        }
    }
    partial
}

pub fn status(c: &Connection, db: &Path) -> R<Value> {
    let mut result = search::status(c)?;
    search::annotate_volumes(c, &mut result)?;
    let has_checks = storage::exists(c, "si_root_checks")?;
    let rows = result["rows"].as_array_mut().ok_or("Нет списка томов")?;
    for row in rows.iter_mut() {
        let v = row["volume"].as_i64().ok_or("Нет идентификатора тома")?;
        row["pending"] = json!(0);
        row["checked_at"] = Value::Null;
        row["updated_at"] = Value::Null;
        if has_checks {
            if let Some((at, update, method)) = c
                .query_row(
                    "SELECT checked_at,updated_at,method FROM si_root_checks WHERE volume=?",
                    [v],
                    |r| {
                        Ok((
                            r.get::<_, Option<i64>>(0)?,
                            r.get::<_, Option<i64>>(1)?,
                            r.get::<_, Option<String>>(2)?,
                        ))
                    },
                )
                .optional()?
            {
                row["checked_at"] = json!(at);
                row["updated_at"] = json!(update);
                row["check_method"] = json!(method);
            }
        }
        row["delay_reason"] = match row["volume_state"].as_str().unwrap_or_default() {
            "replaced" => json!("По этому пути подключён другой диск или папка"),
            "unavailable" => json!("Путь недоступен. Сохранены предыдущие данные"),
            _ if row["errors"].as_u64().unwrap_or_default() > 0 => json!(c.query_row(
                "SELECT message FROM errors WHERE volume=? LIMIT 1",
                [v],
                |r| r.get::<_, String>(0)
            )?),
            _ => Value::Null,
        };
    }
    let partial = pending(db, rows);
    result["queue_partial"] = json!(partial);
    Ok(result)
}
