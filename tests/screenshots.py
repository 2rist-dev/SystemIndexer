"""Render the real Qt views using a disposable catalog of invented metadata.
Run with the QA executable only. No user filenames or registry rows are exported.
"""
import json
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time

from desktop import qt

MIB = 1024 * 1024


def prepare(cli, base):
    data = base/'Data'
    data.mkdir()
    seed = base/'empty'
    seed.mkdir()
    db = data/'index.sqlite'
    subprocess.run([cli, 'scan', db, seed], capture_output=True, check=True, timeout=20)
    (data/'settings.ini').write_text('[General]\nfirstSetup=false\nautoUpdate=false\ndark=true\n'
                                     'pageSize=200\nshowMap=true\n', encoding='utf8')
    c = sqlite3.connect(db)
    stamp = int(time.time())
    for table in ('entries', 'volumes', 'mounts', 'directory_totals', 'journal_checkpoint'):
        c.execute('DELETE FROM '+table)
    counter = 0
    def entry(volume, parent, name, size=None, age=4):
        nonlocal counter
        counter += 1
        kind = 1 if size is None else 0
        return c.execute('INSERT INTO entries(volume,parent,name,kind,bytes,mtime,attrs,file_id,allocated)'
                         ' VALUES(?,?,?,?,?,?,?,?,?)',
                         (volume, parent, name, kind, size or 0, stamp-age*86400, 16 if kind else 32,
                          f'{volume:08x}:{counter:016x}', size)).lastrowid

    roots = {}
    for vol, letter in enumerate('CDEF', 1):
        label = letter + ':\\'
        c.execute('INSERT INTO volumes VALUES(?,?)', (vol, label))
        roots[vol] = entry(vol, None, label)
    def batch(v, name, count, total, pattern, age=5):
        parent = roots[v]
        for part in name.split('/'):
            row = c.execute('SELECT id FROM entries WHERE parent=? AND name=?', (parent, part)).fetchone()
            parent = row[0] if row else entry(v, parent, part)
        for k in range(count):
            entry(v, parent, pattern.format(k+1), max(1, int(total*MIB/count)+k*7), age+(k % 5))

    for args in [
        (1,'Windows/Компоненты',1820,28731,'component-{:04}.dll'),
        (1,'Программы',284,17838,'library-{:04}.dll'),
        (1,'Профили/Рабочий стол',128,814,'Схема-{:03}.pdf'),
        (2,'Видеотека',45,75600,'Экспедиция · серия {:02}.mkv'),
        (2,'Фотографии',2814,23470,'IMG_{:04}.jpg'),
        (2,'Музыка',617,9840,'Дорожка {:03}.flac'),
        (2,'Проекты',71,31553,'Сцена {:02}.blend'),
        (2,'Архивы',20,17632,'Копия {:02}.7z'),
        (2,'Документы',1384,4030,'Техническое задание {:04}.docx'),
        (2,'Библиотека',706,6130,'Книга {:03}.epub'),
        (2,'Материалы',26,3140,'Шаблон {:02}.psd'),
        (2,'Звуки',160,1890,'Атмосфера {:03}.wav'),
        (2,'Шрифты',372,430,'Гарнитура {:03}.otf'),
        (3,'Образы',5,27520,'Сборка {:02}.iso'),
        (3,'Резервные копии',12,28340,'Снимок {:02}.vhdx'),
        (4,'Рабочие материалы',787,12129,'Текстура {:04}.png'),
        (4,'Архив',215,5300,'Набор {:03}.zip'),
        (1,'Профили/Temp',171,1230,'render-{:03}.tmp',51),
        (1,'Профили/Browser/Cache',728,832,'cache-{:04}.bin',60),
        (1,'Профили/CrashDumps',4,178,'player.{:04}.dmp',38),
        (1,'Профили/Logs',52,78,'import-{:03}.log',43),
        (4,'Рабочие материалы/Build',87,612,'module-{:03}.obj',57),
        (2,'Загрузки',19,324,'Материалы-{:02}.zip',52),
        (2,'Архивы/Прошлый сезон',3,1068,'Черновик {:02}.mov',68),
        (2,'Загрузки',6,260,'setup-{:02}.msi',47),
        (3,'$Recycle.Bin',14,108,'$R{:03}.dat',70),
    ]:
        batch(*args)
    for k in range(8):
        entry(4, roots[4], 'Эскизы '+str(k+1), age=58)
    c.execute('''WITH RECURSIVE totals(id,bytes) AS (
        SELECT parent,bytes FROM entries WHERE kind=0 UNION ALL
        SELECT e.parent,t.bytes FROM totals t JOIN entries e ON e.id=t.id WHERE e.parent IS NOT NULL)
        INSERT INTO directory_totals SELECT e.id,coalesce(sum(t.bytes),0) FROM entries e
        LEFT JOIN totals t ON t.id=e.id WHERE e.kind=1 GROUP BY e.id''')
    c.executescript((Path(__file__).resolve().parents[1]/'core/src/stats.sql').read_text(encoding='utf8'))
    c.commit()
    assert c.execute('PRAGMA integrity_check').fetchone()==('ok',)
    c.close()
    return data


