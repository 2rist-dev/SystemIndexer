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
            raise AssertionError((proc.returncode,events[-2000:],logs[-2000:],out[-500:],err[-800:]))
        if screenshots:
            screenshots.mkdir(exist_ok=True,parents=True)
            for image in session.glob('*.png'):
                shutil.copyfile(image,screenshots/image.name)
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()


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
        steps[-4]['image']='tree-small'
        steps[-2]['image']='cleaner-small'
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
    print('PASS Qt copy, rename, move, mkdir, cancel trash, live changes, map, selection and Cleaner')


if __name__=='__main__':
    with tempfile.TemporaryDirectory(prefix='si-desktop-') as scratch:
        exercise(Path(sys.argv[1]).resolve(),Path(sys.argv[2]).resolve(),
                 Path(scratch),Path(sys.argv[3]) if len(sys.argv)>3 else None)
