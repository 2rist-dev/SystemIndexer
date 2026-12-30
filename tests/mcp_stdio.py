
"""SQLite and stdio integration against the actual core executable (stdlib only)."""
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time

class Client:
    def __init__(self, exe, db, *options):
        self.p = subprocess.Popen([exe, 'mcp', db, *options], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.i = 0
        self.p.stdin.write(b'{bad\n')
        assert self.read()['error']['code'] == -32700
        response = self.rpc('initialize', dict(protocolVersion='2025-11-25', capabilities={}, clientInfo=dict(name='si-tests', version='1')))
        assert response['result']['protocolVersion'] == '2025-11-25'
        self.p.stdin.write(b'{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
        assert self.rpc('ping', {})['result'] == {}
        self.tools = {t['name'] for t in self.rpc('tools/list', {})['result']['tools']}

    def rpc(self, method, params):
        self.i += 1
        payload = dict(id=self.i, jsonrpc='2.0', method=method, params=params)
        self.p.stdin.write((json.dumps(payload, ensure_ascii=False)+'\n').encode('utf-8'))
        reply = self.read()
        assert reply['id'] == self.i and reply['jsonrpc'] == '2.0', reply
        return reply

    def read(self):
        self.p.stdin.flush()
        line = self.p.stdout.readline()
        if not line:
            raise AssertionError(self.p.stderr.read().decode('utf-8', errors='replace'))
        return json.loads(line)

    def call(self, tool, bad=False, **args):
        reply = self.rpc('tools/call', dict(name=tool, arguments=args))
        if bad:
            assert 'error' in reply or reply['result'].get('isError'), reply
            return
        assert 'error' not in reply and not reply['result'].get('isError'), reply
        result = reply['result']
        assert result['structuredContent'] == json.loads(result['content'][0]['text'])
        return result['structuredContent']

    def close(self):
        self.p.stdin.close()
        assert self.p.wait(timeout=15) == 0
        assert not self.p.stderr.read()
        self.p.stdout.close()
        self.p.stderr.close()

def run(exe):
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp) / 'Файлы с пробелами'
        folder.mkdir()
        f = folder/'ОтЧЁТ за март.txt'
        f.write_bytes(b'abc')
        (folder/'file_01.txt').write_bytes(b'1234')
        (folder/'other').mkdir()
        db = Path(temp)/'test.sqlite'
        subprocess.run([exe,'checkpoint',db,folder],capture_output=True,check=True)
        c = Client(exe,db)
        try:
            assert 'execute_sql' not in c.tools
            assert c.call('index_status')['access']=='read_only'
            assert 'cleaner_scan' in c.tools and 'diagnostics_report' in c.tools
            assert c.call('cleaner_rules')['deletion_enabled'] is False
            cleaner = c.call('cleaner_scan', category='temp', older_than_days=1, min_bytes=0, limit=20)
            assert cleaner['deletion_enabled'] is False and cleaner['count'] >= 0
            assert c.call('diagnostics_report')['integrity']=='ok'
            assert 'entries' in [o['name'] for o in c.call('database_schema',table='entries')['objects']]
            root = c.call('list_directory')['rows'][0]
            assert Path(root['path']) == folder
            assert len(c.call('list_directory',id=root['id'])['rows']) == 3
            assert c.call('list_directory',path=str(folder),limit=2)['has_more']
            row = c.call('search_files',name='оТчёт',ext='.TXT',kind=0,under=str(folder),min=3,max=3)['rows'][0]
            preview = c.call('cleaner_preview',ids=[row['id']])
            assert preview['deletion_enabled'] is False and preview['count']==1 and preview['rows'][0]['path']==str(f)
            assert c.call('get_entry',path=str(f))['id'] == row['id']
            assert c.call('get_entry',id=row['id'])['path'] == str(f)
            assert c.call('search_files',name='file_',mode='prefix')['rows'][0]['name']=='file_01.txt'
            assert c.call('search_files',name='FILE_01.TXT',mode='exact')['rows'][0]['name']=='file_01.txt'
            assert len(c.call('search_files',name='*.txt')['rows'])==2
            assert not c.call('search_files',name='"; drop table entries; --')['rows']
            assert c.call('query_sql',sql='SELECT name FROM entries WHERE id=?',params=[row['id']])['rows']==[[f.name]]
            assert c.call('query_sql',sql="SELECT rowid FROM name_search WHERE name_search MATCH ?",params=['"отчёт"'])['rows']==[[row['id']]]
            c.call('query_sql',sql='SELECT 1; SELECT 2;',bad=True)
            c.call('query_sql',sql='DELETE FROM entries',bad=True)
            c.call('query_sql',sql='PRAGMA writable_schema=1',bad=True)
            c.call('query_sql',sql='SELECT zeroblob(16777216)',bad=True)
            c.call('execute_sql',sql='DROP TABLE entries',bad=True)
            c.call('search_files',name='abc',limit=100000,bad=True)
            c.call('get_entry',id=1,path=str(f),bad=True)
            c.call('search_files',name='abc',db='D:/elsewhere',bad=True)
            c.call('query_sql',sql="ATTACH DATABASE ':memory:' AS other",bad=True)
            c.call('query_sql',sql="SELECT load_extension('dummy')",bad=True)
            assert c.call('query_sql',sql='SELECT id FROM entries',limit=2)['truncated']
        finally:
            c.close()
        print('PASS MCP initialization, UTF-8 search, paths, schema, paging, read-only restrictions')
        c = Client(exe,db,'--full-access')
        try:
            assert 'execute_sql' in c.tools and len(c.tools)>=11
            assert c.call('index_status')['access']=='full'
            maintained = c.call('maintain_database', analyze=True, optimize=True, integrity_check=True)
            assert 'integrity_check' in maintained['actions']
            assert c.call('execute_sql',sql='CREATE TABLE notes(id INTEGER PRIMARY KEY, body TEXT)')['committed']
            data = "Текст 'с кавычками'\nвторая строка"
            added=c.call('execute_sql',sql='INSERT INTO notes(body) VALUES (?) RETURNING id',params=[data])
            assert added['rows']==[[1]], added
            assert c.call('query_sql',sql='SELECT * FROM notes')['rows']==[[1,data]]
            assert not c.call('execute_sql',sql='DELETE FROM notes',dry_run=True)['committed']
            assert c.call('query_sql',sql='SELECT count(*) FROM notes')['rows']==[[1]]
            c.call('execute_sql',sql='UPDATE notes SET body=? WHERE id=1',params=['обновлено'],backup=True)
            backup=c.call('backup_database')
            with sqlite3.connect(backup['path']) as snap:
                assert snap.execute('SELECT body FROM notes').fetchone()==('обновлено',)
            snap.close()
            c.call('execute_sql',sql='ALTER TABLE notes ADD COLUMN tag TEXT')
            c.call('execute_sql',sql='DELETE FROM notes WHERE id=1')
            c.call('execute_sql',sql='DROP TABLE notes')
            c.call('execute_sql',sql="ATTACH DATABASE ':memory:' AS extra",bad=True)
            c.call('execute_sql',sql='BEGIN',bad=True)
            c.call('execute_sql',sql='DROP TABLE entries; SELECT 1',bad=True)
            c.call('execute_sql',sql='UPDATE entries SET name=? WHERE id=?',params=['Тест.doc',row['id']])
            assert c.call('search_files',name='тест')['rows'][0]['id']==row['id']
            c.call('execute_sql',sql='UPDATE entries SET name=? WHERE id=?',params=[f.name,row['id']])
            assert not c.call('search_files',name='тест')['rows']
            c.call('execute_sql',sql='UPDATE entries SET parent=99999999 WHERE id=?',params=[row['id']],bad=True)
            assert c.call('get_entry',id=row['id'])['path']==str(f)
            fresh=folder/'точечно.txt'
            fresh.write_bytes(b'123456')
            done=c.call('refresh_paths',paths=[str(fresh),str(fresh)])
            assert done['visited']==1 and done['full']==0 and done['requested']==2,done
            assert c.call('get_entry',path=str(fresh))['bytes']==6
            fresh.unlink()
            assert c.call('refresh_paths',paths=[str(fresh)])['removed']==1
            assert not c.call('search_files',name='точечно')['rows']
            c.call('refresh_paths',paths=[str(folder.parent/'outside')],bad=True)
            c.call('refresh_paths',paths=['../relative'],bad=True)
            file2=folder/'newfile.dat'
            file2.write_bytes(b'123')
            assert c.call('refresh_index')['queued']
            for _ in range(100):
                state=c.call('index_status')['monitor']
                if not state['busy']:
                    break
                time.sleep(0.08)
            assert not state['error'] and not state['busy'],state
            assert c.call('search_files',name='newfile.dat')['rows'][0]['path']==str(file2)
            assert any(x['path']==str(file2) for x in c.call('recent_changes')['rows'])
        finally:
            c.close()
        print('PASS MCP full DDL, DML, bindings, dry run, backup, rollback, FTS triggers, refresh and log')
        c=Client(exe,db,'--full-access','--watch')
        try:
            new=folder/'входящие.msg'
            new.write_bytes(b'x')
            start=time.monotonic()
            for _ in range(100):
                if c.call('search_files',name='входящие')['rows']:
                    break
                time.sleep(.1)
            else:
                raise AssertionError(c.call('index_status'))
            if os.name=='nt':
                print(f'PASS live create detected after {time.monotonic()-start:.3f} s')
            new.unlink()
            for _ in range(100):
                if not c.call('search_files',name='входящие')['rows']:
                    break
                time.sleep(.1)
            else:
                raise AssertionError(c.call('index_status'))
        finally:
            c.close()
        print('PASS MCP --watch deletion, automatic update and clean exit')
if __name__=='__main__':
    run(Path(sys.argv[1]).resolve())
