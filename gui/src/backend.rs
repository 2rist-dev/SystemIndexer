use rusqlite::{Connection,OpenFlags,params};
use serde_json::{json,Value};
use std::pin::Pin;
#[cxx_qt::bridge]
mod ffi {
    unsafe extern "C++" { include!("cxx-qt-lib/qstring.h"); type QString = cxx_qt_lib::QString; }
    extern "RustQt" {
        #[qobject] #[qml_element] type Backend = super::BackendRust;
        #[qinvokable] fn start(self: Pin<&mut Backend>, path: QString, mode: QString, term: QString, offset: i32, limit: i32);
        #[qinvokable] fn control(self: Pin<&mut Backend>, action: QString) -> QString;
        #[qinvokable] fn progress(self: Pin<&mut Backend>) -> QString;
        #[qinvokable] fn log(self: Pin<&mut Backend>, message: QString);
        #[qinvokable]
        #[cxx_name = "openNative"]
        fn open_native(self: Pin<&mut Backend>, path: QString, directory: bool) -> QString;
        #[qinvokable]
        #[cxx_name = "cancelRead"]
        fn cancel_read(self: Pin<&mut Backend>);
        #[qinvokable]
        #[cxx_name = "exportRows"]
        fn export_rows(self: Pin<&mut Backend>, payload: QString, path: QString) -> QString;
        #[qinvokable] fn version(self: Pin<&mut Backend>) -> QString;
        #[qinvokable] fn poll(self: Pin<&mut Backend>) -> QString;
    }
}
#[derive(Default)]
pub struct BackendRust { receiver: Option<std::sync::mpsc::Receiver<String>>, started: Option<std::time::Instant>, cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>, scanning: bool, control_dir: Option<std::path::PathBuf> }
impl ffi::Backend {
    fn start(mut self: Pin<&mut Self>, path: cxx_qt_lib::QString, mode: cxx_qt_lib::QString, term: cxx_qt_lib::QString, offset:i32, limit:i32){
        use cxx_qt::CxxQtType;
        if self.as_ref().rust().receiver.is_some(){return;} let (tx,rx)=std::sync::mpsc::channel(); self.as_mut().rust_mut().receiver=Some(rx);
        let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));self.as_mut().rust_mut().cancel=Some(cancel.clone());
        let (p,m,t)=(path.to_string(),mode.to_string(),term.to_string());
        self.as_mut().rust_mut().started=Some(std::time::Instant::now()); self.as_mut().rust_mut().scanning=m=="scan";
        let control=if m=="scan" {let dir=std::env::temp_dir().join(format!("system-indexer-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()));if let Err(e)=std::fs::create_dir(&dir){let _=tx.send(json!({"error":e.to_string()}).to_string());return;}Some(dir)}else{None};
        self.as_mut().rust_mut().control_dir=control.clone();
        let lane=if m=="treemap"{1}else{0}; let work:Job=Box::new(move || { let started=std::time::Instant::now(); let result=if matches!(m.as_str(),"scan"|"optimize"|"discover") {let _guard=DB_GATE.write().unwrap_or_else(|e|e.into_inner());clear_connections();invalidate_cache();if m=="scan"{scan_process(&p,&t,control.as_ref().unwrap())}else{dispatch(&p,&m,&t,offset.max(0),limit.clamp(1,1000),cancel)}}else{let _guard=DB_GATE.read().unwrap_or_else(|e|e.into_inner());if cancel.load(std::sync::atomic::Ordering::Relaxed){Err("Cancelled".into())}else{dispatch(&p,&m,&t,offset.max(0),limit.clamp(1,1000),cancel)}}; crate::logger::event("PERF", &format!("mode={} elapsed_ms={} ok={}",m,started.elapsed().as_millis(),result.is_ok())); if let Some(d)=control{let _=std::fs::remove_dir_all(d);} let _=tx.send(match result {Ok(v)=>v.to_string(),Err(e)=>json!({"error":e.to_string()}).to_string()}); }); if !submit(lane,work){let (tx,rx)=std::sync::mpsc::channel();let _=tx.send(json!({"error":"Worker queue full"}).to_string());self.as_mut().rust_mut().receiver=Some(rx);self.as_mut().rust_mut().scanning=false;self.as_mut().rust_mut().control_dir=None;}
    }
    fn cancel_read(mut self:Pin<&mut Self>){use cxx_qt::CxxQtType;let binding=self.as_mut();let mut state=binding.rust_mut();if !state.scanning {if let Some(flag)=state.cancel.take(){flag.store(true,std::sync::atomic::Ordering::Relaxed);}state.receiver=None;}}
    fn control(self:Pin<&mut Self>,action:cxx_qt_lib::QString)->cxx_qt_lib::QString {use cxx_qt::CxxQtType;let binding=self.as_ref();let Some(d)=binding.rust().control_dir.as_ref() else{return cxx_qt_lib::QString::default()};let result=match action.to_string().as_str(){"pause"=>std::fs::write(d.join("pause"),b""),"resume"=>std::fs::remove_file(d.join("pause")),"cancel"=>std::fs::write(d.join("cancel"),b""),_=>return cxx_qt_lib::QString::default()};cxx_qt_lib::QString::from(result.err().map(|e|e.to_string()).unwrap_or_default().as_str())}
    fn progress(self:Pin<&mut Self>)->cxx_qt_lib::QString {use cxx_qt::CxxQtType;let s=self.as_ref().rust().control_dir.as_ref().and_then(|d|std::fs::read_to_string(d.join("progress")).ok()).unwrap_or_default();cxx_qt_lib::QString::from(s.as_str())}
    fn open_native(self:Pin<&mut Self>,path:cxx_qt_lib::QString,directory:bool)->cxx_qt_lib::QString {
        let p=std::path::PathBuf::from(path.to_string());
        if !p.exists(){return cxx_qt_lib::QString::from("Объект больше не существует или недоступен");}
        #[cfg(windows)] let result={let mut cmd=std::process::Command::new("explorer.exe");if directory {cmd.arg(&p);}else{cmd.arg(format!("/select,{}",p.display()));}cmd.spawn()};
        #[cfg(not(windows))] let result=std::process::Command::new("xdg-open").arg(if directory {p.as_path()}else{p.parent().unwrap_or(p.as_path())}).spawn();
        cxx_qt_lib::QString::from(result.err().map(|e|e.to_string()).unwrap_or_default().as_str())
    }
    fn log(self:Pin<&mut Self>,message:cxx_qt_lib::QString){crate::logger::event("GUI", &message.to_string());use std::io::Write; if let Ok(dir)=data_dir(){if let Ok(mut f)=std::fs::OpenOptions::new().create(true).append(true).open(dir.join("diagnostic.log")){let _=writeln!(f,"{}",message.to_string());}}}
    fn export_rows(self:Pin<&mut Self>,payload:cxx_qt_lib::QString,path:cxx_qt_lib::QString)->cxx_qt_lib::QString {
        let result=export_data(&payload.to_string(),&path.to_string());
        cxx_qt_lib::QString::from(result.err().map(|e|e.to_string()).unwrap_or_default().as_str())
    }
    fn version(self:Pin<&mut Self>)->cxx_qt_lib::QString { cxx_qt_lib::QString::from(env!("CARGO_PKG_VERSION")) }
    fn poll(mut self:Pin<&mut Self>)->cxx_qt_lib::QString { use cxx_qt::CxxQtType; let expired={let r=self.as_ref();let state=r.rust();!state.scanning && state.receiver.is_some() && state.started.map_or(false,|t|t.elapsed().as_secs()>45)}; if expired {if let Some(flag)=self.as_mut().rust_mut().cancel.take(){flag.store(true,std::sync::atomic::Ordering::Relaxed);}self.as_mut().rust_mut().receiver=None;return cxx_qt_lib::QString::from("{\"error\":\"Превышено время ожидания (45 с)\"}");} let result=self.as_ref().rust().receiver.as_ref().map(|r|r.try_recv()); match result {Some(Ok(s))=>{self.as_mut().rust_mut().receiver=None; self.as_mut().rust_mut().control_dir=None; self.as_mut().rust_mut().scanning=false; cxx_qt_lib::QString::from(s.as_str())},Some(Err(std::sync::mpsc::TryRecvError::Disconnected))=>{self.as_mut().rust_mut().receiver=None;self.as_mut().rust_mut().scanning=false;self.as_mut().rust_mut().control_dir=None;self.as_mut().rust_mut().cancel=None;cxx_qt_lib::QString::from("{\"error\":\"Рабочий поток завершился\"}")},_=>cxx_qt_lib::QString::default()} }
}
pub(crate) fn data_dir()->std::io::Result<std::path::PathBuf>{let exe=std::env::current_exe()?;let parent=exe.parent().unwrap();let root=if parent.file_name().and_then(|x|x.to_str())==Some("portable") && parent.parent().and_then(|p|p.file_name()).and_then(|x|x.to_str())==Some("build"){parent.parent().and_then(|p|p.parent()).unwrap_or(parent)}else if parent.file_name().and_then(|x|x.to_str())==Some("dist"){parent.parent().unwrap_or(parent)}else{parent};let dir=root.join("Data");std::fs::create_dir_all(&dir)?;Ok(dir)}
type Cancel = std::sync::Arc<std::sync::atomic::AtomicBool>;
 type Job = Box<dyn FnOnce() + Send + 'static>;
 static DB_GATE: std::sync::RwLock<()> = std::sync::RwLock::new(());
 static CONNECTIONS: std::sync::Mutex<Vec<(String, Connection)>> = std::sync::Mutex::new(Vec::new());
 struct ReadConnection { path: String, conn: Option<Connection> }
 impl std::ops::Deref for ReadConnection { type Target=Connection; fn deref(&self)->&Connection {self.conn.as_ref().unwrap()} }
 impl Drop for ReadConnection { fn drop(&mut self) {if let Some(c)=self.conn.take(){c.progress_handler(0,None::<fn()->bool>);let mut pool=CONNECTIONS.lock().unwrap_or_else(|e|e.into_inner());if pool.len()<3 {pool.push((self.path.clone(),c));}}} }
 fn read_connection(path:&str)->rusqlite::Result<ReadConnection>{
 let old={let mut pool=CONNECTIONS.lock().unwrap_or_else(|e|e.into_inner());let index=pool.iter().position(|(p,_)|p==path);index.map(|i|pool.swap_remove(i).1)};
 let conn=match old {Some(c)=>c,None=>Connection::open_with_flags(path,OpenFlags::SQLITE_OPEN_READ_ONLY)?};
 Ok(ReadConnection{path:path.to_owned(),conn:Some(conn)})}
 fn clear_connections(){CONNECTIONS.lock().unwrap_or_else(|e|e.into_inner()).clear();}
 fn submit(lane:usize,job:Job)->bool {
 static LANES:std::sync::OnceLock<Vec<std::sync::mpsc::SyncSender<Job>>>=std::sync::OnceLock::new();
 let lanes=LANES.get_or_init(||(0..3).map(|_|{let (tx,rx)=std::sync::mpsc::sync_channel::<Job>(4);std::thread::spawn(move||while let Ok(job)=rx.recv(){let _=std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));});tx}).collect());
 lanes[lane].try_send(job).is_ok()
 }
