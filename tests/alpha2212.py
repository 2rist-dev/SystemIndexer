import sqlite3,time
c=sqlite3.connect(':memory:');c.execute('create table entries(id integer primary key,name text,parent integer)');c.executemany('insert into entries values(?,?,?)',[(1,'G:\\',None),(2,'Games',1)]+[(i,str(i)+'.exe',2) for i in range(3,100003)])
def run(cached):
 cache={}; calls=0; out=[]
 for i in range(3,1003):
  chain=[]; base='';cur=i
  while cur is not None:
   if cached and cur in cache:base=cache[cur];break
   n,p=c.execute('select name,parent from entries where id=?',(cur,)).fetchone();calls+=1;chain.append((cur,n));cur=p
  for k,n in reversed(chain):
   base=base+('' if not base or base.endswith('\\') else '\\')+n
   if cached:cache[k]=base
  out.append(base)
 return out,calls
start=time.perf_counter();a,x=run(False);old=time.perf_counter()-start
start=time.perf_counter();b,y=run(True);new=time.perf_counter()-start
assert a==b and y==1002 and x==3000
print(f'PASS path equality; queries {x} -> {y}; {old*1000:.2f} -> {new*1000:.2f} ms')
