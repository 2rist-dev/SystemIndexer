//! One name and path implementation for CLI, MCP, explorer and global search.
use crate::{storage, R};
use rusqlite::{params_from_iter, types::Value as Sql, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
mod batch;
mod path_order;
pub use batch::get_entries;

pub fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        return name.to_owned();
    }
    let sep = if parent.ends_with(['\\', '/']) {
        ""
    } else if parent.starts_with('/') {
        "/"
    } else {
        "\\"
    };
    format!("{parent}{sep}{name}")
}

#[derive(Default)]
pub struct Paths {
    cache: HashMap<i64, String>,
}
impl Paths {
    pub fn path(&mut self, c: &Connection, id: i64) -> R<String> {
        if let Some(cached) = self.cache.get(&id) {
            return Ok(cached.clone());
        }
        let mut base = String::new();
        let mut next = Some(id);
        let mut seen = HashSet::new();
        let mut parts = vec![];
        let mut stmt = c.prepare_cached("SELECT name,parent FROM entries WHERE id=?")?;
        while let Some(i) = next {
            if let Some(path) = self.cache.get(&i) {
                base = path.clone();
                break;
            }
            if !seen.insert(i) || seen.len() > 4096 {
                return Err("Цикл в пути".into());
            }
            let (name, parent): (String, Option<i64>) =
                stmt.query_row([i], |r| Ok((r.get(0)?, r.get(1)?)))?;
            parts.push((i, name));
            next = parent;
        }
        for (i, part) in parts.into_iter().rev() {
            base = join(&base, &part);
            if self.cache.len() >= 16384 {
                self.cache.clear();
            }
            self.cache.insert(i, base.clone());
        }
        Ok(base)
    }
}

fn normalized(s: &str) -> String {
    s.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}
pub fn resolve(c: &Connection, address: &str) -> R<i64> {
    let target = normalized(address.trim());
    let mut current = None;
    let mut best = 0;
    let mut q = c.prepare("SELECT id,name FROM entries WHERE parent IS NULL")?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let root = normalized(&r.get::<_, String>(1)?);
        if root.len() >= best
            && (target == root
                || target
                    .strip_prefix(&root)
                    .is_some_and(|s| s.starts_with('\\')))
        {
            current = Some(r.get::<_, i64>(0)?);
            best = root.len();
        }
    }
    let mut id = current.ok_or("Путь вне индекса")?;
    let mut child = c.prepare_cached("SELECT id,name FROM entries WHERE parent=?")?;
    for name in target[best..].split('\\').filter(|s| !s.is_empty()) {
        let mut rows = child.query([id])?;
        let mut found = None;
        while let Some(r) = rows.next()? {
            if r.get::<_, String>(1)?.to_lowercase() == name {
                if found.is_some() {
                    return Err("Неоднозначный путь. Используйте ID записи.".into());
                }
                found = Some(r.get::<_, i64>(0)?);
            }
        }
        id = found.ok_or("Путь не найден в индексе")?;
    }
    Ok(id)
}

