from pathlib import Path


qml = Path("gui/qml/Main.qml").read_text(encoding="utf-8")

# Every Explorer mutation must request an index refresh after the worker has
# completed. Keep this as a regression check because a missing hook leaves the
# visible database stale until the next scheduled scan.
for marker in (
    'if (v.cut) fileClipboard={paths:[],cut:false}\n            runIndex("refresh"); refresh()',
    'tell("Операция завершена"); runIndex("refresh"); refresh()',
):
    assert marker in qml, marker

# If an index task is already running, the refresh is deferred and submitted
# once the writer is idle instead of being silently discarded.
assert "pendingFileRefresh" in qml
assert 'String(e).indexOf("Операция уже выполняется")>=0' in qml
assert 'runIndex("refresh")' in qml[qml.index("if(finished && pendingFileRefresh"):]

print("PASS Explorer actions refresh the index immediately and defer safely")
