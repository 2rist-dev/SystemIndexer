use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use system_indexer::{
    search::{self, Filter, Paths},
    storage, R,
};
type Cancel = Arc<AtomicBool>;

pub fn run(
    path: &Path,
    mode: &str,
    term: &str,
    offset: usize,
    limit: usize,
    cancel: Cancel,
) -> R<Value> {
    if mode.starts_with("cleaner_") || mode.starts_with("maintenance_") {
        let mut args: Value = serde_json::from_str(term)?;
        let ctl = system_indexer::scan::Control::with_cancel(cancel);
        if matches!(mode, "cleaner_scan" | "cleaner_rules" | "cleaner_history") {
            args["limit"] = json!(limit);
            args["offset"] = json!(offset);
        }
        return match mode {
            "maintenance_status" => {
                let mut db = storage::read(path)?;
                ctl.install(&mut db)?;
                db.execute_batch("BEGIN")?;
                system_indexer::mcp::diagnostics_report(path, &db, &args)
            }
            "maintenance_run" => system_indexer::mcp::maintain_database(path, &args, &ctl),
            "maintenance_backup" => {
                let db = storage::read(path)?;
                let dest = storage::backup(&db, path, "desktop")?;
                Ok(json!({"path":dest,"bytes":std::fs::metadata(&dest)?.len()}))
            }
            _ => system_indexer::cleaner::dispatch(path, mode, &args, true, &ctl),
        };
    }
    if mode == "file_operation" {
        let args: Value = serde_json::from_str(term)?;
        return crate::file_ops::run(path,&args);
    }
    if mode == "optimize" {
        let _guard = storage::Lease::writer(path)?;
        let mut db = storage::write(path)?;
        storage::prepare(&mut db, path)?;
        db.execute_batch("PRAGMA optimize")?;
        return Ok(json!({"summary":"Статистика SQLite обновлена"}));
    }
    let mut db = storage::read(path)?;
    let deadline =
        Instant::now() + Duration::from_secs(if mode == "diagnostics" { 90 } else { 35 });
    let stop = cancel.clone();
    db.progress_handler(
        5000,
        Some(move || stop.load(Ordering::Acquire) || Instant::now() >= deadline),
    )?;
    db.execute_batch("BEGIN")?;
    let args: Value = if term.is_empty() {
        json!({})
    } else {
        serde_json::from_str(term)?
    };
    match mode {
        "overview" | "summary" => search::status(&db),
        "search" => {
            let f = Filter::parse(&db, &args)?;
            search::find(&db, &f, offset, limit)
        }
        "changes" => search::changes(&db, offset, limit, 0),
        "tree" | "treemap" => tree(&db, &args, offset, limit, mode == "treemap"),
        "errors" => {
            let mut stmt =
                db.prepare("SELECT path,message FROM errors ORDER BY rowid LIMIT ? OFFSET ?")?;
            let rows=stmt.query_map(params![limit+1,offset],|r|{
                let path:String=r.get(0)?;
                Ok(json!({"name":path.rsplit(['\\','/']).next().unwrap_or_default(),"path":path,"info":r.get::<_,String>(1)?,"kind":1}))
            })?.collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(page(rows, limit))
        }
        "diagnostics" => {
            storage::check(&db, false)?;
            let count: i64 = db.query_row("SELECT count(*) FROM entries", [], |r| r.get(0))?;
            let schema = storage::validate(&db)?;
            let sqlite = rusqlite::version();
            Ok(
                json!({"summary":format!("Проверка пройдена. SQLite {sqlite} · схема {schema} · записей {count}")}),
            )
        }
        "verified_duplicates" => verified(db, cancel),
        _ => report(&db, mode, offset, limit),
    }
}
fn page(mut rows: Vec<Value>, limit: usize) -> Value {
    let more = rows.len() > limit;
    rows.truncate(limit);
    json!({"rows":rows,"has_more":more})
}

