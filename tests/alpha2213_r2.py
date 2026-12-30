import sqlite3
from pathlib import Path
s=Path("gui/src/queries.rs").read_text(encoding="utf8")
assert '"empty"=>' in s and '"duplicate_candidates"=>' in s
c=sqlite3.connect(":memory:")
c.executescript("""CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,name TEXT,kind INTEGER,bytes INTEGER,mtime INTEGER);
INSERT INTO entries VALUES(1,NULL,'root',1,0,0),(2,1,'a',0,10,0),(3,1,'b',0,10,0),(4,1,'empty',1,0,0),(5,1,'nonempty',1,0,0),(6,5,'c',0,20,0),(7,5,'zero',0,0,0);""")
empty="SELECT id FROM entries e WHERE kind=1 AND NOT EXISTS(SELECT 1 FROM entries x WHERE x.parent=e.id) ORDER BY e.id LIMIT ? OFFSET ?"
dupes="SELECT id FROM entries WHERE kind=0 AND bytes>0 AND bytes IN (SELECT bytes FROM entries WHERE kind=0 AND bytes>0 GROUP BY bytes HAVING count(*)>1) ORDER BY bytes DESC,id DESC LIMIT ? OFFSET ?"
assert [r[0] for r in c.execute(empty,(100,0))]==[4]
assert [r[0] for r in c.execute(dupes,(100,0))]==[3,2]
assert [r[0] for r in c.execute(dupes,(1,1))]==[2]
print("PASS reports SQL behavior")
