"""End-to-end Cleaner regression tests. Never use the actual user's profile."""
import ctypes
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
from mcp_stdio import Client
from mcp_jobs import finish

OLD = 1_700_000_000


def create(p, data=b'sample', old=True):
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_bytes(data)
    if old:
        os.utime(p, (OLD, OLD))
    return p


def preview(c, ids):
    return c.call('cleaner_preview', ids=ids)


def confirm(c, action, ids, token, verb, **kwargs):
    return c.call(action, ids=ids, dry_run=False, preview_token=token, confirm=verb, **kwargs)


def run(exe, base):
    assert Path(os.environ['LOCALAPPDATA']) == base / 'Profile'
    local = base / 'Profile'
    db = base / 'catalog.sqlite'
    temp = local / 'Temp'
    source = create(temp / 'hello.tmp', b'test1')
    other = create(temp / 'другой.tmp', b'test2')
    sub = create(temp / 'project' / 'temp.tmp')
    doc = create(temp / 'Документ.txt')
    late = create(temp / 'recent.tmp', old=False)
    hidden = create(temp / 'hidden.tmp')
    assert ctypes.windll.kernel32.SetFileAttributesW(str(hidden), 2)
    link = create(temp / 'hard.tmp')
    os.link(link, temp / 'alias.tmp')
    cache = local/'Google'/'Chrome'/'User Data'/'Profile 1'/'Cache'/'Cache_Data'
    chromium = create(cache/'f_ab1234', b'cached')
    credentials = create(cache/'Login Data')
    dump = create(local/'CrashDumps'/'example.exe.999.dmp')
    arbitrary = create(base/'Work'/'Temp'/'file.tmp')
    app = create(base/'Downloads'/'app.msi')
    build = create(base/'Work'/'target'/'run.dll')
    log = create(base/'Logs'/'run.log')
    bin_file = create(base/'$Recycle.Bin'/'S-test'/'$R000.doc')
    ordinary = base/'NoMatch'
    for i in range(250):
        create(ordinary/f'big-{i:03}.bin',b'1'*160)
    create(ordinary/'big.bin',b'1'*500)
    empty = base/'Work'/'empty'
    empty.mkdir()
    os.utime(empty, (OLD, OLD))
    fake = base/'Work'/'Fake'
    fake.mkdir()
    roots = [local,base/'Work',ordinary,app.parent,log.parent,bin_file.parents[1]]
    subprocess.run([exe,'scan',db,*roots], check=True, capture_output=True)
    vault = local/'SystemIndexer'/'Quarantine'
    with sqlite3.connect(db) as cx:
        total=cx.execute('SELECT count(*) FROM entries WHERE parent IS NOT NULL').fetchone()[0]
    cx.close()
    c=Client(exe,db)
    try:
        group=c.call('cleaner_scan',categories=['temp','logs'],limit=100)
        assert group['total_count']==sum(g['count'] for g in group['groups'] if g['category'] in ('temp','logs'))
        assert {x['category'] for x in group['rows']} <= {'temp','logs'} and group['total_count']>0
        c.call('cleaner_scan',categories=['duplicates'],bad=True)
        c.call('cleaner_scan',categories=['logs'],category='temp',bad=True)
        potential=c.call('cleaner_scan',quarantine_only=True)['rows']
        assert {str(source),str(chromium),str(dump)} <= {x['path'] for x in potential}
        assert not {str(doc),str(arbitrary),str(credentials),str(sub)} & {x['path'] for x in potential}
        assert not vault.exists()
        assert not {'cleaner_apply','cleaner_restore','cleaner_exclude','cleaner_purge','cleaner_history'} & c.tools
        c.call('start_job',operation='cleaner_apply',arguments={'ids':[1]},bad=True)
        c.call('cleaner_apply',ids=[1],bad=True)
        r=c.call('cleaner_scan',min_bytes=0,limit=1)
        assert r['visited']==total and r['has_more'] and r['total_count']>10,r
        assert r['bytes']==sum(g['bytes'] for g in r['groups'])
        assert r['total_count']==sum(g['count'] for g in r['groups'])
        opts=dict(category='temp',under=str(local),min_bytes=0)
        all_rows=c.call('cleaner_scan',limit=100,**opts)
        pages=[]
        for i in range(0,all_rows['total_count'],2):
            page=c.call('cleaner_scan',limit=2,offset=i,**opts)
            assert page['bytes']==all_rows['bytes'] and page['total_count']==all_rows['total_count']
            pages.extend(page['rows'])
        assert pages==all_rows['rows']
        assert source in [Path(x['path']) for x in pages]
        assert arbitrary not in [Path(x['path']) for x in pages]
        assert late not in [Path(x['path']) for x in pages]
        assert len(pages)==len({x['id'] for x in pages})
        for category, path in [('downloads_old',None),('installers',app),('empty_dirs',empty),('logs',log),('browser_cache',chromium),('crash_dumps',dump),('build_cache',build),('recycle_bin',bin_file)]:
            r=c.call('cleaner_scan',category=category,min_bytes=0,limit=100)
            if path:
                assert str(path) in [x['path'] for x in r['rows']], (category,r)
        assert c.call('cleaner_scan',category='large_old',large_bytes=300)['total_count']==1
        assert c.call('cleaner_scan',category='duplicates',min_bytes=100)['total_count']==250
        assert c.call('cleaner_scan',category='temp',min_bytes=5,under=str(local),older_than_days=0)['total_count']==len(pages)+1
        entry=c.call('get_entry',path=str(source))
        pr=preview(c,[entry['id']])
        assert not pr['eligible_count'] and 'fingerprint' not in pr['rows'][0]
        c.call('cleaner_preview',ids=[1,1],bad=True)
        assert not vault.exists()
    finally:
        c.close()
    print('PASS full analysis, stable totals and pages, scoped filters, 11 rules and read-only isolation')
    c=Client(exe,db,'--full-access')
    try:
        def index(p):
            return c.call('get_entry',path=str(p))['id']
        first,second=index(source),index(other)
        assert 'cleaner_purge' in c.tools
        blocked=[index(p) for p in (late,doc,hidden,arbitrary,credentials,sub,link,app,dump.parent)]
        protected=preview(c,blocked)
        assert protected['eligible_count']==0,protected
        for p in [source,other,chromium,dump]:
            pr=preview(c,[index(p)])
            assert pr['eligible_count']==1,pr
            assert pr['rows'][0]['fingerprint']['sha256']==hashlib.sha256(p.read_bytes()).hexdigest()
        pr=preview(c,[first])
        token=pr['preview_token']
        c.call('cleaner_apply',ids=[first],confirm='quarantine',dry_run=False,bad=True)
        c.call('cleaner_apply',ids=[first],dry_run=False,preview_token=token,bad=True)
        confirm(c,'cleaner_apply',[second],token,'quarantine',bad=True)
        assert c.call('cleaner_apply',ids=[first])['dry_run']
        assert source.exists() and other.exists()
        # Preserve the timestamp and length to ensure the digest is checked.
        create(source,b'abcd1')
        confirm(c,'cleaner_apply',[first],token,'quarantine',bad=True)
        assert source.read_bytes()==b'abcd1'
        create(source,b'test1')
        old_path=temp/'file-elsewhere'
        source.rename(old_path)
        create(source,b'test1')
        assert not preview(c,[first])['eligible_count']
        assert source.read_bytes()==old_path.read_bytes()
        source.rename(temp/'other-old')
        old_path.rename(source)
        # A separate client is subscribed to rule changes.
        reader=Client(exe,db)
        uri='system-indexer://local/cleaner-rules'
        assert 'result' in reader.rpc('resources/subscribe',{'uri':uri})
        ex=c.call('cleaner_exclude',ids=[first])
        action=confirm(c,'cleaner_exclude',[first],ex['preview_token'],'exclude')
        assert Path(action['log_path']).is_file()
        import concurrent.futures
        with concurrent.futures.ThreadPoolExecutor(1) as pool:
            try:
                msg=pool.submit(reader.read).result(timeout=6)
                assert msg['method']=='notifications/resources/updated' and msg['params']['uri']==uri
            except concurrent.futures.TimeoutError:
                reader.p.terminate()
                raise
            else:
                reader.close()
        assert not preview(c,[first])['eligible_count']
        assert str(source) not in [e['path'] for e in c.call('cleaner_scan',category='temp')['rows']]
        paths=c.call('cleaner_rules')['exclusions']
        assert len(paths)==1 and paths[0]==str(source).lower()
        include=c.call('cleaner_exclude',remove=True,paths=paths)
        c.call('cleaner_exclude',remove=True,paths=paths,confirm='include',preview_token=include['preview_token'],dry_run=False)
        assert not c.call('cleaner_rules')['exclusions']
        # Even a row deliberately changed through full DML must not permit
        # following a junction substituted for a trusted Cache directory.
        trigger=cache.parent
        saved=trigger.with_name('Cache-backup')
        trigger.rename(saved)
        subprocess.run(['cmd.exe','/d','/c','mklink','/J',str(trigger),str(saved)],check=True,capture_output=True)
        try:
            assert preview(c,[index(chromium)])['eligible_count']==0
        finally:
            trigger.rmdir()
            saved.rename(trigger)
        fake_id=index(arbitrary)
        c.call('execute_sql',sql='UPDATE entries SET name=? WHERE id=?',params=['..\\Temp\\hello.tmp',fake_id])
        assert not preview(c,[fake_id])['eligible_count']
        assert c.call('cleaner_history')['total_count']==2
        # A single user-selected object must never be moved twice even if
        # SQL created a second entry with a distinct ID for that same path.
        c.call('execute_sql',sql='INSERT INTO entries(volume,parent,name,kind,bytes,mtime,attrs,file_id,allocated) SELECT volume,parent,name,kind,bytes,mtime,attrs,file_id,allocated FROM entries WHERE id=?',params=[first])
        mirror=c.call('query_sql',sql='SELECT max(id) FROM entries')['rows'][0][0]
        c.call('cleaner_preview',ids=[first,mirror],bad=True)
        c.call('execute_sql',sql='DELETE FROM entries WHERE id=?',params=[mirror])
        assert source.exists()
        ids=[first,second,index(doc)]
        token=preview(c,ids)['preview_token']
        job=c.call('start_job',operation='cleaner_apply',arguments={'ids':ids,'confirm':'quarantine','dry_run':False,'preview_token':token})
        applied=finish(c,job)
        assert applied['job_id']==job['job_id']
        assert applied['quarantined']==2 and applied['skipped']==1 and applied['freed_bytes']==0,applied
        assert doc.is_file() and not source.exists() and not other.exists()
        assert applied['index_updated'] and not applied['refresh_recommended'], applied
        c.call('get_entry', path=str(source), bad=True)
        assert all(x['path'] != str(source) for x in c.call('search_files', name='hello.tmp')['rows'])
        op=applied['operation_id']
        folder=Path(applied['log_path']).parent
        assert folder.is_relative_to(vault)
        manifest=json.loads((folder/'manifest.json').read_text('utf-8'))
        assert manifest['rows'][0]['moved_at'] and manifest['rows'][0]['fingerprint']
        assert c.call('cleaner_history',operation_id=op)['quarantined']==2
        assert c.call('cleaner_history',operation_id=op,limit=1)['has_more']
        # Simulate an interrupted write after the file was moved but before
        # the final status was saved in the manifest.
        manifest['rows'][0]['state']='pending'
        (folder/'manifest.json').write_text(json.dumps(manifest),encoding='utf-8')
        assert c.call('cleaner_history',operation_id=op)['quarantined']==2
        confirm(c,'cleaner_apply',ids,token,'quarantine',bad=True)
        c.call('cleaner_restore',ids=[first],operation_id='../'*16+'a',bad=True)
        c.call('cleaner_restore',ids=[first],operation_id=op,dry_run=False,bad=True)
        new=create(source,b'NEW')
        assert c.call('cleaner_restore',ids=[first],operation_id=op)['eligible_count']==0
        assert new.read_bytes()==b'NEW'
        new.rename(temp/'preserved.txt')
        # A beta.6 filename with a suffix must be recoverable by exact file ID.
        original=folder/'files'/f'{first}.bin'
        original.rename(original.with_name(original.name+'имя'))
        create(folder/'files'/f'{first}.bin-extra',b'other')
        restore=c.call('cleaner_restore',ids=[first],operation_id=op)
        assert restore['eligible_count']==1 and restore['dry_run']
        restored=confirm(c,'cleaner_restore',[first],restore['preview_token'],'restore',operation_id=op)
        assert restored['changed']==1 and source.read_bytes()==b'test1'
        assert restored['index_updated'] and c.call('get_entry',path=str(source))['bytes']==5
        assert not c.call('cleaner_restore',ids=[first],operation_id=op)['eligible_count']
        purge=c.call('cleaner_purge',ids=[second],operation_id=op)
        assert purge['irreversible'] and purge['dry_run']
        confirm(c,'cleaner_purge',[second],restore['preview_token'],'purge_quarantine',operation_id=op,bad=True)
        assert (folder/'files'/f'{second}.bin').exists()
        purged=confirm(c,'cleaner_purge',[second],purge['preview_token'],'purge_quarantine',operation_id=op)
        assert purged['purged']==1 and not (folder/'files'/f'{second}.bin').exists()
        assert doc.is_file() and link.is_file()
        assert (folder/'files'/f'{first}.bin-extra').read_bytes()==b'other'
        # Both source and destination cover all UTF-16 alignment offsets.
        fixtures=[create(temp/('длина'+('я'*i)+'.tmp'),bytes([i])*100) for i in range(16)]
        subprocess.run([exe,'refresh',db,'--full'],check=True,capture_output=True)
        group=[index(p) for p in fixtures]
        moved=confirm(c,'cleaner_apply',group,preview(c,group)['preview_token'],'quarantine')
        assert moved['quarantined']==len(group),moved
        content=Path(moved['log_path']).parent/'files'
        assert sorted(p.name for p in content.iterdir())==sorted(f'{x}.bin' for x in group)
        opts=dict(operation_id=moved['operation_id'])
        batch=c.call('cleaner_restore',ids=group,**opts)
        assert batch['eligible_count']==len(group)
        confirm(c,'cleaner_restore',group,batch['preview_token'],'restore',**opts)
        assert all(p.read_bytes()==bytes([i])*100 for i,p in enumerate(fixtures))
        # A changed file in quarantine is neither restored nor purged.
        did=index(dump)
        q=confirm(c,'cleaner_apply',[did],preview(c,[did])['preview_token'],'quarantine')
        assert q['quarantined']==1
        obj=Path(q['log_path']).parent/'files'/f'{did}.bin'
        create(obj,b'Xample')
        for action in ('cleaner_restore','cleaner_purge'):
            assert c.call(action,ids=[did],operation_id=q['operation_id'])['eligible_count']==0
        assert obj.exists() and not dump.exists()
    finally:
        c.close()
    subprocess.run([exe,'refresh',db,'--full'],check=True,capture_output=True)
    c=Client(exe,db,'--full-access')
    try:
        assert not c.call('search_files',name='manifest.json')['rows']
        assert c.call('cleaner_history',operation_id=op)['restored']==1
        assert c.call('get_entry',path=str(source))['bytes']==5
    finally:
        c.close()
    print('PASS quarantine safety, stale hashes, reparse/hard links, exclusions, jobs, restore conflict, tamper and separate purge')


if __name__=='__main__':
    if sys.platform!='win32':
        raise SystemExit('Windows required')
    with tempfile.TemporaryDirectory(prefix='si-cleaner-') as d:
        base=Path(d)
        os.environ['LOCALAPPDATA']=str(base/'Profile')
        run(Path(sys.argv[1]).resolve(),base)