fn tree(c: &Connection, args: &Value, offset: usize, limit: usize, map: bool) -> R<Value> {
    let parent = if let Some(address) = args["address"].as_str().filter(|v| !v.is_empty()) {
        Some(search::resolve(c, address)?)
    } else {
        args["parent"].as_i64()
    };
    let mut ancestors = vec![];
    let mut next = parent;
    let mut seen = std::collections::HashSet::new();
    let mut lookup = c.prepare_cached("SELECT name,parent FROM entries WHERE id=? AND kind=1")?;
    while let Some(id) = next {
        if !seen.insert(id) || seen.len() > 4096 {
            return Err("Обнаружен цикл в пути".into());
        }
        let (name, up): (String, Option<i64>) = lookup
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|_| "Папка не найдена в индексе")?;
        ancestors.push(json!({"id":id,"name":name}));
        next = up;
    }
    ancestors.reverse();
    let address = ancestors.iter().fold(String::new(), |p, row| {
        search::join(&p, row["name"].as_str().unwrap_or_default())
    });
    let mut f = Filter::parse(c, args)?;
    let mut result = if !f.name.is_empty() {
        f.scope = parent;
        if f.name.starts_with('.') && !f.name.contains(['*', '?']) && f.extension.is_empty() {
            f.extension = f.name.clone();
            f.kind = Some(0);
        }
        search::find(c, &f, offset, limit)?
    } else {
        let sort = if map {
            "size"
        } else {
            args["sort"].as_str().unwrap_or("name")
        };
        let order = match sort {
            "mtime" => "e.mtime",
            "size" => "total",
            _ => "e.name COLLATE NOCASE",
        };
        let direction = if !map && args["ascending"].as_bool().unwrap_or(true) {
            "ASC"
        } else {
            "DESC"
        };
        let folders = if !map && args["foldersFirst"].as_bool().unwrap_or(true) {
            "(e.kind=1) DESC,"
        } else {
            ""
        };
        let total = if storage::exists(c, "directory_totals")? {
            "coalesce((SELECT total FROM directory_totals t WHERE t.id=e.id),e.bytes)"
        } else {
            "(WITH RECURSIVE d(id,kind,bytes) AS (SELECT e.id,e.kind,e.bytes UNION ALL SELECT x.id,x.kind,x.bytes FROM entries x JOIN d ON x.parent=d.id) SELECT coalesce(sum(CASE WHEN kind=0 THEN bytes END),0) FROM d)"
        };
        let kind = f.kind.unwrap_or(-1);
        let size_max = f.max.unwrap_or(i64::MAX);
        let sql = format!(
            "SELECT e.id,e.name,e.kind,{total} total,e.mtime FROM entries e
            WHERE e.parent IS ?1 AND (?2=-1 OR e.kind=?2)
            AND (?3=0 OR total>=?3) AND (?4=9223372036854775807 OR total<=?4)
            AND (?5='' OR (e.kind=0 AND si_ends_with(e.name,?5)))
            ORDER BY {folders}{order} {direction},e.id LIMIT ?6 OFFSET ?7"
        );
        c.create_scalar_function(
            "si_ends_with",
            2,
            rusqlite::functions::FunctionFlags::SQLITE_UTF8
                | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| {
                let name: String = ctx.get(0)?;
                let suffix: String = ctx.get(1)?;
                Ok(name.to_lowercase().ends_with(&suffix))
            },
        )?;
        let n = if map { 200 } else { limit };
        let mut stmt = c.prepare(&sql)?;
        let rows=stmt.query_map(params![parent,kind,f.min,size_max,f.extension,n+1,offset],|r|{
            let name:String=r.get(1)?;
            Ok(json!({"id":r.get::<_,i64>(0)?,"parent":parent,"name":name,"kind":r.get::<_,i64>(2)?,
                "bytes":r.get::<_,i64>(3)?,"mtime":r.get::<_,Option<i64>>(4)?,"path":search::join(&address,&name)}))
        })?.collect::<rusqlite::Result<Vec<_>>>()?;
        page(rows, n)
    };
    result["ancestors"] = json!(ancestors);
    result["address"] = json!(address);
    result["parent"] = json!(parent);
    Ok(result)
}

fn report(c: &Connection, mode: &str, offset: usize, limit: usize) -> R<Value> {
    let sql=match mode{
        "sizes"=>"SELECT id,name,bytes,kind,mtime,parent FROM entries WHERE kind=0 ORDER BY bytes DESC,id DESC LIMIT ?1 OFFSET ?2",
        "empty"=>"SELECT id,name,0,kind,mtime,parent FROM entries e WHERE kind=1 AND NOT EXISTS(SELECT 1 FROM entries x WHERE x.parent=e.id) ORDER BY e.id LIMIT ?1 OFFSET ?2",
        "duplicate_candidates"=>"SELECT id,name,bytes,kind,mtime,parent FROM entries WHERE kind=0 AND bytes>0 AND bytes IN (SELECT bytes FROM entries WHERE kind=0 AND bytes>0 GROUP BY bytes HAVING count(*)>1) ORDER BY bytes DESC,id DESC LIMIT ?1 OFFSET ?2",
        "tools"=>"SELECT id,name,bytes,kind,mtime,parent FROM entries WHERE kind=0 AND name COLLATE NOCASE IN ('qmake.exe','rustc.exe','cargo.exe','cl.exe','cmake.exe','ninja.exe','python.exe','node.exe','java.exe','go.exe','UnrealEditor.exe','Unity.exe','godot.exe','ghidraRun.bat','ida64.exe','x64dbg.exe','blender.exe','ffmpeg.exe','nvcc.exe','llama-server.exe','7z.exe','WinRAR.exe') ORDER BY name COLLATE NOCASE,id LIMIT ?1 OFFSET ?2",
        _=>return Err("Неизвестный раздел".into())
    };
    let mut q = c.prepare(sql)?;
    let mut rs = q.query(params![limit + 1, offset])?;
    let mut paths = Paths::default();
    let mut rows = vec![];
    while let Some(r) = rs.next()? {
        let id = r.get(0)?;
        rows.push(json!({"id":id,"path":paths.path(c,id)?,"name":r.get::<_,String>(1)?,"bytes":r.get::<_,i64>(2)?,
            "kind":r.get::<_,i64>(3)?,"mtime":r.get::<_,Option<i64>>(4)?,"parent":r.get::<_,Option<i64>>(5)?}));
    }
    Ok(page(rows, limit))
}

