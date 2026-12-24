param([string]$QtDir=$env:QT_DIR)
$ErrorActionPreference='Stop'
Set-Location $PSScriptRoot
if (!$QtDir) { $QtDir = @("G:\ST TOOLS\Poligon_Eco\.local\qt-6.12.1", "E:\Tools\Qt\6.8.3\msvc2022_64") | Where-Object { Test-Path "$_\bin\qmake.exe" } | Select-Object -First 1 }
if ($QtDir) { $env:Path="$QtDir\bin;$env:Path"; $env:QMAKE="$QtDir\bin\qmake.exe" }
if (!(Get-Command cargo -ErrorAction SilentlyContinue)) {throw 'Rust Cargo missing'}
if (!(Get-Command qmake -ErrorAction SilentlyContinue)) {throw 'Qt 6 MSVC x64 missing; pass -QtDir'}
& cargo build --release --manifest-path core/Cargo.toml
if ($LASTEXITCODE) {throw 'Core build failed'}
& cargo build --release --manifest-path gui/Cargo.toml
if ($LASTEXITCODE) {throw 'GUI build failed'}
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item core/target/release/system-indexer.exe dist
Get-Process system-indexer-gui -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path $PSScriptRoot "dist\system-indexer-gui.exe") } | ForEach-Object { if (!$_.CloseMainWindow()) { throw "Close SystemIndexer before deployment" }; if (!$_.WaitForExit(5000)) { throw "SystemIndexer is still running" } }
Copy-Item gui/target/release/system-indexer-gui.exe dist -Force
& windeployqt --release --qmldir gui/qml dist/system-indexer-gui.exe
if ($LASTEXITCODE) {throw 'Qt deployment failed'}
