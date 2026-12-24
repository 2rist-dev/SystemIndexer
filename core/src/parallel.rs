use super::*;
use std::{sync::{Arc,Mutex,mpsc,atomic::{AtomicBool,AtomicI64,Ordering}},thread,time::{Duration,Instant}};
struct Entry {id:i64,v:i64,parent:Option<i64>,name:String,kind:i64,bytes:i64,mtime:Option<i64>,attrs:i64,fid:Option<String>,allocated:Option<i64>}
enum Event {Entry(Entry),Error(i64,String,String)}
pub fn scan(db:&mut Connection,roots:Vec<String>,excluded:&Path)->R<()> {
 db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA cache_size=-32768;")?;db.execute_batch(SCHEMA)?;
 let mut jobs=std::collections::VecDeque::new();
 for root in roots {db.execute("INSERT INTO volumes(root) VALUES(?)",[&root])?;let v=db.last_insert_rowid();
 #[cfg(windows)] for mount in win::mounts(&root){db.execute("INSERT INTO mounts VALUES(?,?)",params![v,mount])?;}
 jobs.push_back((v,PathBuf::from(&root),None,root));}
 super::journal_checkpoint::capture(db)?;
 let jobs=Arc::new(Mutex::new(jobs));let pending=Arc::new(AtomicI64::new(jobs.lock().unwrap().len() as i64));let ids=Arc::new(AtomicI64::new(1));let stop=Arc::new(AtomicBool::new(false));let (send,recv)=mpsc::sync_channel(4096);
 let control=std::env::var_os("SI_CONTROL").map(PathBuf::from);let workers=std::env::var("SI_WORKERS").ok().and_then(|s|s.parse::<usize>().ok()).unwrap_or_else(||thread::available_parallelism().map(|n|n.get()).unwrap_or(4)).clamp(1,64);let batch_size=std::env::var("SI_BATCH").ok().and_then(|s|s.parse::<usize>().ok()).unwrap_or(4096).clamp(128,65536);let mut handles=Vec::new();
 for _ in 0..workers {let (jobs,pending,ids,stop,send,control,excluded)=(jobs.clone(),pending.clone(),ids.clone(),stop.clone(),send.clone(),control.clone(),excluded.to_owned());handles.push(thread::spawn(move||{
 loop {if stop.load(Ordering::Relaxed){break} if let Some(c)=&control {if c.join("cancel").exists(){stop.store(true,Ordering::Relaxed);break}if c.join("pause").exists(){thread::sleep(Duration::from_millis(80));continue}}
 let job=jobs.lock().unwrap().pop_front();let Some((v,p,parent,name))=job else {if pending.load(Ordering::Acquire)==0{break}thread::sleep(Duration::from_millis(5));continue};
 let skip=p==excluded||p==PathBuf::from(format!("{}-wal",excluded.display()))||p==PathBuf::from(format!("{}-shm",excluded.display()))||fs::canonicalize(&p).ok().as_deref()==Some(excluded.as_path());
 if !skip {match fs::symlink_metadata(&p){Err(e)=>{if send.send(Event::Error(v,p.to_string_lossy().into_owned(),e.to_string())).is_err(){break}},Ok(m)=>{let (attrs,reparse,fid,allocated)=metadata(&p,&m);let kind=if reparse{2}else if m.is_dir(){1}else{0};let id=ids.fetch_add(1,Ordering::Relaxed);let bytes=if kind==0{m.len() as i64}else{0};let mtime=m.modified().ok().and_then(|t|t.duration_since(UNIX_EPOCH).ok()).map(|t|t.as_secs() as i64);
 if send.send(Event::Entry(Entry{id,v,parent,name,kind,bytes,mtime,attrs,fid,allocated})).is_err(){break}
 if kind==1 {match fs::read_dir(&p){Ok(iter)=>for e in iter{if stop.load(Ordering::Relaxed){break}match e{Ok(e)=>{pending.fetch_add(1,Ordering::Release);jobs.lock().unwrap().push_back((v,e.path(),Some(id),e.file_name().to_string_lossy().into_owned()));},Err(e)=>{let _=send.send(Event::Error(v,p.to_string_lossy().into_owned(),e.to_string()));}}},Err(e)=>{let _=send.send(Event::Error(v,p.to_string_lossy().into_owned(),e.to_string()));}}}
 }}}pending.fetch_sub(1,Ordering::Release);
 }}));}drop(send);
 let start=Instant::now();let mut last=Instant::now();let(mut files,mut dirs,mut errors,mut bytes,mut batch)=(0u64,0u64,0u64,0u64,0usize);let mut tx=db.transaction()?;
 loop {match recv.recv_timeout(Duration::from_millis(200)){Ok(Event::Entry(e))=>{tx.execute("INSERT INTO entries(id,volume,parent,name,kind,bytes,mtime,attrs,file_id,allocated) VALUES(?,?,?,?,?,?,?,?,?,?)",params![e.id,e.v,e.parent,e.name,e.kind,e.bytes,e.mtime,e.attrs,e.fid,e.allocated])?;if e.kind==0{files+=1;bytes+=e.bytes as u64}else if e.kind==1{dirs+=1}batch+=1},Ok(Event::Error(v,p,m))=>{tx.execute("INSERT INTO errors VALUES(?,?,?)",params![v,p,m])?;errors+=1;batch+=1},Err(mpsc::RecvTimeoutError::Timeout)=>{},Err(mpsc::RecvTimeoutError::Disconnected)=>break}
 if batch>=batch_size||last.elapsed()>=Duration::from_secs(1){tx.commit()?;tx=db.transaction()?;batch=0;last=Instant::now();if let Some(c)=&control{let _=fs::write(c.join("progress"),format!("{files},{dirs},{errors},{bytes},{}",start.elapsed().as_secs()));}}
 }tx.commit()?;for h in handles{if h.join().is_err(){return Err("worker panic".into())}}
 finalize(db)?;
 let status=if stop.load(Ordering::Relaxed){"cancelled"}else{"complete"};db.execute("UPDATE scan_state SET status=?",[status])?;if let Some(c)=control{let _=fs::write(c.join("progress"),format!("{files},{dirs},{errors},{bytes},{}",start.elapsed().as_secs()));}Ok(())
}

