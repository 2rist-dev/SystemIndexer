import sqlite3,re,pathlib
s=pathlib.Path('gui/src/backend.rs').read_text(); c=sqlite3.connect(':memory:');c.executescript('CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,name TEXT,kind INTEGER,bytes INTEGER,mtime INTEGER); INSERT INTO entries VALUES(1,NULL,"root",1,0,0),(2,1,"a.txt",0,10,2),(3,1,"b.bin",0,20,1),(4,1,"dir",1,0,3),(5,4,"nested",0,100,4); CREATE TABLE directory_totals(id INTEGER PRIMARY KEY,total INTEGER); INSERT INTO directory_totals VALUES(1,130),(4,100);')
prefixes=re.findall(r'"(WITH (?:RECURSIVE )?children AS .*?)"',s);assert len(prefixes)==2
base=re.search(r'let base=format!\("(.*?)"\)',s)[1]; query=re.search(r'let sql=format!\("(\{base\} WHERE.*?)"\)',s)[1]
for prefix in prefixes:
 b=base.replace('{prefix}',prefix)
 for sort,direction,expected in [('t.total','DESC',[4,3,2]),('c.name COLLATE NOCASE','ASC',[4,2,3]),('c.mtime','ASC',[4,3,2])]:
  q=query.replace('{base}',b).replace('{folders}','(c.kind=1) DESC,').replace('{sort}',sort).replace('{direction}',direction)
  assert [r[0] for r in c.execute(q,(1,10,0,-1,0,999,''))]==expected
  assert [r[0] for r in c.execute(q,(1,10,0,0,0,999,'.txt'))]==[2]
  assert [r[0] for r in c.execute(q,(1,1,1,-1,0,999,''))]==expected[1:2]
 assert [r[0] for r in c.execute(b+' ORDER BY t.total DESC,c.id LIMIT 200',(1,))]==[4,3,2]
print('PASS: 20 SQL assertions, cached and recursive totals, sort/filter/pagination/map')
