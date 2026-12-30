param([string]$QtDir,[switch]$ScriptOnly,[switch]$Portable)
. "$PSScriptRoot/scripts/Local.ps1"
Set-Location $Root
Assert-Version
Setup-Scripts
if ($Portable) {
    $exe = Join-Path $Root "build/portable/system-indexer.exe"
    $version = (Get-Content "$Root/VERSION" -Raw).Trim()
    if ((Native $exe @('--version')) -ne $version) { throw 'Build the current version first' }
    foreach ($test in @("tests/indexing.py","tests/volumes.py","tests/mcp_stdio.py","tests/mcp_jobs.py","tests/cleaner.py")) { Native $PythonExe @($test,$exe) }
    return
}
Get-ChildItem tests/alpha*.py,tests/bench_batch.py | ForEach-Object { Native $PythonExe @($_.FullName) }
Get-ChildItem tests/*.js | ForEach-Object { Native $NodeExe @($_.FullName) }
if (!$ScriptOnly) {
    Setup-Qt $QtDir
    foreach ($crate in @('core','gui')) { Native cargo @('test','--locked','--target','x86_64-pc-windows-msvc','--manifest-path',"$crate/Cargo.toml") }
}
