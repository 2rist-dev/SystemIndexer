"""Measure search and external file changes through the actual stdio server.

Run separately from the test suite. Only temporary indexes and files are used.
Times include the local MCP round trip and response decoding, not GUI rendering.
"""
import argparse
from contextlib import closing
import json
import math
import os
from pathlib import Path
import sqlite3
import statistics
import subprocess
import tempfile
from time import perf_counter, sleep

from mcp_stdio import Client


def timings(samples):
    values = sorted(samples)
    return dict(n=len(values), median_ms=round(statistics.median(values), 2),
                p95_ms=round(values[math.ceil(.95 * len(values)) - 1], 2),
                max_ms=round(values[-1], 2))


def seed(source, root, folders):
    # Freeze the v1 input format so the executable being measured builds its
    # own current search tables and indexes through its standard migration.
    with closing(sqlite3.connect(source)) as con:
        con.executescript("""
            PRAGMA user_version=1;
            CREATE TABLE volumes(id INTEGER PRIMARY KEY, root TEXT);
            CREATE TABLE entries(id INTEGER PRIMARY KEY, volume INTEGER, parent INTEGER,
              name TEXT, kind INTEGER, bytes INTEGER, mtime INTEGER, attrs INTEGER,
              file_id TEXT, allocated INTEGER);
            CREATE TABLE errors(volume INTEGER, path TEXT, message TEXT);
            CREATE TABLE mounts(volume INTEGER, path TEXT);
            CREATE TABLE scan_state(status TEXT);
            INSERT INTO scan_state VALUES('complete');
            CREATE TEMP TABLE digits AS WITH RECURSIVE t(n) AS
              (SELECT 0 UNION ALL SELECT n+1 FROM t WHERE n<999) SELECT n FROM t;
        """)
        con.execute("INSERT INTO volumes VALUES(1,?)", (str(root),))
        con.execute("INSERT INTO entries(id,volume,parent,name,kind,bytes) "
                    "VALUES(1,1,NULL,?,1,0)", (str(root),))
        con.executemany("INSERT INTO entries(id,volume,parent,name,kind,bytes) VALUES(?,1,1,?,1,0)",
                        ((i + 2, f'folder-{i:03d}') for i in range(folders)))
        # Keep the two exact hits at the end of the corpus in every run.
        con.execute("""
            INSERT INTO entries(id,volume,parent,name,kind,bytes,mtime)
            SELECT :folders+2+a.n*1000+b.n, 1, a.n+2,
              CASE WHEN a.n=:folders-1 AND b.n=999 THEN 'ЯД'
                   WHEN a.n=:folders-1 AND b.n=998 THEN 'ID'
                   WHEN b.n%10=0 THEN printf('event-%03d-%03d.log',a.n,b.n)
                   WHEN b.n%10=1 THEN printf('отчёт-%03d-%03d.txt',a.n,b.n)
                   ELSE printf('sample-%03d-%03d.txt',a.n,b.n) END,
              0, b.n+10, 1700000000+a.n*1000+b.n
            FROM (SELECT id-2 AS n FROM entries WHERE parent=1) a CROSS JOIN digits b
        """, dict(folders=folders))
        assert con.execute("SELECT count(*) FROM entries").fetchone() == (folders * 1001 + 1,)
        con.commit()


def search(exe, base, samples, millions):
    folders = millions * 1000
    root, source, db = base / 'Тест', base / 'seed.sqlite', base / 'search.sqlite'
    root.mkdir()
    seed(source, root, folders)
    subprocess.run([exe, 'migrate', source, db], check=True, stdout=subprocess.DEVNULL,
                   timeout=180 * millions)
    fragment = f'отчёт-{folders - 1:03d}-991'
    logs = [f'event-000-{i:03d}.log' for i in range(0, 300, 10)]
    queries = [
        ('exact_ascii', dict(name='id', mode='exact'), ['ID']),
        ('exact_cyrillic', dict(name='яд', mode='exact'), ['ЯД']),
        ('fragment', dict(name=fragment), [fragment + '.txt']),
        ('log_id', dict(ext='.log', sort='id'), logs),
        ('log_path', dict(ext='.log', sort='path'), logs),
    ]
    results = {key: [] for key, _, _ in queries}
    methods = {}
    with closing(Client(exe, db)) as client:
        for step in range(samples + 1):
            # Rotate the query order. The first round only warms up the server.
            start = step % len(queries)
            for key, args, expected in queries[start:] + queries[:start]:
                before = perf_counter()
                response = client.call('search_files', limit=30, **args)
                elapsed = (perf_counter() - before) * 1000
                assert [row['name'] for row in response['rows']] == expected, key
                assert response['has_more'] == (len(expected) == 30), key
                methods[key] = response['method']
                if step:
                    results[key].append(elapsed)
    return dict(files=folders * 1000, folders=folders, database_bytes=db.stat().st_size,
                queries={key: dict(method=methods[key], **timings(values))
                         for key, values in results.items()})


