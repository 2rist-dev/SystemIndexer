use super::*;
use key::{check, wide};
use std::{
    ptr,
    time::{SystemTime, UNIX_EPOCH},
};

// Never open an existing user key for writing in a test. The key is
// volatile, uniquely named and deleted only if this test created it.
struct Branch(String);
impl Branch {
    fn new() -> R<Self> {
        let path = format!(
            r"Software\SystemIndexerTest-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        );
        let mut key = ptr::null_mut();
        let mut disposition = 0;
        check(unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                wide(&path).as_ptr(),
                0,
                ptr::null(),
                REG_OPTION_VOLATILE,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                ptr::null(),
                &mut key,
                &mut disposition,
            )
        })?;
        unsafe {
            RegCloseKey(key);
        }
        assert_eq!(disposition, REG_CREATED_NEW_KEY);
        Ok(Self(path))
    }
    fn path(&self) -> String {
        format!("HKEY_CURRENT_USER\\{}", self.0)
    }
}
impl Drop for Branch {
    fn drop(&mut self) {
        let rc = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(&self.0).as_ptr()) };
        assert_eq!(rc, 0);
    }
}
#[test]
fn exact_roundtrips_and_rejection() -> R<()> {
    for (kind, s) in [
        (REG_SZ, "Данные 🪟"),
        (REG_DWORD, "4294967295"),
        (REG_QWORD, "18446744073709551615"),
        (REG_BINARY, "01 00 2A FF"),
        (REG_MULTI_SZ, "α\nβ"),
        (REG_MULTI_SZ, ""),
        (REG_EXPAND_SZ, r"%TEMP%\Example"),
    ] {
        let raw = Raw::parse(kind, s)?;
        assert_eq!(raw.text().as_deref(), Some(s));
        assert!(raw.editable());
        assert_eq!(Raw::unpack(&raw.pack())?.unwrap(), raw)
    }
    assert!(Raw::parse(REG_DWORD, "4294967296").is_err());
    assert!(Raw::parse(REG_SZ, "a\0b").is_err());
    assert!(Raw::parse(REG_BINARY, "АВЪ").is_err());
    assert!(!Raw {
        kind: REG_SZ,
        data: vec![0xff]
    }
    .editable());
    assert_eq!(canonical(r"hkcu\Software\")?, r"HKEY_CURRENT_USER\Software");
    assert!(canonical(r"\\server\HKCU").is_err());
    Ok(())
}
#[test]
fn isolated_editor_backup_conflict_and_undo() -> R<()> {
    let branch = Branch::new()?;
    let path = branch.path();
    let temp = tempfile::tempdir()?;
    let send = |v: &Value| history::dispatch(temp.path(), v);
    let apply = |mut v: Value| -> R<Value> {
        let preview = send(&v)?;
        v["op"] = json!("apply");
        v["token"] = preview["token"].clone();
        v["confirm"] = v["action"].clone();
        send(&v)
    };
    let stop = AtomicBool::new(false);
    let create = json!({"op":"preview","action":"create","path":path,"name":"Пример","kind":REG_SZ,"value":"Только тест"});
    let p = send(&create)?;
    let k = Key::open(&path, KEY_QUERY_VALUE | KEY_SET_VALUE)?;
    assert!(k.read("Пример")?.is_none());
    assert!(!temp.path().join("changes.sqlite").exists());
    assert!(send(&json!({"op":"apply","action":"create","path":path,"name":"Пример","kind":REG_SZ,"value":"Только тест","token":p["token"]})).is_err());
    let created = apply(create.clone())?;
    assert!(send(&create).is_err());
    let list = browse(&path, &stop)?;
    let item = &list["rows"][0];
    assert_eq!(item["name"], "Пример");
    assert_eq!(search(&path, "тест", &stop)?["rows"][0]["path"], path);
    let edit = json!({"op":"preview","action":"edit","path":path,"name":"Пример","kind":REG_DWORD,"value":"0x2a","stamp":item["stamp"]});
    let before = send(&edit)?;
    assert_eq!(before["before"]["text"], "Только тест");
    assert_eq!(before["after"]["text"], "42");
    let changed = apply(edit.clone())?;
    assert!(send(&edit).is_err());
    let undo = |id: &Value| json!({"op":"preview","action":"undo","id":id});
    assert!(send(&undo(&created["id"])).is_err());
    let current = k.read("Пример")?.unwrap();
    let deleted = apply(
        json!({"op":"preview","action":"delete","path":path,"name":"Пример","stamp":stamp(&current)}),
    )?;
    assert!(k.read("Пример")?.is_none());
    apply(undo(&deleted["id"]))?;
    assert_eq!(k.read("Пример")?, Some(current.clone()));
    let rollback = send(&undo(&changed["id"]))?;
    k.write("Пример", Some(&Raw::parse(REG_SZ, "Конфликт")?))?;
    assert!(send(&json!({"op":"apply","action":"undo","id":changed["id"],"token":rollback["token"],"confirm":"undo"})).is_err());
    assert_eq!(
        k.read("Пример")?.unwrap().text().as_deref(),
        Some("Конфликт")
    );
    k.write("Пример", Some(&current))?;
    apply(undo(&changed["id"]))?;
    assert_eq!(k.read("Пример")?, Some(Raw::parse(REG_SZ, "Только тест")?));
    apply(undo(&created["id"]))?;
    assert!(k.read("Пример")?.is_none());
    let doc = send(&json!({"op":"history"}))?;
    assert_eq!(doc["count"], 6);
    let bytes = std::fs::read(temp.path().join("changes.sqlite"))?;
    assert!(!bytes
        .windows(path.len())
        .any(|part| part == path.as_bytes()));
    assert!(send(
        &json!({"op":"preview","action":"create","path":"HKCU","name":"x","kind":1,"value":"x"})
    )
    .is_err());
    stop.store(true, Ordering::Release);
    assert!(search(&path, "x", &stop).is_err());
    Ok(())
}
