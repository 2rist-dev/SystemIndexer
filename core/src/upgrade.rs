use super::*;
// Derived indexes are rebuilt only on a completed snapshot or an explicit copy.
pub const DERIVED: &str = include_str!("upgrade.sql");
pub fn rebuild(db: &mut Connection) -> R<()> {
 let tx=db.transaction()?;
 tx.execute_batch(DERIVED)?;
 tx.commit()?;
 Ok(())
}
pub fn migrate(source:&Path,destination:&Path)->R<()> {
 if destination.exists(){return Err("Destination exists".into())}
 let src=Connection::open_with_flags(source,OpenFlags::SQLITE_OPEN_READ_ONLY)?;
 let version:i64=src.query_row("PRAGMA user_version",[],|r|r.get(0))?;
 if version>2{return Err("Unsupported schema".into())}
 let status:String=src.query_row("SELECT status FROM scan_state",[],|r|r.get(0))?;
 if status!="complete"{return Err("Incomplete index".into())}
 src.execute("VACUUM INTO ?",[destination.to_str().ok_or("Invalid destination")?])?;
 let mut db=Connection::open(destination)?;
 rebuild(&mut db)?;
 let result:String=db.query_row("PRAGMA integrity_check",[],|r|r.get(0))?;
 if result!="ok"{return Err(result.into())} Ok(())
}
