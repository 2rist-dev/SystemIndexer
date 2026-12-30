//! A preview token binds the exact selection, current file identities, hashes
//! and generation. A preview alone never mutates the database or the profile.
#[cfg(windows)]
use super::windows::{Checked, Directory};
use super::{classify, context, describe, Rule};
use crate::{
    monitor, paths,
    scan::{Control, Stats},
    search, storage, R,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Instant,
};

const MIN_AGE: u64 = 7 * 86400;
const MAX_FILE: u64 = 512 * 1024 * 1024;
const MAX_BATCH: u64 = 2 * 1024 * 1024 * 1024;

pub fn vault_root() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    std::env::var_os("LOCALAPPDATA")
        .filter(|x| Path::new(x).is_absolute())
        .map(|v| PathBuf::from(v).join("SystemIndexer").join("Quarantine"))
}

pub(crate) fn rules_revision(db: &Path) -> Option<std::time::SystemTime> {
    fs::symlink_metadata(vault(db).ok()?.join("exclusions.json"))
        .ok()?
        .modified()
        .ok()
}
fn digest(v: &Value) -> String {
    format!("{:x}", Sha256::digest(v.to_string().as_bytes()))
}
fn vault(db: &Path) -> R<PathBuf> {
    let key = paths::key(&std::path::absolute(db)?.to_string_lossy());
    let directory = format!("{:x}", Sha256::digest(key.as_bytes()));
    Ok(vault_root()
        .ok_or("Нет локального профиля Windows")?
        .join(&directory[..32]))
}

pub(super) struct Profile {
    local: String,
}
impl Profile {
    pub(super) fn new() -> Option<Self> {
        let local = std::env::var_os("LOCALAPPDATA")?;
        if !cfg!(windows) || !Path::new(&local).is_absolute() {
            return None;
        }
        Some(Self {
            local: format!("{}\\", paths::key(&local.to_string_lossy())),
        })
    }
    fn cache(parts: &[&str], name: &str) -> bool {
        let rest = match parts {
            ["google", "chrome", "user data", tail @ ..]
            | ["microsoft", "edge", "user data", tail @ ..]
            | ["bravesoftware", "brave-browser", "user data", tail @ ..]
            | ["chromium", "user data", tail @ ..] => tail,
            _ => return false,
        };
        let [profile, "cache", "cache_data"] = rest else {
            return false;
        };
        if *profile != "default"
            && !profile
                .strip_prefix("profile ")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        {
            return false;
        }
        let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
        name.strip_prefix("f_").is_some_and(|n| hex(n, 6))
            || name
                .rsplit_once('_')
                .is_some_and(|(n, s)| hex(n, 16) && matches!(s, "0" | "1" | "s"))
    }
    pub(super) fn matches_path(&self, path: &str, name: &str, rule: Rule) -> bool {
        self.location(&json!({"path":path,"name":name})).ok() == Some(rule)
    }
    fn location(&self, row: &Value) -> R<Rule> {
        let path = row["path"].as_str().ok_or("Нет пути")?;
        if path.contains(['/', '\0'])
            || path.starts_with(r"\\")
            || path.len() > 16000
            || path
                .split('\\')
                .any(|s| s.is_empty() || s.ends_with(['.', ' ']) || s == "..")
        {
            return Err("Недопустимый путь".into());
        }
        let key = paths::key(path);
        let rel = key
            .strip_prefix(&self.local)
            .ok_or("Вне разрешённых каталогов профиля")?;
        if rel.contains(':') {
            return Err("Отдельный поток данных".into());
        }
        let mut parts = rel.split('\\').collect::<Vec<_>>();
        let name = parts.pop().ok_or("Нет имени")?;
        if name != row["name"].as_str().unwrap_or_default().to_lowercase() {
            return Err("Имя не совпадает с путём".into());
        }
        match parts.as_slice() {
            ["temp"] if name.ends_with(".tmp") || name.ends_with(".temp") => Ok(Rule::Temp),
            ["crashdumps"] if name.ends_with(".dmp") || name.ends_with(".mdmp") => Ok(Rule::Dumps),
            d if Self::cache(d, name) => Ok(Rule::Browser),
            _ => Err("Только ручная проверка. Файл вне точных правил карантина".into()),
        }
    }
    pub(super) fn scope(&self, row: &Value) -> R<Rule> {
        if row["kind"] != 0
            || row["file_id"].as_str().is_none_or(str::is_empty)
            || row["attrs"]
                .as_u64()
                .is_none_or(|a| a & (1 | 2 | 4 | 16 | 1024 | 4096 | 16384) != 0)
        {
            return Err("Требуется обычный файл с идентификатором".into());
        }
        if row["bytes"].as_u64().is_none_or(|s| s > MAX_FILE) {
            return Err("Размер больше 512 МиБ".into());
        }
        if row["mtime"]
            .as_u64()
            .is_none_or(|t| t > monitor::now().saturating_sub(MIN_AGE))
        {
            return Err("Файл изменялся за последние 7 дней".into());
        }
        self.location(row)
    }
}