pub fn finalize(db:&mut Connection)->R<()> {
 // Traverse from roots, not by numeric ID: moved directories may have newer parents.
 db.execute_batch("CREATE INDEX IF NOT EXISTS parent_idx ON entries(parent); CREATE INDEX IF NOT EXISTS name_idx ON entries(name COLLATE NOCASE); CREATE INDEX IF NOT EXISTS identity_idx ON entries(volume,file_id) WHERE file_id IS NOT NULL;")?;
 let tx=db.transaction()?;
 let invalid:i64=tx.query_row("SELECT count(*) FROM entries e LEFT JOIN entries p ON p.id=e.parent WHERE e.parent IS NOT NULL AND (p.id IS NULL OR p.kind<>1 OR p.volume<>e.volume)",[],|r|r.get(0))?;
 if invalid!=0{return Err("Invalid parent relation".into())}
 tx.execute_batch("CREATE TEMP TABLE rollup(id INTEGER PRIMARY KEY,parent INTEGER,total INTEGER,depth INTEGER); WITH RECURSIVE tree(id,parent,total,depth) AS (SELECT id,parent,CASE WHEN kind=0 THEN bytes ELSE 0 END,0 FROM entries WHERE parent IS NULL UNION ALL SELECT e.id,e.parent,CASE WHEN e.kind=0 THEN e.bytes ELSE 0 END,t.depth+1 FROM entries e JOIN tree t ON e.parent=t.id) INSERT INTO rollup SELECT * FROM tree;")?;
 let missing:i64=tx.query_row("SELECT (SELECT count(*) FROM entries)-(SELECT count(*) FROM rollup)",[],|r|r.get(0))?;
 if missing!=0{return Err("Cycle or unreachable entry".into())}
 {let mut read=tx.prepare("SELECT id,parent FROM rollup ORDER BY depth DESC")?;let mut add=tx.prepare("UPDATE rollup SET total=total+(SELECT total FROM rollup WHERE id=?1) WHERE id=?2")?;let mut rs=read.query([])?;while let Some(r)=rs.next()?{let id:i64=r.get(0)?;if let Some(parent)=r.get::<_,Option<i64>>(1)?{add.execute(params![id,parent])?;}}}
 tx.execute_batch("DROP TABLE IF EXISTS directory_totals; CREATE TABLE directory_totals(id INTEGER PRIMARY KEY,total INTEGER NOT NULL); INSERT INTO directory_totals SELECT e.id,r.total FROM entries e JOIN rollup r ON r.id=e.id WHERE e.kind=1; DROP TABLE rollup;")?;tx.commit()?;
 super::upgrade::rebuild(db)?;Ok(())
}
