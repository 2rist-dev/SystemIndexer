import sqlite3,time
c=sqlite3.connect(':memory:');c.executescript('CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,name TEXT,kind INTEGER,bytes INTEGER);CREATE INDEX parent_idx ON entries(parent);CREATE TABLE directory_totals(id INTEGER PRIMARY KEY,total INTEGER);')
c.executemany('INSERT INTO entries VALUES(?,?,?,?,?)',((i,1,str(i),0,i) for i in range(2,100002)))
s='SELECT c.id,c.name,c.kind,COALESCE(t.total,c.bytes) FROM entries c LEFT JOIN directory_totals t ON t.id=c.id WHERE c.parent IS ?1 ORDER BY COALESCE(t.total,c.bytes) DESC,c.id'
t=time.perf_counter();allrows=c.execute(s,(1,)).fetchall();print('Full result ms',round((time.perf_counter()-t)*1000,2));t=time.perf_counter();page=c.execute(s+' LIMIT ?2 OFFSET ?3',(1,200,0)).fetchall();print('Page ms',round((time.perf_counter()-t)*1000,2));assert page==allrows[:200];assert c.execute(s+' LIMIT ?2 OFFSET ?3',(1,200,200)).fetchall()==allrows[200:400];print('PASS SQL paging')
c.set_progress_handler(lambda:1,100);try_cancel=False
try:c.execute('SELECT sum(a.bytes*b.bytes) FROM entries a,entries b').fetchone()
except sqlite3.OperationalError as e:try_cancel='interrupted' in str(e)
assert try_cancel;print('PASS SQLite cancellation mechanism')
rows=list(range(1000,2200));incoming=list(range(800,1000));merged=incoming+rows;assert merged[:1200]==list(range(800,2000));print('PASS backward buffer model')
