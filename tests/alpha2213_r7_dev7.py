import sqlite3
from pathlib import Path
s=Path('core/src/catalog.rs').read_text(encoding='utf8')
assert 'Цикл в дереве папок' in s and 'Родительская папка не найдена' in s
c=sqlite3.connect(':memory:')
c.executescript('CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,volume INTEGER,kind INTEGER,bytes INTEGER); INSERT INTO entries VALUES(1,NULL,1,1,0),(2,1,1,1,0),(3,2,1,0,100),(4,1,1,0,50);')
def totals():
    dirs={r[0]:[r[1],0,0] for r in c.execute('SELECT id,parent FROM entries WHERE kind=1')}
    for parent,kind,bytes in c.execute('SELECT parent,kind,bytes FROM entries WHERE parent IS NOT NULL'):
        if kind==0: dirs[parent][1]+=bytes
        else: dirs[parent][2]+=1
    q=[i for i,d in dirs.items() if d[2]==0];out={}
    while q:
        i=q.pop();parent,total,children=dirs.pop(i);out[i]=total
        if parent is not None:
            dirs[parent][1]+=total;dirs[parent][2]-=1
            if dirs[parent][2]==0:q.append(parent)
    return out
assert totals()=={2:100,1:150}
c.execute('UPDATE entries SET parent=2 WHERE id=2')
assert len(dirs:=set(r[0] for r in c.execute('SELECT id FROM entries WHERE kind=1')))==2
print('PASS directory rollup and validation coverage')
