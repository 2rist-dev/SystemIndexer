import sqlite3,re,pathlib
root=pathlib.Path(__file__).resolve().parents[1]
s=(root/'core/src/parallel.rs').read_text()
create=re.search(r'tx.execute_batch\("(CREATE TEMP TABLE rollup.*?)"\)',s)[1]
invalid=re.search(r'query_row\("(SELECT count\(\*\) FROM entries e LEFT JOIN.*?)"',s)[1]
missing=re.search(r'query_row\("(SELECT \(SELECT count\(\*\) FROM entries\).*?)"',s)[1]
for cycle in (False,True):
 c=sqlite3.connect(':memory:');c.executescript('CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,volume INTEGER,kind INTEGER,bytes INTEGER); INSERT INTO entries VALUES(1,NULL,1,1,0),(2,9,1,1,0),(3,2,1,0,100),(9,1,1,1,0),(10,9,1,0,100);')
 if cycle:c.execute('UPDATE entries SET parent=2 WHERE id=9')
 assert c.execute(invalid).fetchone()==(0,)
 c.executescript(create)
 assert c.execute(missing).fetchone()==((4,) if cycle else (0,))
 if not cycle:
  for i,p in c.execute('SELECT id,parent FROM rollup ORDER BY depth DESC').fetchall():
   if p is not None:c.execute('UPDATE rollup SET total=total+(SELECT total FROM rollup WHERE id=?) WHERE id=?',(i,p))
  assert c.execute('SELECT total FROM rollup WHERE id IN (1,2,9) ORDER BY id').fetchall()==[(200,),(100,),(200,)]
 c.execute('UPDATE entries SET parent=999 WHERE id=3');assert c.execute(invalid).fetchone()==(1,)
 c.close()
print('PASS actual rollup SQL: nonmonotonic IDs, logical hardlink totals, cycle and orphan detection')
