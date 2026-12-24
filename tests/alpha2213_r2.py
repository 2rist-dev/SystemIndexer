import sqlite3,re,pathlib
s=pathlib.Path('gui/src/backend.rs').read_text(); c=sqlite3.connect(':memory:');c.executescript('CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,name TEXT,kind INTEGER,bytes INTEGER); INSERT INTO entries VALUES(1,NULL,"root",1,0),(2,1,"a",0,10),(3,1,"b",0,10),(4,1,"empty",1,0),(5,1,"nonempty",1,0),(6,5,"c",0,20),(7,5,"zero",0,0);')
q=re.search(r'let sql=match mode \{"empty"=>"([^"]+)", _=>"([^"]+)"',s)
assert q
assert [r[0] for r in c.execute(q[1],(100,0))]==[4]
assert [r[0] for r in c.execute(q[2],(100,0))]==[2,3]
assert [r[0] for r in c.execute(q[2],(1,1))]==[3]
print('PASS: 3 SQL checks: empty folders, size candidates, pagination')
