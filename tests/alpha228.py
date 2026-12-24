import sqlite3,time
c=sqlite3.connect(':memory:');c.executescript('CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,kind INTEGER,bytes INTEGER); CREATE INDEX p ON entries(parent);')
c.executemany('INSERT INTO entries VALUES(?,?,?,?)',[(1,None,1,0),(2,1,1,0)]+[(i,2,0,10) for i in range(3,100003)])
t=time.perf_counter();c.executescript('CREATE TABLE directory_totals(id INTEGER PRIMARY KEY,total INTEGER NOT NULL); INSERT INTO directory_totals SELECT id,0 FROM entries WHERE kind=1; CREATE TEMP TABLE rollup(id INTEGER PRIMARY KEY,parent INTEGER,total INTEGER); INSERT INTO rollup SELECT id,parent,CASE WHEN kind=0 THEN bytes ELSE 0 END FROM entries;')
for i,p in c.execute('SELECT id,parent FROM rollup ORDER BY id DESC'):
 if p is not None:c.execute('UPDATE rollup SET total=total+(SELECT total FROM rollup WHERE id=?1) WHERE id=?2',(i,p))
c.execute('UPDATE directory_totals SET total=(SELECT total FROM rollup WHERE rollup.id=directory_totals.id)');assert c.execute('SELECT total FROM directory_totals ORDER BY id').fetchall()==[(1000000,),(1000000,)];print('PASS rollup 100000 files',round(time.perf_counter()-t,3),'s')
t=time.perf_counter();assert c.execute('SELECT COALESCE(t.total,c.bytes) FROM entries c LEFT JOIN directory_totals t ON t.id=c.id WHERE c.parent IS ?',(1,)).fetchone()==(1000000,);print('PASS cached directory lookup',round((time.perf_counter()-t)*1000,3),'ms')
