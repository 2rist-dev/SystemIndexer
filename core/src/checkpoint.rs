use super::*;
use std::time::{Duration,Instant};
// Each directory and its child jobs are committed together. Interrupted transactions replay.
pub fn scan(db:&mut Connection,roots:Vec<String>,excluded:&Path,resume:bool)->R<()> {
 db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA cache_size=-32768;")?;
 let rules=std::env::var("SI_EXCLUDE").unwrap_or_default();
 if !resume {
  let tx=db.transaction()?;tx.execute_batch(SCHEMA)?;
  tx.execute_batch("CREATE TABLE scan_queue(id INTEGER PRIMARY KEY,volume INTEGER,path TEXT,parent INTEGER,name TEXT); CREATE TABLE scan_config(rules TEXT);")?;
  tx.execute("INSERT INTO scan_config VALUES(?)",[&rules])?;
  for root in roots {tx.execute("INSERT INTO volumes(root) VALUES(?)",[&root])?;let v=tx.last_insert_rowid();
   #[cfg(windows)] for mount in win::mounts(&root){tx.execute("INSERT INTO mounts VALUES(?,?)",params![v,mount])?;}
   tx.execute("INSERT INTO scan_queue(volume,path,parent,name) VALUES(?,?,NULL,?)",params![v,root,root])?;
  }tx.commit()?;
 } else {let saved:String=db.query_row("SELECT rules FROM scan_config",[],|r|r.get(0))?;if saved!=rules{return Err("Resume requires original exclusions".into())}}
 let control=std::env::var_os("SI_CONTROL").map(PathBuf::from);let start=Instant::now();let mut last=Instant::now();
 let (mut files,mut dirs,mut bytes):(i64,i64,i64)=db.query_row("SELECT count(CASE WHEN kind=0 THEN 1 END),count(CASE WHEN kind=1 THEN 1 END),coalesce(sum(bytes),0) FROM entries",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
 let mut errors:i64=db.query_row("SELECT count(*) FROM errors",[],|r|r.get(0))?;
 let batch=std::env::var("SI_BATCH").ok().and_then(|x|x.parse::<usize>().ok()).unwrap_or(4096).clamp(128,65536);
 db.execute("UPDATE scan_state SET status='running'",[])?;
 loop {
  if let Some(c)=&control {if c.join("cancel").exists(){db.execute("UPDATE scan_state SET status='cancelled'",[])?;return Ok(())}if c.join("pause").exists(){std::thread::sleep(Duration::from_millis(80));continue}}
  let tx=db.transaction()?;let mut processed=0;
  for _ in 0..batch {
   use rusqlite::OptionalExtension;
   let job=tx.query_row("SELECT id,volume,path,parent,name FROM scan_queue ORDER BY id LIMIT 1",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<i64>>(3)?,r.get::<_,String>(4)?))).optional()?;
   let Some((job,v,path,parent,name))=job else{break};processed+=1;let p=PathBuf::from(&path);
   let norm=|s:&str|s.replace('\\',"/").trim_end_matches('/').to_lowercase();let normalized=norm(&path);
   let target=std::env::var("SI_TARGET_DB").unwrap_or_default();let skip=(!target.is_empty()&&["","-wal","-shm","-journal"].iter().any(|s|normalized==norm(&format!("{target}{s}"))))||rules.lines().map(str::trim).filter(|s|!s.is_empty()).any(|s|{let r=norm(s);!r.is_empty()&&(normalized==r||normalized.starts_with(&(r+"/")))}) || ["","-wal","-shm","-journal"].iter().any(|s|normalized==norm(&format!("{}{s}",excluded.display())));
   if !skip {match fs::symlink_metadata(&p){Err(e)=>{tx.execute("INSERT INTO errors VALUES(?,?,?)",params![v,path,e.to_string()])?;errors+=1;},Ok(m)=>{
    let (attrs,reparse,fid,allocated)=metadata(&p,&m);let kind=if reparse{2}else if m.is_dir(){1}else{0};let size=if kind==0{m.len() as i64}else{0};let mtime=m.modified().ok().and_then(|t|t.duration_since(UNIX_EPOCH).ok()).map(|t|t.as_secs() as i64);
    tx.execute("INSERT INTO entries(volume,parent,name,kind,bytes,mtime,attrs,file_id,allocated) VALUES(?,?,?,?,?,?,?,?,?)",params![v,parent,name,kind,size,mtime,attrs,fid,allocated])?;let id=tx.last_insert_rowid();
    if kind==0{files+=1;bytes+=size;}else if kind==1{dirs+=1;match fs::read_dir(&p){Ok(iter)=>for e in iter{match e{Ok(e)=>{tx.execute("INSERT INTO scan_queue(volume,path,parent,name) VALUES(?,?,?,?)",params![v,e.path().to_string_lossy().as_ref(),id,e.file_name().to_string_lossy().as_ref()])?;},Err(e)=>{tx.execute("INSERT INTO errors VALUES(?,?,?)",params![v,path,e.to_string()])?;errors+=1;}}},Err(e)=>{tx.execute("INSERT INTO errors VALUES(?,?,?)",params![v,path,e.to_string()])?;errors+=1;}}}
   }}}
   tx.execute("DELETE FROM scan_queue WHERE id=?",[job])?;
   if last.elapsed()>=Duration::from_secs(1)||control.as_ref().map(|c|c.join("cancel").exists()||c.join("pause").exists()).unwrap_or(false){break}
  }tx.commit()?;last=Instant::now();if let Some(c)=&control{let _=fs::write(c.join("progress"),format!("{files},{dirs},{errors},{bytes},{}",start.elapsed().as_secs()));}if processed==0{break}
 }
 super::parallel::finalize(db)?;db.execute("UPDATE scan_state SET status='complete'",[])?;Ok(())
}