fn query(path:&str,mode:&str,term:&str,offset:i32,limit:i32,cancel:std::sync::Arc<std::sync::atomic::AtomicBool>)->rusqlite::Result<Value>{
 let c=read_connection(path)?;
 let deadline=std::time::Instant::now()+std::time::Duration::from_secs(35);c.progress_handler(10000,Some(move || cancel.load(std::sync::atomic::Ordering::Relaxed)||std::time::Instant::now()>deadline));c.execute_batch("PRAGMA query_only=ON; PRAGMA busy_timeout=3000; PRAGMA cache_size=-32768; PRAGMA mmap_size=134217728;")?;
 let mut rows=Vec::new();
 if mode=="overview" || mode=="disks" {
 let has_stats:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='volume_stats')",[],|r|r.get(0))?;
 let mut s=c.prepare(if has_stats {"SELECT v.root,coalesce(a.files,0),coalesce(a.dirs,0),coalesce(a.bytes,0) FROM volumes v LEFT JOIN volume_stats a ON a.volume=v.id"}else{"SELECT v.root,coalesce(a.files,0),coalesce(a.dirs,0),coalesce(a.bytes,0) FROM volumes v LEFT JOIN (SELECT volume,count(CASE WHEN kind=0 THEN 1 END) files,count(CASE WHEN kind=1 THEN 1 END) dirs,sum(CASE WHEN kind=0 THEN bytes ELSE 0 END) bytes FROM entries GROUP BY volume) a ON a.volume=v.id"})?;
 for r in s.query_map([],|r|Ok(json!({"name":r.get::<_,String>(0)?,"files":r.get::<_,i64>(1)?,"dirs":r.get::<_,i64>(2)?,"bytes":r.get::<_,i64>(3)?})))? {rows.push(r?);}
 } else {
 let indexed=term.chars().count()>=3 && term.is_ascii() && c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='name_search')",[],|r|r.get::<_,bool>(0))?;
 let sql=if mode=="sizes" {"SELECT id,name,bytes,kind FROM entries WHERE kind=0 AND ?1 IS NOT NULL ORDER BY bytes DESC,id LIMIT ?2 OFFSET ?3"}else if indexed {"SELECT id,name,bytes,kind FROM entries WHERE id IN (SELECT rowid FROM name_search WHERE name MATCH (char(34)||replace(?1,char(34),char(34)||char(34))||char(34))) AND instr(lower(name),lower(?1))>0 ORDER BY id LIMIT ?2 OFFSET ?3"}else{"SELECT id,name,bytes,kind FROM entries WHERE instr(lower(name),lower(?1))>0 ORDER BY id LIMIT ?2 OFFSET ?3"};
 let mut s=c.prepare(sql)?; let mut rs=s.query(params![term,limit,offset])?;
 while let Some(r)=rs.next()? {let id:i64=r.get(0)?; let mut current=Some(id);let mut parts=Vec::new();let mut seen=std::collections::HashSet::new();while let Some(i)=current {if !seen.insert(i){break}let (n,p):(String,Option<i64>)=c.query_row("SELECT name,parent FROM entries WHERE id=?",[i],|x|Ok((x.get(0)?,x.get(1)?)))?;parts.push(n);current=p;}parts.reverse();let sep=if parts.first().map_or(false,|p|p.contains('\\')){"\\"}else{"/"};let path=parts.into_iter().reduce(|a,b|if a.ends_with(sep){a+&b}else{a+sep+&b}).unwrap_or_default();rows.push(json!({"name":r.get::<_,String>(1)?,"bytes":r.get::<_,i64>(2)?,"kind":r.get::<_,i64>(3)?,"path":path}));}
 }
 Ok(json!({"rows":rows}))
}
fn dispatch_uncached(path:&str,mode:&str,term:&str,offset:i32,limit:i32,cancel:std::sync::Arc<std::sync::atomic::AtomicBool>)->Result<Value,Box<dyn std::error::Error>> {
 if mode=="drives" {let mut roots=Vec::new();for letter in b'A'..=b'Z' {let root=format!("{}:\\",letter as char);if std::path::Path::new(&root).is_dir(){roots.push(root);}}return Ok(json!({"drives":roots}));}
 if mode=="discover" {
  let data=data_dir()?; let target=data.join("index.sqlite");
  if !target.exists() && target.with_extension("previous.tmp").is_file(){std::fs::rename(target.with_extension("previous.tmp"),&target)?;}
  if !target.exists(){let mut candidates=Vec::new();for e in std::fs::read_dir(&data)?.flatten(){let p=e.path();if p.extension().and_then(|x|x.to_str())!=Some("sqlite")||!p.file_name().unwrap_or_default().to_string_lossy().starts_with("system-"){continue}if let Ok(c)=Connection::open_with_flags(&p,OpenFlags::SQLITE_OPEN_READ_ONLY){if c.query_row("SELECT status FROM scan_state",[],|r|r.get::<_,String>(0)).ok().as_deref()==Some("complete"){candidates.push(p);}}}candidates.sort_by_key(|p|std::cmp::Reverse(std::fs::metadata(p).and_then(|m|m.modified()).ok()));if let Some(old)=candidates.first(){let c=Connection::open_with_flags(old,OpenFlags::SQLITE_OPEN_READ_ONLY)?;c.execute("VACUUM INTO ?1",[target.to_string_lossy().as_ref()])?;}}
  return Ok(json!({"new_path":target.to_string_lossy(),"exists":target.exists()}));
 }
 if mode=="scan" {
  if std::path::Path::new(path).exists(){return Err("База уже существует; выберите новый файл".into());}
  let exe=std::env::current_exe()?.with_file_name("system-indexer.exe");
  let mut cmd=std::process::Command::new(exe);cmd.arg("scan").arg(path);
  let config:Value=serde_json::from_str(term).unwrap_or_else(|_|json!({"roots":term}));cmd.env("SI_WORKERS",config["workers"].as_u64().unwrap_or(8).clamp(1,64).to_string()).env("SI_BATCH",config["batch"].as_u64().unwrap_or(4096).clamp(128,65536).to_string());for root in config["roots"].as_str().unwrap_or("").lines().map(str::trim).filter(|x|!x.is_empty()){cmd.arg(root);}
  #[cfg(windows)] {use std::os::windows::process::CommandExt;cmd.creation_flags(0x08000000);}
  let out=cmd.output()?;crate::logger::event("SCAN", &format!("exit={} stdout={} stderr={}",out.status,String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr)));if !out.status.success(){return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());}return Ok(json!({"scanned":true}));
 }
 if mode=="verified_duplicates" {return verified_duplicates(path,cancel);}
 if mode=="disk_analysis" {return disk_analysis(path,cancel);}
 if !matches!(mode,"tree"|"treemap"|"advanced"|"errors"|"tools"|"diagnostics"|"optimize"|"empty"|"duplicate_candidates") {return Ok(query(path,mode,term,offset,limit,cancel)?);}
 if mode=="optimize" {let c=Connection::open_with_flags(path,OpenFlags::SQLITE_OPEN_READ_WRITE)?;let deadline=std::time::Instant::now()+std::time::Duration::from_secs(35);c.progress_handler(10000,Some(move || cancel.load(std::sync::atomic::Ordering::Relaxed)||std::time::Instant::now()>deadline));c.execute_batch("PRAGMA busy_timeout=5000; CREATE INDEX IF NOT EXISTS si06_size ON entries(kind,bytes DESC,id); CREATE INDEX IF NOT EXISTS si06_parent ON entries(parent); PRAGMA optimize;")?;return Ok(json!({"rows":[{"name":"Индексы SQLite обновлены","bytes":0,"path":path}]}));}
 let c=read_connection(path)?;let deadline=std::time::Instant::now()+std::time::Duration::from_secs(35);c.progress_handler(10000,Some(move || cancel.load(std::sync::atomic::Ordering::Relaxed)||std::time::Instant::now()>deadline));c.execute_batch("PRAGMA query_only=ON; PRAGMA busy_timeout=5000; PRAGMA cache_size=-32768; PRAGMA mmap_size=134217728;")?;let mut rows=Vec::new(); let mut paths=std::collections::HashMap::new();
 if matches!(mode,"empty"|"duplicate_candidates") {
 let sql=match mode {"empty"=>"SELECT id,name,0 FROM entries e WHERE kind=1 AND NOT EXISTS(SELECT 1 FROM entries x WHERE x.parent=e.id) ORDER BY id LIMIT ?1 OFFSET ?2", _=>"SELECT id,name,bytes FROM entries WHERE kind=0 AND bytes>0 AND bytes IN (SELECT bytes FROM entries WHERE kind=0 AND bytes>0 GROUP BY bytes HAVING count(*)>1) ORDER BY bytes DESC,id LIMIT ?1 OFFSET ?2"};
 let mut st=c.prepare(sql)?;let mut rs=st.query(params![limit,offset])?;while let Some(r)=rs.next()?{let id:i64=r.get(0)?;rows.push(json!({"id":id,"name":r.get::<_,String>(1)?,"bytes":r.get::<_,i64>(2)?,"kind":if mode=="empty"{1}else{0},"path":if id==0{String::new()}else{cached_entry_path(&c,id,&mut paths)?}}));}return Ok(json!({"rows":rows}));}
 if mode=="diagnostics" {for (name,sql) in [("SQLite","SELECT sqlite_version()"),("Целостность","PRAGMA quick_check"),("Записи","SELECT CAST(count(*) AS TEXT) FROM entries")] {let value:String=c.query_row(sql,[],|r|r.get(0))?;rows.push(json!({"name":name,"path":value,"bytes":0}));}return Ok(json!({"rows":rows}));}
 if mode=="tools" {let mut st=c.prepare("SELECT id,name,bytes FROM entries WHERE kind=0 AND name COLLATE NOCASE IN ('qmake.exe','rustc.exe','cargo.exe','cl.exe','cmake.exe','ninja.exe','python.exe','node.exe','java.exe','go.exe','UnrealEditor.exe','Unity.exe','godot.exe','ghidraRun.bat','ida64.exe','x64dbg.exe','blender.exe','ffmpeg.exe','nvcc.exe','llama-server.exe','7z.exe','WinRAR.exe') ORDER BY name,id LIMIT ?1 OFFSET ?2")?;let mut rs=st.query(params![limit,offset])?;while let Some(r)=rs.next()?{let id:i64=r.get(0)?;rows.push(json!({"id":id,"name":r.get::<_,String>(1)?,"bytes":r.get::<_,i64>(2)?,"path":cached_entry_path(&c,id,&mut paths)?}));}return Ok(json!({"rows":rows}));}
 if mode=="errors" {let mut s=c.prepare("SELECT path,message FROM errors LIMIT ?1 OFFSET ?2")?;for r in s.query_map(params![limit,offset],|r|Ok(json!({"name":r.get::<_,String>(0)?,"path":r.get::<_,String>(1)?,"bytes":0})))?{rows.push(r?);}}
 else if matches!(mode,"tree"|"treemap") {
 let request:Value=serde_json::from_str(term).unwrap_or_else(|_|json!({"parent":term}));
 let mut parent=request["parent"].as_str().unwrap_or("").parse::<i64>().ok();
 if let Some(path)=request["address"].as_str().filter(|s|!s.is_empty()) {
 let normalized=path.replace('/', "\\"); let mut parts=normalized.split('\\').filter(|s|!s.is_empty());
 let root=parts.next().ok_or("Пустой путь")?; let root_slash=format!("{}\\",root);
 let mut id:i64=c.query_row("SELECT id FROM entries WHERE parent IS NULL AND kind=1 AND (name=?1 COLLATE NOCASE OR name=?2 COLLATE NOCASE)",params![root,root_slash],|r|r.get(0))?;
 for part in parts {id=c.query_row("SELECT id FROM entries WHERE parent=?1 AND kind=1 AND name=?2 COLLATE NOCASE",params![id,part],|r|r.get(0))?;} parent=Some(id);
 }
 if let Some(filter)=request["filter"].as_str().filter(|x|!x.is_empty()) {
 let pattern=filter.to_lowercase();let glob=pattern.contains('*')||pattern.contains('?');let suffix=pattern.starts_with('.')&&!glob;
 let sql="WITH RECURSIVE scope(id,name,kind,bytes) AS (SELECT id,name,kind,bytes FROM entries WHERE parent IS ?1 UNION ALL SELECT e.id,e.name,e.kind,e.bytes FROM entries e JOIN scope s ON e.parent=s.id WHERE s.kind=1) SELECT id,name,kind,bytes FROM scope WHERE (?2=1 AND lower(name) GLOB ?3) OR (?2=0 AND instr(lower(name),?3)>0) ORDER BY id";
 let mut st=c.prepare(sql)?;let mut rs=st.query(params![parent,glob as i32,pattern])?;let mut skipped=0;while let Some(r)=rs.next()?{let name:String=r.get(1)?;let k:i64=r.get(2)?;if suffix&&(k!=0||!name.to_lowercase().ends_with(&pattern)){continue}if glob&&pattern.starts_with("*.")&&k!=0{continue}if skipped<offset{skipped+=1;continue}let id:i64=r.get(0)?;rows.push(json!({"id":id,"name":name,"kind":k,"bytes":r.get::<_,i64>(3)?,"path":cached_entry_path(&c,id,&mut paths)?}));if rows.len()>=limit as usize{break}}
 let address=match parent{Some(id)=>entry_path(&c,id)?,None=>String::new()};let mut ancestors=Vec::new();let mut cur=parent;while let Some(id)=cur{let (name,up):(String,Option<i64>)=c.query_row("SELECT name,parent FROM entries WHERE id=?",[id],|r|Ok((r.get(0)?,r.get(1)?)))?;ancestors.push(json!({"id":id,"name":name}));cur=up;if ancestors.len()>512{break}}ancestors.reverse();return Ok(json!({"rows":rows,"map":[],"address":address,"parent":parent.map(|x|x.to_string()).unwrap_or_default(),"ancestors":ancestors}));
 }
 let sort=match request["sort"].as_str(){Some("name"|"path")=>"c.name COLLATE NOCASE",Some("mtime")=>"c.mtime",_=>"t.total"};
 let direction=if request["ascending"].as_bool().unwrap_or(false){"ASC"}else{"DESC"};
 let cached:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='directory_totals')",[],|r|r.get(0))?;
 let prefix=if cached {"WITH children AS (SELECT * FROM entries WHERE parent IS ?1), totals AS (SELECT c.id AS top,COALESCE(t.total,c.bytes) AS total FROM children c LEFT JOIN directory_totals t ON t.id=c.id)"}else{"WITH RECURSIVE children AS (SELECT * FROM entries WHERE parent IS ?1), descendants(top,id,kind,bytes) AS (SELECT id,id,kind,bytes FROM children UNION ALL SELECT d.top,e.id,e.kind,e.bytes FROM descendants d JOIN entries e ON e.parent=d.id WHERE d.kind=1), totals AS (SELECT top,sum(CASE WHEN kind=0 THEN bytes ELSE 0 END) AS total FROM descendants GROUP BY top)"};
 let base=format!("{prefix} SELECT c.id,c.name,c.kind,t.total,c.mtime FROM children c JOIN totals t ON t.top=c.id");
 let folders=if request["foldersFirst"].as_bool().unwrap_or(true){"(c.kind=1) DESC,"}else{""};
 let sql=format!("{base} WHERE (?4=-1 OR c.kind=?4) AND t.total>=?5 AND t.total<=?6 AND (?7='' OR (c.kind=0 AND substr(lower(c.name),-length(?7))=?7)) ORDER BY {folders}{sort} {direction},c.id LIMIT ?2 OFFSET ?3");
 let address=match parent{Some(id)=>entry_path(&c,id)?,None=>String::new()}; let mut s=c.prepare(&sql)?;
 let kind=request["kind"].as_i64().unwrap_or(-1);let min=request["min"].as_i64().unwrap_or(0);let max=request["max"].as_i64().filter(|v|*v>0).unwrap_or(i64::MAX);let ext=request["ext"].as_str().unwrap_or("").to_lowercase();
 let decode=|r:&rusqlite::Row<'_>|Ok(json!({"id":r.get::<_,i64>(0)?,"name":r.get::<_,String>(1)?,"kind":r.get::<_,i64>(2)?,"bytes":r.get::<_,i64>(3)?,"mtime":r.get::<_,Option<i64>>(4)?,"path":child_path(&address,&r.get::<_,String>(1)?)}));
 if mode=="tree" {for r in s.query_map(params![parent,limit,offset,kind,min,max,ext],decode)?{rows.push(r?);}}
 let mut map=Vec::new();if mode=="treemap"{let mut st=c.prepare(&format!("{base} ORDER BY t.total DESC,c.id LIMIT 200"))?;for r in st.query_map([parent],decode)?{map.push(r?);}}
 let mut ancestors=Vec::new();let mut cur=parent;while let Some(id)=cur {let (name,up):(String,Option<i64>)=c.query_row("SELECT name,parent FROM entries WHERE id=?1",[id],|r|Ok((r.get(0)?,r.get(1)?)))?;ancestors.push(json!({"id":id,"name":name}));cur=up;if ancestors.len()>512{break;}} ancestors.reverse();
 let page=rows.clone();
 return Ok(json!({"rows":page,"map":map,"address":address,"parent":parent.map(|x|x.to_string()).unwrap_or_default(),"ancestors":ancestors}));
 } else {
 let f:Value=serde_json::from_str(term)?;let name=f["name"].as_str().unwrap_or("").to_lowercase();let ext=f["ext"].as_str().unwrap_or("").to_lowercase();let min=f["min"].as_i64().unwrap_or(0);let kind=f["kind"].as_i64().unwrap_or(-1);let path_filter=f["path"].as_str().unwrap_or("").to_lowercase();let max=f["max"].as_i64().filter(|v|*v>0).unwrap_or(i64::MAX);
 let mut s=c.prepare("SELECT id,name,kind,bytes FROM entries WHERE bytes>=?1 AND (?2=-1 OR kind=?2) AND bytes<=?3 ORDER BY id")?;let mut rs=s.query(params![min,kind,max])?;let mut skipped=0;
 while let Some(r)=rs.next()? {let n:String=r.get(1)?;let lower=n.to_lowercase();if !lower.contains(&name)||!lower.ends_with(&ext){continue;}let id:i64=r.get(0)?;if path_filter.is_empty() && skipped<offset{skipped+=1;continue;}let full=cached_entry_path(&c,id,&mut paths)?;if !full.to_lowercase().contains(&path_filter){continue;}if skipped<offset{skipped+=1;continue;}rows.push(json!({"id":id,"name":n,"kind":r.get::<_,i64>(2)?,"bytes":r.get::<_,i64>(3)?,"path":full}));if rows.len()>=limit as usize{break;}}
 } Ok(json!({"rows":rows}))
}

