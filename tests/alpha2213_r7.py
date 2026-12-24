from pathlib import Path
import re, sqlite3, tempfile
root=Path(__file__).resolve().parents[1]
v=(root/'VERSION').read_text().strip()
for crate in ('core','gui'):
 assert f'version = "{v}"' in (root/crate/'Cargo.toml').read_text()
b=(root/'gui/src/backend.rs').read_text(); q=(root/'gui/qml/Main.qml').read_text()
assert 'backend.version()' in q and 'env!("CARGO_PKG_VERSION")' in b
for name in ('cancelRead','openNative','exportRows'): assert f'#[cxx_name = "{name}"]' in b
schema=re.search(r'const SCHEMA:&str="([^"]+)"', (root/'core/src/main.rs').read_text())[1]
with sqlite3.connect(':memory:') as c:
 c.executescript(schema); assert c.execute('pragma user_version').fetchone()==(1,)
 assert c.execute('pragma integrity_check').fetchone()==('ok',)
assert 'remove_file(backup)' not in b
assert 'portable-stage-' in (root/'Build.ps1').read_text()
print('PASS R7 version, bridge declarations, new schema, backup retention and staged build static checks')
