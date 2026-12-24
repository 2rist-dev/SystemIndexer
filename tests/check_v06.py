import sqlite3,re,sys,time
from pathlib import Path
c=sqlite3.connect(sys.argv[1]);s=(Path(__file__).resolve().parents[1]/'gui/src/backend.rs').read_text()
for prefix,args in [('SELECT v.root',()),('SELECT id,name,bytes,kind FROM entries WHERE kind=0',('',20,0)),('SELECT id,name,bytes,kind FROM entries WHERE instr',('test',20,0)),('SELECT path,message',(20,0)),('WITH RECURSIVE children',(None,200,0)),('SELECT id,name,kind,bytes FROM entries WHERE bytes',(1048576,0,9223372036854775807))]:
 q=next(x for x in re.findall(r'"([^"\n]+)"',s) if x.startswith(prefix));t=time.monotonic();r=c.execute(q,args).fetchmany(200);print('PASS',prefix,len(r),round(time.monotonic()-t,3),'s');assert r
 if prefix.startswith('WITH'): assert sum(x[3] for x in r)==c.execute('SELECT sum(bytes) FROM entries WHERE kind=0').fetchone()[0]
print('PASS tree total matches logical file size')
q=next(x for x in re.findall(r'"([^"\n]+)"',s) if x.startswith('SELECT id,name,bytes FROM entries WHERE kind=0 AND name COLLATE'))
r=c.execute(q,(200,0)).fetchall();assert r;print('PASS tools',len(r))
assert c.execute('PRAGMA quick_check').fetchone()[0]=='ok';print('PASS quick_check')

