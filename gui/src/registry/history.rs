//! Per-user undo journal. Back up the exact bytes before calling RegSetValueExW.
//! No registry data is copied to the searchable filesystem index or MCP.
use super::*;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::{io, path::Path, ptr};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};

fn protect(bytes: &[u8], seal: bool) -> R<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI reads the input synchronously, allocates the output and
    // binds it to this Windows account. No credentials or prompts are needed.
    let ok = unsafe {
        if seal {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if ok == 0 {
        return Err(io::Error::last_os_error().into());
    }
    // SAFETY: DPAPI owns this initialized byte array until LocalFree.
    let data = if output.cbData == 0 {
        vec![]
    } else {
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec()
    };
    unsafe {
        LocalFree(output.pbData.cast());
    }
    Ok(data)
}

fn open_log(dir: &Path) -> R<Connection> {
    std::fs::create_dir_all(dir)?;
    let log = Connection::open(dir.join("changes.sqlite"))?;
    log.execute_batch(
        "PRAGMA trusted_schema=OFF;
        PRAGMA synchronous=FULL;
        PRAGMA busy_timeout=1000;
        CREATE TABLE IF NOT EXISTS edits(
          id INTEGER PRIMARY KEY, at INTEGER NOT NULL, outcome TEXT NOT NULL,
          payload BLOB NOT NULL, undo_of INTEGER
        );",
    )?;
    Ok(log)
}
fn digest(value: &Value) -> String {
    format!("{:x}", Sha256::digest(value.to_string().as_bytes()))
}
pub(super) fn stamp(value: &Raw) -> String {
    let mut hash = Sha256::new();
    hash.update(value.kind.to_le_bytes());
    hash.update(&value.data);
    format!("{:x}", hash.finalize())
}
fn string<'a>(v: &'a Value, k: &str) -> R<&'a str> {
    v[k].as_str().ok_or_else(|| format!("Нет поля {k}").into())
}
fn display(value: Option<&Raw>) -> Value {
    match value {
        Some(raw) => {
            json!({"type":label(raw.kind),"text":raw.text().unwrap_or_else(||raw.display()),"bytes":raw.data.len()})
        }
        None => Value::Null,
    }
}
fn list(dir: &Path, offset: u64) -> R<Value> {
    if !dir.join("changes.sqlite").is_file() {
        return Ok(json!({"rows":[],"count":0}));
    }
    let log = open_log(dir)?;
    let count: u64 = log.query_row("SELECT count(*) FROM edits", [], |r| r.get(0))?;
    let mut q = log.prepare(
        "SELECT id,at,outcome,payload,undo_of FROM edits ORDER BY id DESC LIMIT 50 OFFSET ?",
    )?;
    let mut stmt = q.query([offset])?;
    let mut rows = vec![];
    while let Some(row) = stmt.next()? {
        let data: Vec<u8> = row.get(3)?;
        let doc: R<Value> = (|| Ok(serde_json::from_slice(&protect(&data, false)?)?))();
        let mut item = json!({"id":row.get::<_,i64>(0)?,"at":row.get::<_,i64>(1)?,"status":row.get::<_,String>(2)?,"undo_of":row.get::<_,Option<i64>>(4)?});
        match doc {
            Ok(doc) => {
                item["path"] = doc["path"].clone();
                item["name"] = doc["name"].clone();
                item["action"] = doc["action"].clone();
                item["before"] = display(Raw::unpack(&doc["before"])?.as_ref());
                item["after"] = display(Raw::unpack(&doc["after"])?.as_ref());
            }
            Err(_) => item["status"] = json!("unreadable"),
        }
        rows.push(item)
    }
    Ok(json!({"rows":rows,"count":count,"offset":offset,"more":offset+50<count}))
}

