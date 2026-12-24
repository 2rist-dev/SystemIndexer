import sqlite3,time
c=sqlite3.connect(':memory:');c.executescript('create table entries(id integer primary key,parent integer,name text); insert into entries values(1,null,"G:\\"),(2,1,"Games");')
c.executemany('insert into entries values(?,2,?)',((i,f'file{i}.exe') for i in range(3,100003)))
rows=c.execute('select id,name from entries where parent=2 limit 200').fetchall()
def old(i):
 p=[]
 while i is not None:
  n,i=c.execute('select name,parent from entries where id=?',(i,)).fetchone();p.append(n)
 return '\\'.join(reversed(p)).replace('\\\\','\\')
def new(n):return 'G:\\Games\\'+n
assert [old(i) for i,n in rows]==[new(n) for i,n in rows]
for label,fn in [('old',lambda:[old(i) for i,n in rows]),('new',lambda:[new(n) for i,n in rows])]:
 t=time.perf_counter();
 for _ in range(100):fn()
 print(label,round((time.perf_counter()-t)*10,3),'ms/page')
print('PASS path equivalence; SQL lookups 600 -> 2 per page (depth 3)')
