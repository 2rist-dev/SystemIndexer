use super::*;
use rusqlite::OptionalExtension;
use std::collections::{HashMap,VecDeque};
// Work on a separate snapshot. Never modify the active database.
pub fn update(source:&Path,destination:&Path)->R<()> {
 match update_inner(source,destination,false) {
  Err(e) if e.to_string().starts_with("TARGETED_FALLBACK:") => {
   // The snapshot is ours; restart its queue without deleting the active database.
   let mut db=Connection::open(destination)?;
   let tx=db.transaction()?;
   tx.execute_batch("DELETE FROM incremental_queue; DELETE FROM incremental_targeted; DELETE FROM incremental_journal; INSERT INTO incremental_queue SELECT id,volume,name FROM entries WHERE parent IS NULL AND kind=1; DELETE FROM journal_checkpoint;")?;
   super::journal_checkpoint::capture(&tx)?;tx.commit()?;drop(db);
   update_inner(source,destination,true)
  },other=>other
 }
}
fn update_inner(source:&Path,destination:&Path,_fallback:bool)->R<()> {
 if source==destination || (destination.exists() && fs::canonicalize(source)?==fs::canonicalize(destination)?){return Err("Source and destination must differ".into())}
 let resume=destination.exists();
 if !resume {
 let src=Connection::open_with_flags(source,OpenFlags::SQLITE_OPEN_READ_ONLY)?;
 let status:String=src.query_row("SELECT status FROM scan_state",[],|r|r.get(0))?;
 if status!="complete"{return Err("Incomplete source".into())}
 src.execute("VACUUM INTO ?",[destination.to_str().ok_or("Invalid destination")?])?;
 drop(src);
 }
 let mut db=Connection::open(destination)?;
 db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; CREATE INDEX IF NOT EXISTS parent_idx ON entries(parent);")?;
 let rules=std::env::var("SI_EXCLUDE").unwrap_or_default();
 let saved:Option<String>=if db.query_row("SELECT count(*) FROM sqlite_master WHERE name='scan_config'",[],|r|r.get::<_,i64>(0))?>0 {db.query_row("SELECT rules FROM scan_config",[],|r|r.get(0)).optional()?}else{None};
 if saved.as_deref().unwrap_or("")!=rules{return Err("Exclusions changed; full scan required".into())}
 let mut queue:VecDeque<(i64,i64,PathBuf)>=VecDeque::new();
 if !resume {
 let roots:i64=db.query_row("SELECT count(*) FROM volumes",[],|r|r.get(0))?;
 {let mut q=db.prepare("SELECT id,volume,name FROM entries WHERE parent IS NULL AND kind=1")?;let rows=q.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,PathBuf::from(r.get::<_,String>(2)?))))?;for row in rows{queue.push_back(row?);}}
 if queue.len() as i64 != roots{return Err("Missing or unsupported volume root; full scan required".into())}
 queue.retain(|(_,v,path)| !super::journal_checkpoint::unchanged(&db,*v,&path.to_string_lossy()));
 let selected:Vec<i64>=queue.iter().map(|(_,v,_)|*v).collect();
 let mut targeted:Vec<(i64,Vec<(i64,i64,PathBuf)>,String,i64)>=Vec::new();
 #[cfg(windows)] if rules.is_empty(){for (_,v,path) in &queue {
  if let Ok((ids,journal,end))=super::journal_checkpoint::affected(&db,*v,&path.to_string_lossy()) {
   if !ids.is_empty(){let mut jobs=Vec::new();let mut valid=true;for id in ids {match directory_path(&db,id,*v){Ok(p)=>jobs.push((id,*v,p)),Err(_)=>{valid=false;break}}}if valid{targeted.push((*v,jobs,journal,end));}}
  }
 }}
 let full:Vec<i64>=selected.into_iter().filter(|v|!targeted.iter().any(|(t,_,_,_)|t==v)).collect();
 let tx=db.transaction()?;
 super::journal_checkpoint::capture_selected(&tx,Some(&full))?;
 tx.execute_batch("CREATE TABLE incremental_queue(parent INTEGER PRIMARY KEY,volume INTEGER,path TEXT); CREATE TABLE incremental_config(source TEXT,rules TEXT); CREATE TABLE IF NOT EXISTS incremental_targeted(volume INTEGER PRIMARY KEY); CREATE TABLE IF NOT EXISTS incremental_journal(volume INTEGER PRIMARY KEY,journal_id TEXT,start_usn INTEGER); DELETE FROM incremental_journal; DELETE FROM incremental_targeted; UPDATE scan_state SET status='running';")?;
 tx.execute("INSERT INTO incremental_config VALUES(?,?)",params![source.to_string_lossy().as_ref(),rules])?;
 for (parent,v,path) in queue {if full.contains(&v){tx.execute("INSERT INTO incremental_queue VALUES(?,?,?)",params![parent,v,path.to_string_lossy().as_ref()])?;}}
 for (v,jobs,journal,end) in targeted {tx.execute("INSERT INTO incremental_journal VALUES(?,?,?)",params![v,journal,end])?;tx.execute("INSERT INTO incremental_targeted VALUES(?)",[v])?;for (id,_,p) in jobs {tx.execute("INSERT INTO incremental_queue VALUES(?,?,?)",params![id,v,p.to_string_lossy().as_ref()])?;}}
 tx.commit()?;
 } else {
 db.execute_batch("CREATE TABLE IF NOT EXISTS incremental_targeted(volume INTEGER PRIMARY KEY); CREATE TABLE IF NOT EXISTS incremental_journal(volume INTEGER PRIMARY KEY,journal_id TEXT,start_usn INTEGER)")?;
 let config:(String,String)=db.query_row("SELECT source,rules FROM incremental_config",[],|r|Ok((r.get(0)?,r.get(1)?)))?;
 if config!=(source.to_string_lossy().into_owned(),rules.clone()){return Err("Incremental checkpoint configuration mismatch".into())}
 db.execute("UPDATE scan_state SET status='running'",[])?;
 }
 let control=std::env::var_os("SI_CONTROL").map(PathBuf::from);
 let norm=|p:&Path| {let s=p.to_string_lossy().replace('\\',"/"); if cfg!(windows){s.to_lowercase()}else{s}};
 let excluded=[source,destination].iter().flat_map(|p|["","-wal","-shm","-journal"].map(|s|norm(Path::new(&format!("{}{s}",p.display()))))).collect::<Vec<_>>();
 let mut changed=0u64;let mut removed=0u64;let mut visited=0u64;
 loop {
 let job=db.query_row("SELECT parent,volume,path FROM incremental_queue ORDER BY parent LIMIT 1",[],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,PathBuf::from(r.get::<_,String>(2)?)))).optional()?;
 let Some((parent,v,path))=job else{break};
  if let Some(c)=&control {while c.join("pause").exists()&&!c.join("cancel").exists(){std::thread::sleep(std::time::Duration::from_millis(80));}if c.join("cancel").exists(){db.execute("UPDATE scan_state SET status='cancelled'",[])?;return Ok(())}}
  // Fail closed on inaccessible directories: do not infer deletion from errors.
  if metadata(&path,&fs::symlink_metadata(&path)?).1{return Err("Directory replaced by reparse point".into())}
  let targeted=db.query_row("SELECT count(*) FROM incremental_targeted WHERE volume=?",[v],|r|r.get::<_,i64>(0))?!=0;
  let listing=match fs::read_dir(&path){Ok(x)=>x,Err(e) if targeted=>return Err(format!("TARGETED_FALLBACK: {e}").into()),Err(e)=>return Err(e.into())};
  let tx=db.transaction()?;
  let mut old=HashMap::new();
  {let mut q=tx.prepare("SELECT id,name,kind FROM entries WHERE parent=?")?;let rows=q.query_map([parent],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?)))?;for row in rows{let(id,name,kind)=row?;old.insert(name,(id,kind));}}
  for item in listing {let item=item?;let p=item.path();let name=item.file_name().to_string_lossy().into_owned();let n=norm(&p);if excluded.contains(&n)||rules.lines().map(str::trim).filter(|s|!s.is_empty()).any(|s|{let r=norm(Path::new(s));n==r||n.starts_with(&(r+"/"))}){continue}
   let m=fs::symlink_metadata(&p)?;let(attrs,reparse,fid,allocated)=metadata(&p,&m);let kind=if reparse{2}else if m.is_dir(){1}else{0};let bytes=if kind==0{m.len() as i64}else{0};let mtime=m.modified().ok().and_then(|t|t.duration_since(UNIX_EPOCH).ok()).map(|t|t.as_secs() as i64);
   if targeted && !matches!(old.get(&name),Some((_,k)) if *k==kind){return Err("TARGETED_FALLBACK: concurrent structural change".into())}
   if !targeted && !old.contains_key(&name) {if let Some(ref identity)=fid {let count:i64=tx.query_row("SELECT count(*) FROM entries WHERE volume=? AND file_id=?",params![v,identity],|r|r.get(0))?;if count==1 {let candidate:Option<(i64,String)>=tx.query_row("SELECT id,name FROM entries WHERE volume=? AND parent=? AND file_id=? AND kind=?",params![v,parent,identity,kind],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;if let Some((id,old_name))=candidate{if old.contains_key(&old_name)&&matches!(fs::symlink_metadata(path.join(&old_name)),Err(e) if e.kind()==std::io::ErrorKind::NotFound){tx.execute("UPDATE entries SET name=? WHERE id=?",params![name,id])?;old.remove(&old_name);old.insert(name.clone(),(id,kind));}}}}}
   let id=match old.remove(&name){Some((id,k)) if k==kind=>{changed+=tx.execute("UPDATE entries SET bytes=?1,mtime=?2,attrs=?3,file_id=?4,allocated=?5 WHERE id=?6 AND (bytes IS NOT ?1 OR mtime IS NOT ?2 OR attrs IS NOT ?3 OR file_id IS NOT ?4 OR allocated IS NOT ?5)",params![bytes,mtime,attrs,fid,allocated,id])? as u64;id},previous=>{if let Some((id,_))=previous{removed+=delete(&tx,id)?;}tx.execute("INSERT INTO entries(volume,parent,name,kind,bytes,mtime,attrs,file_id,allocated) VALUES(?,?,?,?,?,?,?,?,?)",params![v,parent,name,kind,bytes,mtime,attrs,fid,allocated])?;changed+=1;tx.last_insert_rowid()}};
   if kind==1 && !targeted{tx.execute("INSERT INTO incremental_queue VALUES(?,?,?)",params![id,v,p.to_string_lossy().as_ref()])?;}
  }
  if targeted && !old.is_empty(){return Err("TARGETED_FALLBACK: concurrent deletion".into())}
  for (_, (id,_)) in old{removed+=delete(&tx,id)?;}
  tx.execute("DELETE FROM incremental_queue WHERE parent=?",[parent])?;
  tx.commit()?;visited+=1;
  if let Some(c)=&control{let _=fs::write(c.join("progress"),format!("0,{visited},0,0,0"));}
 }
 parallel::finalize(&mut db)?;db.execute_batch("BEGIN; DROP TABLE incremental_queue; DROP TABLE incremental_config; DROP TABLE incremental_targeted; INSERT OR REPLACE INTO journal_checkpoint SELECT volume,journal_id,start_usn FROM incremental_journal; DROP TABLE incremental_journal; UPDATE scan_state SET status='complete'; COMMIT;")?;println!("directories={visited} changed={changed} removed={removed}");Ok(())
}
fn delete(tx:&Connection,id:i64)->R<u64>{Ok(tx.execute("WITH RECURSIVE subtree(id) AS (SELECT ?1 UNION ALL SELECT e.id FROM entries e JOIN subtree s ON e.parent=s.id) DELETE FROM entries WHERE id IN (SELECT id FROM subtree)",[id])? as u64)}

#[cfg(windows)] fn directory_path(db:&Connection,mut id:i64,v:i64)->R<PathBuf>{
 let mut parts=Vec::new();let mut seen=std::collections::HashSet::new();loop{if !seen.insert(id)||seen.len()>4096{return Err("Invalid directory ancestry".into())}let (parent,name):(Option<i64>,String)=db.query_row("SELECT parent,name FROM entries WHERE id=? AND volume=? AND kind=1",params![id,v],|r|Ok((r.get(0)?,r.get(1)?)))?;if let Some(p)=parent{parts.push(name);id=p;}else{let mut path=PathBuf::from(name);for part in parts.iter().rev(){path.push(part)}return Ok(path)}}
}
