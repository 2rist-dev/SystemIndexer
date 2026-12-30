import sqlite3
from pathlib import Path
s=Path("core/src/stats.sql").read_text(encoding="utf8")
assert "volume_stats" in s and "volume_physical_stats" in s
c=sqlite3.connect(":memory:")
c.executescript("""CREATE TABLE entries(id INTEGER,volume INTEGER,name TEXT,kind INTEGER,bytes INTEGER,file_id TEXT,allocated INTEGER);
INSERT INTO entries VALUES(1,1,'a',0,3,'a',4),(2,2,'b',0,3,'b',4),(3,1,'c',0,5,'c',NULL),(4,1,'d',1,3,NULL,0),(5,1,'e',0,0,'e',0);
""")
c.executescript(s)
assert c.execute("select volume,files,dirs,bytes from volume_stats order by volume").fetchall()==[(1,3,1,8),(2,1,0,3)]
assert c.execute("select volume,identities,allocated_known,unknown from volume_physical_stats order by volume").fetchall()==[(1,3,4,1),(2,1,4,0)]
print("PASS statistics SQL behavior")
