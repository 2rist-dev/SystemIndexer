import sqlite3
from pathlib import Path
sql=Path("core/src/stats.sql").read_text(); live=Path("core/src/live.sql").read_text()
c=sqlite3.connect(":memory:")
c.executescript("""CREATE TABLE errors(volume INTEGER,path TEXT,message TEXT); CREATE TABLE scan_config(rules TEXT); CREATE TABLE index_meta(singleton INTEGER PRIMARY KEY,revision INTEGER,prepared_at INTEGER,checked_at INTEGER,changed_at INTEGER); INSERT INTO scan_config VALUES(''); INSERT INTO index_meta VALUES(1,1,0,NULL,NULL); CREATE TABLE entries(id INTEGER PRIMARY KEY,volume INTEGER,name TEXT,kind INTEGER,bytes INTEGER,file_id TEXT,allocated INTEGER);
INSERT INTO entries VALUES(1,1,'Alpha.txt',0,10,'a',4096),(2,1,'alphabet',0,20,'b',8192),(3,1,'folder',1,0,NULL,NULL);""")
c.executescript(sql)
assert c.execute("select * from volume_stats").fetchall()==[(1,2,1,30)]
c.executescript("CREATE VIRTUAL TABLE IF NOT EXISTS name_search USING fts5(name,content='entries',content_rowid='id',tokenize='trigram'); INSERT INTO name_search(name_search) VALUES('rebuild');")
for _ in range(2):
    c.executescript(sql); c.executescript("CREATE VIRTUAL TABLE IF NOT EXISTS name_search USING fts5(name,content='entries',content_rowid='id',tokenize='trigram'); INSERT INTO name_search(name_search) VALUES('rebuild');")
assert c.execute("select count(*) from name_search").fetchone()[0]==3
for term in ("alpha","PHA","a.t"):
    assert c.execute("select id from entries where lower(name) like '%'||lower(?)||'%' order by id",(term,)).fetchall()
print("PASS derived statistics and FTS rebuild")
