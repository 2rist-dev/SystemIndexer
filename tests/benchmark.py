r"""Measure time to a searchable index, including process startup and SQLite close.
Examples: py -3 tests/benchmark.py build/portable/system-indexer.exe E:\ --runs 5
"""
import argparse
import json
import os
from pathlib import Path
import sqlite3
from statistics import median
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("exe", type=Path)
parser.add_argument("roots", nargs="+")
parser.add_argument("--runs", type=int, default=3)
parser.add_argument("--engine", choices=["auto", "mft", "directory"], default="auto")
parser.add_argument("--layout", choices=["single", "per-volume"], default="single")
options = parser.parse_args()
if not 1 <= options.runs <= 100:
    parser.error("runs must be between 1 and 100")
durations = []
for _ in range(options.runs):
    with TemporaryDirectory(prefix="system-indexer-bench-") as temp:
        base = Path(temp)
        path = base / "index.sqlite"
        env = dict(os.environ, SI_EXCLUDE=os.environ.get("SI_EXCLUDE", "") + "\n" + str(base),
                   SI_ENGINE=options.engine)
        args = [str(options.exe.resolve()), "scan", str(path)]
        if options.layout != "single":
            args.extend(["--database-layout", options.layout])
        started = perf_counter()
        output = subprocess.check_output([*args, *options.roots], env=env)
        elapsed = perf_counter() - started
        result = json.loads(output)
        db = sqlite3.connect(path.as_uri() + "?mode=ro", uri=True)
        try:
            assert db.execute("PRAGMA quick_check").fetchone() == ("ok",)
            assert db.execute("SELECT status FROM scan_state").fetchone() == ("complete",)
            exact = db.execute("SELECT count(*),sum(kind=0),sum(kind=1),sum(bytes) FROM entries").fetchone()
            assert exact[1:] == db.execute("SELECT sum(files),sum(dirs),sum(bytes) FROM volume_stats").fetchone()
            db.execute("SELECT rowid FROM name_search WHERE name_search MATCH 'test' LIMIT 1").fetchone()
        finally:
            db.close()
        durations.append(elapsed)
        print(json.dumps(dict(seconds=round(elapsed, 4), entries=exact[0], errors=result["errors"],
                              database_bytes=path.stat().st_size, total_bytes=sum(f.stat().st_size for f in base.rglob("*.sqlite")), engine=result.get("engine"),
                              phases_ms=result.get("timings"))), flush=True)
print(json.dumps(dict(median_seconds=round(median(durations), 4), runs=len(durations))))
