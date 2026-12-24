import sqlite3, pathlib, re
s=pathlib.Path('gui/src/backend.rs').read_text()
c=sqlite3.connect(':memory:')
c.executescript('create table entries(id integer,name text,kind integer,bytes integer,allocated integer,volume integer); create table volumes(id integer,root text); insert into volumes values(1,"C:"),(2,"D:"); insert into entries values(1,"a",0,3,4,1),(2,"b",0,3,4,2),(3,"c",0,5,null,1),(4,"d",1,3,0,1),(5,"e",0,0,0,1);')
q=re.search(r'"(SELECT id,name,bytes FROM entries WHERE kind=0 AND bytes BETWEEN.*?)"',s)[1]
assert [r[0] for r in c.execute(q)]==[1,2]
q=re.search(r'"(SELECT v.root, count\(\*\).*?)"',s)[1]
assert c.execute(q).fetchall()==[('C:',3,8,4),('D:',1,3,4)]
print('PASS: R5 candidate selection and disk totals SQL')
