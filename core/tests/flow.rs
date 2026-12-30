use rusqlite::Connection;
use serde_json::json;
use std::{fs, path::Path};
use system_indexer::{
    scan::{build, Control, Settings},
    search::{changes, entry, find, resolve, status, Filter},
    storage, sync, R,
};
use tempfile::tempdir;
fn total(c: &Connection, path: &Path) -> i64 {
    let id = resolve(c, &path.to_string_lossy()).unwrap();
    entry(c, id).unwrap()["bytes"].as_i64().unwrap()
}
fn names(c: &Connection, query: &str) -> Vec<String> {
    let f = Filter::parse(c, &json!({"name":query})).unwrap();
    find(c, &f, 0, 50).unwrap()["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap().to_string())
        .collect()
}
fn verify(c: &Connection) -> R<()> {
    storage::check(c, false)?;
    let bad:i64=c.query_row("SELECT count(*) FROM directory_totals d LEFT JOIN entries e ON d.id=e.id WHERE e.id IS NULL OR e.kind<>1 OR d.total<>(SELECT coalesce(sum(coalesce(t.total,x.bytes)),0) FROM entries x LEFT JOIN directory_totals t ON t.id=x.id WHERE x.parent=d.id)",[],|r|r.get(0))?;
    assert_eq!(bad, 0);
    let n: i64 = c.query_row(
        "SELECT count(*) FROM entries WHERE kind=1 AND id NOT IN (SELECT id FROM directory_totals)",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(n, 0);
    let n:i64=c.query_row("SELECT count(*) FROM volume_stats v WHERE v.files<>(SELECT count(*) FROM entries e WHERE e.volume=v.volume AND e.kind=0) OR v.dirs<>(SELECT count(*) FROM entries e WHERE e.volume=v.volume AND e.kind=1) OR v.bytes<>(SELECT coalesce(sum(bytes),0) FROM entries e WHERE e.volume=v.volume)",[],|r|r.get(0))?;
    assert_eq!(n, 0);
    let n:i64=c.query_row("SELECT count(*) FROM (SELECT volume,identities,allocated_known,unknown FROM volume_physical_stats WHERE identities<>0 EXCEPT SELECT volume,count(*),coalesce(sum(a),0),count(*)-count(a) FROM (SELECT volume,CASE WHEN count(allocated)=count(*) AND min(allocated)=max(allocated) THEN max(allocated) END a FROM entries WHERE kind=0 GROUP BY volume,coalesce(file_id,'row:'||id)) GROUP BY volume)",[],|r|r.get(0))?;
    assert_eq!(n, 0);
    Ok(())
}
#[test]
fn monitor_actual_disk_and_metadata() -> R<()> {
    let dir = tempdir()?;
    let root = dir.path().join("Сканер");
    let sub = root.join("ДОКУМЕНТЫ");
    fs::create_dir_all(&sub)?;
    fs::create_dir(root.join("hide"))?;
    fs::create_dir(root.join("hide-not"))?;
    fs::write(root.join("hide/skip.txt"), b"not indexed")?;
    fs::write(root.join("hide-not/show.txt"), b"data")?;
    let db = root.join("files.sqlite");
    let config = Settings {
        rules: root.join("hide").to_string_lossy().into_owned(),
        ..Default::default()
    };
    let ctl = Control::default();
    fs::write(sub.join("ОтЧЁТ 100%.pdf"), b"123")?;
    build(
        &db,
        &[
            root.to_string_lossy().to_string(),
            sub.to_string_lossy().to_string(),
        ],
        false,
        &config,
        &ctl,
    )?;
    let c = storage::read(&db)?;
    verify(&c)?;
    assert_eq!(total(&c, &root), 7);
    assert_eq!(names(&c, "отчёт"), ["ОтЧЁТ 100%.pdf"]);
    assert_eq!(names(&c, "*.txt"), ["show.txt"]);
    assert_eq!(names(&c, "*.sqlite*").len(), 0);
    assert_eq!(names(&c, "100%"), ["ОтЧЁТ 100%.pdf"]);
    let f = Filter::parse(
        &c,
        &json!({"under":sub.to_string_lossy(),"name":"?тЧЁТ*","kind":0,"min":3,"max":3}),
    )?;
    assert_eq!(find(&c, &f, 0, 30)?["rows"].as_array().unwrap().len(), 1);
    let old_id = resolve(&c, &sub.join("отчёт 100%.pdf").to_string_lossy())?;
    let refresh = || sync::refresh(&db, &config, false, &ctl);
    let first = refresh()?;
    if cfg!(windows) && first.journal == 1 {
        assert_eq!(first.full, 0)
    }
    let a = sub.join("Ведомость.PDF");
    fs::rename(sub.join("ОтЧЁТ 100%.pdf"), &a)?;
    fs::write(&a, b"123456")?;
    fs::create_dir_all(root.join("new/level2"))?;
    fs::write(root.join("new/level2/inside.txt"), b"ZZ")?;
    fs::remove_file(root.join("hide-not/show.txt"))?;
    let result = refresh()?;
    eprintln!("refresh {}", result.value());
    assert_eq!(resolve(&c, &a.to_string_lossy())?, old_id);
    assert!(names(&c, "отчёт").is_empty());
    assert_eq!(names(&c, "ВЕДОМОСТЬ"), ["Ведомость.PDF"]);
    assert_eq!(names(&c, "*.txt"), ["inside.txt"]);
    assert_eq!(total(&c, &root), 8);
    verify(&c)?;
    fs::rename(root.join("new"), sub.join("relocated"))?;
    fs::write(sub.join("relocated/level2/inside.txt"), b"changed")?;
    refresh()?;
    verify(&c)?;
    assert_eq!(total(&c, &root), 13);
    assert_eq!(total(&c, &sub), 13);
    fs::hard_link(&a, root.join("alias.bin"))?;
    refresh()?;
    verify(&c)?;
    assert_eq!(total(&c, &root), 19);
    fs::write(&a, b"abcde")?;
    refresh()?;
    verify(&c)?;
    assert_eq!(total(&c, &root), 17);
    fs::remove_dir_all(sub.join("relocated"))?;
    refresh()?;
    verify(&c)?;
    assert_eq!(total(&c, &root), 10);
    assert!(changes(&c, 0, 200, 0)?["rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v["action"] == "renamed"));
    assert_eq!(status(&c)?["schema_version"], 3);
    assert_eq!(refresh()?.changed, 0);
    Ok(())
}
#[test]
fn checkpoint_and_cancel() -> R<()> {
    let dir = tempdir()?;
    let root = dir.path().join("files");
    fs::create_dir(&root)?;
    fs::write(root.join("file.bin"), b"ok")?;
    let db = dir.path().join("db.sqlite");
    let ctl = Control::default();
    ctl.cancel();
    let s = Settings::default();
    assert!(build(&db, &[root.to_string_lossy().to_string()], false, &s, &ctl).is_err());
    assert_eq!(
        storage::read(&db)?.query_row("SELECT status FROM scan_state", [], |r| r
            .get::<_, String>(0))?,
        "cancelled"
    );
    build(&db, &[], true, &s, &Control::default())?;
    assert!(build(&db, &[], true, &s, &Control::default()).is_err());
    assert_eq!(total(&storage::read(&db)?, &root), 2);
    Ok(())
}
#[test]
fn legacy_copy_and_exclusive_writer() -> R<()> {
    let d = tempdir()?;
    let db = d.path().join("old.sqlite");
    let dest = d.path().join("new.sqlite");
    let c = Connection::open(&db)?;
    c.execute_batch(system_indexer::SCHEMA)?;
    c.execute_batch("INSERT INTO volumes VALUES(1,'C:');INSERT INTO entries(id,volume,name,kind,bytes) VALUES(1,1,'C:',1,0);
        INSERT INTO entries(id,volume,parent,name,kind,bytes) VALUES(2,1,1,'ТЕСТ-файл',0,8);UPDATE scan_state SET status='complete';PRAGMA user_version=0;")?;
    assert_eq!(names(&c, "тест"), ["ТЕСТ-файл"]);
    storage::migrate(&db, &dest)?;
    assert!(storage::migrate(&db, &dest).is_err());
    let old = storage::read(&db)?;
    assert_eq!(storage::validate(&old)?, 0);
    let new = storage::read(&dest)?;
    assert_eq!(storage::validate(&new)?, 3);
    assert_eq!(names(&new, "тест"), ["ТЕСТ-файл"]);
    let _guard = storage::Lease::writer(&db)?;
    assert!(storage::Lease::writer(&db).is_err());
    Ok(())
}
