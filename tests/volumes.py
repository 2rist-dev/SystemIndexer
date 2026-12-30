"""Compare searchable snapshots, updates, cancellation, backup and restore."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
from tempfile import TemporaryDirectory


def normalized(db):
    c = sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)
    try:
        rows = c.execute("""WITH RECURSIVE files(id,path) AS (
        SELECT id,name FROM entries WHERE parent IS NULL
        UNION ALL SELECT e.id,f.path||'/'||e.name FROM entries e JOIN files f ON f.id=e.parent)
        SELECT f.path,e.kind,e.bytes,e.allocated,e.file_id,t.total FROM files f JOIN entries e USING(id)
        LEFT JOIN directory_totals t USING(id) ORDER BY f.path""").fetchall()
        assert len(rows) == c.execute("SELECT count(*) FROM entries").fetchone()[0]
        assert c.execute("PRAGMA quick_check").fetchone() == ("ok",)
        return rows
    finally:
        c.close()


def run(exe):
    with TemporaryDirectory() as temp:
        base = Path(temp)
        left, right = base / 'Первый', base / 'Второй'
        for root in (left, right):
            (root / 'папка').mkdir(parents=True)
            (root / 'папка' / 'readme.txt').write_bytes(b"abc")
            (root / 'skip').mkdir()
        file = left / 'папка' / 'readme.txt'
        os.link(file, left / 'alias')
        (left / 'skip' / 'excluded').touch()
        env = {**os.environ, 'SI_EXCLUDE': str(left / 'skip')}
        def call(*args, bad=False, extra=None):
            result = subprocess.run([exe, *args], capture_output=True, env={**env, **(extra or {})}, timeout=60)
            assert (result.returncode != 0) == bad, (args, result.stderr)
            if not bad:
                text = result.stdout.decode('utf-8').strip()
                return json.loads(text) if text.startswith('{') else text

        one, many, backup, restored = [base / (s + '.sqlite') for s in ('one','many','set','restored')]
        call('scan', one, left, right)
        assert call('catalog', one)['layout'] == 'single'
        ctl = base / 'control'
        ctl.mkdir()
        (ctl / 'cancel').touch()
        assert call('scan', many, '--database-layout', 'per-volume', left, right,
                    extra={'SI_CONTROL': str(ctl)}) == 'cancelled'
        details = call('resume', many)
        assert details['parts'] == 1 and details['layout'] == 'per-volume'
        assert normalized(one) == normalized(many)
        assert call('search', one, 'readme').count('readme.txt') == 2
        assert call('search', many, 'readme').count('readme.txt') == 2
        assert not call('search', many, 'excluded')
        part = call('catalog', many)['parts'][0]
        assert part['available'] and part['entries'] == len(normalized(many))
        assert call('catalog-check', many)['integrity'] == 'ok'
        (right / 'added.txt').write_text('change')
        call('refresh', many, '--full')
        assert call('search', many, 'added.txt')
        assert call('backup-set', many, backup)['parts'] == 1
        assert normalized(backup) == normalized(many)
        assert call('catalog-check', backup)['integrity'] == 'ok'
        call('backup-set', many, backup, bad=True)
        call('restore-volume', backup, '../invalid', restored, bad=True)
        call('restore-volume', backup, part['key'], restored)
        assert normalized(restored) == normalized(one)
        assert call('search', restored, 'readme').count('readme.txt') == 2
        call('restore-volume', backup, part['key'], restored, bad=True)
        # Simulate removal of a staging drive. The unified search stays live.
        source = Path(part['path'])
        assert source.resolve().is_relative_to(base.resolve())
        source.rename(source.with_suffix('.offline'))
        assert not call('catalog', many)['parts'][0]['available']
        call('catalog-check', many, bad=True)
        assert call('search', many, 'added.txt')
        assert call('catalog-check', backup)['integrity'] == 'ok'
        print('PASS per-volume merge, grouped roots, exclusions, resume, backups, restore and offline snapshots')


if __name__ == '__main__':
    run(Path(sys.argv[1]).resolve())
