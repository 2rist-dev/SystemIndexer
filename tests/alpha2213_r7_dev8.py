import sqlite3,pathlib
root=pathlib.Path(__file__).resolve().parents[1]
s=(root/'core/src/upgrade.sql').read_text().split('DROP TABLE IF EXISTS volume_physical_stats;')[1]
c=sqlite3.connect(':memory:')
c.executescript('CREATE TABLE entries(id INTEGER PRIMARY KEY,volume INTEGER,kind INTEGER,file_id TEXT,allocated INTEGER); INSERT INTO entries VALUES(1,1,0,"a",4096),(2,1,0,"a",4096),(3,1,0,"b",NULL),(4,1,0,NULL,512),(5,2,0,"a",4096);')
c.executescript('DROP TABLE IF EXISTS volume_physical_stats;'+s)
assert c.execute('SELECT * FROM volume_physical_stats ORDER BY volume').fetchall()==[(1,3,4608,1),(2,1,4096,0)]
c.execute('UPDATE entries SET allocated=8192 WHERE id=2');c.executescript('DROP TABLE IF EXISTS volume_physical_stats;'+s)
assert c.execute('SELECT * FROM volume_physical_stats WHERE volume=1').fetchone()==(1,3,512,2)
print('PASS physical hardlink accounting and inconsistent allocation')
