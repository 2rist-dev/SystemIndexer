use super::*;
use rusqlite::OptionalExtension;
use std::collections::{HashMap,VecDeque};
// Work on a separate snapshot. Never modify the active database.
pub fn update(source:&Path,destination:&Path)->R<()> {
 if destination.exists(){return Err("Destination exists".into())}
 let src=Connection::open_with_flags(source,OpenFlags::SQLITE_OPEN_READ_ONLY)?;
 let status:String=src.query_row("SELECT status FROM scan_state",[],|r|r.get(0))?;
 if status!="complete"{return Err("Incomplete source".into())}
 src.execute("VACUUM INTO ?",[destination.to_str().ok_or("Invalid destination")?])?;
 drop(src);
 let mut db=Connection::open(destination)?;
 db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; UPDATE scan_state SET status='running'; CREATE INDEX IF NOT EXISTS parent_idx ON entries(parent);")?;
 let rules=std::env::var("SI_EXCLUDE").unwrap_or_default();
 let saved:Option<String>=if db.query_row("SELECT count(*) FROM sqlite_master WHERE name='scan_config'",[],|r|r.get::<_,i64>(0))?>0 {db.query_row("SELECT rules FROM scan_config",[],|r|r.get(0)).optional()?}else{None};
 if saved.as_deref().unwrap_or("")!=rules{return Err("Exclusions changed; full scan required".into())}
 let mut queue=VecDeque::new();
 let roots:i64=db.query_row("SELECT count(*) FROM volumes",[],|r|r.get(0))?;
 {let mut q=db.prepare("SELECT id,volume,name FROM entries WHERE parent IS NULL AND kind=1")?;let rows=q.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,PathBuf::from(r.get::<_,String>(2)?))))?;for row in rows{queue.push_back(row?);}}
 if queue.len() as i64 != roots{return Err("Missing or unsupported volume root; full scan required".into())}
 let control=std::env::var_os("SI_CONTROL").map(PathBuf::from);
 let norm=|p:&Path| {let s=p.to_string_lossy().replace('\\',"/"); if cfg!(windows){s.to_lowercase()}else{s}};
 let excluded=[source,destination].iter().flat_map(|p|["","-wal","-shm","-journal"].map(|s|norm(Path::new(&format!("{}{s}",p.display()))))).collect::<Vec<_>>();
 let mut changed=0u64;let mut removed=0u64;let mut visited=0u64;
 while let Some((parent,v,path))=queue.pop_front(){
  if let Some(c)=&control {while c.join("pause").exists()&&!c.join("cancel").exists(){std::thread::sleep(std::time::Duration::from_millis(80));}if c.join("cancel").exists(){db.execute("UPDATE scan_state SET status='cancelled'",[])?;return Ok(())}}
  // Fail closed on inaccessible directories: do not infer deletion from errors.
  if metadata(&path,&fs::symlink_metadata(&path)?).1{return Err("Directory replaced by reparse point".into())}
  let listing=fs::read_dir(&path)?.collect::<Result<Vec<_>,_>>()?;
  let tx=db.transaction()?;
  let mut old=HashMap::new();
  {let mut q=tx.prepare("SELECT id,name,kind FROM entries WHERE parent=?")?;let rows=q.query_map([parent],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)?)))?;for row in rows{let(id,name,kind)=row?;old.insert(name,(id,kind));}}
  for item in listing {let p=item.path();let name=item.file_name().to_string_lossy().into_owned();let n=norm(&p);if excluded.contains(&n)||rules.lines().map(str::trim).filter(|s|!s.is_empty()).any(|s|{let r=norm(Path::new(s));n==r||n.starts_with(&(r+"/"))}){continue}
   let m=fs::symlink_metadata(&p)?;let(attrs,reparse,fid,allocated)=metadata(&p,&m);let kind=if reparse{2}else if m.is_dir(){1}else{0};let bytes=if kind==0{m.len() as i64}else{0};let mtime=m.modified().ok().and_then(|t|t.duration_since(UNIX_EPOCH).ok()).map(|t|t.as_secs() as i64);
   let id=match old.remove(&name){Some((id,k)) if k==kind=>{changed+=tx.execute("UPDATE entries SET bytes=?1,mtime=?2,attrs=?3,file_id=?4,allocated=?5 WHERE id=?6 AND (bytes IS NOT ?1 OR mtime IS NOT ?2 OR attrs IS NOT ?3 OR file_id IS NOT ?4 OR allocated IS NOT ?5)",params![bytes,mtime,attrs,fid,allocated,id])? as u64;id},previous=>{if let Some((id,_))=previous{removed+=delete(&tx,id)?;}tx.execute("INSERT INTO entries(volume,parent,name,kind,bytes,mtime,attrs,file_id,allocated) VALUES(?,?,?,?,?,?,?,?,?)",params![v,parent,name,kind,bytes,mtime,attrs,fid,allocated])?;changed+=1;tx.last_insert_rowid()}};
   if kind==1{queue.push_back((id,v,p));}
  }
  for (_, (id,_)) in old{removed+=delete(&tx,id)?;}
  tx.commit()?;visited+=1;
  if let Some(c)=&control{let _=fs::write(c.join("progress"),format!("0,{visited},0,0,0"));}
 }
 parallel::finalize(&mut db)?;db.execute("UPDATE scan_state SET status='complete'",[])?;println!("directories={visited} changed={changed} removed={removed}");Ok(())
}
fn delete(tx:&Connection,id:i64)->R<u64>{Ok(tx.execute("WITH RECURSIVE subtree(id) AS (SELECT ?1 UNION ALL SELECT e.id FROM entries e JOIN subtree s ON e.parent=s.id) DELETE FROM entries WHERE id IN (SELECT id FROM subtree)",[id])? as u64)}