fn plan(dir: &Path, args: &Value) -> R<Value> {
    let action = string(args, "action")?;
    let (path, name, undo) = if action == "undo" {
        let id = args["id"].as_i64().ok_or("Выберите запись журнала")?;
        let log = open_log(dir)?;
        let blob: Vec<u8> = log
            .query_row(
                "SELECT payload FROM edits WHERE id=? AND outcome IN ('applied','prepared')",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or("Запись недоступна для отката")?;
        let previous: Value = serde_json::from_slice(&protect(&blob, false)?)?;
        (
            canonical(string(&previous, "path")?)?,
            string(&previous, "name")?.to_owned(),
            Some(previous),
        )
    } else {
        (
            canonical(string(args, "path")?)?,
            string(args, "name")?.to_owned(),
            None,
        )
    };
    if !path.contains('\\') || path.starts_with("HKEY_CLASSES_ROOT\\") {
        return Err("Для правки выберите обычный раздел. Корни и объединённое представление HKCR доступны для чтения.".into());
    }
    let key = Key::open(&path, KEY_QUERY_VALUE)?;
    let before = key.read(&name)?;
    if before
        .as_ref()
        .is_some_and(|v| v.data.len() > 65536 || !v.editable())
    {
        return Err("Для этого значения доступен только просмотр".into());
    }
    let after = if let Some(old) = undo {
        if before != Raw::unpack(&old["after"])? {
            return Err("Данные изменились после записи. Откат остановлен, чтобы сохранить текущее значение.".into());
        }
        Raw::unpack(&old["before"])?
    } else {
        match action {
            "create" if before.is_some() => return Err("Такой параметр уже существует".into()),
            "create" => (),
            "edit" | "delete" => {
                let original = before.as_ref().ok_or("Параметр больше не существует")?;
                if args["stamp"] != stamp(original) {
                    return Err("Параметр изменён. Обновите раздел и повторите проверку.".into());
                }
            }
            _ => return Err("Неизвестное действие с параметром".into()),
        }
        if action == "delete" {
            None
        } else {
            let kind: u32 = serde_json::from_value(args["kind"].clone())?;
            Some(Raw::parse(kind, string(args, "value")?)?)
        }
    };
    if before == after {
        return Err("Значение осталось прежним".into());
    }
    Ok(json!({"path":path,"name":name,"action":action,
        "before":before.as_ref().map(Raw::pack),"after":after.as_ref().map(Raw::pack),
        "undo_of":if action=="undo"{args["id"].clone()}else{Value::Null}}))
}

pub(super) fn dispatch(dir: &Path, args: &Value) -> R<Value> {
    let op = string(args, "op")?;
    if op == "history" {
        return list(dir, args["offset"].as_u64().unwrap_or_default());
    }
    let doc = plan(dir, args)?;
    let before = Raw::unpack(&doc["before"])?;
    let after = Raw::unpack(&doc["after"])?;
    let path = string(&doc, "path")?;
    let name = string(&doc, "name")?;
    let token = digest(&doc);
    if op == "preview" {
        return Ok(
            json!({"token":token,"path":path,"name":name,"before":display(before.as_ref()),
            "after":display(after.as_ref()),"action":doc["action"]}),
        );
    }
    if op != "apply" || args["token"] != token || args["confirm"] != doc["action"] {
        return Err("Для сохранения требуется подтверждение актуального предпросмотра".into());
    }
    let key = Key::open(path, KEY_QUERY_VALUE | KEY_SET_VALUE)?;
    let log = open_log(dir)?;
    let _guard = system_indexer::storage::Lease::writer(&dir.join("changes.sqlite"))?;
    // Store and commit the complete undo data first. A crash leaves a
    // prepared record which can be undone only if its after-image matches.
    let encrypted = protect(&serde_json::to_vec(&doc)?, true)?;
    let original = doc["undo_of"].as_i64();
    log.execute(
        "INSERT INTO edits(at,outcome,payload,undo_of) VALUES(unixepoch(),'prepared',?,?)",
        params![encrypted, original],
    )?;
    let id = log.last_insert_rowid();
    let apply = || -> R<()> {
        if key.read(name)? != before {
            return Err("Значение изменилось во время проверки. Запись отменена.".into());
        }
        key.write(name, after.as_ref())
    };
    if let Err(e) = apply() {
        log.execute("UPDATE edits SET outcome='failed' WHERE id=?", [id])?;
        return Err(e);
    }
    if key.read(name)? != after {
        return Err("После записи данные снова изменились. Проверьте раздел и журнал.".into());
    }
    let tx = log.unchecked_transaction()?;
    tx.execute("UPDATE edits SET outcome='applied' WHERE id=?", [id])?;
    if let Some(old) = original {
        tx.execute("UPDATE edits SET outcome='reverted' WHERE id=?", [old])?;
    }
    tx.commit()?;
    Ok(json!({"id":id,"path":path,"name":name,"action":doc["action"],"saved":true}))
}
