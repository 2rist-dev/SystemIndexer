"""Scoped refresh and changed drive letters, without mounting a real volume."""
from contextlib import closing
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time

from mcp_jobs import finish
from mcp_stdio import Client


def run(exe):
    with tempfile.TemporaryDirectory(prefix='si-roots-') as tmp:
        base = Path(tmp)
        db = base/'index.sqlite'
        a, b = base/'Первый', base/'Второй'
        sub = a/'подпапка'
        deep = sub/'ниже'
        ignored = sub/'исключено'
        for folder in [deep, ignored, b]:
            folder.mkdir(parents=True)
        (ignored/'secret').write_bytes(b'ignored')
        subprocess.run([exe,'scan',db,a,b],check=True,capture_output=True,
            env={**os.environ,'SI_EXCLUDE':str(ignored)},timeout=30)

        def query(sql):
            with closing(sqlite3.connect(db)) as c:
                return c.execute(sql).fetchall()

        before = query('SELECT * FROM journal_checkpoint ORDER BY volume')
        files = [deep/'selected', a/'outside', b/'other']
        for f in files:
            f.write_bytes(b'fresh')
        with closing(Client(exe,db)) as reader, closing(Client(exe,db,'--full-access')) as writer:
            assert 'refresh_index' not in reader.tools
            reader.call('refresh_index',path=str(sub),bad=True)
            result = finish(writer,writer.call('start_job',operation='refresh_index',arguments={'path':str(sub)}))
            assert result['errors']==0 and result['visited']==2, result
            assert query('SELECT name FROM entries WHERE kind=0')==[('selected',)]
            assert reader.call('get_entry',path=str(a))['bytes']==5
            assert before == query('SELECT * FROM journal_checkpoint ORDER BY volume')
            finish(writer,writer.call('start_job',operation='refresh_index',arguments={'path':str(base)}),'failed')
            writer.call('refresh_index',path=str(a))
            for _ in range(250):
                if len(query('SELECT id FROM entries WHERE kind=0'))==2:
                    break
                time.sleep(.02)
            assert query('SELECT name FROM entries WHERE kind=0 ORDER BY name')==[('outside',),('selected',)]
            assert before == query('SELECT * FROM journal_checkpoint ORDER BY volume')
            roots = reader.call('index_status')['rows']
            assert all(x['volume_state']=='online' and x['checked_at'] for x in roots)
        print('PASS recursive scoped refresh, sibling isolation, unchanged USN, full and read-only MCP')
        if os.name != 'nt':
            return
        import ctypes
        mask = ctypes.windll.kernel32.GetLogicalDrives()
        # Change only our private index. Never touch or create the unused mount.
        missing = next((chr(65+i) for i in range(25,3,-1) if mask & (1<<i)==0),None)
        if not missing or not query('SELECT guid FROM si_devices WHERE volume=1'):
            print('SKIP volume GUID remap, requires local drive and one unused letter')
            return
        old = missing+str(a)[1:]
        old_rule = missing+str(ignored)[1:]
        with closing(sqlite3.connect(db)) as c:
            c.execute("UPDATE volumes SET root=? WHERE id=1",[old])
            c.execute("UPDATE entries SET name=? WHERE volume=1 AND parent IS NULL",[old])
            c.execute("UPDATE scan_config SET rules=?",[old_rule])
            c.commit()
        with closing(Client(exe,db,'--full-access')) as writer:
            before = writer.call('index_status')
            assert next(x for x in before['rows'] if x['volume']==1)['volume_state']=='unavailable'
            result = finish(writer,writer.call('start_job',operation='refresh_index',arguments={}))
            after = writer.call('index_status')
            assert result['errors']==0 and after['generation']!=before['generation']
            assert writer.call('get_entry',path=str(files[0]))['bytes']==5
            assert query('SELECT rules FROM scan_config')==[(str(ignored),)]
            assert query('SELECT name FROM entries WHERE kind=0 ORDER BY name')==[('other',),('outside',),('selected',)]
            assert query("SELECT previous_path,path FROM change_log WHERE action='renamed'")==[(old,str(a))]
            assert query('PRAGMA integrity_check')==[('ok',)]
        print('PASS simulated drive change, GUID and directory identity, exclusions and journal')


if __name__ == '__main__':
    run(Path(sys.argv[1]).resolve(strict=True))