fn child_path(parent:&str,name:&str)->String {if parent.is_empty(){name.to_owned()}else if parent.ends_with('\\')||parent.ends_with('/'){format!("{parent}{name}")}else{format!("{parent}\\{name}")}}
fn entry_path(c:&Connection,id:i64)->rusqlite::Result<String>{let mut cur=Some(id);let mut parts=Vec::new();let mut seen=std::collections::HashSet::new();while let Some(i)=cur{if !seen.insert(i){break;}let (n,p):(String,Option<i64>)=c.prepare_cached("SELECT name,parent FROM entries WHERE id=?")?.query_row([i],|r|Ok((r.get(0)?,r.get(1)?)))?;parts.push(n);cur=p;}parts.reverse();Ok(parts.into_iter().reduce(|a,b|if a.ends_with('\\')||a.ends_with('/') {a+&b}else{a+"\\"+&b}).unwrap_or_default())}

fn scan_process(path:&str,term:&str,control:&std::path::Path)->Result<Value,Box<dyn std::error::Error>> {
 let target=std::path::Path::new(path);let config:Value=serde_json::from_str(term).unwrap_or_else(|_|json!({"roots":term}));let incremental=config["incremental"].as_bool().unwrap_or(false);let resume=config["resume"].as_bool().unwrap_or(false);let checkpoint=incremental||resume||config["checkpoint"].as_bool().unwrap_or(false);let staged=if incremental{target.with_extension("incremental.sqlite")}else if checkpoint{target.with_extension("checkpoint.sqlite")}else{target.with_extension(format!("scan-{}.tmp",std::process::id()))};if !incremental && staged.exists()!=resume{return Err("Checkpoint exists or is missing; choose resume or move checkpoint manually".into());}let path=staged.to_str().ok_or("Invalid path")?;
 let exe=std::env::current_exe()?.with_file_name("system-indexer.exe");let mut cmd=std::process::Command::new(exe);if incremental{cmd.arg("incremental").arg(target).arg(path);}else{cmd.arg(if resume{"resume"}else if checkpoint{"checkpoint"}else{"scan"}).arg(path);}cmd.env("SI_CONTROL",control).env("SI_EXCLUDE",config["exclude"].as_str().unwrap_or("")).env("SI_TARGET_DB",target);cmd.env("SI_WORKERS",config["workers"].as_u64().unwrap_or(8).clamp(1,64).to_string()).env("SI_BATCH",config["batch"].as_u64().unwrap_or(4096).clamp(128,65536).to_string());for root in config["roots"].as_str().unwrap_or("").lines().map(str::trim).filter(|x|!x.is_empty()){cmd.arg(root);}
 #[cfg(windows)] {use std::os::windows::process::CommandExt;cmd.creation_flags(0x08000000);}
 let out=cmd.output()?;crate::logger::event("SCAN", &format!("exit={} stdout={} stderr={}",out.status,String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr)));if !out.status.success(){return Err(String::from_utf8_lossy(&out.stderr).into_owned().into());}let c=Connection::open_with_flags(path,OpenFlags::SQLITE_OPEN_READ_ONLY)?;let status:String=c.query_row("SELECT status FROM scan_state",[],|r|r.get(0))?;drop(c);if status=="complete"{let c=Connection::open(&staged)?;let integrity:String=c.query_row("PRAGMA integrity_check",[],|r|r.get(0))?;if integrity!="ok"{return Err(integrity.into())}c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode=DELETE;")?;drop(c);let backup=target.with_extension("previous.tmp");if target.exists(){if backup.exists(){let archive=target.with_extension(format!("previous-{}.sqlite",std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()));std::fs::rename(&backup,archive)?;}std::fs::rename(target,&backup)?;}if let Err(e)=std::fs::rename(&staged,target){if backup.exists(){let _=std::fs::rename(&backup,target);}return Err(e.into())}}else if !checkpoint{std::fs::remove_file(staged)?;}Ok(json!({"scanned":true,"status":status}))
}

