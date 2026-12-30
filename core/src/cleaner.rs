//! Safe, read-only Cleaner analysis over indexed metadata.
//! The beta1 implementation only reports candidates. It never deletes files.
use crate::{search::Paths, R};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy)]
struct Rule {
    id: &'static str,
    label: &'static str,
    risk: &'static str,
    description: &'static str,
}

const RULES: &[Rule] = &[
    Rule { id: "temp", label: "Временные файлы", risk: "low", description: "Файлы в каталогах Temp и временных каталогах приложений" },
    Rule { id: "browser_cache", label: "Кэш браузеров", risk: "low", description: "Cache, Code Cache, GPUCache, Dawn и похожие кэши" },
    Rule { id: "crash_dumps", label: "Отчёты о сбоях", risk: "low", description: "Crashpad, Crash Reports, dump и dmp-файлы" },
    Rule { id: "logs", label: "Старые журналы", risk: "low", description: "Логи старше заданного срока" },
    Rule { id: "build_cache", label: "Кэш сборки", risk: "medium", description: "target, node_modules/.cache, .gradle и каталоги сборки" },
    Rule { id: "downloads_old", label: "Старые загрузки", risk: "medium", description: "Файлы в Downloads старше заданного срока" },
    Rule { id: "large_old", label: "Большие старые файлы", risk: "medium", description: "Файлы больше заданного размера без недавнего изменения" },
];

pub fn rules() -> Value {
    json!({"rules": RULES.iter().map(|r| json!({
        "id": r.id, "label": r.label, "risk": r.risk, "description": r.description,
        "default_action": if r.risk == "low" { "quarantine" } else { "preview" }
    })).collect::<Vec<_>>(),
    "actions":["analyze","preview","quarantine"],
    "deletion_enabled":false,
    "note":"beta1 только анализирует индекс. Файлы не изменяются."})
}

fn normalized(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}
fn has_component(path: &str, component: &str) -> bool {
    let p = format!("\\{}\\", component.to_lowercase());
    let n = format!("\\{}\\", path.trim_matches('\\'));
    n.contains(&p) || n.ends_with(&format!("\\{}", component.to_lowercase()))
}
fn classify(path: &str, name: &str, mtime: Option<i64>, bytes: i64, now: i64, older: i64, min_bytes: i64) -> Option<&'static Rule> {
    let p = normalized(path);
    let name_l = name.to_lowercase();
    if p.contains("\\appdata\\local\\temp\\") || p.contains("\\windows\\temp\\") || has_component(&p, "temp") || p.contains("\\tmp\\") {
        return Some(&RULES[0]);
    }
    if ["\\cache\\", "\\code cache\\", "\\gpucache\\", "\\dawn\\", "\\grshadercache\\", "\\component_crx_cache\\", "\\extensions_crx_cache\\"]
        .iter().any(|x| p.contains(x)) {
        return Some(&RULES[1]);
    }
    if p.contains("\\crashpad\\") || p.contains("\\crash reports\\") || name_l.ends_with(".dmp") || name_l.ends_with(".mdmp") {
        return Some(&RULES[2]);
    }
    if (name_l.ends_with(".log") || p.contains("\\logs\\")) && mtime.is_some_and(|t| now.saturating_sub(t) >= older) {
        return Some(&RULES[3]);
    }
    if p.contains("\\target\\") || p.contains("\\node_modules\\.cache\\") || p.contains("\\.gradle\\caches\\") || p.contains("\\build\\") {
        return Some(&RULES[4]);
    }
    if (p.contains("\\downloads\\") || p.contains("\\загрузки\\")) && mtime.is_some_and(|t| now.saturating_sub(t) >= older) {
        return Some(&RULES[5]);
    }
    if bytes >= min_bytes && mtime.is_some_and(|t| now.saturating_sub(t) >= older) {
        return Some(&RULES[6]);
    }
    None
}

