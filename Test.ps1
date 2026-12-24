param([string]$QtDir,[switch]$ScriptOnly)
. "$PSScriptRoot/scripts/Local.ps1"
Set-Location $Root
Assert-Version
Setup-Scripts
Get-ChildItem tests/alpha*.py,tests/bench_batch.py | ForEach-Object { Native $PythonExe @($_.FullName) }
Get-ChildItem tests/*.js | ForEach-Object { Native $NodeExe @($_.FullName) }
if (!$ScriptOnly) {
    Setup-Qt $QtDir
    foreach ($crate in @('core','gui')) { Native cargo @('test','--locked','--target','x86_64-pc-windows-msvc','--manifest-path',"$crate/Cargo.toml") }
}
