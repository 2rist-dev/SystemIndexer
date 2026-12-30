from pathlib import Path
import sqlite3
v=Path("VERSION").read_text().strip()
for crate in ("core","gui"): assert f'version = "{v}"' in Path(crate,"Cargo.toml").read_text()
b=Path("gui/src/backend.rs").read_text()
q=Path("gui/qml/Main.qml").read_text()
assert 'backend.version()' in q and 'env!("CARGO_PKG_VERSION")' in b
for name in ("cancelRead","openNative","exportRows"): assert f'#[cxx_name = "{name}"]' in b
schema=Path("core/src/lib.rs").read_text()
assert "CREATE TABLE volumes" in schema and "PRAGMA user_version=1" in schema
c=sqlite3.connect(":memory:"); c.executescript(schema.split('pub const SCHEMA:&str="',1)[1].split('";',1)[0])
assert c.execute("pragma user_version").fetchone()==(1,)
assert c.execute("pragma integrity_check").fetchone()==("ok",)
assert "portable-stage-" in Path("Build.ps1").read_text()
print("PASS version, bridge, schema and staged build checks")
