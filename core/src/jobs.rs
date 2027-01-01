//! A bounded session-local queue. All operations open their own SQLite
//! connection; the JSON-RPC thread can answer searches while a job is running.
use crate::{
    monitor,
    scan::{Control, Settings, Stats},
    storage, sync,
    volumes::DatabaseCatalog,
    R,
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const CAPACITY: usize = 8;
const HISTORY: usize = 24;

struct Job {
    id: String,
    name: String,
    args: Value,
    control: Control,
    created: u64,
    started: Option<u64>,
    finished: Option<u64>,
    outcome: Option<Result<Value, String>>,
}
impl Job {
    fn status(&self, result: bool) -> Value {
        let state = match &self.outcome {
            Some(Ok(_)) => "completed",
            Some(Err(_)) if self.control.cancelled() => "cancelled",
            Some(Err(_)) => "failed",
            None if self.control.cancelled() => "cancelling",
            None if self.control.paused() => "paused",
            None if self.started.is_some() => "running",
            None => "queued",
        };
        let mut v = json!({"job_id":self.id,"operation":self.name,"state":state,"created_at":self.created,
            "started_at":self.started,"finished_at":self.finished,"done":self.finished.is_some(),"progress":self.control.status().value()});
        match &self.outcome {
            Some(Ok(data)) if result => {
                let mut data = data.clone();
                if self.name.starts_with("cleaner_") {
                    data["job_id"] = json!(self.id);
                }
                v["result"] = data
            }
            Some(Err(e)) => v["error"] = json!(e),
            _ => (),
        }
        v
    }
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    closed: bool,
    serial: u64,
}
type Shared = Arc<(Mutex<Queue>, Condvar)>;
pub struct Jobs {
    table: Shared,
    worker: Option<thread::JoinHandle<()>>,
}
impl Jobs {
    pub fn new(db: PathBuf, full: bool) -> Self {
        let table = Shared::default();
        let worker = table.clone();
        Self {
            table,
            worker: Some(thread::spawn(move || work(worker, db, full))),
        }
    }
    pub fn schedule(&self, name: &str, args: Value, paused: bool) -> R<Value> {
        let (table, wake) = &*self.table;
        let mut q = table.lock().unwrap_or_else(|e| e.into_inner());
        if q.closed || self.worker.as_ref().is_none_or(|w| w.is_finished()) {
            return Err("Очередь остановлена".into());
        }
        if q.jobs.iter().filter(|j| j.outcome.is_none()).count() >= CAPACITY {
            return Err("Очередь заполнена. Дождитесь завершения задания или отмените его.".into());
        }
        while q.jobs.len() >= HISTORY {
            let n = q
                .jobs
                .iter()
                .position(|j| j.outcome.is_some())
                .ok_or("Очередь заполнена")?;
            q.jobs.remove(n);
        }
        q.serial += 1;
        let id = format!(
            "j-{:x}-{:x}-{:x}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
            q.serial
        );
        let job = Job {
            id,
            name: name.to_owned(),
            args,
            control: Control::default(),
            created: monitor::now(),
            started: None,
            finished: None,
            outcome: None,
        };
        job.control.set_paused(paused);
        let mut state = job.status(false);
        state["queued"] = json!(true);
        q.jobs.push_back(job);
        wake.notify_one();
        Ok(state)
    }
    pub fn action(&self, method: &str, args: &Value) -> R<Value> {
        let (table, wake) = &*self.table;
        let mut q = table.lock().unwrap_or_else(|e| e.into_inner());
        if method == "job_list" {
            return Ok(
                json!({"jobs":q.jobs.iter().rev().map(|j|j.status(false)).collect::<Vec<_>>(),"capacity":CAPACITY,"max_history":HISTORY}),
            );
        }
        let j = q
            .jobs
            .iter_mut()
            .find(|j| j.id == args["job_id"].as_str().unwrap_or_default())
            .ok_or("Неизвестное или устаревшее задание")?;
        if j.outcome.is_none() && !j.control.cancelled() {
            match method {
                "job_pause" => j.control.set_paused(true),
                "job_resume" => j.control.set_paused(false),
                "job_cancel" => {
                    j.control.cancel();
                    if j.started.is_none() {
                        j.outcome = Some(Err("Отменено до запуска".into()));
                        j.finished = Some(monitor::now());
                    }
                }
                _ => (),
            }
            wake.notify_one();
        }
        Ok(j.status(method == "job_result"))
    }
}
impl Drop for Jobs {
    fn drop(&mut self) {
        let (table, wake) = &*self.table;
        {
            let mut q = table.lock().unwrap_or_else(|e| e.into_inner());
            q.closed = true;
            for j in &q.jobs {
                if j.outcome.is_none() {
                    j.control.cancel()
                }
            }
            wake.notify_all();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
fn work(shared: Shared, db: PathBuf, full: bool) {
    let (table, wake) = &*shared;
    loop {
        let (id, name, args, control) = {
            let mut q = table.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if q.closed {
                    return;
                }
                if let Some(j) = q
                    .jobs
                    .iter_mut()
                    .find(|j| j.started.is_none() && j.outcome.is_none() && !j.control.paused())
                {
                    j.started = Some(monitor::now());
                    break (
                        j.id.clone(),
                        j.name.clone(),
                        j.args.clone(),
                        j.control.clone(),
                    );
                }
                q = wake.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        };
        let start = Instant::now();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| loop {
            match perform(&db, full, &name, &args, &control) {
                Ok(v) => break Ok(v),
                Err(e)
                    if e.to_string()
                        .contains("База уже обновляется другим процессом")
                        && start.elapsed() < Duration::from_secs(10)
                        && !control.cancelled() =>
                {
                    thread::sleep(Duration::from_millis(100))
                }
                Err(e) => break Err(e.to_string()),
            }
        }))
        .unwrap_or_else(|_| Err("Рабочий поток прервался".into()));
        let mut q = table.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(job) = q.jobs.iter_mut().find(|j| j.id == id) {
            let mut progress = control.status();
            progress.phase = if outcome.is_ok() {
                "complete"
            } else if control.cancelled() {
                "cancelled"
            } else {
                "failed"
            }
            .into();
            control.report(&mut progress, start);
            job.finished = Some(monitor::now());
            job.outcome = Some(outcome.and_then(|result| {
                if result.to_string().len() > 480 * 1024 {
                    Err("Слишком большой результат. Уменьшите limit.".into())
                } else {
                    Ok(result)
                }
            }));
        }
    }
}
pub(crate) fn perform(db: &Path, full: bool, name: &str, args: &Value, ctl: &Control) -> R<Value> {
    let start = Instant::now();
    ctl.checkpoint()?;
    let mut progress = Stats {
        phase: name.into(),
        ..Default::default()
    };
    ctl.report(&mut progress, start);
    if name.starts_with("cleaner_") {
        return crate::cleaner::dispatch(db, name, args, full, ctl);
    }
    match name {
        "refresh_paths" if full => return crate::mcp::refresh_paths(db, args, ctl),
        "refresh_index" if full => {
            if let Some(path) = args["path"].as_str() {
                return Ok(sync::refresh_subtree(db, std::path::Path::new(path), ctl)?.value());
            }
            return Ok(sync::refresh(
                db,
                &Settings::default(),
                args["full"].as_bool().unwrap_or(false),
                ctl,
            )?
            .value());
        }
        "maintain_database" if full => return crate::mcp::maintain_database(db, args, ctl),
        "backup_database" if full => {
            let src = storage::read(db)?;
            let dest = storage::backup_path(db, "mcp")?;
            if args["include_volumes"] == true && storage::exists(&src, "si_generation")? {
                return DatabaseCatalog::from_connection(db, &src)?.backup_set(&dest, ctl);
            }
            storage::snapshot_controlled(&src, &dest, ctl)?;
            return Ok(json!({"path":dest,"bytes":std::fs::metadata(&dest)?.len()}));
        }
        "migrate_database" if full => {
            let dest = storage::backup_path(db, "migrated")?;
            storage::migrate_controlled(db, &dest, ctl)?;
            return Ok(
                json!({"path":dest,"schema_version":storage::VERSION,"source_unchanged":true}),
            );
        }
        "check_catalog" => return DatabaseCatalog::open(db)?.check(ctl),
        _ => (),
    }
    let mut c = storage::read(db)?;
    ctl.install(&mut c)?;
    c.execute_batch("BEGIN")?;
    match name {
        "diagnostics_report" => crate::mcp::diagnostics_report(db, &c, args),
        _ => Err("Недоступная операция задания".into()),
    }
}
