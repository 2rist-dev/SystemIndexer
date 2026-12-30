//! One name and path implementation for CLI, MCP, explorer and global search.
use crate::{storage, R};
use rusqlite::{params_from_iter, types::Value as Sql, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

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
            if self.cache.len() < 16384 {
                self.cache.insert(i, base.clone());
            }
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

#[derive(Default, Debug)]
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
        })
    }
}

pub fn find(c: &Connection, filter: &Filter, offset: usize, limit: usize) -> R<Value> {
    let f = filter;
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
    let exact = f.mode == "exact" && f.name.is_ascii() && !f.name.is_empty();
    let prefix = f.mode == "prefix" && f.name.is_ascii() && !f.name.is_empty();
    let indexed =
        !exact && !prefix && needle.chars().count() >= 3 && storage::exists(c, "name_search")?;
    let totals = storage::exists(c, "directory_totals")?;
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
        sql.push_str("AND e.name=? COLLATE NOCASE ");
        values.push(f.name.clone().into());
    } else if prefix {
        sql.push_str("AND e.name LIKE ? ESCAPE '!' ");
        values.push(
            format!(
                "{}%",
                f.name
                    .replace('!', "!!")
                    .replace('%', "!%")
                    .replace('_', "!_")
            )
            .into(),
        );
    }
    if let Some(v) = f.volume {
        sql.push_str("AND e.volume=? ");
        values.push(v.into())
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
    if indexed {
        sql.push_str("ORDER BY name_search.rowid")
    } else if prefix {
        sql.push_str("ORDER BY e.name COLLATE NOCASE,e.id")
    } else {
        sql.push_str("ORDER BY e.id")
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
        if scope_path.is_none() && f.path.is_empty() && skipped < offset {
            skipped += 1;
            continue;
        }
        let parent = r.get::<_, Option<i64>>(1)?;
        let path = if let Some(p) = parent {
            join(&paths.path(c, p)?, name)
        } else {
            name.to_owned()
        };
        if scope_path.is_some() || !f.path.is_empty() {
            let n = normalized(&path);
            if !n.contains(&f.path) || scope_path.as_ref().is_some_and(|s| !n.starts_with(s)) {
                continue;
            }
        }
        if skipped < offset {
            skipped += 1;
            continue;
        }
        results.push(json!({"id":r.get::<_,i64>(0)?,"parent":parent,"name":name,"kind":r.get::<_,i64>(3)?,
            "bytes":r.get::<_,i64>(4)?,"mtime":r.get::<_,Option<i64>>(5)?,"volume":r.get::<_,i64>(6)?,"path":path}));
        if results.len() > limit {
            break;
        }
    }
    let more = results.len() > limit;
    results.truncate(limit);
    let method = if indexed {
        "fts5"
    } else if exact || prefix {
        "name_idx"
    } else if f.scope.is_some() {
        "subtree"
    } else {
        "scan"
    };
    Ok(json!({"rows":results,"has_more":more,"offset":offset,"method":method}))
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
