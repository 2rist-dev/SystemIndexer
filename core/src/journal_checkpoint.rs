//! Conservative USN integration: only a proven unchanged whole volume can be skipped.
use super::*;
pub fn capture(db:&Connection)->R<()> { capture_selected(db,None) }
pub fn capture_selected(db:&Connection, selected:Option<&[i64]>)->R<()> {
 db.execute_batch("CREATE TABLE IF NOT EXISTS journal_checkpoint(volume INTEGER PRIMARY KEY,journal_id TEXT NOT NULL,start_usn INTEGER NOT NULL);")?;
 #[cfg(windows)] {
 let mut q=db.prepare("SELECT id,root FROM volumes")?;
 let rows=q.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)))?;
 for row in rows {let(v,root)=row?;if selected.is_some_and(|ids|!ids.contains(&v)){continue}db.execute("DELETE FROM journal_checkpoint WHERE volume=?",[v])?;if !whole_volume(&root){continue}if let Ok((id,_,next))=ntfs::win::journal(&root){db.execute("INSERT INTO journal_checkpoint VALUES(?,?,?)",params![v,id.to_string(),next])?;}}
 }
 let _=selected;
 Ok(())
}
#[cfg(windows)] fn whole_volume(root:&str)->bool {let s=root.trim_end_matches('\\');s.starts_with(r"\\?\Volume{")&&s.ends_with('}')&&s.len()==48}
pub fn unchanged(db:&Connection,volume:i64,root:&str)->bool {
 #[cfg(windows)] {
 if !whole_volume(root){return false}
 let errors=db.query_row("SELECT count(*) FROM errors WHERE volume=?",[volume],|r|r.get::<_,i64>(0));if !matches!(errors,Ok(0)){return false}
 let saved=db.query_row("SELECT journal_id,start_usn FROM journal_checkpoint WHERE volume=?",[volume],|r|Ok((r.get::<_,String>(0)?,r.get::<_,i64>(1)?)));
 if let Ok((id,start))=saved {if let Ok(id)=id.parse::<u64>() {if let Ok((current,first,next))=ntfs::win::journal(root){if current==id&&start>=first&&start==next {if let Ok((cursor,records))=ntfs::win::changes(root,id,start){return cursor==start&&records.is_empty()&&matches!(ntfs::win::journal(root),Ok((j,_,n)) if j==id&&n==start)}}}}}
 }
 let _=(db,volume,root);false
}

// Resolve event parent FRNs to existing directory IDs. Unknown identities require full reconciliation.
#[cfg(windows)]
pub fn affected(db:&Connection,volume:i64,root:&str)->R<(Vec<i64>,String,i64)> {
 use std::collections::BTreeSet;
 if !whole_volume(root) || db.query_row("SELECT count(*) FROM errors WHERE volume=?",[volume],|r|r.get::<_,i64>(0))?!=0{return Err("Incomplete volume baseline".into())}
 let (saved,start):(String,i64)=db.query_row("SELECT journal_id,start_usn FROM journal_checkpoint WHERE volume=?",[volume],|r|Ok((r.get(0)?,r.get(1)?)))?;
 let id:u64=saved.parse()?;let (current,first,end)=ntfs::win::journal(root)?;
 if id!=current||start<first||start>end{return Err("Invalid journal checkpoint".into())}
 let mut cursor=start;let mut parents=BTreeSet::new();
 while cursor<end {
  let (next,records)=ntfs::win::changes(root,id,cursor)?;
  if next<=cursor{return Err("Stalled journal".into())}
  for r in records {
   // Only data/basic-info/close events on regular files are eligible. Structural events require full reconciliation.
   if r.attrs & 0x410 != 0 || r.reason & !0x80008007 != 0 {return Err("Structural or unsupported USN event".into())}
   let file_suffix=format!(":{:016x}",r.id);
   let count:i64=db.query_row("SELECT count(*) FROM entries WHERE volume=? AND kind=0 AND substr(file_id,-17)=?",params![volume,file_suffix],|row|row.get(0))?;
   if count!=1{return Err("Unknown or multiply linked file".into())}
   let suffix=format!(":{:016x}",r.parent);
   let mut q=db.prepare("SELECT id FROM entries WHERE volume=? AND kind=1 AND substr(file_id,-17)=?")?;
   let ids=q.query_map(params![volume,suffix],|row|row.get::<_,i64>(0))?.collect::<Result<Vec<_>,_>>()?;
   if ids.len()!=1{return Err("Ambiguous parent FRN".into())}parents.insert(ids[0]);
   if parents.len()>10000{return Err("Too many changed directories".into())}
  }
  cursor=next;
 }
 if !matches!(ntfs::win::journal(root),Ok((j,f,_)) if j==id&&f<=start){return Err("Journal changed during read".into())}
 Ok((parents.into_iter().collect(),id.to_string(),end))
}
