param([string]$QtDir,[switch]$ScriptOnly)
. "$PSScriptRoot/scripts/Local.ps1"
Set-Location $Root
$env:PYTHONUTF8 = '1'
Get-ChildItem tests/alpha*.py,tests/bench_batch.py | ForEach-Object { Native python @($_.FullName) }
Get-ChildItem tests/*.js | ForEach-Object { Native node @($_.FullName) }
if (!$ScriptOnly) {
    Setup-Qt $QtDir
    foreach ($crate in @('core','gui')) { Native cargo @('test','--locked','--target','x86_64-pc-windows-msvc','--manifest-path',"$crate/Cargo.toml") }
}