fn cached_entry_path(c:&Connection,id:i64,cache:&mut std::collections::HashMap<i64,String>)->rusqlite::Result<String>{
 let mut cur=Some(id);let mut chain=Vec::new();let mut seen=std::collections::HashSet::new();let mut base=String::new();
 while let Some(i)=cur {if let Some(p)=cache.get(&i){base=p.clone();break;}if !seen.insert(i){break;}let (n,p):(String,Option<i64>)=c.prepare_cached("SELECT name,parent FROM entries WHERE id=?")?.query_row([i],|r|Ok((r.get(0)?,r.get(1)?)))?;chain.push((i,n));cur=p;}
 for (i,n) in chain.into_iter().rev(){base=child_path(&base,&n);if cache.len()<8192{cache.insert(i,base.clone());}}
 Ok(base)
}

// Cache only immutable read results; invalidate before any database mutation.
static READ_CACHE: std::sync::Mutex<VecDequeEntry> = std::sync::Mutex::new(std::collections::VecDeque::new());
type VecDequeEntry = std::collections::VecDeque<(String, Value)>;
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn invalidate_cache(){GENERATION.fetch_add(1,std::sync::atomic::Ordering::SeqCst);READ_CACHE.lock().unwrap_or_else(|e|e.into_inner()).clear();}
fn dispatch(path:&str,mode:&str,term:&str,offset:i32,limit:i32,cancel:std::sync::Arc<std::sync::atomic::AtomicBool>)->Result<Value,Box<dyn std::error::Error>> {
 if matches!(mode,"optimize"|"discover"|"scan"){invalidate_cache();}
 if mode!="tree" {return dispatch_uncached(path,mode,term,offset,limit,cancel);}
 let metadata=std::fs::metadata(path)?;
 let generation=GENERATION.load(std::sync::atomic::Ordering::SeqCst);
 let mut normalized:Value=serde_json::from_str(term).unwrap_or_else(|_|json!({"parent":term}));if let Some(o)=normalized.as_object_mut(){o.remove("prefetch");o.remove("map");}let key=format!("{:?}", (path,metadata.len(),metadata.modified().ok(),generation,normalized.to_string(),offset,limit));
 {let mut cache=READ_CACHE.lock().unwrap_or_else(|e|e.into_inner());if let Some(i)=cache.iter().position(|(k,_)|k==&key){if let Some(entry)=cache.remove(i){let value=entry.1.clone();cache.push_back(entry);crate::logger::event("CACHE","tree hit");return Ok(value);}}}
 let result=dispatch_uncached(path,mode,term,offset,limit,cancel.clone())?;
 if !cancel.load(std::sync::atomic::Ordering::Relaxed) && generation==GENERATION.load(std::sync::atomic::Ordering::SeqCst){let mut cache=READ_CACHE.lock().unwrap_or_else(|e|e.into_inner());cache.retain(|(k,_)|k!=&key);while cache.len()>=24{cache.pop_front();}cache.push_back((key,result.clone()));}
 if offset==0 && !cancel.load(std::sync::atomic::Ordering::Relaxed) {let req:Value=serde_json::from_str(term).unwrap_or(Value::Null);if req["prefetch"].as_bool().unwrap_or(true) && req["filter"].as_str().unwrap_or("").is_empty(){if let Some(id)=result["rows"].as_array().and_then(|r|r.iter().find(|x|x["kind"].as_i64()==Some(1))).and_then(|r|r["id"].as_i64()){let mut next=req;next["parent"]=json!(id.to_string());next["address"]=json!("");next["prefetch"]=json!(false);let p=path.to_owned();let _=submit(2,Box::new(move||{let _guard=DB_GATE.read().unwrap_or_else(|e|e.into_inner());if !cancel.load(std::sync::atomic::Ordering::Relaxed) && generation==GENERATION.load(std::sync::atomic::Ordering::SeqCst){let _=dispatch(&p,"tree",&next.to_string(),0,limit,cancel);}}));}}}
 Ok(result)
}

