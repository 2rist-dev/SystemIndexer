"""Time navigation through rendering the first 200 rows, with real offscreen Qt."""
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile

from benchmark_mcp import seed, timings
from desktop import qt


def benchmark(exe, gui, samples=30):
    for key in list(os.environ):
        if key.startswith("SI_"):
            del os.environ[key]
    with tempfile.TemporaryDirectory(prefix="si-desktop-bench-") as temp:
        base = Path(temp)
        data = base/"Data"
        data.mkdir()
        root = base/"Корень"
        root.mkdir()
        (data/"settings.ini").write_text("[General]\nfirstSetup=false\nautoUpdate=false\nshowMap=false\n", "utf-8")
        db = data/"index.sqlite"
        source = base/"original.sqlite"
        seed(source, root, 100)
        with closing(sqlite3.connect(source)) as c:
            c.execute("UPDATE entries SET parent=2 WHERE kind=0")
            c.commit()
        subprocess.run([exe, "migrate", source, db], check=True, capture_output=True, timeout=60)
        steps = [dict(until="ready && hasDb && !busy && !summaryBusy", eval="autoMode(false)")]
        for i in range(samples+1):
            steps += [
                dict(eval="navigate(1)", wait=2),
                dict(until="!busy && rows.length===100 && rows[0].id===2", poll=2,
                     startMeasure=True, eval="navigate(2)", wait=2),
                dict(until="!busy && rows.length===200 && hasMore", poll=2,
                     **{"assert": 'rows[0].name==="event-000-000.log" && rows[199].name==="event-001-990.log"'},
                     endMeasure="folder", wait=5),
            ]
        events = qt(gui, data, steps)
        times = [float(line.split()[-1]) for line in events.splitlines() if line.startswith("MEASURE folder ")]
        assert len(times) == samples+1
        return dict(version=subprocess.check_output([exe, "--version"]).decode().strip(),
                    rows=100000, page=200, **timings(times[1:]))


if __name__ == "__main__":
    print(json.dumps(benchmark(*[Path(arg).resolve(strict=True) for arg in sys.argv[1:3]]), indent=2))