fn selected(args: &Value) -> R<Vec<i64>> {
    let ids = args["ids"].as_array().ok_or("Укажите выбранные объекты")?;
    if ids.is_empty() || ids.len() > 200 {
        return Err("Выберите от 1 до 200 объектов".into());
    }
    let mut seen = HashSet::new();
    ids.iter()
        .map(|v| {
            v.as_i64()
                .filter(|id| *id > 0 && seen.insert(*id))
                .ok_or_else(|| "Повторяющийся или некорректный ID".into())
        })
        .collect()
}

fn read_json(path: &Path) -> R<Value> {
    let md = fs::symlink_metadata(path)?;
    if !md.is_file() || md.len() > 16 * 1024 * 1024 {
        return Err("Недопустимый файл журнала".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if md.file_attributes() & 1024 != 0 {
            return Err("Нельзя читать журнал через ссылку".into());
        }
    }
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
pub(super) fn excluded(db: Option<&Path>) -> R<Vec<String>> {
    let Some(db) = db else { return Ok(vec![]) };
    if vault_root().is_none() {
        return Ok(vec![]);
    }
    let dir = vault(db)?;
    let file = dir.join("exclusions.json");
    if !file.try_exists()? {
        return Ok(vec![]);
    }
    #[cfg(windows)]
    let _pin = Directory::open(&dir, false)?;
    let data = read_json(&file)?;
    let items = data["paths"].as_array().ok_or("Ошибка списка исключений")?;
    items
        .iter()
        .map(|s| {
            s.as_str()
                .map(paths::key)
                .ok_or_else(|| "Некорректное исключение".into())
        })
        .collect()
}

fn save(path: &Path, data: &Value) -> R<()> {
    let mut t = tempfile::NamedTempFile::new_in(path.parent().ok_or("Не задан каталог журнала")?)?;
    serde_json::to_writer_pretty(&mut t, data)?;
    t.flush()?;
    t.as_file().sync_all()?;
    t.persist(path)?;
    Ok(())
}

fn unique() -> R<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|_| "Не удалось создать ID операции")?;
    Ok(format!(
        "{:016x}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_micros() as u64,
        b.iter().map(|b| format!("{b:02x}")).collect::<String>()
    ))
}
fn valid_id(s: &str) -> bool {
    s.len() == 49
        && s.as_bytes()[16] == b'-'
        && s.bytes()
            .enumerate()
            .all(|(i, c)| i == 16 || c.is_ascii_hexdigit())
}

fn check_token(args: &Value, token: &str, verb: &str) -> R<bool> {
    if args["dry_run"] != false {
        return Ok(false);
    }
    if args["confirm"] != verb {
        return Err(format!("Для подтверждения передайте confirm = {verb}").into());
    }
    if args["preview_token"] != token {
        return Err(
            "Изменилась выборка, файл или состояние индекса. Повторите предпросмотр.".into(),
        );
    }
    Ok(true)
}

