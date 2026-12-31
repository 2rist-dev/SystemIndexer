param([string]$QtDir)
. "$PSScriptRoot/scripts/Local.ps1"
Set-Location $Root
Assert-Version
Setup-Qt $QtDir
foreach ($crate in @('core','gui')) {
    Native cargo @('build','--locked','--release','--target','x86_64-pc-windows-msvc','--manifest-path',"$crate/Cargo.toml")
}
$live = Join-Path $Root 'build/portable'
$stage = Join-Path $Root ('build/portable-stage-' + [guid]::NewGuid().ToString('N'))
if (Test-Path "$live/Data") { throw "Existing portable/Data must be backed up and moved before rebuilding; no files deleted." }
if (Test-Path $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory -Path $stage -Force | Out-Null
foreach ($exe in @('system-indexer.exe','system-indexer-gui.exe')) {
    Copy-Item "$env:CARGO_TARGET_DIR/x86_64-pc-windows-msvc/release/$exe" $stage
}
Native windeployqt @('--release','--no-compiler-runtime','--no-translations','--qmldir',"$Root/gui/qml","$stage/system-indexer-gui.exe")
foreach ($file in @('system-indexer.exe','system-indexer-gui.exe','Qt6Core.dll','Qt6Qml.dll','platforms/qwindows.dll')) {
    if (!(Test-Path "$stage/$file" -PathType Leaf)) { throw "Missing $file" }
}
$crt = Join-Path $env:VCToolsRedistDir 'x64'
$crtDir = Get-ChildItem -LiteralPath $crt -Directory -Filter 'Microsoft.VC*.CRT' | Sort-Object Name -Descending | Select-Object -First 1
if (!$crtDir) { throw 'MSVC redistributable CRT not found' }
Copy-Item "$($crtDir.FullName)/*.dll" $stage
if (Test-Path "$stage/qmltooling") { Remove-Item -LiteralPath "$stage/qmltooling" -Recurse -Force }
foreach ($dll in @('msvcp140.dll','vcruntime140.dll','vcruntime140_1.dll')) { if (!(Test-Path "$stage/$dll")) { throw "Missing CRT $dll" } }
Copy-Item README.md,CHANGELOG.md,ROADMAP-0.8.0.md,ROADMAP-0.9.0.md $stage
foreach ($folder in @("mcp","docs/images")) {
    $dir = Join-Path $stage $folder
    New-Item -ItemType Directory -Path $dir -Force | Out-Null
    Get-ChildItem -LiteralPath "$Root/$folder" -File | Where-Object Extension -In @(".toml",".json",".png") | ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $dir }
}

$previous = Join-Path $Root ('build/portable-previous-' + [guid]::NewGuid().ToString('N'))
if (Test-Path $live) { Move-Item -LiteralPath $live -Destination $previous }
try { Move-Item -LiteralPath $stage -Destination $live } catch { if (Test-Path $previous) { Move-Item -LiteralPath $previous -Destination $live }; throw }