pub fn entry(c: &Connection, id: i64) -> R<Value> {
    let size = if storage::exists(c, "directory_totals")? {
        "coalesce((SELECT total FROM directory_totals WHERE id=e.id),e.bytes)"
    } else {
        "e.bytes"
    };
    let sql=format!("SELECT id,parent,volume,name,kind,{size},mtime,attrs,file_id,allocated FROM entries e WHERE id=?");
    let mut row=c.query_row(&sql,[id],|r|Ok(json!({"id":r.get::<_,i64>(0)?,"parent":r.get::<_,Option<i64>>(1)?,
        "volume":r.get::<_,i64>(2)?,"name":r.get::<_,String>(3)?,"kind":r.get::<_,i64>(4)?,
        "bytes":r.get::<_,i64>(5)?,"mtime":r.get::<_,Option<i64>>(6)?,"attrs":r.get::<_,Option<i64>>(7)?,
        "file_id":r.get::<_,Option<String>>(8)?,"allocated":r.get::<_,Option<i64>>(9)?})))?;
    row["path"] = json!(Paths::default().path(c, id)?);
    Ok(row)
}
pub fn directory(c: &Connection, parent: Option<i64>, offset: usize, limit: usize) -> R<Value> {
    let base = if let Some(id) = parent {
        let row = entry(c, id)?;
        if row["kind"] != 1 {
            return Err("Указанный объект не является папкой".into());
        }
        row["path"].as_str().unwrap_or_default().to_owned()
    } else {
        String::new()
    };
    let size = if storage::exists(c, "directory_totals")? {
        "coalesce((SELECT total FROM directory_totals WHERE id=e.id),e.bytes)"
    } else {
        "e.bytes"
    };
    let mut q=c.prepare(&format!("SELECT id,name,kind,{size},mtime FROM entries e WHERE parent IS ? ORDER BY (kind=1) DESC,name COLLATE NOCASE,id LIMIT ? OFFSET ?"))?;
    let mut rows=q.query_map(rusqlite::params![parent,limit+1,offset],|r|{
        let name:String=r.get(1)?;
        Ok(json!({"id":r.get::<_,i64>(0)?,"name":name,"kind":r.get::<_,i64>(2)?,"bytes":r.get::<_,i64>(3)?,
           "mtime":r.get::<_,Option<i64>>(4)?,"path":join(&base,&name)}))
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    Ok(json!({"directory":base,"rows":rows,"offset":offset,"has_more":more}))
}

/// Wildcards apply to Unicode scalar values. No SQL wildcard or regular
/// expression syntax is injected from a file name.
fn wildcard(pattern: &[char], s: &str) -> bool {
    let text: Vec<_> = s.chars().collect();
    let (mut i, mut j) = (0, 0);
    let mut retry = None;
    while i < text.len() {
        if j < pattern.len() && pattern[j] == '*' {
            j += 1;
            retry = Some((i, j));
        } else if j < pattern.len() && (pattern[j] == '?' || pattern[j] == text[i]) {
            i += 1;
            j += 1;
        } else if let Some((x, y)) = retry {
            i = x + 1;
            j = y;
            retry = Some((i, j));
        } else {
            return false;
        }
    }
    pattern[j..].iter().all(|s| *s == '*')
}

#[derive(Default, Debug, Hash)]
pub struct Filter {
    pub name: String,
    pub mode: String,
    pub extension: String,
    pub kind: Option<i64>,
    pub min: i64,
    pub max: Option<i64>,
    pub path: String,
    pub scope: Option<i64>,
    pub modified_after: Option<i64>,
    pub volume: Option<i64>,
    pub volumes: Vec<i64>,
    pub roots: Vec<String>,
    pub sort: String,
    pub descending: bool,
}
impl Filter {
    pub fn parse(c: &Connection, v: &Value) -> R<Self> {
        let text = |k: &str| v[k].as_str().unwrap_or_default().trim().to_lowercase();
        let name = text("name");
        let mut mode = text("mode");
        if mode.is_empty() {
            mode = if name.contains(['*', '?']) {
                "glob"
            } else {
                "contains"
            }
            .to_owned();
        }
        if !matches!(mode.as_str(), "contains" | "exact" | "prefix" | "glob") {
            return Err("Неизвестный режим поиска".into());
        }
        let mut extension = text("ext");
        if !extension.is_empty() && !extension.starts_with('.') {
            extension.insert(0, '.')
        }
        let mut path = normalized(&text("path"));
        let scope = if let Some(dir) = v["under"].as_str().filter(|s| !s.is_empty()) {
            Some(resolve(c, dir)?)
        } else if let Some(id) = v["scope"].as_i64() {
            Some(id)
        } else if path.contains('\\') {
            if let Ok(id) = resolve(c, &path) {
                path.clear();
                Some(id)
            } else {
                None
            }
        } else {
            None
        };
        let mut volumes = Vec::new();
        if let Some(ids) = v["volumes"].as_array() {
            if v.get("volume").is_some() {
                return Err("Выберите volume либо volumes".into());
            }
            for id in ids {
                volumes.push(id.as_i64().filter(|n| *n > 0).ok_or("Неверный ID тома")?);
            }
            volumes.sort_unstable();
            volumes.dedup();
        }
        let mut roots = Vec::new();
        if let Some(items) = v["roots"].as_array() {
            if scope.is_some() {
                return Err("Не объединяйте roots с under или scope".into());
            }
            for root in items {
                let id = resolve(c, root.as_str().ok_or("Укажите строки путей")?)?;
                let row = entry(c, id)?;
                if row["kind"] != 1 {
                    return Err("В roots допустимы только папки".into());
                }
                roots.push(format!(
                    "{}\\",
                    normalized(row["path"].as_str().unwrap_or_default())
                ));
            }
            roots.sort();
            roots.dedup();
        }
        let mut sort = text("sort");
        if sort.is_empty() {
            sort = if mode == "prefix" && name.is_ascii() && !name.is_empty() {
                "name"
            } else {
                "id"
            }
            .into();
        }
        if !matches!(
            sort.as_str(),
            "id" | "name" | "size" | "mtime" | "path" | "relevance"
        ) {
            return Err("Неверная сортировка".into());
        }
        let descending = v["order"]
            .as_str()
            .map(|s| s == "desc")
            .or_else(|| v["ascending"].as_bool().map(|x| !x))
            .unwrap_or(matches!(sort.as_str(), "size" | "mtime" | "relevance"));
        let min = v["min"].as_i64().unwrap_or(0).max(0);
        let max = v["max"].as_i64();
        if max.is_some_and(|m| m < min) {
            return Err("Максимум меньше минимума".into());
        }
        let kind = v["kind"].as_i64().filter(|k| (0..=2).contains(k));
        if name.len() > 1024 || extension.len() > 255 || name.contains('\0') {
            return Err("Слишком длинный или недопустимый запрос".into());
        }
        Ok(Self {
            name,
            mode,
            extension,
            kind,
            min,
            max,
            path,
            scope,
            modified_after: v["modified_after"].as_i64(),
            volume: v["volume"].as_i64(),
            volumes,
            roots,
            sort,
            descending,
        })
    }
}

pub fn find(c: &Connection, filter: &Filter, offset: usize, limit: usize) -> R<Value> {
    find_page(c, filter, offset, limit, None, false)
}

// SQLite NOCASE covers ASCII only, while FTS trigrams need three letters.
// Enumerate at most four short Russian case variants. All candidates still
// go through the same Unicode and wildcard checks as a full scan.
fn index_spellings(name: &str) -> Vec<String> {
    if name.is_empty() {
        return vec![];
    }
    if name.is_ascii() {
        return vec![name.to_owned()];
    }
    if name.chars().count() > 2 {
        return vec![];
    }
    let mut variants = vec![String::new()];
    for ch in name.chars() {
        if ch.is_ascii() {
            for s in &mut variants {
                s.push(ch);
            }
        } else if matches!(ch, 'а'..='я' | 'ё') {
            for i in 0..variants.len() {
                let mut alt = variants[i].clone();
                alt.extend(ch.to_uppercase());
                variants[i].push(ch);
                variants.push(alt);
            }
        } else {
            return vec![];
        }
    }
    variants
}

pub fn find_page(
    c: &Connection,
    filter: &Filter,
    offset: usize,
    limit: usize,
    cursor: Option<&str>,
    explain: bool,
) -> R<Value> {
    if cursor.is_some() && offset != 0 {
        return Err("Нельзя одновременно использовать cursor и offset".into());
    }
    let f = filter;
    if f.sort == "path" && offset > 10_000 {
        return Err("Для глубокой сортировки по пути используйте cursor".into());
    }
    let generation = generation(c)?;
    let sig = signature(&generation, f);
    let last = cursor
        .map(|s| decode_cursor(s, sig))
        .transpose()?
        .map(|id| entry(c, id))
        .transpose()?;
    let mut ordered = std::collections::BTreeMap::<(String, i64), Value>::new();
    let path_key = last.as_ref().map(|v| {
        (
            normalized(v["path"].as_str().unwrap_or_default()),
            v["id"].as_i64().unwrap_or_default(),
        )
    });
    let pattern: Vec<char> = f.name.chars().collect();
    let literal = if f.mode == "glob" {
        f.name
            .split(['*', '?'])
            .max_by_key(|s| s.chars().count())
            .unwrap_or_default()
    } else {
        &f.name
    };
    let needle = if literal.chars().count() >= f.extension.chars().count() {
        literal
    } else {
        &f.extension
    };
    let variants = index_spellings(&f.name);
    let exact = f.mode == "exact" && !variants.is_empty();
    let prefix = f.mode == "prefix" && !variants.is_empty();
    let indexed =
        !exact && !prefix && needle.chars().count() >= 3 && storage::exists(c, "name_search")?;
    let totals =
        f.kind != Some(0) && f.extension.is_empty() && storage::exists(c, "directory_totals")?;
    let size = if totals {
        "coalesce(t.total,e.bytes)"
    } else {
        "e.bytes"
    };
    let mut sql = format!("SELECT e.id,e.parent,e.name,e.kind,{size},e.mtime,e.volume FROM ");
    if indexed {
        sql.push_str("name_search CROSS JOIN entries e ON e.id=name_search.rowid ")
    } else {
        sql.push_str("entries e ")
    }
    if totals {
        sql.push_str("LEFT JOIN directory_totals t ON t.id=e.id ")
    }
    sql.push_str("WHERE 1 ");
    let mut values = Vec::<Sql>::new();
    if indexed {
        sql.push_str("AND name_search MATCH ? ");
        values.push(format!("\"{}\"", needle.replace('"', "\"\"")).into());
    } else if exact {
        sql.push_str("AND e.name COLLATE NOCASE IN (");
        sql.push_str(&vec!["?"; variants.len()].join(","));
        sql.push_str(") ");
        values.extend(variants.into_iter().map(Sql::Text));
    } else if prefix {
        sql.push_str("AND (");
        sql.push_str(&vec!["e.name LIKE ? ESCAPE '!'"; variants.len()].join(" OR "));
        sql.push_str(") ");
        for v in variants {
            values.push(
                format!(
                    "{}%",
                    v.replace('!', "!!").replace('%', "!%").replace('_', "!_")
                )
                .into(),
            );
        }
    }
    if let Some(v) = f.volume {
        sql.push_str("AND e.volume=? ");
        values.push(v.into())
    }
    if !f.volumes.is_empty() {
        sql.push_str("AND e.volume IN (");
        sql.push_str(&vec!["?"; f.volumes.len()].join(","));
        sql.push_str(") ");
        values.extend(f.volumes.iter().copied().map(Sql::Integer));
    }
    if let Some(k) = f.kind {
        sql.push_str("AND e.kind=? ");
        values.push(k.into())
    }
    if !f.extension.is_empty() {
        sql.push_str("AND e.kind=0 ")
    }
    if f.min > 0 {
        sql.push_str(&format!("AND {size}>=? "));
        values.push(f.min.into())
    }
    if let Some(max) = f.max {
        sql.push_str(&format!("AND {size}<=? "));
        values.push(max.into())
    }
    if let Some(m) = f.modified_after {
        sql.push_str("AND e.mtime>=? ");
        values.push(m.into())
    }
    let scope_path = if let Some(scope) = f.scope {
        let path = normalized(&Paths::default().path(c, scope)?);
        if !indexed && !prefix && !exact {
            sql.push_str("AND e.id IN (WITH RECURSIVE scope(id) AS (SELECT id FROM entries WHERE parent=? UNION ALL SELECT x.id FROM entries x JOIN scope ON x.parent=scope.id) SELECT id FROM scope) ");
            values.push(scope.into());
        }
        Some(format!("{path}\\"))
    } else {
        None
    };
    let key = match f.sort.as_str() {
        "name" => "e.name COLLATE NOCASE",
        "size" => size,
        "mtime" => "coalesce(e.mtime,-1)",
        "relevance" => {
            let query = f.name.clone();
            c.create_scalar_function(
                "si_rank",
                1,
                rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC
                    | rusqlite::functions::FunctionFlags::SQLITE_UTF8,
                move |ctx| {
                    let name: String = ctx.get(0)?;
                    Ok(relevance(&name.to_lowercase(), &query))
                },
            )?;
            "si_rank(e.name)"
        }
        _ => {
            if indexed {
                "name_search.rowid"
            } else {
                "e.id"
            }
        }
    };
    let dir = if f.descending { "DESC" } else { "ASC" };
    if let Some(rows) = path_order::page(
        c,
        f,
        path_key.as_ref(),
        offset,
        limit,
        scope_path.as_deref(),
        explain,
        indexed,
    )? {
        return Ok(finish_page(
            rows,
            f,
            offset,
            limit,
            sig,
            generation,
            "path_tree",
            explain,
            needle,
            scope_path,
        ));
    }
    let cmp = if f.descending { "<" } else { ">" };
    if f.sort != "path" {
        let plain = f.sort == "id" || f.sort.is_empty();
        if let Some(row) = &last {
            if plain {
                sql.push_str(&format!("AND {key} {cmp} ? "));
            } else {
                sql.push_str(&format!("AND ({key},e.id) {cmp} (?,?) "));
                let name = row["name"].as_str().unwrap_or_default();
                values.push(match f.sort.as_str() {
                    "name" => name.to_owned().into(),
                    "size" => row["bytes"].as_i64().unwrap_or_default().into(),
                    "mtime" => row["mtime"].as_i64().unwrap_or(-1).into(),
                    _ => relevance(&name.to_lowercase(), &f.name).into(),
                });
            }
            values.push(row["id"].as_i64().ok_or("Курсор повреждён")?.into());
        }
        sql.push_str(&format!("ORDER BY {key} {dir}"));
        if !plain {
            sql.push_str(&format!(",e.id {dir}"));
        }
    }
    let mut q = c.prepare_cached(&sql)?;
    let mut rs = q.query(params_from_iter(values))?;
    let mut paths = Paths::default();
    let mut skipped = 0;
    let mut results = vec![];
    while let Some(r) = rs.next()? {
        let name = r.get_ref(2)?.as_str()?;
        let lower = name.to_lowercase();
        let matched = match f.mode.as_str() {
            "exact" => lower == f.name,
            "prefix" => lower.starts_with(&f.name),
            "glob" => wildcard(&pattern, &lower),
            _ => lower.contains(&f.name),
        };
        if !matched || !lower.ends_with(&f.extension) {
            continue;
        }
        if scope_path.is_none()
            && f.roots.is_empty()
            && f.path.is_empty()
            && f.sort != "path"
            && skipped < offset
        {
            skipped += 1;
            continue;
        }
        let parent = r.get::<_, Option<i64>>(1)?;
        let path = if let Some(p) = parent {
            join(&paths.path(c, p)?, name)
        } else {
            name.to_owned()
        };
        if scope_path.is_some() || !f.roots.is_empty() || !f.path.is_empty() {
            let n = normalized(&path);
            if !n.contains(&f.path)
                || scope_path.as_ref().is_some_and(|s| !n.starts_with(s))
                || (!f.roots.is_empty() && !f.roots.iter().any(|s| n.starts_with(s)))
            {
                continue;
            }
        }
        if f.sort != "path" && skipped < offset {
            skipped += 1;
            continue;
        }
        let id: i64 = r.get(0)?;
        let k = if f.sort == "path" {
            let k = (normalized(&path), id);
            if path_key
                .as_ref()
                .is_some_and(|v| if f.descending { k >= *v } else { k <= *v })
            {
                continue;
            }
            if ordered.len() > offset + limit {
                let boundary = if f.descending {
                    ordered.first_key_value()
                } else {
                    ordered.last_key_value()
                };
                if boundary.is_some_and(|(b, _)| if f.descending { k <= *b } else { k >= *b }) {
                    continue;
                }
            }
            Some(k)
        } else {
            None
        };
        let mut row = json!({"id":id,"parent":parent,"name":name,"kind":r.get::<_,i64>(3)?,
            "bytes":r.get::<_,i64>(4)?,"mtime":r.get::<_,Option<i64>>(5)?,"volume":r.get::<_,i64>(6)?,"path":path});
        if explain || f.sort == "relevance" {
            row["score"] = json!(relevance(&lower, &f.name));
        }
        if let Some(k) = k {
            ordered.insert(k, row);
            if ordered.len() > offset + limit + 1 {
                if f.descending {
                    ordered.pop_first();
                } else {
                    ordered.pop_last();
                }
            }
        } else {
            results.push(row);
            if results.len() > limit {
                break;
            }
        }
    }
    if f.sort == "path" {
        results = if f.descending {
            ordered.into_values().rev().skip(offset).collect()
        } else {
            ordered.into_values().skip(offset).collect()
        };
    }
    let method = if indexed {
        "fts5"
    } else if exact || prefix {
        "name_idx"
    } else if f.scope.is_some() {
        "subtree"
    } else {
        "scan"
    };
    Ok(finish_page(
        results, f, offset, limit, sig, generation, method, explain, needle, scope_path,
    ))
}

fn finish_page(
    mut results: Vec<Value>,
    f: &Filter,
    offset: usize,
    limit: usize,
    sig: u64,
    generation: String,
    method: &str,
    explain: bool,
    needle: &str,
    scope_path: Option<String>,
) -> Value {
    let more = results.len() > limit;
    results.truncate(limit);
    let dir = if f.descending { "desc" } else { "asc" };
    let next = results
        .last()
        .filter(|_| more)
        .map(|v| format!("s1-{sig:016x}-{}", v["id"]));
    let mut response = json!({"rows":results,"has_more":more,"offset":offset,"method":method,"next_cursor":next,
        "generation":generation,"sort":f.sort,"order":dir.to_lowercase()});
    if explain {
        response["explanation"] = json!({"mode":f.mode,"literal":needle,"strategy":method,"scope":scope_path,
            "roots":f.roots,"volumes":f.volumes,"volume":f.volume,
            "ranking":"4 exact, 3 prefix, 2 substring, 1 wildcard, 0 empty query","tie_breaker":"id",
            "final_filter":"Unicode lowercase, extension and path filters","cursor":"Keyset within this index generation"});
    }
    response
}

pub fn generation(c: &Connection) -> R<String> {
    let id = if storage::exists(c, "si_index_generation")? {
        c.query_row("SELECT id FROM si_index_generation", [], |r| {
            r.get::<_, String>(0)
        })?
    } else {
        "legacy".into()
    };
    let revision = if storage::exists(c, "index_meta")? {
        c.query_row(
            "SELECT prepared_at,revision FROM index_meta WHERE singleton=1",
            [],
            |r| Ok(format!("{}-{}", r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        )?
    } else {
        c.query_row("SELECT coalesce(max(id),0) FROM entries", [], |r| {
            Ok(r.get::<_, i64>(0)?.to_string())
        })?
    };
    Ok(format!("{id}-{revision}"))
}

/// Keep the original response when no projection is requested. Never lose
/// the cursor's hidden tie-breaker if id/path were omitted from the payload.
pub fn project(c: &Connection, filter: &Filter, fields: &Value, result: &mut Value) -> R<()> {
    if fields
        .as_array()
        .is_none_or(|a| a.iter().any(|s| s == "volume_state" || s == "volume_id"))
    {
        annotate_volumes(c, result)?;
    }
    let generation = result["generation"].as_str().unwrap_or_default().to_owned();
    let rows = result["rows"]
        .as_array_mut()
        .ok_or("Нет результата поиска")?;
    let mut size = 0usize;
    let mut last = None;
    for (i, row) in rows.iter_mut().enumerate() {
        let id = row["id"].as_i64().ok_or("Нет идентификатора записи")?;
        if let Some(keys) = fields.as_array() {
            row.as_object_mut()
                .ok_or("Поля недоступны")?
                .retain(|k, _| keys.iter().any(|s| s == k.as_str()));
        }
        size += row.to_string().len() + 1;
        if size > 440 * 1024 {
            let last = last.ok_or("Слишком большой результат. Уточните список полей.")?;
            let sig = signature(&generation, filter);
            rows.truncate(i);
            result["has_more"] = json!(true);
            result["next_cursor"] = json!(format!("s1-{sig:016x}-{last}"));
            break;
        }
        last = Some(id);
    }
    Ok(())
}

fn relevance(name: &str, query: &str) -> i64 {
    if query.is_empty() {
        0
    } else if name == query {
        4
    } else if name.starts_with(query) {
        3
    } else if name.contains(query) {
        2
    } else {
        1
    }
}
fn signature(generation: &str, filter: &Filter) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    generation.hash(&mut h);
    filter.hash(&mut h);
    h.finish()
}
fn decode_cursor(cursor: &str, sig: u64) -> R<i64> {
    let expected = format!("s1-{sig:016x}-");
    cursor
        .strip_prefix(&expected)
        .and_then(|last| last.parse::<i64>().ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| {
            "Курсор устарел или изменены параметры поиска. Начните с первой страницы.".into()
        })
}

/// Probe a local indexed root only. Never connect to a remote share as a
/// side effect of returning a search result or database status.
pub fn volume_state(c: &Connection, volume: i64) -> R<&'static str> {
    let (root,expected):(String,Option<String>)=c.query_row("SELECT v.root,e.file_id FROM volumes v JOIN entries e ON e.volume=v.id AND e.parent IS NULL WHERE v.id=?",[volume],|r|Ok((r.get(0)?,r.get(1)?)))?;
    #[cfg(windows)]
    {
        if !root.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            || root.as_bytes().get(1) != Some(&b':')
            || root.as_bytes().get(2) != Some(&b'\\')
        {
            return Ok("unknown");
        }
        let mount: Vec<u16> = root[..3].encode_utf16().chain(Some(0)).collect();
        // SAFETY: NUL-terminated drive root valid for this call.
        if unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(mount.as_ptr()) } == 4 {
            return Ok("network");
        }
        let actual = crate::ntfs::win::file_id(std::path::Path::new(&root));
        return Ok(match (actual, expected) {
            (None, _) => "unavailable",
            (Some(actual), Some(expected)) if actual != expected => "replaced",
            _ => "online",
        });
    }
    #[cfg(not(windows))]
    {
        let _ = expected;
        Ok(if std::path::Path::new(&root).is_dir() {
            "online"
        } else {
            "unavailable"
        })
    }
}
pub fn annotate_volumes(c: &Connection, result: &mut Value) -> R<()> {
    let mut states = HashMap::new();
    if let Some(rows) = result["rows"].as_array_mut() {
        for row in rows {
            if let Some(v) = row["volume"].as_i64() {
                let state = states
                    .entry(v)
                    .or_insert_with(|| volume_state(c, v).unwrap_or("unknown"));
                row["volume_id"] = json!(v);
                row["volume_state"] = json!(state);
            }
        }
    }
    Ok(())
}

pub fn status(c: &Connection) -> R<Value> {
    let version = storage::validate(c)?;
    let fast = storage::exists(c, "volume_stats")?;
    let source = if fast {
        "volume_stats"
    } else {
        "(SELECT volume,count(CASE WHEN kind=0 THEN 1 END) files,count(CASE WHEN kind=1 THEN 1 END) dirs,sum(bytes) bytes FROM entries GROUP BY volume)"
    };
    let mut q=c.prepare(&format!("SELECT v.id,v.root,coalesce(s.files,0),coalesce(s.dirs,0),coalesce(s.bytes,0),
      (SELECT id FROM entries WHERE parent IS NULL AND volume=v.id LIMIT 1),(SELECT count(*) FROM errors WHERE volume=v.id)
      FROM volumes v LEFT JOIN {source} s ON s.volume=v.id ORDER BY v.root COLLATE NOCASE"))?;
    let mut rows=q.query_map([],|r|Ok(json!({"volume":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,
        "files":r.get::<_,i64>(2)?,"dirs":r.get::<_,i64>(3)?,"bytes":r.get::<_,i64>(4)?,"id":r.get::<_,Option<i64>>(5)?,
        "errors":r.get::<_,i64>(6)?,"kind":1,"path":r.get::<_,String>(1)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
    if storage::exists(c, "volume_physical_stats")? {
        for row in &mut rows {
            if let Some((count,known,unknown))=c.query_row("SELECT identities,allocated_known,unknown FROM volume_physical_stats WHERE volume=?",
                [row["volume"].as_i64().unwrap()],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?))).optional()?{
                row["identities"]=json!(count);row["allocated_known"]=json!(known);row["unknown"]=json!(unknown);
            }
        }
    }
    let metadata = if storage::exists(c, "index_meta")? {
        c.query_row(
            "SELECT revision,prepared_at,checked_at,changed_at FROM index_meta WHERE singleton=1",
            [],
            |r| {
                Ok(
                    json!({"revision":r.get::<_,i64>(0)?,"prepared_at":r.get::<_,i64>(1)?,
              "checked_at":r.get::<_,Option<i64>>(2)?,"changed_at":r.get::<_,Option<i64>>(3)?}),
                )
            },
        )?
    } else {
        Value::Null
    };
    let rules = if storage::exists(c, "scan_config")? {
        c.query_row("SELECT rules FROM scan_config LIMIT 1", [], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .unwrap_or_default()
    } else {
        String::new()
    };
    Ok(
        json!({"schema_version":version,"rows":rows,"fts5":storage::exists(c,"name_search")?,"meta":metadata,"exclusions":rules}),
    )
}
pub fn changes(c: &Connection, offset: usize, limit: usize, after: i64) -> R<Value> {
    if !storage::exists(c, "change_log")? {
        return Ok(json!({"rows":[],"has_more":false}));
    }
    let mut q=c.prepare("SELECT seq,at,action,path,previous_path,kind,bytes FROM change_log WHERE seq>? ORDER BY seq DESC LIMIT ? OFFSET ?")?;
    let mut rows=q.query_map(rusqlite::params![after,limit+1,offset],|r|{
        let path:String=r.get(3)?;
        Ok(json!({"seq":r.get::<_,i64>(0)?,"mtime":r.get::<_,i64>(1)?,"action":r.get::<_,String>(2)?,
        "name":path.rsplit(['\\','/']).next().unwrap_or(&path),"path":path,
        "previous_path":r.get::<_,Option<String>>(4)?,"kind":r.get::<_,i64>(5)?,"bytes":r.get::<_,i64>(6)?}))
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    let more = rows.len() > limit;
    rows.truncate(limit);
    Ok(json!({"rows":rows,"has_more":more,"offset":offset}))
}
#[test]
fn glob_tests() {
    for (pattern, text, yes) in [
        ("?.txt", "я.txt", true),
        ("a*?z", "a123z", true),
        ("*.*", "x", false),
        ("*.txt", "a.txt.b", false),
        ("*", "", true),
        ("[a]", "[a]", true),
    ] {
        assert_eq!(wildcard(&pattern.chars().collect::<Vec<_>>(), text), yes);
    }
}
