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
fn file_action_refresh_commits_before_the_operation_returns() -> R<()> {
    let d = tempfile::tempdir()?;
    let root = d.path().join("root");
    let db = d.path().join("index.sqlite");
    fs::create_dir_all(root.join("incoming"))?;
    build(&db, &root)?;

    let created = root.join("incoming/new.txt");
    fs::write(&created, b"fresh")?;
    let mut response = json!({});
    sync::after_files(&db, HashSet::from([root.join("incoming")]), &mut response);

    assert_eq!(response["index_updated"], true, "{response}");
    let c = storage::read(&db)?;
    assert!(search::resolve(&c, &created.display().to_string()).is_ok());
    assert_eq!(
        c.query_row(
            "SELECT action FROM change_log ORDER BY seq DESC LIMIT 1",
            [],
            |r| { r.get::<_, String>(0) }
        )?,
        "created"
    );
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

#[test]
fn offline_root_does_not_delay_independent_updates_or_split_a_move() -> R<()> {
    let d = tempfile::tempdir()?;
    let db = d.path().join("index.sqlite");
    let a = d.path().join("A");
    let b = d.path().join("B");
    let offline = d.path().join("offline");
    let dest = b.join("destination");
    let source = a.join("move.txt");
    let moved = dest.join("move.txt");
    let separate = b.join("new.txt");
    fs::create_dir(&a)?;
    fs::create_dir_all(&dest)?;
    fs::write(&source, b"moved")?;
    let roots = [a.display().to_string(), b.display().to_string()];
    scan::build(
        &db,
        &roots,
        false,
        &Settings::default(),
        &Control::default(),
    )?;
    let c = storage::read(&db)?;
    let exists = |p: &Path| search::resolve(&c, &p.display().to_string()).is_ok();
    let queue = storage::sibling(&db, ".updates");
    let lock = storage::Lease::writer(&db)?;
    fs::rename(&source, &moved)?;
    fs::write(&separate, b"new")?;
    for folders in [vec![a.clone(), dest.clone()], vec![b.clone()]] {
        let mut response = json!({});
        sync::after_files(&db, folders.into_iter().collect(), &mut response);
        assert_eq!(response["index_pending"], true, "{response}");
    }
    fs::rename(&a, &offline)?;
    drop(lock);
    let w = Watcher::new(db.clone(), Settings::default(), false, 300);
    wait_for(
        || exists(&separate) && w.status()["pending_files"] == true,
        "independent operation on the available root",
    );
    assert!(exists(&source) && !exists(&moved));
    assert_eq!(fs::read_dir(&queue)?.count(), 1);
    assert_eq!(
        search::entry(&c, search::resolve(&c, &roots[1])?)?["bytes"],
        3
    );
    drop(w);
    // The failed operation has to survive a restart. Only re-list parents,
    // never move a file again or repeat the already committed update.
    fs::rename(&offline, &a)?;
    let w = Watcher::new(db.clone(), Settings::default(), false, 300);
    wait_for(
        || exists(&moved) && !exists(&source) && fs::read_dir(&queue).unwrap().count() == 0,
        "reconnected root after restart",
    );
    wait_for(
        || w.status()["pending_files"] == false,
        "no pending changes",
    );
    assert_eq!(fs::read(&moved)?, b"moved");
    assert_eq!(
        search::entry(&c, search::resolve(&c, &roots[0])?)?["bytes"],
        0
    );
    assert_eq!(
        search::entry(&c, search::resolve(&c, &roots[1])?)?["bytes"],
        8
    );
    let created: i64 = c.query_row(
        "SELECT count(*) FROM change_log WHERE path=? AND action='created'",
        [separate.display().to_string()],
        |r| r.get(0),
    )?;
    assert_eq!(created, 1);
    drop(w);
    storage::check(&c, true)
}

#[test]
fn replaced_root_cannot_consume_the_entire_retry_batch() -> R<()> {
    let d = tempfile::tempdir()?;
    let db = d.path().join("index.sqlite");
    let a = d.path().join("disk");
    let b = d.path().join("disk-two");
    let detached = d.path().join("original");
    fs::create_dir(&a)?;
    fs::create_dir(&b)?;
    fs::write(a.join("old.txt"), b"old")?;
    let roots = [a.display().to_string(), b.display().to_string()];
    scan::build(
        &db,
        &roots,
        false,
        &Settings::default(),
        &Control::default(),
    )?;
    let c = storage::read(&db)?;
    let exists = |p: &Path| search::resolve(&c, &p.display().to_string()).is_ok();
    let queue = storage::sibling(&db, ".updates");
    fs::create_dir(&queue)?;
    let record = serde_json::to_vec(&[&a])?;
    for i in 0..130 {
        fs::write(queue.join(format!("folders-{i:03}.json")), &record)?;
    }
    fs::write(queue.join("folders-999.json"), serde_json::to_vec(&[&b])?)?;
    fs::write(a.join("returned.txt"), b"123")?;
    fs::rename(&a, &detached)?;
    fs::create_dir(&a)?;
    fs::write(a.join("other.txt"), b"different device")?;
    fs::write(b.join("ok.txt"), b"OK")?;
    let w = Watcher::new(db.clone(), Settings::default(), false, 300);
    wait_for(
        || exists(&b.join("ok.txt")) && w.status()["pending_files"] == true,
        "ready request after a full batch of disconnected ones",
    );
    assert!(exists(&a.join("old.txt")) && !exists(&a.join("other.txt")));
    assert_eq!(fs::read_dir(&queue)?.count(), 130);
    fs::rename(&a, d.path().join("replacement"))?;
    fs::rename(&detached, &a)?;
    // With monitoring disabled, the queue must recover on its own.
    let reconnected = Instant::now();
    wait_for(
        || exists(&a.join("returned.txt")) && w.status()["pending_files"] == false,
        "original identity and second batch",
    );
    assert_eq!(fs::read_dir(&queue)?.count(), 0);
    assert!(reconnected.elapsed() < Duration::from_secs(3));
    assert_eq!(w.status()["error"], "");
    let count: i64 = c.query_row(
        "SELECT count(*) FROM change_log WHERE action='created'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(count, 2);
    storage::check(&c, true)
}

#[test]
fn corrupt_request_does_not_block_other_file_operations() -> R<()> {
    let d = tempfile::tempdir()?;
    let root = d.path().join("root");
    let db = d.path().join("index.sqlite");
    fs::create_dir(&root)?;
    build(&db, &root)?;
    let dir = storage::sibling(&db, ".updates");
    fs::create_dir(&dir)?;
    fs::write(dir.join("folders-000.json"), b"[")?;
    fs::write(dir.join("folders-001.json"), serde_json::to_vec(&[&root])?)?;
    fs::write(root.join("ok.txt"), b"ok")?;
    let w = Watcher::new(db.clone(), Settings::default(), false, 300);
    let c = storage::read(&db)?;
    wait_for(|| w.status()["info"]["revision"] == 2, "recovered queue");
    assert!(w.status()["error"].as_str().unwrap().contains("очереди"));
    assert!(search::resolve(&c, &root.join("ok.txt").display().to_string()).is_ok());
    assert!(!dir.join("folders-001.json").exists());
    assert_eq!(fs::read(fs::read_dir(dir)?.next().unwrap()?.path())?, b"[");
    storage::check(&c, true)
}

#[cfg(windows)]
#[test]
fn clients_handover_and_follow_a_replaced_index() -> R<()> {
    let d = tempfile::tempdir()?;
    let db = d.path().join("index.sqlite");
    let first = d.path().join("first");
    let second = d.path().join("second");
    fs::create_dir(&first)?;
    fs::create_dir(&second)?;
    build(&db, &first)?;
    let primary = Watcher::new(db.clone(), Settings::default(), true, 300);
    wait_for(|| primary.status()["live_roots"] == 1, "primary watch");
    let secondary = Watcher::new(db.clone(), Settings::default(), true, 300);
    wait_for(|| secondary.status()["external"] == true, "observer");
    fs::write(first.join("file"), b"a")?;
    wait_for(
        || secondary.status()["info"]["revision"] == 2,
        "observer sees primary write",
    );
    drop(primary);
    wait_for(|| secondary.status()["live_roots"] == 1, "client takeover");
    let old = secondary.status()["info"]["generation"].clone();
    let stage = d.path().join("stage.sqlite");
    build(&stage, &second)?;
    {
        let _lease = storage::Lease::writer(&db)?;
        storage::publish(&stage, &db)?;
    }
    wait_for(
        || secondary.status()["info"]["generation"] != old,
        "published generation",
    );
    let target = second.join("new-root.txt");
    fs::write(&target, b"new")?;
    let c = storage::read(&db)?;
    wait_for(
        || search::resolve(&c, &target.display().to_string()).is_ok(),
        "replaced watch",
    );
    assert!(search::resolve(&c, &first.display().to_string()).is_err());
    storage::check(&c, true)
}

#[cfg(windows)]
#[test]
fn v3_index_without_generation_uses_native_notifications() -> R<()> {
    let d = tempfile::tempdir()?;
    let db = d.path().join("index.sqlite");
    let root = d.path().join("legacy");
    fs::create_dir(&root)?;
    build(&db, &root)?;
    storage::write(&db)?.execute_batch("DROP TABLE si_index_generation")?;
    let w = Watcher::new(db.clone(), Settings::default(), true, 300);
    wait_for(|| w.status()["live_roots"] == 1, "legacy watch");
    let target = root.join("new.txt");
    fs::write(&target, b"legacy")?;
    let c = storage::read(&db)?;
    wait_for(
        || search::resolve(&c, &target.display().to_string()).is_ok(),
        "legacy write",
    );
    storage::check(&c, true)
}

#[cfg(windows)]
#[test]
fn paused_rebuild_keeps_current_index_live_and_replays_before_publish() -> R<()> {
    use system_indexer::monitor::{self, Request, Task};
    let d = tempfile::tempdir()?;
    let db = d.path().join("index.sqlite");
    let root = d.path().join("root");
    fs::create_dir(&root)?;
    for i in 0..128 {
        fs::create_dir(root.join(format!("d{i}")))?;
    }
    build(&db, &root)?;
    let settings = Settings {
        rules: root.join("exclude").display().to_string(),
        ..Settings::default()
    };
    let w = Watcher::new(db.clone(), settings.clone(), true, 300);
    wait_for(
        || w.status()["live_roots"] == 1 && w.status()["busy"] == false,
        "initial watch",
    );
    let original = w.status()["info"]["generation"].clone();
    let c = storage::read(&db)?;
    let present = |p: &Path| search::resolve(&c, &p.display().to_string()).is_ok();
    w.request(Request {
        task: Task::Scan,
        roots: vec![root.display().to_string()],
        settings,
    })?;
    let start = Instant::now();
    while w.status()["task"] != "scan" {
        assert!(start.elapsed() < Duration::from_secs(3));
        thread::yield_now()
    }
    w.control("pause")?;
    wait_for(
        || monitor::checkpoint(&db).is_file() && w.status()["paused"] == true,
        "paused rebuild",
    );
    assert!(storage::Lease::writer(&db).is_err());
    let first = root.join("new.txt");
    fs::write(&first, b"four")?;
    let mut res = json!({});
    sync::after_files(&db, HashSet::from([root.clone()]), &mut res);
    assert_eq!(res["index_updated"], true, "{res}");
    assert!(present(&first));
    let second = root.join("d7/external.txt");
    fs::write(&second, b"changed")?;
    wait_for(|| present(&second), "external update during pause");
    assert_eq!(w.status()["info"]["generation"], original);
    assert_eq!(w.status()["paused"], true);
    w.control("resume")?;
    wait_for(
        || w.status()["info"]["generation"] != original && w.status()["busy"] == false,
        "publish",
    );
    assert_eq!(w.status()["error"], "");
    assert!(present(&first) && present(&second));
    assert_eq!(
        search::entry(&c, search::resolve(&c, &root.display().to_string())?)?["bytes"],
        11
    );
    assert!(!monitor::checkpoint(&db).exists());
    storage::check(&c, true)
}

#[cfg(windows)]
#[test]
fn reattach_after_inaccessible_root_and_busy_database() -> R<()> {
    let d = tempfile::tempdir()?;
    let a = d.path().join("A");
    let b = d.path().join("B");
    let unplugged = d.path().join("unplugged");
    let db = d.path().join("index.sqlite");
    fs::create_dir(&a)?;
    fs::create_dir(&b)?;
    fs::write(a.join("known"), b"old")?;
    scan::build(
        &db,
        &[a.display().to_string(), b.display().to_string()],
        false,
        &Settings::default(),
        &Control::default(),
    )?;
    let watcher = Watcher::new(db.clone(), Settings::default(), true, 300);
    wait_for(|| watcher.status()["live_roots"] == 2, "both subscriptions");
    let second = Watcher::new(db.clone(), Settings::default(), true, 300);
    wait_for(|| second.status()["external"] == true, "monitor lease");
    let c = storage::read(&db)?;
    let exists = |p: &Path| search::resolve(&c, &p.display().to_string()).is_ok();
    fs::rename(&a, &unplugged)?;
    fs::create_dir(&a)?;
    fs::write(a.join("other-device"), b"other")?;
    wait_for(|| watcher.status()["live_roots"] == 1, "reject replacement");
    let writer = storage::write(&db)?;
    writer.execute_batch("BEGIN IMMEDIATE")?;
    fs::write(b.join("live"), b"new")?;
    thread::sleep(Duration::from_millis(180));
    assert!(!exists(&b.join("live")));
    writer.execute_batch("COMMIT")?;
    wait_for(|| exists(&b.join("live")), "independent live root");
    assert!(exists(&a.join("known")) && !exists(&a.join("other-device")));
    fs::write(unplugged.join("returned"), b"restored")?;
    fs::rename(&a, d.path().join("foreign"))?;
    fs::rename(&unplugged, &a)?;
    wait_for(
        || watcher.status()["live_roots"] == 2 && exists(&a.join("returned")),
        "reconnect",
    );
    assert!(exists(&a.join("known")) && !exists(&a.join("other-device")));
    let count: i64 = c.query_row(
        "SELECT count(*) FROM change_log WHERE action='created'",
        [],
        |r| r.get(0),
    )?;
    assert_eq!(count, 2);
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
