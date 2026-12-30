"""Wiring only. The filesystem, SQLite, restart and USN tests run in live.rs
and file_ops.rs. desktop.py exercises the actual Qt event loop."""
from pathlib import Path

qml = Path("gui/qml/Main.qml").read_text(encoding="utf-8")
worker = Path("gui/src/file_ops.rs").read_text(encoding="utf-8")
cleaner = Path("core/src/cleaner/actions.rs").read_text(encoding="utf-8")
for source in worker, cleaner:
    assert "sync::after_files" in source
assert "observeFiles(v)" in qml and 'backend.control("observe"' in qml
assert 'app.observeFiles(v)' in Path("gui/qml/CleanerPane.qml").read_text(encoding="utf-8")
assert 'runIndex("refresh")' not in qml.split('function finishFileOperation', 1)[1].split('function trashFiles', 1)[0]
print("PASS folder sync wired to file operations and Cleaner")