fn verified(c: Connection, cancel: Cancel) -> R<Value> {
    let deadline = Instant::now() + Duration::from_secs(32);
    let mut paths = Paths::default();
    let mut items = Vec::new();
    {
        let mut st=c.prepare("SELECT id,name,bytes FROM entries WHERE kind=0 AND bytes BETWEEN 1 AND 67108864 AND bytes IN (SELECT bytes FROM entries WHERE kind=0 AND bytes BETWEEN 1 AND 67108864 GROUP BY bytes HAVING count(*)>1) ORDER BY bytes,id LIMIT 2000")?;
        let mut rs = st.query([])?;
        while let Some(r) = rs.next()? {
            let id = r.get(0)?;
            items.push(crate::duplicates::Candidate {
                id,
                name: r.get(1)?,
                bytes: r.get::<_, i64>(2)? as u64,
                path: paths.path(&c, id)?,
            });
        }
    }
    drop(c);
    let (groups, skipped) = crate::duplicates::find(&items, &cancel, deadline);
    let mut rows = vec![];
    for (n, g) in groups.iter().enumerate() {
        for i in g {
            let a = &items[*i];
            rows.push(
                json!({"id":a.id,"group":n+1,"name":a.name,"bytes":a.bytes,"kind":0,"path":a.path}),
            );
        }
    }
    Ok(json!({"rows":rows,"has_more":false,
        "summary":format!("Групп совпадений: {} · кандидатов: {} · пропущено: {}",groups.len(),items.len(),skipped)}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tree_filters_totals_sort_ancestors_and_map() -> R<()> {
        let c = Connection::open_in_memory()?;
        c.execute_batch("CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,name TEXT,kind INTEGER,bytes INTEGER,mtime INTEGER,volume INTEGER);
        INSERT INTO entries VALUES(1,NULL,'C:\\My folder',1,0,0,1),(2,1,'a.ТЕС',0,10,2,1),(3,1,'b.bin',0,20,3,1),(4,1,'dir',1,0,1,1),(5,4,'nested',0,100,4,1);")?;
        for cached in [false, true] {
            if cached {
                c.execute_batch("CREATE TABLE directory_totals(id INTEGER PRIMARY KEY,total INTEGER);INSERT INTO directory_totals VALUES(1,130),(4,100);")?;
            }
            for (sort, asc, ids) in [
                ("name", true, [4, 2, 3]),
                ("size", false, [4, 3, 2]),
                ("mtime", true, [4, 2, 3]),
            ] {
                let v = json!({"parent":1,"sort":sort,"ascending":asc});
                let actual = tree(&c, &v, 0, 3, false)?;
                let got: Vec<_> = actual["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| r["id"].as_i64().unwrap())
                    .collect();
                assert_eq!(got, ids);
                assert_eq!(tree(&c, &v, 1, 1, false)?["rows"][0]["id"], ids[1]);
                assert_eq!(tree(&c, &v, 0, 1, true)?["rows"][0]["bytes"], 100);
            }
            let v = tree(
                &c,
                &json!({"parent":1,"ext":"тес","kind":0,"min":9,"max":11}),
                0,
                100,
                false,
            )?;
            assert_eq!(v["rows"].as_array().unwrap().len(), 1);
            assert_eq!(v["rows"][0]["id"], 2);
            let v = tree(&c, &json!({"address":"c:/my folder/DIR"}), 0, 5, false)?;
            assert_eq!(v["ancestors"].as_array().unwrap().len(), 2);
            assert_eq!(v["rows"][0]["path"], "C:\\My folder\\dir\\nested");
            assert_eq!(report(&c, "sizes", 0, 1)?["rows"][0]["id"], 5);
            assert!(report(&c, "empty", 0, 1)?["rows"]
                .as_array()
                .unwrap()
                .is_empty());
            c.execute("INSERT INTO entries VALUES(6,1,'foo',1,0,0,1)", [])?;
            assert_eq!(report(&c, "empty", 0, 1)?["rows"][0]["id"], 6);
            c.execute("DELETE FROM entries WHERE id=6", [])?;
        }
        Ok(())
    }
}