fn matches_index(c: &Connection, row: &Value) -> R<()> {
    // A writable index is untrusted. Reject separators in non-root components
    // even when a changed entry would resolve to an otherwise allowed path.
    let mut current = row["id"].as_i64();
    let mut seen = HashSet::new();
    let mut q = c.prepare_cached("SELECT name,parent,kind FROM entries WHERE id=?")?;
    while let Some(id) = current {
        if seen.len() > 4096 || !seen.insert(id) {
            return Err("Цикл в пути".into());
        }
        let (name, parent, kind): (String, Option<i64>, i64) =
            q.query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        if parent.is_some()
            && (name.is_empty()
                || name.contains(['\\', '/', ':', '\0'])
                || name.ends_with(['.', ' ']))
        {
            return Err("Недопустимый фрагмент пути".into());
        }
        if row["id"] != id && kind != 1 {
            return Err("Неверный родительский каталог".into());
        }
        current = parent;
    }
    Ok(())
}

#[cfg(windows)]
fn fingerprint(file: &mut Checked, row: &Value, ctl: &Control) -> R<Value> {
    if row["file_id"] != file.id
        || row["bytes"] != file.size
        || row["mtime"] != file.mtime
        || file.size > MAX_FILE
    {
        return Err("Файл исчез, изменился или заменён. Обновите индекс.".into());
    }
    Ok(
        json!({"sha256":file.hash(ctl)?,"created":file.created.to_string(),"modified":file.ticks.to_string()}),
    )
}
#[cfg(windows)]
fn check_source(c: &Connection, row: &Value, ctl: &Control, total: &mut u64) -> R<Value> {
    matches_index(c, row)?;
    let path = Path::new(row["path"].as_str().ok_or("Нет пути")?);
    let mut file = Checked::open(path, false)?;
    *total = total.saturating_add(file.size);
    if *total > MAX_BATCH {
        return Err("Для проверки выберите до 2 ГиБ за один раз".into());
    }
    fingerprint(&mut file, row, ctl)
}

fn preview(db: &Path, c: &Connection, args: &Value, full: bool, ctl: &Control) -> R<Value> {
    let ids = selected(args)?;
    let profile = Profile::new();
    let excluded = excluded(Some(db))?;
    let mut bytes = 0u64;
    let mut ready = 0;
    let mut can_move = 0u64;
    let mut checked = 0u64;
    let mut rows = Vec::new();
    let mut identities = HashSet::new();
    let mut stats = Stats {
        phase: "cleaner_preview".into(),
        ..Stats::default()
    };
    let start = Instant::now();
    let protected = paths::Exclusions::new(db, "", None)?;
    for id in ids {
        ctl.checkpoint()?;
        let mut row = search::entry(c, id)?;
        let path = row["path"].as_str().ok_or("Нет пути")?.to_owned();
        let key = paths::key(&path);
        let dir = key
            .rsplit_once(std::path::MAIN_SEPARATOR)
            .map(|p| p.0)
            .unwrap_or("");
        let name = row["name"].as_str().unwrap_or_default();
        let size = row["bytes"].as_i64().unwrap_or_default().max(0);
        let r = if row["kind"] == 0 {
            classify(context(dir), name, size, 104857600)
        } else {
            None
        };
        describe(&mut row, r, profile.as_ref());
        bytes = bytes.saturating_add(size as u64);
        let mut verify = || -> R<Value> {
            if !full {
                return Err("Режим чтения. Доступны только метаданные".into());
            }
            if protected.contains(Path::new(&path))
                || excluded.iter().any(|e| paths::inside(&key, e))
            {
                return Err("Защищено исключением".into());
            }
            let category = profile
                .as_ref()
                .ok_or("Требуется локальный профиль Windows")?
                .scope(&row)?;
            if r != Some(category) {
                return Err("Категория не соответствует правилу карантина".into());
            }
            #[cfg(windows)]
            return check_source(c, &row, ctl, &mut checked);
            #[cfg(not(windows))]
            Err("Карантин доступен в Windows".into())
        };
        match verify() {
            Ok(hash) => {
                if !identities.insert(row["file_id"].as_str().unwrap_or_default().to_owned()) {
                    return Err("Разные ID указывают на один файл".into());
                }
                row["fingerprint"] = hash;
                row["eligible"] = json!(true);
                row["action"] = json!("quarantine");
                can_move += size as u64;
                ready += 1
            }
            Err(e) => {
                row["eligible"] = json!(false);
                row["risk"] = json!(if row["risk"] == "low" {
                    "medium"
                } else {
                    row["risk"].as_str().unwrap_or("high")
                });
                row["blocked"] = json!(e.to_string());
                row["action"] = json!("review");
            }
        }
        rows.push(row);
        stats.files += 1;
        stats.bytes = checked;
        ctl.report(&mut stats, start);
    }
    ctl.checkpoint()?;
    let generation = search::generation(c)?;
    let token = digest(&json!(["quarantine", db, generation, rows]));
    Ok(
        json!({"rows":rows,"count":rows.len(),"bytes":bytes,"eligible_count":ready,"eligible_bytes":can_move,"freed_bytes":0,
        "generation":generation,"preview_token":token,"action":"preview","dry_run":true,"deletion_enabled":false}),
    )
}

