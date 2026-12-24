import pathlib, sqlite3, re, tempfile
s=(pathlib.Path(__file__).resolve().parents[1]/'core/src/incremental.rs').read_text()
update=re.search(r'tx.execute\("(UPDATE entries SET bytes=.*?)",params!',s)[1]
delete=re.search(r'tx.execute\("(WITH RECURSIVE subtree.*?)",\[id\]',s)[1]
with tempfile.TemporaryDirectory() as d:
 c=sqlite3.connect(d+'/original.db')
 c.executescript('CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,bytes INTEGER,mtime INTEGER,attrs INTEGER,file_id TEXT,allocated INTEGER); INSERT INTO entries VALUES(1,NULL,0,NULL,0,NULL,NULL),(2,1,0,NULL,0,NULL,NULL),(3,2,10,1,0,"x",10),(4,1,20,1,0,"y",20);')
 c.execute('VACUUM INTO ?',(d+'/copy.db',))
 b=sqlite3.connect(d+'/copy.db')
 assert b.execute(update,(20,1,0,'y',20,4)).rowcount==0
 assert b.execute(update,(30,2,0,'y',30,4)).rowcount==1
 b.execute(delete,(2,))
 assert b.execute('SELECT id,bytes FROM entries ORDER BY id').fetchall()==[(1,0),(4,30)]
 b.rollback()
 assert b.execute('SELECT count(*) FROM entries').fetchone()==(4,)
 assert c.execute('SELECT sum(bytes) FROM entries').fetchone()==(30,)
 b.close();c.close()
print('PASS incremental SQL: unchanged, changed, subtree removal, rollback, source preservation')
