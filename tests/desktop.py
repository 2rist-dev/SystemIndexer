"""Offline Qt smoke tests with real SQLite and a private fixture. Requires --features qa."""
import json
import os
from pathlib import Path
import sqlite3
import shutil
import subprocess
import sys
import tempfile
import time


def qt(gui, data, steps, screenshots=None, on_start=None):
    assert data.parent.name.startswith('si-desktop-') and (data/'index.sqlite').is_file()
    session=data.parent / ('run-'+str(time.time_ns()))
    session.mkdir()
    (session/'steps.json').write_text(json.dumps(steps,ensure_ascii=False),encoding='utf-8')
    env=dict(os.environ,SI_DATA_DIR=str(data),SI_QA_DIR=str(session),
             QT_QPA_PLATFORM='offscreen',QT_QUICK_BACKEND='software',
             QT_SCALE_FACTOR='1',QSG_RHI_BACKEND='software',QT_QUICK_CONTROLS_STYLE='Basic')
    if sys.platform=='win32':
        env['LOCALAPPDATA']=str(data.parent/'profile')
        fonts=data.parent/'fonts'
        fonts.mkdir(exist_ok=True)
        for name in ['segoeui.ttf','seguisb.ttf','segoeuib.ttf','consola.ttf','seguisym.ttf']:
            src=Path(os.environ['WINDIR'])/'Fonts'/name
            if src.exists() and not (fonts/name).exists():
                shutil.copyfile(src,fonts/name)
        env['QT_QPA_FONTDIR']=str(fonts)
    proc=subprocess.Popen([gui],env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
    try:
        if on_start:
            on_start(proc,session)
        out,err=proc.communicate(timeout=90)
        events=(session/'events.log').read_text('utf8') if (session/'events.log').exists() else ''
        qtlog=data/'logs'/'system-indexer.log'
        logs=qtlog.read_text('utf8') if qtlog.exists() else ''
        issues=[line for line in logs.splitlines() if any(word in line for word in ('[warning]','[critical]','[fatal]','[ERROR]','ReferenceError','TypeError','SyntaxError'))]
        if proc.returncode or 'PASS' not in events or 'ERROR ' in events or issues:
            raise AssertionError((proc.returncode,events[-1150:],logs[-1300:],out[-500:],err[-800:]))
        if screenshots:
            screenshots.mkdir(exist_ok=True,parents=True)
            for image in session.glob('*.png'):
                shutil.copyfile(image,screenshots/image.name)
        return events
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


def background(cli, gui, base):
    from contextlib import closing
    from mcp_stdio import Client
    root = base/'Фоновая проверка'
    data = base/'Watcher'
    data.mkdir()
    root.mkdir()
    db = data/'index.sqlite'
    subprocess.run([cli,'scan',db,root],check=True,capture_output=True,timeout=20)
    (data/'settings.ini').write_text('[General]\nfirstSetup=false\nautoUpdate=true\n',encoding='utf8')
    steps = [
        {'until':'ready && !busy && !summaryBusy && state.live_roots===1',
         'assert':'summary.rows[0].checked_at>0 && startupState===0 && !trayReady'},
        {'eval':'setStartup(true);setTray(true)','assert':'trayReady && startupState===1'},
        {'eval':'close()'},
        {'until':'!visible && trayReady','wait':400},
        {'until':'!summaryBusy && summary.rows[0].files===1 && !visible','eval':'trayAction("open")'},
        {'until':'visible','eval':'trayAction("toggle")'},
        {'until':'!autoEnabled && state.live_roots===0','eval':'trayAction("toggle")'},
        {'until':'autoEnabled && state.live_roots===1','eval':'setStartup(false);setTray(false);go("scan")'},
        {'assert':'startupState===0 && !trayReady && !indexError && !problem && visible'},
    ]
    observed = []
    def observe(proc, session):
        deadline = time.monotonic()+20
        with closing(Client(cli, db)) as reader:
            while proc.poll() is None and time.monotonic()<deadline:
                log = session/'events.log'
                if log.is_file() and '!visible && trayReady' in log.read_text('utf8'):
                    assert '--background' in (session/'startup.ini').read_text('utf8')
                    target = root/'извне.txt'
                    target.write_bytes(b'123')
                    while time.monotonic()<deadline:
                        rows = reader.call('search_files',name=target.name,mode='exact')['rows']
                        if rows:
                            assert rows[0]['bytes']==3
                            status = reader.call('index_status')
                            assert status['access']=='read_only' and status['rows'][0]['pending']==0
                            assert status['rows'][0]['updated_at'] or status['rows'][0]['checked_at']
                            observed.append(True)
                            return
                        time.sleep(.02)
                    break
                time.sleep(.025)
    qt(gui,data,steps,on_start=observe)
    assert observed
    print('PASS Qt hide to tray, isolated startup, read-only MCP live change, restore, pause and resume')


def exercise(cli,gui,base,screenshots):
    data=base/'Data'
    data.mkdir()
    root=base/'Каталог'
    (root/'Архив').mkdir(parents=True)
    (root/'Текст.txt').write_bytes(b'original')
    db=data/'index.sqlite'
    subprocess.run([cli,'scan',db,root],check=True,capture_output=True,timeout=20)
    steps=[
        {'until':'ready && hasDb && !busy && !summaryBusy','eval':'autoMode(false)'},
        {'click':'nav-tree'},
        {'until':'mode==="tree" && !busy && rows.length===1','click':'result-0','double':True},
        {'until':'!busy && rows.length===2 && pathText.length>0','click':'result-1'},
        {'assert':'!affectsFolder(["C:/AB/test"],"c:/A") && affectsFolder(["C:/a/Sub"],"c:/A") && affectsFolder(["c:/a"],"c:/a/Sub")'},
        {'key':'Ctrl+C'},
        {'assert':'fileClipboard.paths.length===1 && !fileClipboard.cut','click':'result-0','double':True},
        {'until':'!busy && pathText.endsWith("Архив")','click':'file-paste'},
        {'until':'!busy && !fileBusy && rows.length===1 && rows[0].name==="Текст.txt"','click':'result-0'},
        {'key':'F2'},
        {'until':'fileDialogName==="Текст.txt"','text':'Копия.txt'},
        {'key':'Return'},
        {'until':'!busy && !fileBusy && rows.length===1 && rows[0].name==="Копия.txt" && !selectionCount'},
        {'click':'file-mkdir'},
        {'text':'Папка'},
        {'key':'Return'},
        {'until':'!busy && !fileBusy && rows.length===2 && rows[0].name==="Папка"','click':'result-1'},
        {'key':'Ctrl+X'},
        {'assert':'fileClipboard.cut','click':'result-0','double':True},
        {'until':'!busy && pathText.endsWith("Папка")','click':'file-paste'},
        {'until':'!busy && !fileBusy && rows.length===1 && rows[0].name==="Копия.txt" && fileClipboard.paths.length===0'},
        {'click':'result-0'},
        {'key':'Delete'},
        {'until':'fileTrashPaths.length===1','key':'Escape'},
        {'assert':'rows.length===1 && !fileBusy && !problem && !indexError'},
        {'click':'nav-changes'},
        {'until':'!busy && rows.length>=4 && rows.some(function(x){return x.action==="renamed"})'},
        {'click':'nav-tree'},
        {'until':'!busy && rows.length===1','click':'map-toggle'},
        {'until':'mapVisible && !mapBusy && mapRows.length===1','eval':'autoMode(true)'},
        {'until':'state.live_roots===1','click':'result-0'},
        {'until':'!busy && rows.length===2 && mapRows.length===2 && selectionCount===1 && !stale'},
        {'assert':'!problem && !indexError && rows.some(function(x){return x.name==="Снаружи.txt"})'},
        {'size':[760,500],'wait':350},
        {'click':'nav-cleaner'},
        {'until':'!cleanerView.loading && cleanerView.lastCheck.length>0 && !cleanerView.error','wait':200},
        {'eval':'preferences.dark=false','wait':250},
        {'assert':'!problem && !indexError && !dark'},
    ]
    if screenshots:
        steps.insert(-4,{'image':'tree-small'})
        steps[-1]['image']='cleaner-small'
        steps.extend([{'size':[1320,845],'eval':'preferences.dark=true','wait':350},
                      {'image':'cleaner'}, {'click':'cleaner-tab-1'}, {'until':'!cleanerView.loading','image':'files'}])
    def external(proc,session):
        deadline=time.monotonic()+45
        while proc.poll() is None and time.monotonic()<deadline:
            log=session/'events.log'
            if log.exists() and 'state.live_roots===1' in log.read_text('utf8'):
                (root/'Архив'/'Папка'/'Снаружи.txt').write_bytes(b'external')
                return
            time.sleep(.05)
    qt(gui,data,steps,screenshots,external)
    assert (root/'Архив'/'Папка'/'Копия.txt').read_bytes()==b'original'
    assert not (root/'Архив'/'Текст.txt').exists()
    with sqlite3.connect(db) as c:
        assert c.execute("SELECT files,bytes FROM volume_stats").fetchone()==(3,24)
        assert c.execute("PRAGMA integrity_check").fetchone()==('ok',)
    c.close()
    # Change the open directory outside the app. It should track the new
    # name and go to the nearest indexed parent if the directory disappears.
    active=root/'Архив'/'Папка'
    moved=active.with_name('Переезд')
    steps=[
        {'until':'ready && hasDb && !busy && !summaryBusy','eval':'autoMode(true)'},
        {'until':'state.live_roots===1','click':'nav-tree'},
        {'until':'!busy && mode==="tree" && rows.length===1','eval':'navigate(null,'+json.dumps(str(active))+')'},
        {'until':'!busy && pathText.endsWith("Папка") && rows.length===2 && !!folderAnchor'},
        {'until':'!busy && pathText.endsWith("Переезд") && rows.length===2 && !mapBusy'},
        {'until':'!busy && pathText.endsWith("Архив") && !rows.length && !mapRows.length'},
        {'assert':'!problem && !indexError && !selectionCount && parentId!==null'},
        {'key':'Alt+Left'},
        {'until':'!busy && parentId===null && rows.length===1','key':'Alt+Right'},
        {'until':'!busy && pathText.endsWith("Архив") && rows.length===0'},
    ]
    def switch_folder(proc,session):
        for signal,action in [('!!folderAnchor',lambda:active.rename(moved)),
                              ('Переезд',lambda:moved.rename(base/'moved-outside-index'))]:
            deadline=time.monotonic()+20
            while proc.poll() is None and time.monotonic()<deadline:
                log=session/'events.log'
                if log.exists() and signal in log.read_text('utf8'):
                    action()
                    break
                time.sleep(.04)
    qt(gui,data,steps,on_start=switch_folder)
    assert (base/'moved-outside-index'/'Копия.txt').read_bytes()==b'original'
    print('PASS Qt copy, rename, move, mkdir, cancel trash, live changes, map, selection and Cleaner')


def cleaner(cli,gui,base,screenshots):
    """Exercise the real dialogs and check the catalog after restoring a file."""
    data=base/'Cleaner'
    data.mkdir()
    local=base/'profile'
    folder=local/'Temp'
    folder.mkdir(parents=True,exist_ok=True)
    source=folder/'render-18.tmp'
    source.write_bytes(b'original-temporary-file')
    os.utime(source,(1700000000,1700000000))
    db=data/'index.sqlite'
    env={**os.environ,'LOCALAPPDATA':str(local)}
    subprocess.run([cli,'scan',db,folder],env=env,check=True,capture_output=True,timeout=20)
    ready='!cleanerView.loading && !cleanerView.error && !indexError && !summaryBusy'
    steps=[
        {'until':'ready && hasDb && !busy && !summaryBusy','size':[1320,845],'eval':'autoMode(false)'},
        {'click':'nav-cleaner'},
        {'until':ready+' && cleanerView.overview.total_count===1','click':'cleaner-eligible'},
        {'until':ready+' && cleanerView.displayRows.length===1','click':'cleaner-select-0'},
        {'assert':'cleanerView.chosen===1','click':'cleaner-review'},
        {'until':ready+' && cleanerView.reviewing && cleanerView.review.eligible_count===1','click':'cleaner-proceed'},
        {'until':'cleanerView.dialogOpen','click':'cleaner-cancel'},
        {'until':'!cleanerView.dialogOpen && cleanerView.reviewing && totals.files===1','click':'cleaner-proceed'},
        {'until':'cleanerView.dialogOpen','click':'cleaner-confirm'},
        {'until':ready+' && cleanerView.tab===2 && cleanerView.record && cleanerView.record.quarantined===1 && totals.files===0'},
        {'click':'cleaner-select-0'},
        {'assert':'cleanerView.chosen===1','click':'cleaner-review'},
        {'until':ready+' && cleanerView.reviewing && cleanerView.review.eligible_count===1','click':'cleaner-proceed'},
        {'until':'cleanerView.dialogOpen','click':'cleaner-confirm'},
        {'until':ready+' && cleanerView.record && cleanerView.record.restored===1 && totals.files===1'},
        {'click':'cleaner-tab-4'},
        {'until':ready+' && cleanerView.tab===4','click':'cleaner-verify'},
        {'until':ready+' && cleanerView.metrics.integrity==="ok"','click':'cleaner-trim'},
        {'until':'!cleanerView.loading && !!notice','size':[760,500],'wait':300},
        {'assert':'!cleanerView.error && !indexError && !problem'},
    ]
    if screenshots:
        steps[-1]['image']='maintenance-small'
    qt(gui,data,steps,screenshots)
    assert source.read_bytes()==b'original-temporary-file'
    with sqlite3.connect(db) as c:
        assert c.execute('SELECT files,bytes FROM volume_stats').fetchone()==(1,len(source.read_bytes()))
        assert c.execute("SELECT action FROM change_log WHERE kind=0 ORDER BY seq").fetchall()==[('removed',),('created',)]
    c.close()
    print('PASS Qt Cleaner preview, cancel, quarantine and restore with monitoring off, integrity and memory')


def registry(gui,base,screenshots):
    """The native editor may change values only under the new disposable HKCU branch."""
    import ctypes as ct
    from ctypes import wintypes as wt
    import uuid
    import winreg as reg

    data=base/'Data'
    branch='Software\\SystemIndexer-QA-'+uuid.uuid4().hex
    path='HKEY_CURRENT_USER\\'+branch
    handle=wt.HKEY()
    disposition=wt.DWORD()
    create=ct.WinDLL('advapi32').RegCreateKeyExW
    create.argtypes=[wt.HKEY,wt.LPCWSTR,wt.DWORD,wt.LPWSTR,wt.DWORD,wt.DWORD,
                     wt.LPVOID,ct.POINTER(wt.HKEY),ct.POINTER(wt.DWORD)]
    create.restype=wt.LONG
    rc=create(wt.HKEY(-2147483647),branch,0,None,1,reg.KEY_READ|reg.KEY_SET_VALUE,
              None,ct.byref(handle),ct.byref(disposition))
    if rc:
        raise ct.WinError(rc)
    reg.CloseKey(handle.value)
    if disposition.value!=1:
        raise RuntimeError('Expected a new volatile key')
    ready='!registryView.loading && !registryView.error'
    here=ready+' && registryView.path==='+json.dumps(path)
    start=[
        {'until':'ready && hasDb && !busy && !summaryBusy','size':[760,500],'eval':'autoMode(false)'},
        {'click':'nav-registry'},
        {'until':'mode==="registry" && registryView.branchData.path==="HKEY_CURRENT_USER"','key':'Ctrl+L'},
        {'text':'HKCU\\'+branch}, {'key':'Return'},
        {'until':here,'assert':'registryView.branchData.can_write'},
    ]
    try:
        steps=start+[
            {'assert':'registryView.shown.length===0','click':'reg-star'},
            {'until':'registryView.starred','click':'reg-add'},
            {'until':'registryView.dialogOpen','text':'Оформление'},
            {'click':'reg-data','text':'Бирюзовый'},
            {'click':'reg-preview'},
            {'until':ready+' && registryView.review.after && registryView.review.after.text==="Бирюзовый"','click':'registry-cancel'},
            {'assert':'registryView.dialogOpen && !registryView.shown.length','click':'reg-preview'},
            {'until':ready+' && !!registryView.review.token','click':'registry-confirm'},
            {'until':here+' && !registryView.dialogOpen && registryView.shown.length===1 && registryView.allowEdit'},
            {'click':'reg-edit'},
            {'until':'registryView.dialogOpen','text':'Графитовый'},
            {'click':'reg-preview'},
            {'until':ready+' && registryView.review.action==="edit" && registryView.review.after.text==="Графитовый"'},
            {'click':'registry-confirm'},
            {'until':here+' && registryView.allowEdit && registryView.selected.text==="Графитовый"','key':'Ctrl+F'},
            {'text':'графит'}, {'key':'Return'},
            {'until':ready+' && registryView.found && registryView.shown.length===1','click':'reg-value-0','double':True},
            {'until':here+' && registryView.allowEdit && !registryView.found','click':'reg-remove'},
            {'until':ready+' && registryView.review.action==="delete"','click':'registry-confirm'},
            {'until':here+' && !registryView.dialogOpen && !registryView.shown.length','click':'registry-tab-2'},
            {'until':ready+' && registryView.list.count===3','click':'reg-record-0'},
            {'assert':'registryView.record && registryView.record.action==="delete"'},
        ]
        if screenshots:
            steps[10]['image']='registry-confirm-small'
            steps[14]['image']='registry-small'
            steps[-1]['image']='registry-log-small'
        qt(gui,data,steps,screenshots)
        with reg.OpenKey(reg.HKEY_CURRENT_USER,branch) as key:
            assert reg.QueryInfoKey(key)[1]==0
        log=base/'profile'/'SystemIndexer'/'Registry'/'changes.sqlite'
        assert log.exists() and branch.encode() not in log.read_bytes()
        steps=[
            {'until':'ready && hasDb && !busy && !summaryBusy','size':[1320,845],'eval':'preferences.dark=false'},
            {'click':'nav-registry'},
            {'until':'mode==="registry" && !registryView.loading','click':'registry-tab-1'},
            {'until':'registryView.listed.length && registryView.listed[0].favorite===true','click':'reg-record-0','double':True},
            {'until':here,'assert':'registryView.starred','click':'registry-tab-2'},
            {'until':ready+' && registryView.list.count===3','click':'reg-record-0'},
            {'click':'reg-undo'},
            {'until':ready+' && registryView.review.action==="undo" && registryView.review.after.text==="Графитовый"','click':'registry-confirm'},
            {'until':ready+' && registryView.list.count===4 && registryView.listed[1].status==="reverted"','click':'reg-record-0','double':True},
            {'until':here+' && registryView.allowEdit && registryView.selected.text==="Графитовый"','click':'reg-star'},
            {'assert':'!registryView.starred','click':'registry-tab-3'},
            {'until':ready+' && registryView.tab===3 && registryView.list.rows!==undefined','click':'registry-tab-4'},
            {'until':ready+' && registryView.tab===4 && registryView.list.rows!==undefined','click':'nav-overview'},
            {'assert':'!registryView.selected && registryView.branchData.rows.length===0 && !registryView.list.rows.length'},
        ]
        qt(gui,data,steps)
        with reg.OpenKey(reg.HKEY_CURRENT_USER,branch) as key:
            assert reg.QueryValueEx(key,'Оформление')==('Графитовый',reg.REG_SZ)
        print('PASS Qt registry editor, preview, cancellation, search, history, restart, undo and inventory')
    finally:
        reg.DeleteKey(reg.HKEY_CURRENT_USER,branch)


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='si-desktop-') as scratch:
        exercise(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),
                 Path(scratch),Path(sys.argv[3]) if len(sys.argv)>3 else None)

        if sys.platform=='win32':
            background(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),Path(scratch))
            cleaner(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),Path(scratch),
                    Path(sys.argv[3]) if len(sys.argv)>3 else None)
            registry(Path(sys.argv[2]).resolve(),Path(scratch),
                     Path(sys.argv[3]) if len(sys.argv)>3 else None)
