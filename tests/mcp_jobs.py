"""MCP queue, subscriptions and deterministic keyset pagination."""
from pathlib import Path
import json
import os
import sqlite3
import subprocess
import sys
import tempfile
import time
from mcp_stdio import Client


def finish(c, job, expected='completed'):
    until = time.monotonic()+40
    while time.monotonic() < until:
        result = c.call("job_result", job_id=job['job_id'])
        if result['done']:
            assert result['state'] == expected, result
            return result.get('result')
        time.sleep(.025)
    raise AssertionError(result)


def pages(c, filters):
    all_rows = c.call("search_files", limit=200, **filters)["rows"]
    cursor = None
    seen = []
    for _ in range(100):
        opts = dict(filters)
        if cursor is not None:
            opts["cursor"] = cursor
        page = c.call("search_files", limit=3, **opts)
        seen.extend(page["rows"])
        cursor = page["next_cursor"]
        assert bool(cursor) == page["has_more"]
        if not cursor:
            break
    assert [r["id"] for r in all_rows] == [r["id"] for r in seen], filters
    assert len({r["id"] for r in seen}) == len(seen) and seen
    assert all(r["volume_id"] == r["volume"] and "volume_state" in r for r in seen)
    return seen


def run(exe):
    with tempfile.TemporaryDirectory(prefix='si-mcp-') as temp:
        base = Path(temp)
        left, right, other = [base / d for d in ('Альфа','Бета','Другая')]
        db = base / 'index.sqlite'
        for root in (left, right, other):
            root.mkdir()
            (root/'sub').mkdir()
            for i in range(11):
                name = root/'sub'/f'ТЕСТ_{i:02}.bin' if i%2 else root/f'file-тест_{i:02}.bin'
                name.write_bytes(b'1234'*(i%3))
                os.utime(name, (1700000000,1700000000+i%4))
        subprocess.run([exe,'scan',db,'--database-layout','per-volume',left,right,other],check=True,capture_output=True)
        c = Client(exe, db)
        try:
            assert {"start_job","job_status","job_list","job_cancel","job_pause","job_resume","job_result"} <= c.tools
            assert c.call("database_catalog")["layout"] == "per-volume"
            c.call("start_job", operation="backup_database", bad=True)
            c.call("start_job", operation="maintain_database", bad=True)
            c.call("start_job", operation="diagnostics_report", arguments={"path":"x"},bad=True)
            c.call("start_job", operation="check_catalog", arguments=[],bad=True)
            c.call("cleaner_preview",ids=[True],bad=True)
            c.call("search_files",roots=[1],bad=True)
            c.call("search_files",volumes=[],bad=True)
            c.call("search_files",volumes=[1],volume=1,bad=True)
            assert c.call("explain_search",name='тест')['explanation']['strategy']=='fts5'
            for sort in ("id","name","size","mtime","path","relevance"):
                for order in ("asc","desc"):
                    rows=pages(c,dict(name="тест",roots=[str(left),str(right)],sort=sort,order=order))
                    assert len(rows)==22
                    if sort!='name':
                        field={"size":"bytes","relevance":"score"}.get(sort,sort)
                        values=[r[field] for r in rows]
                        if field=='path':
                            values=[v.lower() for v in values]
                        assert values==sorted(values,reverse=order=="desc")
            assert len(pages(c,dict(name="file-",mode="prefix",volumes=[1,2])))==12
            assert len(pages(c,dict(name="тест*",mode="glob",volumes=[2])))==5
            cur=c.call("search_files",limit=1,name='bin')["next_cursor"]
            c.call("search_files",cursor=cur,name="тест",bad=True)
            c.call("search_files",cursor=cur,name="bin",offset=1,bad=True)
            c.call("search_files",cursor=cur,sort="size",name="bin",bad=True)
            paused=[c.call("start_job",operation="diagnostics_report",paused=True) for _ in range(8)]
            c.call("start_job",operation="diagnostics_report",bad=True)
            for j in paused[1:]:
                c.call("job_cancel",job_id=j["job_id"])
                finish(c,j,"cancelled")
            assert c.call("job_status",job_id=paused[0]["job_id"])["state"]=="paused"
            assert len(c.call("job_list")["jobs"])==8
            assert c.call("search_files",name="тест")["rows"]
            c.call("job_resume",job_id=paused[0]["job_id"])
            assert finish(c,paused[0])["files"]==33
            deep=finish(c,c.call("start_job",operation="diagnostics_report",arguments={"deep":True}))
            assert deep["integrity"]=="ok" and deep["fts_bytes"]>0 and len(deep["coverage"])==3,deep
            assert finish(c,c.call("start_job",operation="check_catalog"))["integrity"]=="ok"
            assert len(c.rpc("resources/list",{})["result"]["resources"])==4
            for url in ["status","changes","cleaner-rules","catalog"]:
                r=c.rpc("resources/read",{"uri":"system-indexer://local/"+url})
                assert json.loads(r["result"]["contents"][0]["text"])
            assert "error" in c.rpc("resources/read",{"uri":db.as_uri()})
        finally:
            c.close()
        print("PASS 12 cursor orders, equal keys, multiple roots, invalid arguments, queue limits and read-only jobs")
        c=Client(exe,db,'--full-access')
        try:
            j=c.call("start_job",operation="backup_database",arguments={"include_volumes":True})
            backup=finish(c,j)
            assert backup['parts']==1
            subprocess.run([exe,'catalog-check',backup['path']],capture_output=True,check=True)
            j=c.call("start_job",operation="migrate_database")
            migrated=finish(c,j)
            assert migrated["source_unchanged"]
            assert subprocess.check_output([exe,'search',migrated['path'],'тест']).count(b".bin")==33
            j=c.call("start_job",operation="maintain_database",arguments={"analyze":True,"fts_optimize":True,"integrity_check":True,"wal_checkpoint":True})
            assert "integrity_check" in finish(c,j)["actions"]
            # Simulate a v3 file with an accidentally dropped search table.
            with sqlite3.connect(db) as connection:
                connection.execute('DROP TABLE name_search')
            connection.close()
            assert c.call("explain_search",name='тест')['explanation']['strategy']!='fts5'
            j=c.call("start_job",operation="maintain_database",arguments={"rebuild_search":True,"fts_optimize":True})
            maintenance=finish(c,j)
            assert maintenance["actions"]==["rebuild_search","fts_optimize"]
            assert Path(maintenance["backup"]).is_file()
            with sqlite3.connect(maintenance["backup"]) as before:
                assert not before.execute("SELECT 1 FROM sqlite_schema WHERE name='name_search'").fetchone()
                assert before.execute('SELECT count(*) FROM entries WHERE kind=0').fetchone()==(33,)
            before.close()
            assert c.call("explain_search",name='тест')['explanation']['strategy']=='fts5'
            assert len(c.call("search_files",name="тест",limit=100)["rows"])==33
            j=c.call("start_job",operation="cleaner_scan")
            assert "rows" in finish(c,j)
            (left/'new.dat').write_bytes(b'x')
            j=c.call("start_job",operation="refresh_index",arguments={"full":True})
            assert finish(c,j)["changed"]>=1
            c.call("search_files",cursor=cur,name='bin',bad=True)
            uri="system-indexer://local/changes"
            assert not c.rpc("resources/subscribe",{"uri":uri})["result"]
            time.sleep(.1)
            (right/'subscription.tmp').write_bytes(b'x')
            subprocess.run([exe,"refresh",db,'--full'],capture_output=True,check=True)
            import concurrent.futures
            with concurrent.futures.ThreadPoolExecutor(1) as pool:
                pending=pool.submit(c.read)
                try:
                    notification=pending.result(timeout=6)
                except concurrent.futures.TimeoutError:
                    c.p.terminate()
                    raise
            assert notification["method"]=="notifications/resources/updated" and notification["params"]["uri"]==uri
            c.rpc("resources/unsubscribe",{"uri":uri})
        finally:
            c.close()
        print("PASS MCP snapshot set, migration, FTS maintenance, refresh, generation change and subscribed notification")


if __name__=='__main__':
    run(Path(sys.argv[1]).resolve())
