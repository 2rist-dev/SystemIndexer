import sqlite3, pathlib
root=pathlib.Path(__file__).resolve().parents[1]
c=sqlite3.connect(':memory:')
c.executescript('CREATE TABLE entries(id INTEGER PRIMARY KEY,volume INTEGER,name TEXT,kind INTEGER,bytes INTEGER); INSERT INTO entries VALUES(1,1,"Alpha.txt",0,10),(2,1,"alphabet",0,20),(3,1,"folder",1,0);')
c.execute("ALTER TABLE entries ADD COLUMN file_id TEXT")
c.execute("ALTER TABLE entries ADD COLUMN allocated INTEGER")
sql=(root/'core/src/upgrade.sql').read_text()
for _ in range(2): c.executescript(sql)
assert c.execute('select * from volume_stats').fetchall()==[(1,2,1,30)]
assert c.execute('pragma user_version').fetchone()==(2,)
for term in ['alpha','PHA','a.t','"xx','   ']:
 a=c.execute('select id from entries where instr(lower(name),lower(?))>0 order by id',(term,)).fetchall()
 b=c.execute('select id from entries where id in (select rowid from name_search where name match (char(34)||replace(?,char(34),char(34)||char(34))||char(34))) and instr(lower(name),lower(?))>0 order by id',(term,term)).fetchall()
 assert a==b,(term,a,b)
print('PASS R7-dev2 derived indexes, repeat rebuild, search equivalence')
