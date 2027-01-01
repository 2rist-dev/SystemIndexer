"""Batch paths and revision-independent change cursors via real MCP clients."""
from contextlib import closing
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time

from mcp_stdio import Client


def run(exe):
    with tempfile.TemporaryDirectory(prefix='si-feed-') as tmp:
        base = Path(tmp)
        root = base/'Каталог'
        other = base/'Недоступно'
        root.mkdir()
        other.mkdir()
        original = other/'stored'
        original.write_bytes(b'old')
        db = base/'feed.sqlite'
        subprocess.run([exe,'scan',db,root,other],capture_output=True,check=True,timeout=30)
        other.rename(base/'disconnected')
        files = [root/f'Отчёт-{n:03}.log' for n in range(500)]
        with closing(Client(exe,db)) as reader, closing(Client(exe,db,'--full-access')) as writer:
            for c in (reader,writer):
                assert {'changes_since','get_entries'}<=c.tools
            zero = reader.call('changes_since')
            assert not zero['rows'] and not zero['resync_required']
            for n,p in enumerate(files):
                p.write_bytes(bytes(n+1))
            writer.call('refresh_paths',paths=[str(files[0])])
            selected = files[-94:]+[files[0],root/'нет',base/'x',original,other/'missing',files[0]]
            paths = [str(x) for x in selected]
            paths[0]=paths[0].upper().replace('\\','/')
            start = time.monotonic()
            batch = reader.call('get_entries',paths=paths)
            elapsed = (time.monotonic()-start)*1000
            rows = batch['rows']
            assert len(rows)==100 and [r['requested_path'] for r in rows]==paths
            assert [r['index'] for r in rows]==list(range(100))
            assert [r['entry']['bytes'] for r in rows[:94]]==list(range(407,501))
            assert [r['state'] for r in rows[-6:]]==['indexed','not_indexed','outside_index','unavailable','unavailable','indexed']
            assert rows[-3]['indexed'] and not rows[-2]['indexed'] and rows[-1]['entry']==rows[-6]['entry']
            reader.call('get_entries',paths=paths+['X'],bad=True)
            reader.call('get_entries',paths=[],bad=True)
            reader.call('get_entries',paths=paths,generation='previous',bad=True)
            reader.call('search_files',fields=['bad'],bad=True)
            filtered = dict(ext='log',fields=['path','bytes'],limit=30,sort='path')
            part = reader.call('search_files',**filtered)
            assert all(set(r)=={'path','bytes'} for r in part['rows'])
            second = reader.call('search_files',**filtered,cursor=part['next_cursor'])
            assert second['rows'][0]['path']==str(files[30])
            print(f'PASS 100 ordered paths in {elapsed:.1f} ms, missing, offline, duplicates, projection and cursor')
            page = reader.call('changes_since',limit=30,**zero['checkpoint'])
            seen, extra = [], 0
            previous = page['next_cursor']
            assert page['until_seq']==500
            reader.call('changes_since',cursor=previous,after_seq=0,bad=True)
            while True:
                assert page['until_seq']==500 and not page['resync_required']
                seen.extend(page['rows'])
                if not page['has_more']:
                    break
                extra+=1
                path = root/f'new-{extra}'
                path.write_bytes(b'pending')
                writer.call('refresh_paths',paths=[str(path)])
                page = reader.call('changes_since',cursor=page['next_cursor'],limit=30)
            assert [r['seq'] for r in seen]==list(range(1,501))
            assert {r['path'] for r in seen}==set(map(str,files))
            tail = reader.call('changes_since',**page['checkpoint'])
            assert len(tail['rows'])==extra==16
            assert not tail['has_more'] and tail['high_water']==516
            assert not reader.call('changes_since',**tail['checkpoint'])['rows']
            assert reader.call('changes_since',generation='unrelated',after_seq=0)['resync_required']
            print('PASS 500 changes in 17 pages, 16 interleaved commits caught on next poll')
        with closing(Client(exe,db)) as reader:
            assert reader.call('changes_since',cursor=previous)['rows'][0]['seq']==31
            with closing(sqlite3.connect(db)) as c:
                c.execute("DELETE FROM change_log WHERE seq=40")
                c.commit()
            assert reader.call('changes_since',cursor=previous)['reason']=='journal_gap'
            with closing(sqlite3.connect(db)) as c:
                c.executescript("""WITH RECURSIVE t(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM t WHERE n<10001)
                    INSERT INTO change_log(at,action,path,kind,bytes) SELECT unixepoch(),'created','synthetic-'||n,0,0 FROM t;
                    DELETE FROM change_log WHERE seq<=(SELECT max(seq)-10000 FROM change_log);""")
                c.commit()
            expired = reader.call('changes_since',cursor=previous)
            assert expired['resync_required'] and expired['reason']=='history_expired'
            assert not reader.call('changes_since',**expired['checkpoint'])['resync_required']
            print('PASS restart, internal journal gap, retention expiry and fresh checkpoint')


if __name__=='__main__':
    run(Path(sys.argv[1]).resolve(strict=True))
