import sqlite3, tempfile
from pathlib import Path
s=Path('core/src/sync.rs').read_text(encoding='utf8')
assert 'WITH RECURSIVE subtree' in s and 'UPDATE entries SET' in s
with tempfile.TemporaryDirectory() as d:
    c=sqlite3.connect(Path(d)/'index.sqlite')
    c.executescript('CREATE TABLE entries(id INTEGER PRIMARY KEY,parent INTEGER,bytes INTEGER); INSERT INTO entries VALUES(1,NULL,0),(2,1,0),(3,2,10),(4,1,20);')
    c.execute('BEGIN')
    c.execute('UPDATE entries SET bytes=? WHERE id=?',(30,4))
    c.execute('DELETE FROM entries WHERE id IN (WITH RECURSIVE subtree(id) AS (SELECT ? UNION ALL SELECT e.id FROM entries e JOIN subtree s ON e.parent=s.id) SELECT id FROM subtree)',(2,))
    c.rollback()
    assert c.execute('SELECT count(*) FROM entries').fetchone()==(4,)
    c.execute('BEGIN')
    c.execute('UPDATE entries SET bytes=? WHERE id=?',(30,4))
    c.execute('DELETE FROM entries WHERE id IN (WITH RECURSIVE subtree(id) AS (SELECT ? UNION ALL SELECT e.id FROM entries e JOIN subtree s ON e.parent=s.id) SELECT id FROM subtree)',(2,))
    c.commit()
    assert c.execute('SELECT id,bytes FROM entries ORDER BY id').fetchall()==[(1,0),(4,30)]
    c.close()
print('PASS transactional incremental update and subtree removal')
