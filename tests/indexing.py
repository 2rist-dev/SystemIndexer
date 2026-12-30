"""Test a real suspended queue and a directory exceeding two 4096-entry pages."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory
import time


def run(exe):
    with TemporaryDirectory(prefix='systemindexer-flow-') as tmp:
        work = Path(tmp)
        controls, root, db = work / 'control', work / 'файлы', work / 'test.sqlite'
        for folder in (controls, root):
            folder.mkdir()
        large = root / 'много имён'
        large.mkdir()
        for i in range(8300):
            (large / f'номер {i:05d}.dat').touch()
        for i in range(200):
            d = root / f'группа {i:03d}'
            d.mkdir()
            (d / 'запись.bin').write_bytes(b'abc')
        original = root / 'origin.txt'
        original.write_bytes(b'x' * 5000)
        os.link(original, root / 'link.txt')
        env = {**os.environ, 'SI_CONTROL': str(controls), 'SI_BATCH': '128',
               'SI_WORKERS': '2', 'SI_ENGINE': 'mft'}
        (controls / 'pause').touch()
        p = subprocess.Popen([exe, 'scan', db, root], stdout=subprocess.PIPE,
                             stderr=subprocess.PIPE, env=env)
        try:
            for _ in range(250):
                if (controls / 'progress').exists():
                    break
                time.sleep(.02)
            assert p.poll() is None
            (controls / 'cancel').touch()
            stdout, stderr = p.communicate(timeout=15)
            assert p.returncode == 0 and stdout.strip() == b'cancelled', (stdout, stderr)
        finally:
            if p.poll() is None:
                p.kill()
                p.wait()
        for f in ('pause', 'cancel'):
            (controls / f).unlink()
        out = subprocess.check_output([exe, 'resume', db, '--profile', 'network'], env=env, timeout=40)
        stats = json.loads(out)
        assert stats['workers'] == 2 and stats['engine'] == 'directory'
        if os.name == 'nt':
            assert stats['fallback'], stats
        assert (stats['files'], stats['dirs'], stats['bytes']) == (8502, 202, 10600), stats
        assert stats['errors'] == 0 and stats['visited'] == stats['dirs']
        assert all(k in stats['timings'] for k in ('enumerate_write', 'identity', 'search', 'statistics'))
        con = sqlite3.connect(db)
        try:
            assert con.execute('pragma integrity_check').fetchone() == ('ok',)
            assert con.execute('select identities from volume_physical_stats').fetchone() == (8501,)
            assert con.execute('select count(*) from name_search where name_search match ?', ('"номер"',)).fetchone() == (8300,)
            assert con.execute('select count(*) from entries x left join entries p on p.id=x.parent where x.parent is not null and p.kind is not 1').fetchone() == (0,)
            assert con.execute('select count(*) from (select name,parent from entries group by name,parent having count(*)>1)').fetchone() == (0,)
            assert con.execute('select max(total) from directory_totals').fetchone() == (10600,)
        finally:
            con.close()
        out = subprocess.check_output([exe, 'refresh', db, '--full'], timeout=30)
        assert json.loads(out)['changed'] == 0, out
        print('PASS 8,300 files in one directory, 200 subfolders, links, fallback, resume, full reconciliation')


if __name__ == '__main__':
    run(Path(sys.argv[1]).resolve())
