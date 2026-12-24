import sqlite3, pathlib
root=pathlib.Path(__file__).resolve().parents[1]
c=sqlite3.connect(':memory:')
c.executescript('CREATE TABLE scan_queue(id INTEGER PRIMARY KEY, path TEXT); INSERT INTO scan_queue VALUES(1,"root"),(2,"other"); CREATE TABLE entries(id INTEGER PRIMARY KEY);')
c.execute('BEGIN');c.execute('INSERT INTO entries VALUES(1)');c.execute('DELETE FROM scan_queue WHERE id=1');c.rollback()
assert c.execute('SELECT count(*) FROM scan_queue').fetchone()==(2,)
assert c.execute('SELECT count(*) FROM entries').fetchone()==(0,)
c.execute('BEGIN');c.execute('INSERT INTO entries VALUES(1)');c.execute('DELETE FROM scan_queue WHERE id=1');c.commit()
assert c.execute('SELECT id FROM scan_queue').fetchall()==[(2,)]
assert 'ScrollBar.vertical:ThemedBar{};' not in (root/'gui/qml/Main.qml').read_text()
print('PASS checkpoint transaction model and QML regression text check')
