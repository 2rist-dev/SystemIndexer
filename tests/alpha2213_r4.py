import sqlite3,tempfile, pathlib, concurrent.futures, threading
from contextlib import closing
with tempfile.TemporaryDirectory() as d:
 p=pathlib.Path(d)/'index.sqlite'; c=sqlite3.connect(p);c.execute('create table entries(id integer, parent integer, bytes integer)');c.executemany('insert into entries values(?,?,?)',[(i,1,i) for i in range(1000)]);c.commit();c.close()
 def read(limit):
  with closing(sqlite3.connect(p)) as c:return c.execute('select id from entries where parent=1 order by bytes desc,id limit ?',(limit,)).fetchall()
 with concurrent.futures.ThreadPoolExecutor(2) as ex:
  a=ex.submit(read,20);b=ex.submit(read,200);assert a.result()==b.result()[:20];assert len(b.result())==200
 c=sqlite3.connect(p);c.set_progress_handler(lambda:1,1)
 try:c.execute('select count(*) from entries').fetchone();raise AssertionError('not cancelled')
 except sqlite3.OperationalError as e:assert 'interrupt' in str(e)
 c.set_progress_handler(None,0);assert c.execute('select count(*) from entries').fetchone()==(1000,);c.close()
 p.rename(p.with_suffix('.old'));assert not p.exists()
print('PASS: independent SQL reads, map limit, cancellation, handler reset, closed database rename (Python/SQLite model)')