fn export_data(payload:&str,path:&str)->Result<(),Box<dyn std::error::Error>> {
 use std::io::Write;
 let rows:Vec<Value>=serde_json::from_str(payload)?;
 let csv=path.to_ascii_lowercase().ends_with(".csv");
 let mut f=std::io::BufWriter::new(std::fs::OpenOptions::new().write(true).create_new(true).open(path)?);
 if csv { f.write_all(b"\xef\xbb\xbf")?; writeln!(f,"name,path,bytes,kind,mtime")?;
 for row in rows {let fields=["name","path","bytes","kind","mtime"].map(|k|{let v=&row[k];let mut text=if let Some(s)=v.as_str(){s.to_owned()}else if v.is_null(){String::new()}else{v.to_string()};if text.chars().next().map_or(false,|c|matches!(c,'='|'+'|'-'|'@'|'\t'|'\r')) && v.is_string(){text.insert(0,'\'');}format!("\"{}\"",text.replace('\"',"\"\""))});writeln!(f,"{}",fields.join(","))?;}
 }else{serde_json::to_writer_pretty(&mut f,&rows)?;} f.flush()?;Ok(())
}

fn verified_duplicates(path:&str,cancel:Cancel)->Result<Value,Box<dyn std::error::Error>>{
 let start=std::time::Instant::now();let deadline=start+std::time::Duration::from_secs(32);let c=read_connection(path)?;let flag=cancel.clone();c.progress_handler(10000,Some(move||flag.load(std::sync::atomic::Ordering::Relaxed)||std::time::Instant::now()>deadline));
 let mut st=c.prepare("SELECT id,name,bytes FROM entries WHERE kind=0 AND bytes BETWEEN 1 AND 67108864 AND bytes IN (SELECT bytes FROM entries WHERE kind=0 AND bytes BETWEEN 1 AND 67108864 GROUP BY bytes HAVING count(*)>1) ORDER BY bytes,id LIMIT 2000")?;
 let mut rs=st.query([])?;let mut items=Vec::new();let mut paths=std::collections::HashMap::new();while let Some(r)=rs.next()?{let id=r.get(0)?;items.push(crate::duplicates::Candidate{id,name:r.get(1)?,bytes:r.get::<_,i64>(2)? as u64,path:cached_entry_path(&c,id,&mut paths)?});}drop(rs);drop(st);drop(c);
 let (groups,skipped)=crate::duplicates::find(&items,&cancel,deadline);let mut rows=Vec::new();for (n,g) in groups.iter().enumerate(){for i in g{let a=&items[*i];rows.push(json!({"id":a.id,"name":format!("#{} {}",n+1,a.name),"bytes":a.bytes,"kind":0,"path":a.path}));}}
 crate::logger::event("PERF",&format!("duplicates candidates={} groups={} skipped={} elapsed_ms={}",items.len(),groups.len(),skipped,start.elapsed().as_millis()));Ok(json!({"rows":rows,"summary":format!("Групп: {} | кандидатов: {} | пропущено при хешировании: {} | лимит 2000 файлов, 64 МиБ, 32 с",groups.len(),items.len(),skipped)}))
}
fn disk_analysis(path:&str,cancel:Cancel)->Result<Value,Box<dyn std::error::Error>>{let c=read_connection(path)?;let deadline=std::time::Instant::now()+std::time::Duration::from_secs(30);c.progress_handler(10000,Some(move||cancel.load(std::sync::atomic::Ordering::Relaxed)||std::time::Instant::now()>deadline));let mut st=c.prepare("SELECT v.root, count(*), coalesce(sum(e.bytes),0), coalesce(sum(e.allocated),0) FROM entries e JOIN volumes v ON v.id=e.volume WHERE e.kind=0 GROUP BY v.id ORDER BY sum(e.bytes) DESC")?;let rows=st.query_map([],|r|Ok(json!({"name":r.get::<_,String>(0)?,"bytes":r.get::<_,i64>(2)?,"path":format!("Файлов: {} | учтено выделенных байт: {}",r.get::<_,i64>(1)?,r.get::<_,i64>(3)?)})))?.collect::<rusqlite::Result<Vec<_>>>()?;Ok(json!({"rows":rows}))}
