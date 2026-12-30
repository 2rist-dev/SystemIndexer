use serde_json::json;
use std::{
    collections::HashSet,
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};
use system_indexer::{
    monitor::Watcher,
    scan::{self, Control, Settings},
    search, storage, sync, R,
};

fn wait_for(mut ready: impl FnMut() -> bool, label: &str) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(5), "timeout: {label}");
        thread::sleep(Duration::from_millis(12));
    }
    eprintln!("{label}: {} ms", start.elapsed().as_millis());
}
fn build(db: &Path, root: &Path) -> R<()> {
    scan::build(
        db,
        &[root.display().to_string()],
        false,
        &Settings {
            rules: root.join("exclude").display().to_string(),
            ..Settings::default()
        },
        &Control::default(),
    )?;
    Ok(())
}
#[test]
fn targeted_updates_are_atomic_and_leave_other_changes_for_usn() -> R<()> {
    let d = tempfile::tempdir()?;
    let root = d.path().join("root");
    let db = d.path().join("index.sqlite");
    let a = root.join("one");
    let b = root.join("two");
    let third = root.join("three");
    for p in [&a, &b, &third, &root.join("exclude")] {
        fs::create_dir_all(p)?
    }
    let name = "Договор №1.doc";
    fs::write(a.join(name), b"ABC")?;
    build(&db, &root)?;
    let c = storage::read(&db)?;
    let lookup = |p: &Path| search::resolve(&c, &p.display().to_string());
    let revision = || {
        c.query_row("SELECT revision FROM index_meta", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
    };
    let cursor = || {
        c.query_row("SELECT max(start_usn) FROM journal_checkpoint", [], |r| {
            r.get::<_, Option<i64>>(0)
        })
        .unwrap()
    };
    let prev = revision();
    let usn = cursor();
    fs::rename(a.join(name), b.join("Контракт.doc"))?;
    fs::write(third.join("other.bin"), b"DEF")?;
    fs::write(root.join("exclude/secret.txt"), b"GHI")?;
    let folders = [
        a.clone(),
        a.clone(),
        b.clone(),
        root.join("exclude"),
        d.path().to_owned(),
    ];
    let ctl = Control::default();
    let stats = sync::refresh_folders(&db, &folders, &ctl)?.unwrap();
    assert_eq!(stats.full, 0);
    assert_eq!(stats.visited, 2);
    assert_eq!(cursor(), usn);
    assert_eq!(revision(), prev + 1);
    assert!(lookup(&a.join(name)).is_err());
    assert!(lookup(&third.join("other.bin")).is_err());
    assert!(lookup(&root.join("exclude")).is_err());
    assert_eq!(search::entry(&c, lookup(&b)?)?["bytes"], 3);
    assert_eq!(search::entry(&c, lookup(&a)?)?["bytes"], 0);
    let f = search::Filter::parse(&c, &json!({"name":"контракт"}))?;
    assert_eq!(
        search::find(&c, &f, 0, 5)?["rows"][0]["name"],
        "Контракт.doc"
    );
    sync::refresh_folders(&db, &folders, &ctl)?;
    assert_eq!(revision(), prev + 1);
    let deep = a.join("level1/level2");
    fs::create_dir_all(&deep)?;
    fs::write(deep.join("inside.txt"), b"12345")?;
    sync::refresh_folders(&db, std::slice::from_ref(&deep), &ctl)?;
    assert_eq!(search::entry(&c, lookup(&a)?)?["bytes"], 5);
    fs::remove_dir_all(a.join("level1"))?;
    sync::refresh_folders(&db, &[deep], &ctl)?;
    assert_eq!(search::entry(&c, lookup(&a)?)?["bytes"], 0);
    sync::refresh(&db, &Settings::default(), false, &ctl)?;
    assert!(lookup(&third.join("other.bin")).is_ok());
    assert_eq!(search::entry(&c, lookup(&root)?)?["bytes"], 6);
    storage::check(&c, true)
}
#[test]
fn busy_writer_and_restart_preserve_updates_even_if_monitoring_off() -> R<()> {
    let d = tempfile::tempdir()?;
    let db = d.path().join("index.sqlite");
    let root = d.path().join("root");
    fs::create_dir_all(&root)?;
    build(&db, &root)?;
    let lock = storage::Lease::writer(&db)?;
    let mut response = json!({});
    let p = root.join("added.txt");
    fs::write(&p, b"file")?;
    sync::after_files(&db, HashSet::from([root.clone()]), &mut response);
    assert_eq!(response["index_pending"], true);
    let c = storage::read(&db)?;
    let contains = || search::resolve(&c, &p.display().to_string()).is_ok();
    assert!(!contains());
    let w = Watcher::new(db.clone(), Settings::default(), false, 300);
    wait_for(|| w.status()["pending_files"] == true, "persistent queue");
    drop(w);
    drop(lock);
    let w = Watcher::new(db.clone(), Settings::default(), false, 300);
    wait_for(contains, "retry on restart");
    wait_for(
        || w.status()["pending_files"] == false && w.status()["info"]["revision"] == 2,
        "queue drained",
    );
    assert_eq!(fs::read_dir(storage::sibling(&db, ".updates"))?.count(), 0);
    storage::check(&c, true)
}

#[cfg(windows)]
#[test]
fn external_changes_are_visible_before_the_five_minute_poll() -> R<()> {
    let d = tempfile::tempdir()?;
    let root = d.path().join("indexed");
    let db = root.join("index.sqlite");
    fs::create_dir_all(root.join("sub"))?;
    build(&db, &root)?;
    let w = Watcher::new(db.clone(), Settings::default(), true, 300);
    wait_for(|| w.status()["live_roots"] == 1, "native subscription");
    let c = storage::read(&db)?;
    let exists = |p: &Path| search::resolve(&c, &p.display().to_string()).is_ok();
    let p = root.join("Данные.dat");
    let q = root.join("sub/other.bin");
    fs::write(&p, b"1")?;
    wait_for(|| exists(&p), "create");
    fs::write(&p, b"123456789")?;
    wait_for(
        || {
            c.query_row(
                "SELECT bytes FROM entries WHERE name='Данные.dat'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .ok()
                == Some(9)
        },
        "resize",
    );
    fs::rename(&p, &q)?;
    wait_for(|| !exists(&p) && exists(&q), "move");
    fs::remove_file(&q)?;
    wait_for(|| !exists(&q), "delete");
    for i in 0..150 {
        fs::write(root.join("sub").join(format!("file-{i:03}.tmp")), b"x")?
    }
    wait_for(
        || {
            c.query_row("SELECT files FROM volume_stats", [], |r| r.get::<_, i64>(0))
                .ok()
                == Some(150)
        },
        "burst",
    );
    let last = w.status()["serial"].clone();
    thread::sleep(Duration::from_millis(440));
    assert!(
        w.status()["serial"].as_u64().unwrap() <= last.as_u64().unwrap() + 2,
        "database feedback loop"
    );
    assert_eq!(w.status()["task"], "folders");
    assert!(!exists(&db));
    w.configure(false, 300, Settings::default());
    wait_for(|| w.status()["live_roots"] == 0, "disable");
    fs::write(&p, b"off")?;
    thread::sleep(Duration::from_millis(350));
    assert!(!exists(&p));
    w.configure(true, 300, Settings::default());
    wait_for(|| exists(&p), "resume and catch up");
    storage::check(&c, true)
}
