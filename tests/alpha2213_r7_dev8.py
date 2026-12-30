import sqlite3
from pathlib import Path
sql=Path("core/src/stats.sql").read_text(encoding="utf8")
c=sqlite3.connect(":memory:")
c.executescript("""CREATE TABLE entries(id INTEGER PRIMARY KEY,volume INTEGER,kind INTEGER,file_id TEXT,allocated INTEGER,bytes INTEGER);
INSERT INTO entries VALUES(1,1,0,'a',4096,4),(2,1,0,'a',4096,4),(3,1,0,'b',NULL,5),(4,1,0,NULL,512,1),(5,2,0,'a',4096,4);""")
c.executescript(sql)
assert c.execute("SELECT * FROM volume_physical_stats ORDER BY volume").fetchall()==[(1,3,4608,1),(2,1,4096,0)]
c.execute("UPDATE entries SET allocated=8192 WHERE id=2"); c.executescript(sql)
assert c.execute("SELECT * FROM volume_physical_stats WHERE volume=1").fetchone()==(1,3,512,2)
print("PASS physical hardlink accounting")