def demo_registry():
    hive='HKEY_CURRENT_USER'
    software=hive+'\\Software'
    project=software+'\\Studio'
    path=project+'\\Workspace'
    levels=[
        ('',[hive,'HKEY_LOCAL_MACHINE','HKEY_CLASSES_ROOT','HKEY_USERS','HKEY_CURRENT_CONFIG']),
        (hive,['AppEvents','Control Panel','Environment','Software','System']),
        (software,['Classes','Microsoft','Studio','Windows']),
        (project,['Export','History','Workspace']),
        (path,['Colors','Layouts','Panels']),
    ]
    values=[
        ('AutoSaveInterval',4,'REG_DWORD','300'),
        ('BackupFolder',2,'REG_EXPAND_SZ',r'%LOCALAPPDATA%\Studio\Backups'),
        ('ColorScheme',1,'REG_SZ','Графитовый'),
        ('GridSize',4,'REG_DWORD','16'),
        ('Language',1,'REG_SZ','ru-RU'),
        ('LastProject',1,'REG_SZ',r'D:\Проекты\Сцена 12.blend'),
        ('RecentFolders',7,'REG_MULTI_SZ','D:\\Проекты\nD:\\Материалы\nD:\\Архивы'),
        ('ShowGuides',4,'REG_DWORD','1'),
        ('WindowLayout',3,'REG_BINARY','02 00 00 00 10 01 00 00 08 00 00 00'),
    ]
    result=dict(path=path, levels=[dict(parent=k, names=v) for k,v in levels], children=3,
                can_write=True, rows=[dict(name=name,kind=k,type=t,text=s,editable=True,
                                           size=4 if k==4 else 12 if k==3 else (len(s)+1)*2)
                                     for name,k,t,s in values])
    return ('registryView.cancelRead(); registryView.job={op:"browse"}; registryView.handle('
            +json.dumps(result,ensure_ascii=False)+'); registryView.selected=registryView.shown[5]')


def run(cli,gui,output):
    with tempfile.TemporaryDirectory(prefix='si-desktop-') as tmp:
        data=prepare(cli,Path(tmp))
        steps=[
            {'until':'ready && hasDb && !busy && !summaryBusy','size':[1360,890],
             'assert':'!autoEnabled && !indexError && !problem && summary.rows.length===4','wait':340},
            {'image':'overview'},
            {'eval':r'navigate(null,"D:\\")','wait':330},
            {'until':'mode==="tree" && mapVisible && !busy && !mapBusy && mapRows.length===11','image':'resource-map'},
            {'eval':'go("cleaner")','wait':340},
            {'until':'!cleanerView.loading && cleanerView.overview.total_count>0 && !cleanerView.error','image':'cleaner'},
            {'eval':'preferences.dark=false','wait':300},
            {'image':'cleaner-light'},
            {'eval':'cleanerView.files("installers",false)','wait':320},
            {'until':'!cleanerView.loading && cleanerView.displayRows.length===6','image':'cleaner-files'},
            {'eval':'go("registry")','wait':250},
            {'until':'!registryView.loading && registryView.branchData.path==="HKEY_CURRENT_USER"',
             'eval':demo_registry(),'wait':560},
            {'assert':'registryView.shown.length===9 && registryView.path.endsWith("Workspace") && !registryView.error',
             'image':'registry'},
            {'eval':'preferences.dark=true','wait':310},
            {'image':'registry-dark'},
        ]
        qt(gui,data,steps,output)
        print('PASS Qt screenshots with a synthetic catalog and fictional registry rows')


if __name__=='__main__':
    run(*(Path(a).resolve() for a in sys.argv[1:]))
