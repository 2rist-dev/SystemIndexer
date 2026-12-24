import sqlite3,time,tempfile,pathlib
N=100000
with tempfile.TemporaryDirectory() as d:
 for batch in (1,4096):
  c=sqlite3.connect(pathlib.Path(d)/str(batch));c.execute('PRAGMA journal_mode=WAL');c.execute('PRAGMA synchronous=NORMAL');c.execute('CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,name TEXT,bytes INTEGER)');t=time.perf_counter()
  for i in range(N):
   c.execute('INSERT INTO entries VALUES(?,?,?,?)',(i+1,None if i==0 else 1,str(i),i))
   if (i+1)%batch==0:c.commit()
  c.commit();elapsed=time.perf_counter()-t;assert c.execute('SELECT count(*) FROM entries').fetchone()[0]==N;assert c.execute('PRAGMA quick_check').fetchone()[0]=='ok';print(f'Python SQLite proxy: batch={batch}, {N} rows, {elapsed:.3f}s, {N/elapsed:.0f} rows/s');c.close()
