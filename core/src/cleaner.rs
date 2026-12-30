//! Metadata-only analysis, shared by the GUI and MCP. A match is a reason to
//! review a file, never permission to move it. Mutations live in a separate module.
use crate::{
    monitor, paths,
    scan::{Control, Stats},
    search, R,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap, HashSet},
    path::{Path, PathBuf},
    time::Instant,
};

mod actions;
#[cfg(windows)]
mod windows;
pub(crate) use actions::rules_revision;
pub use actions::{dispatch, vault_root};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
enum Rule {
    Temp,
    Browser,
    Dumps,
    Logs,
    Build,
    Downloads,
    Large,
    Installers,
    Bin,
    Empty,
    Duplicate,
}
use Rule::*;
const RULES: &[(Rule, &str, &str, &str)] = &[
    (Temp, "temp", "Временные файлы", "Файлы в папках Temp и tmp"),
    (
        Browser,
        "browser_cache",
        "Кэши приложений",
        "Кэши браузеров и графических приложений",
    ),
    (
        Dumps,
        "crash_dumps",
        "Отчёты о сбоях",
        "Дампы и данные аварийного завершения",
    ),
    (Logs, "logs", "Журналы", "Файлы журналов и каталоги Logs"),
    (
        Build,
        "build_cache",
        "Сборки и зависимости",
        "Артефакты сборки, target, .gradle и node_modules/.cache",
    ),
    (
        Downloads,
        "downloads_old",
        "Загрузки",
        "Файлы из папки загрузок. Проверьте, есть ли другая копия",
    ),
    (
        Large,
        "large_old",
        "Крупные файлы",
        "Размер превышает порог крупных файлов. Проверьте назначение",
    ),
    (
        Installers,
        "installers",
        "Установщики",
        "Пакеты установки в каталоге загрузок",
    ),
    (
        Bin,
        "recycle_bin",
        "Корзина Windows",
        "Файлы в корзине. Управляйте ими через проводник Windows",
    ),
    (
        Empty,
        "empty_dirs",
        "Пустые папки",
        "В индексе нет дочерних объектов. Возможны исключения и ограничения доступа",
    ),
    (
        Duplicate,
        "duplicates",
        "Возможные дубликаты",
        "Размер совпадает. Сравните содержимое в разделе «Дубликаты»",
    ),
];
impl Rule {
    fn id(self) -> &'static str {
        RULES[self as usize].1
    }
    fn label(self) -> &'static str {
        RULES[self as usize].2
    }
    fn reason(self) -> &'static str {
        RULES[self as usize].3
    }
    fn parse(s: &str) -> R<Self> {
        RULES
            .iter()
            .find(|r| r.1 == s)
            .map(|r| r.0)
            .ok_or_else(|| "Неизвестная категория Cleaner".into())
    }
}
pub fn rules() -> Value {
    json!({"rules":RULES.iter().map(|(r,id,label,description)|json!({
        "id":id,"label":label,"description":description,"risk":"review",
        "default_action":"preview","supports_quarantine":matches!(r,Temp|Browser|Dumps)
    })).collect::<Vec<_>>(),"deletion_enabled":false,"actions":["analyze","preview","quarantine","restore","exclude","purge_quarantine"],
    "note":"Анализ читает метаданные. Карантин доступен только для проверенных файлов в профиле пользователя, он не освобождает место. Очистка карантина требует отдельного подтверждения."})
}
pub(crate) fn categories() -> Value {
    json!(RULES.iter().map(|x| x.1).collect::<Vec<_>>())
}

