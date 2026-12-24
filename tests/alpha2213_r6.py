import sqlite3, tempfile
from pathlib import Path
with tempfile.TemporaryDirectory() as d:
 p=Path(d)/'checkpoint.sqlite'
 c=sqlite3.connect(p)
 c.executescript('CREATE TABLE scan_queue(id INTEGER PRIMARY KEY, path TEXT); CREATE TABLE entries(id INTEGER PRIMARY KEY,path TEXT); INSERT INTO scan_queue VALUES(1,"root");')
 c.execute('BEGIN'); c.execute('INSERT INTO entries VALUES(1,"root")'); c.execute('INSERT INTO scan_queue VALUES(2,"child")'); c.execute('DELETE FROM scan_queue WHERE id=1'); c.close()
 c=sqlite3.connect(p)
 assert c.execute('SELECT path FROM scan_queue').fetchall()==[('root',)]
 assert c.execute('SELECT count(*) FROM entries').fetchone()==(0,)
 with c:
  c.execute('INSERT INTO entries VALUES(1,"root")'); c.execute('INSERT INTO scan_queue VALUES(2,"child")'); c.execute('DELETE FROM scan_queue WHERE id=1')
 c.close(); c=sqlite3.connect(p)
 assert c.execute('SELECT path FROM scan_queue').fetchall()==[('child',)]
 assert c.execute('SELECT path FROM entries').fetchall()==[('root',)]
 assert c.execute('PRAGMA integrity_check').fetchone()==('ok',)
 c.close()
print('PASS: 5 checkpoint transaction and integrity model assertions')