fn operation(args: &Value) -> R<&str> {
    args["operation_id"]
        .as_str()
        .filter(|s| valid_id(s))
        .ok_or_else(|| "Некорректный номер операции".into())
}

fn report(dir: &Path, doc: &Value, summary: &str) -> Value {
    let count = |state: &str| {
        doc["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["state"] == state)
            .count()
    };
    json!({"operation_id":doc["operation_id"],"created_at":doc["created_at"],"updated_at":doc["updated_at"],
    "action":doc["action"],"count":doc["rows"].as_array().map_or(0,Vec::len),"quarantined":count("quarantined"),
    "restored":count("restored"),"purged":count("purged"),"skipped":count("skipped"),"pending":count("pending"),
    "log_path":dir.join("manifest.json"),"dry_run":false,"summary":summary})
}

#[cfg(windows)]
fn vault_item(dir: &Path, id: i64, row: &Value) -> R<PathBuf> {
    let files = dir.join("files");
    let _pin = Directory::open(&files, false)?;
    let expected = format!("{id}.bin");
    let path = files.join(&expected);
    if path.try_exists()? {
        return Ok(path);
    }
    // In beta.6 some Win32 renames appended a suffix. Only recover an
    // unambiguous file in this operation with the exact NTFS identity. The
    // full fingerprint must still pass before restore or removal.
    let mut matched = None;
    for item in fs::read_dir(&files)? {
        let item = item?;
        if !item.file_name().to_string_lossy().starts_with(&expected)
            || !item.file_type()?.is_file()
        {
            continue;
        }
        if let Ok(file) = Checked::open(&item.path(), false) {
            if row["file_id"] == file.id && matched.replace(item.path()).is_some() {
                return Err("Несколько возможных копий в карантине".into());
            }
        }
    }
    Ok(matched.unwrap_or(path))
}

#[cfg(windows)]
fn load(dir: &Path) -> R<Value> {
    let _pin = Directory::open(dir, false)?;
    let mut doc = read_json(&dir.join("manifest.json"))?;
    if doc["operation_id"].as_str() != dir.file_name().and_then(|x| x.to_str()) {
        return Err("Ошибка идентификатора журнала".into());
    }
    let rows = doc["rows"]
        .as_array_mut()
        .filter(|a| a.len() <= 200)
        .ok_or("Ошибка журнала")?;
    let mut ids = HashSet::new();
    for row in rows {
        let Some(id) = row["id"].as_i64().filter(|id| *id > 0 && ids.insert(*id)) else {
            return Err("Ошибка ID в журнале".into());
        };
        // The manifest is durable before the first rename. Recover moves if the
        // process ended between the rename and its corresponding state update.
        if row["state"] == "pending" {
            row["state"] = json!(if vault_item(dir, id, row)?.try_exists()? {
                "quarantined"
            } else {
                "skipped"
            });
        }
    }
    Ok(doc)
}

#[cfg(windows)]
fn history(root: &Path, args: &Value) -> R<Value> {
    if args.get("operation_id").is_some() {
        let dir = root.join(operation(args)?);
        let doc = load(&dir)?;
        let mut result = report(&dir, &doc, "");
        let rows = doc["rows"].as_array().unwrap();
        let offset = args["offset"].as_u64().unwrap_or_default() as usize;
        let limit = args["limit"].as_u64().unwrap_or(200).clamp(1, 200) as usize;
        result["rows"] = json!(rows.iter().skip(offset).take(limit).collect::<Vec<_>>());
        result["has_more"] = json!(offset + limit < rows.len());
        result["paths"] = doc["paths"].clone();
        return Ok(result);
    }
    let mut ids = Vec::new();
    if root.try_exists()? {
        let _pin = Directory::open(root, false)?;
        for d in fs::read_dir(root)? {
            let d = d?;
            let s = d.file_name().to_string_lossy().into_owned();
            if valid_id(&s) && d.file_type()?.is_dir() {
                ids.push(s)
            }
        }
    }
    ids.sort_unstable_by(|a, b| b.cmp(a));
    let offset = args["offset"].as_u64().unwrap_or_default() as usize;
    let limit = args["limit"].as_u64().unwrap_or(30).clamp(1, 200) as usize;
    let mut rows = vec![];
    for id in ids.iter().skip(offset).take(limit) {
        let dir = root.join(id);
        match load(&dir) {
            Ok(doc) => rows.push(report(&dir, &doc, "")),
            Err(e) => rows.push(json!({"operation_id":id,"error":e.to_string()})),
        }
    }
    Ok(
        json!({"rows":rows,"count":rows.len(),"total_count":ids.len(),"has_more":offset+rows.len()<ids.len(),"offset":offset}),
    )
}

#[cfg(windows)]
fn apply(
    db: &Path,
    root: &Path,
    args: &Value,
    c: &Connection,
    ctl: &Control,
    folders: &mut HashSet<PathBuf>,
) -> R<Value> {
    let mut p = preview(db, c, args, true, ctl)?;
    if !check_token(args, p["preview_token"].as_str().unwrap(), "quarantine")? {
        return Ok(p);
    }
    if p["eligible_count"] == 0 {
        return Err("В этой выборке нет файлов для карантина".into());
    }
    let id = unique()?;
    let dir = root.join(&id);
    fs::create_dir(&dir)?;
    let files = dir.join("files");
    let _pins = Directory::open(&files, true)?;
    let log = dir.join("manifest.json");
    for row in p["rows"].as_array_mut().unwrap() {
        row["state"] = json!(if row["eligible"] == true {
            "pending"
        } else {
            "skipped"
        });
    }
    if p["rows"].to_string().len() > 460 * 1024 {
        return Err("Слишком длинные пути. Уменьшите выборку.".into());
    }
    let mut doc = json!({"operation_id":id,"created_at":monitor::now(),"action":"quarantine",
        "updated_at":monitor::now(),"generation":p["generation"],"rows":p["rows"].take()});
    save(&log, &doc)?;
    let mut stats = Stats {
        phase: "cleaner_quarantine".into(),
        ..Stats::default()
    };
    let start = Instant::now();
    let mut interrupted = false;
    for n in 0..doc["rows"].as_array().unwrap().len() {
        let row = &mut doc["rows"][n];
        if row["state"] != "pending" {
            continue;
        }
        let destination = files.join(format!("{}.bin", row["id"]));
        let go = || -> R<()> {
            ctl.checkpoint()?;
            let mut file = Checked::open(Path::new(row["path"].as_str().ok_or("Нет пути")?), true)?;
            if row["fingerprint"] != fingerprint(&mut file, row, ctl)? {
                return Err("Файл изменился после предпросмотра".into());
            }
            ctl.checkpoint()?;
            file.rename(&destination)
        };
        match go() {
            Ok(()) => {
                if let Some(dir) = row["path"].as_str().and_then(|s| Path::new(s).parent()) {
                    folders.insert(dir.to_owned());
                }
                row["state"] = json!("quarantined");
                row["moved_at"] = json!(monitor::now());
                stats.files += 1;
                stats.bytes += row["bytes"].as_u64().unwrap_or_default();
            }
            Err(e) => {
                row["state"] = json!("skipped");
                row["blocked"] = json!(e.to_string());
                stats.errors += 1;
                interrupted |= ctl.cancelled();
            }
        }
        // Each completed step survives cancellation or a failure on later files.
        ctl.report(&mut stats, start);
        if interrupted {
            break;
        }
    }
    for r in doc["rows"].as_array_mut().unwrap() {
        if r["state"] == "pending" {
            r["state"] = json!("skipped");
            r["blocked"] = json!("Операция прервана")
        }
    }
    doc["updated_at"] = json!(monitor::now());
    save(&log, &doc)?;
    let mut out = report(
        &dir,
        &doc,
        &format!(
            "В карантине · {}. Место на диске пока не освободилось.",
            stats.files
        ),
    );
    out["freed_bytes"] = json!(0);
    out["moved_bytes"] = json!(stats.bytes);
    out["interrupted"] = json!(interrupted);
    out["refresh_recommended"] = json!(stats.files > 0);
    Ok(out)
}

#[cfg(windows)]
fn verify_item(dir: &Path, row: &Value, purge: bool, mutate: bool, ctl: &Control) -> R<Checked> {
    if row["state"] != "quarantined" || row["eligible"] != true {
        return Err("Объект уже обработан или не помещён в карантин".into());
    }
    let p = Profile::new().ok_or("Нет локального профиля")?;
    let rule = p.location(row)?;
    if row["category"] != rule.id() {
        return Err("Неверное правило в истории".into());
    }
    let dest = Path::new(row["path"].as_str().ok_or("Неизвестный путь")?);
    if !purge {
        let _pin = Directory::open(dest.parent().ok_or("Неизвестная папка")?, false)?;
        if dest.try_exists()? {
            return Err(
                "На этом месте уже есть файл. Восстановление без перезаписи невозможно.".into(),
            );
        }
    }
    let id = row["id"].as_i64().ok_or("Нет номера")?;
    let mut file = Checked::open(&vault_item(dir, id, row)?, mutate)?;
    if row["fingerprint"] != fingerprint(&mut file, row, ctl)? {
        return Err("Содержимое карантина изменилось".into());
    }
    Ok(file)
}

#[cfg(windows)]
fn from_vault(
    root: &Path,
    args: &Value,
    purge: bool,
    ctl: &Control,
    folders: &mut HashSet<PathBuf>,
) -> R<Value> {
    let ids = selected(args)?;
    let dir = root.join(operation(args)?);
    let _pin = Directory::open(&dir, false)?;
    let mut doc = load(&dir)?;
    if doc["action"] != "quarantine" {
        return Err("В этой операции нет карантина".into());
    }
    let log = dir.join("manifest.json");
    let mut ready = Vec::new();
    let mut rows = Vec::new();
    let mut bytes = 0u64;
    let verb = if purge { "purge_quarantine" } else { "restore" };
    for id in ids {
        ctl.checkpoint()?;
        let (i, r) = doc["rows"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .find(|(_, r)| r["id"] == id)
            .ok_or("Нет такого объекта в операции")?;
        let mut row = r.clone();
        match verify_item(&dir, r, purge, false, ctl) {
            Ok(_) => {
                row["eligible"] = json!(true);
                ready.push(i);
                bytes = bytes.saturating_add(row["bytes"].as_u64().unwrap_or(0));
            }
            Err(e) => {
                row["eligible"] = json!(false);
                row["blocked"] = json!(e.to_string())
            }
        }
        rows.push(row);
    }
    ctl.checkpoint()?;
    let token = digest(&json!([verb, dir, rows]));
    if !check_token(args, &token, verb)? {
        return Ok(
            json!({"action":verb,"dry_run":true,"operation_id":doc["operation_id"],"rows":rows,"eligible_count":ready.len(),"eligible_bytes":bytes,"preview_token":token,
            "irreversible":purge,"log_path":log}),
        );
    }
    if ready.is_empty() {
        return Err("Нет доступных объектов".into());
    }
    let mut changed = 0;
    let mut errors = Vec::new();
    let start = Instant::now();
    let mut stats = Stats {
        phase: format!("cleaner_{verb}"),
        ..Stats::default()
    };
    for i in ready {
        if ctl.checkpoint().is_err() {
            break;
        }
        let r = &mut doc["rows"][i];
        let go = || -> R<()> {
            let item = verify_item(&dir, r, purge, true, ctl)?;
            ctl.checkpoint()?;
            if purge {
                item.purge()
            } else {
                item.rename(Path::new(r["path"].as_str().ok_or("Нет пути")?))
            }
        };
        match go() {
            Ok(()) => {
                if !purge {
                    if let Some(dir) = r["path"].as_str().and_then(|s| Path::new(s).parent()) {
                        folders.insert(dir.to_owned());
                    }
                }
                r["state"] = json!(if purge { "purged" } else { "restored" });
                r["processed_at"] = json!(monitor::now());
                stats.files += 1;
                stats.bytes += r["bytes"].as_u64().unwrap_or_default();
                changed += 1;
                doc["updated_at"] = json!(monitor::now());
                save(&log, &doc)?;
            }
            Err(e) => {
                stats.errors += 1;
                errors.push(json!({"id":r["id"],"reason":e.to_string()}));
            }
        }
        ctl.report(&mut stats, start);
    }
    let mut out = report(
        &dir,
        &doc,
        &format!(
            "{} · {changed}",
            if purge {
                "Удалено из карантина"
            } else {
                "Восстановлено"
            }
        ),
    );
    out["action"] = json!(verb);
    out["errors"] = json!(errors);
    out["changed"] = json!(changed);
    out["processed_bytes"] = json!(stats.bytes);
    out["interrupted"] = json!(ctl.cancelled());
    out["refresh_recommended"] = json!(!purge && changed > 0);
    Ok(out)
}

#[cfg(windows)]
fn exclude(db: &Path, root: &Path, args: &Value, c: &Connection) -> R<Value> {
    let mut list = excluded(Some(db))?;
    let remove = args["remove"] == true;
    let mut selected_paths = Vec::new();
    if remove {
        for s in args["paths"]
            .as_array()
            .filter(|a| !a.is_empty() && a.len() <= 200)
            .ok_or("Укажите paths из списка исключений")?
        {
            let key = paths::key(s.as_str().ok_or("Недопустимый путь")?);
            if !list.contains(&key) || selected_paths.contains(&key) {
                return Err("Исключение не найдено или дублируется".into());
            }
            selected_paths.push(key)
        }
    } else {
        for id in selected(args)? {
            let row = search::entry(c, id)?;
            matches_index(c, &row)?;
            let path = row["path"].as_str().ok_or("Нет пути")?;
            if !Path::new(path).is_absolute() {
                return Err("Нужен абсолютный путь".into());
            }
            selected_paths.push(paths::key(path));
        }
    }
    let verb = if remove { "include" } else { "exclude" };
    let token = digest(&json!([
        verb,
        root,
        list,
        selected_paths,
        search::generation(c)?
    ]));
    if remove {
        list.retain(|x| !selected_paths.contains(x))
    } else {
        list.extend(selected_paths.iter().cloned());
        list.sort_unstable();
        list.dedup()
    }
    if selected_paths.iter().map(String::len).sum::<usize>() > 200 * 1024
        || serde_json::to_vec(&list)?.len() > 8 * 1024 * 1024
    {
        return Err("Слишком большой список исключений".into());
    }
    if list.len() > 4096 {
        return Err("Достигнут предел в 4096 исключений".into());
    }
    let mut result = json!({"action":verb,"dry_run":true,"preview_token":token,"paths":selected_paths,"total_count":list.len()});
    if !check_token(args, &token, verb)? {
        return Ok(result);
    }
    let id = unique()?;
    let dir = root.join(&id);
    fs::create_dir(&dir)?;
    let _pin = Directory::open(&dir, false)?;
    let log = dir.join("manifest.json");
    let mut doc = json!({"action":verb,"operation_id":id,"created_at":monitor::now(),"updated_at":monitor::now(),"paths":selected_paths,"rows":[],"state":"pending"});
    save(&log, &doc)?;
    save(
        &root.join("exclusions.json"),
        &json!({"paths":list,"operation_id":id}),
    )?;
    doc["state"] = json!("complete");
    save(&log, &doc)?;
    result["dry_run"] = json!(false);
    result["operation_id"] = json!(id);
    result["log_path"] = json!(log);
    Ok(result)
}

/// Use a private profile journal so raw SQL access to the index cannot turn
/// arbitrary database rows into restore targets or overwrite the audit trail.
pub fn dispatch(db: &Path, method: &str, args: &Value, full: bool, ctl: &Control) -> R<Value> {
    ctl.checkpoint()?;
    let db = std::path::absolute(db)?;
    if method == "cleaner_rules" {
        let mut result = super::rules();
        let list = excluded(Some(&db))?;
        let offset = args["offset"].as_u64().unwrap_or_default() as usize;
        let limit = args["limit"].as_u64().unwrap_or(200).clamp(1, 200) as usize;
        result["exclusions"] = json!(list.iter().skip(offset).take(limit).collect::<Vec<_>>());
        result["has_more"] = json!(offset + limit < list.len());
        result["exclusions_count"] = json!(list.len());
        result["full_access"] = json!(full);
        result["min_age_days"] = json!(MIN_AGE / 86400);
        return Ok(result);
    }
    let mut c = storage::read(&db)?;
    ctl.install(&mut c)?;
    c.execute_batch("BEGIN")?;
    storage::validate(&c)?;
    if method == "cleaner_scan" {
        return super::scan_with(&c, args, ctl);
    }
    if method == "cleaner_preview" {
        return preview(&db, &c, args, full, ctl);
    }
    if !full {
        return Err("Требуется полный локальный доступ".into());
    }
    #[cfg(windows)]
    {
        let root = vault(&db)?;
        if method == "cleaner_history" {
            return history(&root, args);
        }
        if !matches!(
            method,
            "cleaner_apply" | "cleaner_exclude" | "cleaner_restore" | "cleaner_purge"
        ) {
            return Err("Неизвестная команда Cleaner".into());
        }
        let _lock = if args["dry_run"] == false {
            let pin = Directory::open(&root, true)?;
            Some((pin, storage::Lease::writer(&root.join("cleaner"))?))
        } else {
            None
        };
        let mut folders = HashSet::new();
        let response = match method {
            "cleaner_apply" => apply(&db, &root, args, &c, ctl, &mut folders),
            "cleaner_exclude" => exclude(&db, &root, args, &c),
            "cleaner_restore" | "cleaner_purge" => {
                from_vault(&root, args, method == "cleaner_purge", ctl, &mut folders)
            }
            _ => unreachable!(),
        };
        // Drop the read transaction before switching to the SQLite writer.
        // Reconcile even a partially completed, cancelled batch.
        drop(c);
        let mut update = json!({});
        crate::sync::after_files(&db, folders, &mut update);
        let mut result = response?;
        if let Some(obj) = result.as_object_mut() {
            obj.extend(update.as_object().unwrap().clone());
        }
        Ok(result)
    }
    #[cfg(not(windows))]
    Err("Карантин доступен в Windows".into())
}
