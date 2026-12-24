$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
function Run-Native {
    param([string]$Program, [string[]]$Arguments)
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed ($LASTEXITCODE): $Arguments" }
}
$env:PYTHONUTF8 = '1'
$env:CARGO_BUILD_TARGET = 'x86_64-pc-windows-msvc'
$env:QMAKE = (Get-Command qmake.exe -ErrorAction Stop).Source
$env:CL = "$env:CL /Zc:__cplusplus /permissive- /utf-8 /EHsc"
Run-Native qmake @('-query','QT_VERSION')
Get-ChildItem tests/alpha*.py, tests/bench_batch.py | ForEach-Object { Run-Native python @($_.FullName) }
Get-ChildItem tests/*.js | ForEach-Object { Run-Native node @($_.FullName) }
foreach ($crate in @('core','gui')) {
    Run-Native cargo @('test','--locked','--manifest-path',"$crate/Cargo.toml")
    Run-Native cargo @('build','--locked','--release','--manifest-path',"$crate/Cargo.toml")
}
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item core/target/x86_64-pc-windows-msvc/release/system-indexer.exe dist -Force
Copy-Item gui/target/x86_64-pc-windows-msvc/release/system-indexer-gui.exe dist -Force
Run-Native windeployqt @('--release','--qmldir','gui/qml','dist/system-indexer-gui.exe')
foreach ($file in @('system-indexer.exe','system-indexer-gui.exe','Qt6Core.dll','Qt6Qml.dll','platforms/qwindows.dll')) {
    if (!(Test-Path "dist/$file" -PathType Leaf)) { throw "Missing deployment file: $file" }
}