pub fn scan(c: &Connection, args: &Value) -> R<Value> {
    let older_days = args["older_than_days"].as_i64().unwrap_or(30).clamp(1, 3650);
    let older = older_days.saturating_mul(86_400);
    let min_bytes = args["min_bytes"].as_i64().unwrap_or(100 * 1024 * 1024).max(0);
    let limit = args["limit"].as_u64().unwrap_or(200).clamp(1, 5000) as usize;
    let offset = args["offset"].as_u64().unwrap_or(0) as usize;
    let category = args["category"].as_str();
    if category.is_some_and(|x| !RULES.iter().any(|r| r.id == x)) {
        return Err("Неизвестная категория Cleaner".into());
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() as i64;
    let mut q = c.prepare("SELECT id,parent,name,bytes,mtime,volume FROM entries WHERE kind=0 ORDER BY bytes DESC,id DESC LIMIT ? OFFSET ?")?;
    let mut rows = q.query(rusqlite::params![(limit+offset+1).saturating_mul(40) as i64, 0i64])?;
    let mut paths = Paths::default();
    let mut out = Vec::new();
    let mut matched = 0usize;
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let name: String = r.get(2)?;
        let bytes: i64 = r.get(3)?;
        let mtime: Option<i64> = r.get(4)?;
        let path = paths.path(c, id)?;
        let Some(rule) = classify(&path, &name, mtime, bytes, now, older, min_bytes) else { continue };
        if category.is_some_and(|x| x != rule.id) { continue }
        if matched < offset { matched += 1; continue }
        out.push(json!({
            "id":id,"path":path,"name":name,"bytes":bytes.max(0),"mtime":mtime,
            "volume":r.get::<_,i64>(5)?,"category":rule.id,"label":rule.label,
            "risk":rule.risk,"reason":rule.description,"action":"preview"
        }));
        if out.len() > limit { break }
    }
    let more = out.len() > limit;
    if more { out.truncate(limit); }
    let total_bytes: i64 = out.iter().map(|r| r["bytes"].as_i64().unwrap_or(0)).sum();
    Ok(json!({"rows":out,"count":out.len(),"bytes":total_bytes,"offset":offset,"older_than_days":older_days,
        "min_bytes":min_bytes,"has_more":more,"deletion_enabled":false,
        "summary":format!("Найдено кандидатов: {} · потенциально: {} байт",out.len(),total_bytes)}))
}

pub fn preview(c: &Connection, args: &Value) -> R<Value> {
    let ids = args["ids"].as_array().ok_or("Укажите ids")?;
    if ids.len() > 200 { return Err("Не более 200 объектов за один предпросмотр".into()); }
    let mut out = Vec::new();
    let mut total = 0i64;
    for id in ids {
        let id = id.as_i64().filter(|v| *v > 0).ok_or("Некорректный id")?;
        let row = crate::search::entry(c, id)?;
        let bytes = row["bytes"].as_i64().unwrap_or_default().max(0);
        total = total.saturating_add(bytes);
        out.push(row);
    }
    Ok(json!({"rows":out,"count":out.len(),"bytes":total,"action":"preview","deletion_enabled":false}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classify_safe_categories() {
        assert_eq!(classify(r"C:\Users\A\AppData\Local\Temp\x.tmp", "x.tmp", Some(0), 1, 100, 1, 10).unwrap().id, "temp");
        assert_eq!(classify(r"C:\Users\A\AppData\Local\Google\Chrome\Cache\x", "x", Some(0), 1, 100, 1, 10).unwrap().id, "browser_cache");
        assert_eq!(classify(r"C:\Users\A\dump.dmp", "dump.dmp", Some(0), 1, 100, 1, 10).unwrap().id, "crash_dumps");
        assert!(classify(r"C:\Users\A\Documents\notes.txt", "notes.txt", Some(99), 1, 100, 30, 10).is_none());
    }
}