fn component(dir: &str, name: &str) -> bool {
    dir.split(['\\', '/']).any(|s| s == name)
}
fn context(p: &str) -> Option<Rule> {
    if component(p, "$recycle.bin") {
        return Some(Bin);
    }
    if component(p, "crashdumps") || component(p, "crashpad") || component(p, "crash reports") {
        return Some(Dumps);
    }
    if p.split(['\\', '/']).any(|s| {
        matches!(
            s,
            "cache"
                | "cache_data"
                | "code cache"
                | "gpucache"
                | "dawncache"
                | "grshadercache"
                | "cache2"
                | "component_crx_cache"
                | "extensions_crx_cache"
        )
    }) {
        return Some(Browser);
    }
    if component(p, "target")
        || component(p, "build")
        || p.contains(r"\node_modules\.cache")
        || p.contains(r"\.gradle\caches")
    {
        return Some(Build);
    }
    if component(p, "logs") {
        return Some(Logs);
    }
    if component(p, "downloads") || component(p, "загрузки") {
        return Some(Downloads);
    }
    if component(p, "temp") || component(p, "tmp") {
        return Some(Temp);
    }
    None
}
fn classify(parent: Option<Rule>, name: &str, bytes: i64, threshold: i64) -> Option<Rule> {
    if parent == Some(Bin) {
        return parent;
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    if ext.eq_ignore_ascii_case("dmp") || ext.eq_ignore_ascii_case("mdmp") {
        return Some(Dumps);
    }
    if ext.eq_ignore_ascii_case("log") {
        return Some(Logs);
    }
    if parent == Some(Downloads)
        && ["msi", "msix", "msu", "appx", "exe", "cab"]
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
    {
        return Some(Installers);
    }
    parent.or_else(|| (bytes >= threshold).then_some(Large))
}

#[derive(Default, Clone, Copy)]
struct Folder {
    rule: Option<Rule>,
    allowed: bool,
    contains_exclusions: bool,
    nonempty: bool,
}
/// Resolve from the directory graph in memory. Per-file work never needs to
/// issue queries for parents, even when the index has millions of rows.
fn folders(
    c: &Connection,
    scope: Option<&str>,
    excluded: &[String],
    ctl: &Control,
) -> R<HashMap<i64, Folder>> {
    let mut tree = HashMap::<i64, (Option<i64>, String)>::new();
    let mut stmt = c.prepare("SELECT id,parent,name FROM entries NOT INDEXED WHERE kind=1")?;
    let mut rs = stmt.query([])?;
    while let Some(r) = rs.next()? {
        tree.insert(r.get(0)?, (r.get(1)?, r.get(2)?));
    }
    let mut folders = HashMap::with_capacity(tree.len());
    let mut components = Vec::with_capacity(16);
    let mut key = String::new();
    for &id in tree.keys() {
        if folders.len() % 2048 == 0 {
            ctl.checkpoint()?
        }
        let mut next = Some(id);
        components.clear();
        while let Some(i) = next {
            let (parent, part) = tree.get(&i).ok_or("Неполное дерево каталогов")?;
            if components.len() > 4096 {
                return Err("Цикл в пути Cleaner".into());
            }
            components.push(part.as_str());
            next = *parent;
        }
        key.clear();
        for s in components.iter().rev() {
            if !key.is_empty() && !key.ends_with(['\\', '/']) {
                key.push(std::path::MAIN_SEPARATOR)
            }
            key.push_str(s);
        }
        let key = paths::key(&key);
        let allowed = scope.is_none_or(|s| paths::inside(&key, s))
            && !excluded.iter().any(|s| paths::inside(&key, s));
        let contains_exclusions = allowed
            && excluded
                .iter()
                .any(|s| paths::inside(s, &key) && Path::new(s).parent() == Some(Path::new(&key)));
        folders.insert(
            id,
            Folder {
                rule: allowed.then(|| context(&key)).flatten(),
                allowed,
                contains_exclusions,
                nonempty: false,
            },
        );
    }
    Ok(folders)
}

type SortKey = (i64, Reverse<i64>, usize);
struct Output {
    page: BinaryHeap<Reverse<SortKey>>,
    keep: usize,
    groups: [(u64, i64); RULES.len()],
    total: u64,
    bytes: i64,
}
impl Output {
    fn add(&mut self, rule: Rule, id: i64, bytes: i64) {
        let g = &mut self.groups[rule as usize];
        g.0 += 1;
        g.1 = g.1.saturating_add(bytes);
        self.total += 1;
        self.bytes = self.bytes.saturating_add(bytes);
        let k = (bytes, Reverse(id), rule as usize);
        if self.page.len() < self.keep {
            self.page.push(Reverse(k))
        } else if self.page.peek().is_some_and(|x| x.0 < k) {
            *self.page.peek_mut().unwrap() = Reverse(k);
        }
    }
}

pub fn scan(c: &Connection, args: &Value) -> R<Value> {
    scan_with(c, args, &Control::default())
}

pub(crate) fn scan_with(c: &Connection, args: &Value, ctl: &Control) -> R<Value> {
    let start = Instant::now();
    let db = c.path().filter(|s| !s.is_empty()).map(PathBuf::from);
    let mut excluded = actions::excluded(db.as_deref())?;
    if let Some(v) = vault_root() {
        excluded.push(paths::key(&v.to_string_lossy()))
    }
    let mut stats = Stats {
        phase: "cleaner_folders".into(),
        ..Stats::default()
    };
    ctl.report(&mut stats, start);
    let rule = args["category"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(Rule::parse)
        .transpose()?;
    let mut categories = Vec::new();
    if let Some(group) = args["categories"].as_array() {
        if rule.is_some() || group.is_empty() {
            return Err("Выберите category или непустой список categories".into());
        }
        for value in group {
            let selected = Rule::parse(value.as_str().ok_or("Неизвестная категория")?)?;
            if selected == Duplicate {
                return Err("Дубликаты проверяются отдельно".into());
            }
            if !categories.contains(&selected) {
                categories.push(selected)
            }
        }
    }
    let included = |r| categories.is_empty() || categories.contains(&r);
    let days = args["older_than_days"]
        .as_i64()
        .unwrap_or(30)
        .clamp(0, 3650);
    let before = monitor::now() as i64 - days * 86400;
    let min = args["min_bytes"]
        .as_i64()
        .unwrap_or(if rule == Some(Duplicate) { 1048576 } else { 0 })
        .max(0);
    let large = args["large_bytes"]
        .as_i64()
        .unwrap_or(100 * 1024 * 1024)
        .max(1);
    let offset = args["offset"].as_u64().unwrap_or_default().min(5_000_000) as usize;
    let limit = args["limit"].as_u64().unwrap_or(30).clamp(1, 1000) as usize;
    let under = args["under"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| {
            let row = search::entry(c, search::resolve(c, s)?)?;
            if row["kind"] != 1 {
                return Err("Укажите корневую папку".into());
            }
            Ok::<_, Box<dyn std::error::Error>>(paths::key(
                row["path"].as_str().unwrap_or_default(),
            ))
        })
        .transpose()?;
    let mut folders = folders(c, under.as_deref(), &excluded, ctl)?;
    stats.phase = "cleaner_entries".into();
    stats.dirs = folders.len() as u64;
    ctl.report(&mut stats, start);
    let mut result = Output {
        keep: offset + limit,
        page: BinaryHeap::new(),
        groups: [(0, 0); RULES.len()],
        total: 0,
        bytes: 0,
    };
    let mut same_size = HashMap::<i64, i64>::new();
    let profile = actions::Profile::new();
    let candidates_only = args["quarantine_only"] == true;
    if candidates_only && matches!(rule, Some(Empty | Duplicate)) {
        return Err("Для этой категории доступен только анализ".into());
    }
    let mut empty = Vec::new();
    let mut stmt=c.prepare("SELECT id,parent,name,kind,bytes,mtime,file_id FROM entries NOT INDEXED WHERE parent IS NOT NULL")?;
    let mut rs = stmt.query([])?;
    let mut paths = search::Paths::default();
    // Ordinary files never enter this set. On large drives a set of every
    // file identity would cost hundreds of MiB even for a one-row page.
    let mut aliases = HashSet::<String>::new();
    if rule == Some(Duplicate) {
        let mut query=c.prepare("SELECT file_id FROM entries WHERE file_id IS NOT NULL AND file_id<>'' AND kind=0 GROUP BY volume,file_id HAVING count(*)>1")?;
        for alias in query.query_map([], |r| r.get(0))? {
            aliases.insert(alias?);
        }
    }
    let mut alias_ids = HashSet::<String>::new();
    while let Some(row) = rs.next()? {
        stats.visited += 1;
        if stats.visited.is_multiple_of(16384) {
            ctl.checkpoint()?;
            stats.bytes = result.bytes as u64;
            ctl.report(&mut stats, start)
        }
        let id: i64 = row.get(0)?;
        let parent: i64 = row.get(1)?;
        let dir = folders
            .get_mut(&parent)
            .ok_or("Неверная родительская папка")?;
        dir.nonempty = true;
        let kind: i64 = row.get(3)?;
        let size = row.get::<_, i64>(4)?.max(0);
        if kind == 0 {
            stats.files += 1
        }
        if kind == 2
            || size < min
            || (days > 0 && row.get::<_, Option<i64>>(5)?.is_none_or(|t| t > before))
        {
            continue;
        }
        if kind == 1 {
            if !candidates_only
                && included(Empty)
                && matches!(rule, None | Some(Empty))
                && folders.get(&id).is_some_and(|d| d.allowed)
            {
                empty.push(id)
            }
            continue;
        }
        if !dir.allowed || kind != 0 || rule == Some(Empty) {
            continue;
        }
        if dir.contains_exclusions {
            let key = paths::key(&paths.path(c, id)?);
            if excluded.iter().any(|s| paths::inside(&key, s)) {
                continue;
            }
        }
        if rule == Some(Duplicate) {
            if size == 0 {
                continue;
            }
            let fid = row.get::<_, Option<String>>(6)?.filter(|s| !s.is_empty());
            // Collapse hard links. Only count distinct indexed file identities.
            if let Some(ref f) = fid {
                if aliases.contains(f) && !alias_ids.insert(f.clone()) {
                    continue;
                }
            }
            match same_size.entry(size) {
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert(id);
                }
                std::collections::hash_map::Entry::Occupied(mut o) => {
                    let first = o.get_mut();
                    if *first != 0 {
                        result.add(Duplicate, *first, size);
                        *first = 0;
                    }
                    result.add(Duplicate, id, size);
                }
            }
            continue;
        }
        let matched = if rule == Some(Large) {
            (size >= large).then_some(Large)
        } else {
            classify(dir.rule, row.get_ref(2)?.as_str()?, size, large)
        };
        if let Some(r) = matched.filter(|r| included(*r) && rule.is_none_or(|want| want == *r)) {
            if candidates_only {
                if !matches!(r, Temp | Dumps | Browser) {
                    continue;
                }
                let Some(profile) = &profile else { continue };
                if !profile.matches_path(&paths.path(c, id)?, row.get_ref(2)?.as_str()?, r) {
                    continue;
                }
                let item = search::entry(c, id)?;
                if profile.scope(&item).ok() != Some(r) {
                    continue;
                }
            }
            result.add(r, id, size)
        }
    }
    for id in empty {
        if !folders[&id].nonempty {
            result.add(Empty, id, 0)
        }
    }
    drop(folders);
    let mut out = Vec::new();
    for Reverse((_, Reverse(id), n)) in result.page.into_sorted_vec().into_iter().skip(offset) {
        let mut row = search::entry(c, id)?;
        let r = RULES[n].0;
        if r == Empty {
            row["bytes"] = json!(0);
        }
        describe(&mut row, Some(r), profile.as_ref());
        out.push(row)
    }
    let groups=RULES.iter().zip(result.groups).map(|((_,id,label,_),(count,bytes))|json!({"category":id,"label":label,"count":count,"bytes":bytes})).collect::<Vec<_>>();
    let more = result.total > offset as u64 + out.len() as u64;
    stats.bytes = result.bytes as u64;
    ctl.report(&mut stats, start);
    Ok(
        json!({"rows":out,"count":out.len(),"total_count":result.total,"bytes":result.bytes,"total_bytes":result.bytes,"offset":offset,"older_than_days":days,
        "min_bytes":min,"large_bytes":large,"has_more":more,"groups":groups,"generation":search::generation(c)?,"visited":stats.visited,
        "deletion_enabled":false,"quarantine_only":candidates_only,"duplicates_on_demand":true,"summary":format!("Для проверки · {} объектов, {} байт",result.total,result.bytes)}),
    )
}

fn describe(row: &mut Value, rule: Option<Rule>, profile: Option<&actions::Profile>) {
    let eligible = profile
        .and_then(|p| p.scope(row).ok())
        .is_some_and(|r| Some(r) == rule);
    let risk = if eligible {
        "low"
    } else if matches!(
        rule,
        Some(Logs | Build | Installers | Browser | Temp | Dumps)
    ) {
        "medium"
    } else {
        "high"
    };
    row["category"] = json!(rule.map(Rule::id).unwrap_or("other"));
    row["label"] = json!(rule.map(Rule::label).unwrap_or("Другие файлы"));
    row["reason"] = json!(rule.map(Rule::reason).unwrap_or("Нет подходящего правила"));
    row["risk"] = json!(risk);
    row["action"] = json!(if eligible { "check" } else { "review" });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn categories_and_priority() {
        assert_eq!(
            classify(context(r"c:\temp\build\logs"), "x.log", 10, 1),
            Some(Logs)
        );
        assert_eq!(
            classify(context(r"c:\downloads"), "setup.MSI", 100, 1),
            Some(Installers)
        );
        assert_eq!(context(r"c:\not-temp\template"), None);
        assert_eq!(classify(context(r"c:\work"), "x", 11, 10), Some(Large));
        assert_eq!(classify(context(r"c:\work"), "x", 9, 10), None);
        for (i, (r, ..)) in RULES.iter().enumerate() {
            assert_eq!(*r as usize, i)
        }
    }
}
