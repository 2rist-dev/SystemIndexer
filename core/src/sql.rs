//! Local SQL for MCP. Access is to the configured SQLite file. The full mode
//! includes DDL and DML. No extension loading, file attachments or implicit
//! transactions controlled by the caller. Each write is atomic.
use crate::{catalog, storage, R};
use rusqlite::{
    fallible_iterator::FallibleIterator,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit,
    params_from_iter,
    types::{Value as Sql, ValueRef},
    Batch, Connection,
};
use serde_json::{json, Value};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

fn parameter(v: &Value) -> R<Sql> {
    match v {
        Value::Null => Ok(Sql::Null),
        Value::String(s) => Ok(Sql::Text(s.to_owned())),
        Value::Bool(b) => Ok(Sql::Integer(i64::from(*b))),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(Sql::Integer(i))
            } else if n.is_f64() {
                Ok(Sql::Real(n.as_f64().ok_or("Invalid float")?))
            } else {
                Err("Integer out of range".into())
            }
        }
        _ => Err("SQL parameters must be JSON scalars".into()),
    }
}
fn authorize(ctx: AuthContext<'_>, write: bool, dirty: &AtomicBool) -> Authorization {
    use AuthAction::*;
    let ok = match ctx.action {
        Attach { .. } | Detach { .. } | Transaction { .. } | Savepoint { .. } | Unknown { .. } => {
            false
        }
        Pragma { pragma_name, .. } => matches!(
            pragma_name.to_ascii_lowercase().as_str(),
            "table_info"
                | "table_xinfo"
                | "index_list"
                | "index_info"
                | "index_xinfo"
                | "foreign_key_list"
                | "database_list"
                | "integrity_check"
                | "quick_check"
                | "compile_options"
                | "table_list"
                | "data_version"
        ),
        Function { function_name } => !matches!(
            function_name.to_ascii_lowercase().as_str(),
            "load_extension"
                | "readfile"
                | "writefile"
                | "edit"
                | "fts3_tokenizer"
                | "eval"
                | "shell"
                | "system"
        ),
        Select | Read { .. } | Recursive => true,
        Insert { table_name } | Update { table_name, .. } | Delete { table_name } => {
            if table_name.eq_ignore_ascii_case("entries") {
                dirty.store(true, Ordering::Relaxed)
            }
            write
        }
        _ => write,
    };
    if ok {
        Authorization::Allow
    } else {
        Authorization::Deny
    }
}

pub fn deadline(c: &mut Connection, seconds: u64) -> R<()> {
    let end = Instant::now() + Duration::from_secs(seconds);
    c.progress_handler(10_000, Some(move || Instant::now() >= end))?;
    Ok(())
}
fn column(v: ValueRef<'_>) -> Value {
    match v {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
        ValueRef::Blob(b) => {
            json!({"blob_bytes":b.len(),"hex":b.iter().take(4096).map(|x|format!("{x:02x}")).collect::<String>(),"truncated":b.len()>4096})
        }
    }
}

