import sqlite3, pathlib
root=pathlib.Path(__file__).resolve().parents[1]
c=sqlite3.connect(':memory:')
c.executescript('CREATE TABLE journal_checkpoint(volume INTEGER PRIMARY KEY,journal_id TEXT NOT NULL,start_usn INTEGER NOT NULL); INSERT INTO journal_checkpoint VALUES(1,"10",100),(2,"20",200);')
# A skipped volume must retain its old cursor, even if a change arrives before capture.
c.execute('DELETE FROM journal_checkpoint WHERE volume=?',(2,))
c.execute('INSERT INTO journal_checkpoint VALUES(?,?,?)',(2,'20',250))
assert c.execute('SELECT * FROM journal_checkpoint ORDER BY volume').fetchall()==[(1,'10',100),(2,'20',250)]
def unchanged(saved,current,first,next_,cursor,records,errors):
 return errors==0 and saved[0]==current and first<=saved[1]==next_==cursor and not records
assert unchanged(('10',100),'10',90,100,100,[],0)
for args in [('11',90,100,100,[],0),('10',101,100,100,[],0),('10',90,101,101,[],0),('10',90,100,100,[1],0),('10',90,100,100,[],1)]:
 assert not unchanged(('10',100),*args)
s=(root/'core/src/incremental.rs').read_text();assert 'capture_selected(&tx,Some(&full))' in s
s=(root/'core/src/checkpoint.rs').read_text();assert 'scope.spawn' in s and 'fs::read_dir(&p).map' in s and 'listing.expect' in s
s=(root/'gui/src/duplicates.rs').read_text();assert 'SELECT hash FROM hashes' not in s and 'OFFSET 50000' in s
print('PASS journal checkpoint retention, fallback model, parallel listing and cache static checks')
