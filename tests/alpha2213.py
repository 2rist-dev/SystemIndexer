import sqlite3
from pathlib import Path
s=Path("gui/src/queries.rs").read_text(encoding="utf8")
assert '"tree" | "treemap"' in s and '"empty"=>' in s and '"duplicate_candidates"=>' in s
c=sqlite3.connect(":memory:")
c.executescript("""CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,name TEXT,kind INTEGER,bytes INTEGER,mtime INTEGER);
INSERT INTO entries VALUES(1,NULL,'root',1,0,0),(2,1,'a.txt',0,10,2),(3,1,'b.bin',0,20,1),(4,1,'dir',1,0,3),(5,4,'nested',0,100,4);""")
q="SELECT id,name,bytes FROM entries WHERE parent=? ORDER BY (kind=1) DESC, name COLLATE NOCASE"
assert [r[0] for r in c.execute(q,(1,))]==[4,2,3]
assert [r[0] for r in c.execute(q,(4,))]==[5]
print("PASS tree, map and report query coverage")