def wait_for(check, label):
    deadline = perf_counter() + 8
    while not check():
        if perf_counter() >= deadline:
            raise TimeoutError(f'Index did not converge after {label}')
        sleep(.01)


def live(exe, base, samples):
    root, db = base / 'fixture', base / 'live.sqlite'
    root.mkdir()
    subprocess.run([exe, 'scan', db, '--engine', 'directory', root], check=True,
                   stdout=subprocess.DEVNULL, timeout=30)
    results = {key: [] for key in ('create', 'resize', 'rename', 'delete')}
    with closing(Client(exe, db, '--full-access', '--watch')) as client:
        wait_for(lambda: client.call('index_status')['monitor']['live_roots'] == 1, 'watch start')

        def current():
            rows = client.call('search_files', name='live-test-', mode='prefix', limit=5)['rows']
            return [(row['name'], row['bytes']) for row in rows]

        for step in range(samples + 1):
            a, b = root / f'live-test-{step:03d}.txt', root / f'live-test-{step:03d}.bak'
            for key, action, expected in [
                ('create', lambda: a.write_bytes(b'file'), [(a.name, 4)]),
                ('resize', lambda: a.write_bytes(b'changed'), [(a.name, 7)]),
                ('rename', lambda: a.rename(b), [(b.name, 7)]),
                ('delete', b.unlink, []),
            ]:
                action()
                before = perf_counter()
                wait_for(lambda: current() == expected, key)
                if step:
                    results[key].append((perf_counter() - before) * 1000)
    with closing(sqlite3.connect(db.as_uri() + '?mode=ro', uri=True)) as con:
        assert con.execute("PRAGMA integrity_check").fetchone() == ('ok',)
        assert con.execute("SELECT sum(files),sum(bytes) FROM volume_stats").fetchone() == (0, 0)
    return dict(poll_ms=10, events={k: timings(v) for k, v in results.items()},
                total=timings([ms for values in results.values() for ms in values]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('exe', type=Path)
    parser.add_argument('--mode', choices=['all', 'search', 'live'], default='all')
    parser.add_argument('--samples', type=int, default=100, help='samples per case, after warm-up')
    parser.add_argument('--millions', type=int, choices=[1, 10, 20], default=1,
                        help='number of synthetic files in millions for search')
    parser.add_argument('--temp-dir', type=Path, help='parent folder for temporary data')
    options = parser.parse_args()
    if not 1 <= options.samples <= 10000:
        parser.error('samples must be between 1 and 10000')
    if options.mode != 'search' and os.name != 'nt':
        parser.error('live changes require Windows, use --mode search on other platforms')
    if not __debug__:
        parser.error('run without -O to keep response validation enabled')
    exe = options.exe.resolve(strict=True)
    # Do not inherit custom scan roots, controls or exclusions from another run.
    for key in list(os.environ):
        if key.startswith('SI_'):
            del os.environ[key]
    report = dict(version=subprocess.check_output([exe, '--version'], timeout=10).decode().strip())
    for mode in ('search', 'live'):
        if options.mode not in ('all', mode):
            continue
        with tempfile.TemporaryDirectory(prefix='si-mcp-benchmark-', dir=options.temp_dir) as tmp:
            base = Path(tmp).resolve()
            if mode == 'search':
                report[mode] = search(exe, base, options.samples, options.millions)
            else:
                report[mode] = live(exe, base, options.samples)
    print(json.dumps(report, indent=2))


if __name__ == '__main__':
    main()