fn statement(c: &Connection, args: &Value, write: bool, limit: usize) -> R<Value> {
    let text = args["sql"].as_str().ok_or("Missing sql")?.trim();
    if text.is_empty() || text.len() > 65536 || text.contains('\0') {
        return Err("Invalid or oversized SQL".into());
    }
    let bindings = match args.get("params") {
        None => vec![],
        Some(Value::Array(a)) => a.iter().map(parameter).collect::<R<Vec<_>>>()?,
        _ => return Err("params must be an array".into()),
    };
    let mut batch = Batch::new(c, text);
    let mut st = batch.next()?.ok_or("Empty statement")?;
    if batch.next()?.is_some() {
        return Err("Use one SQL statement per call".into());
    }
    if !write && !st.readonly() {
        return Err("query_sql only accepts read operations".into());
    }
    let cols: Vec<String> = st.column_names().into_iter().map(String::from).collect();
    let mut rows = Vec::new();
    let mut size = 0;
    let mut truncated = false;
    let mut rs = st.query(params_from_iter(bindings))?;
    while let Some(row) = rs.next()? {
        if rows.len() == limit || truncated {
            truncated = true;
            if !write {
                break;
            }
            // DML with RETURNING must still run to completion.
            continue;
        }
        let mut items = vec![];
        for i in 0..cols.len() {
            let value = column(row.get_ref(i)?);
            size += value.to_string().len() + 2;
            if size > 256 * 1024 {
                truncated = true;
                break;
            }
            items.push(value)
        }
        if !truncated {
            rows.push(items)
        }
    }
    drop(rs);
    Ok(
        json!({"columns":cols,"rows":rows,"truncated":truncated,"changed":if write{c.changes()}else{0}}),
    )
}
pub fn execute(db: &Path, args: &Value, write: bool, limit: usize) -> R<Value> {
    let _lease = if write {
        Some(storage::Lease::writer(db)?)
    } else {
        None
    };
    let mut c = if write {
        storage::write(db)?
    } else {
        storage::read(db)?
    };
    let backup = if write && args["backup"].as_bool().unwrap_or(false) {
        Some(storage::backup(&c, db, "mcp")?)
    } else {
        None
    };
    // Resolve the built-in FTS module before installing the SQL-only authorizer.
    if storage::exists(&c, "name_search")? {
        let _ = c.prepare("SELECT rowid FROM name_search LIMIT 0");
    }
    for (key, value) in [
        (Limit::SQLITE_LIMIT_LENGTH, 1_048_576),
        (Limit::SQLITE_LIMIT_SQL_LENGTH, 65536),
        (Limit::SQLITE_LIMIT_VARIABLE_NUMBER, 256),
        (Limit::SQLITE_LIMIT_COLUMN, 128),
        (Limit::SQLITE_LIMIT_EXPR_DEPTH, 100),
        (Limit::SQLITE_LIMIT_COMPOUND_SELECT, 24),
        (Limit::SQLITE_LIMIT_ATTACHED, 0),
        (Limit::SQLITE_LIMIT_LIKE_PATTERN_LENGTH, 4096),
        (Limit::SQLITE_LIMIT_VDBE_OP, 250_000),
    ] {
        c.set_limit(key, value)?;
    }
    let dirty = Arc::new(AtomicBool::new(false));
    let flag = dirty.clone();
    // Hooks need exclusive access to the connection. Keep BEGIN/COMMIT
    // outside the authorizer; every error drops this private connection and
    // SQLite rolls its pending transaction back.
    c.execute_batch("BEGIN")?;
    deadline(&mut c, if write { 45 } else { 12 })?;
    c.authorizer(Some(move |ctx: AuthContext<'_>| {
        authorize(ctx, write, &flag)
    }))?;
    let mut out = statement(&c, args, write, limit)?;
    c.authorizer(None::<fn(AuthContext<'_>) -> Authorization>)?;
    let dry = write && args["dry_run"].as_bool().unwrap_or(false);
    if write {
        // Rebuild only after direct edits of the underlying file table, never
        // for notes or other auxiliary tables created by an AI client.
        if dirty.load(Ordering::Relaxed)
            && storage::exists(&c, "entries")?
            && storage::exists(&c, "index_meta")?
        {
            deadline(&mut c, 120)?;
            catalog::totals(&c)?;
            c.execute_batch(catalog::STATS)?;
            // Direct SQL changes carry no reliable per-file event list.
            // Make feed clients re-list instead of silently skipping them.
            if storage::exists(&c, "si_index_generation")? {
                c.execute(
                    "UPDATE si_index_generation SET id=lower(hex(randomblob(16)))",
                    [],
                )?;
            }
        }
        if storage::exists(&c, "index_meta")? {
            c.execute("UPDATE index_meta SET revision=revision+1,changed_at=unixepoch() WHERE singleton=1",[])?;
        }
        out["committed"] = json!(!dry);
        out["backup"] = json!(backup);
    }
    if dry {
        c.execute_batch("ROLLBACK")?;
    } else {
        c.execute_batch("COMMIT")?;
    }
    Ok(out)
}
