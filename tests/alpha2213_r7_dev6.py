import sqlite3,pathlib
r=pathlib.Path(__file__).resolve().parents[1]
c=sqlite3.connect(':memory:')
c.executescript('CREATE TABLE incremental_queue(parent INTEGER PRIMARY KEY,volume INTEGER,path TEXT); INSERT INTO incremental_queue VALUES(1,1,"root"); CREATE TABLE entries(id INTEGER PRIMARY KEY);')
for commit in (False,True):
 c.execute('BEGIN');c.execute('INSERT INTO entries VALUES(2)');c.execute('INSERT INTO incremental_queue VALUES(2,1,"child")');c.execute('DELETE FROM incremental_queue WHERE parent=1');c.commit() if commit else c.rollback()
 assert c.execute('SELECT parent FROM incremental_queue').fetchall()==([(2,)] if commit else [(1,)])
 assert c.execute('SELECT count(*) FROM entries').fetchone()[0]==int(commit)
assert 'take(4097)' in (r/'core/src/checkpoint.rs').read_text()
assert 'r.parent' in (r/'core/src/journal_checkpoint.rs').read_text()
print('PASS incremental queue atomic replay model, bounded listing and FRN static checks')
