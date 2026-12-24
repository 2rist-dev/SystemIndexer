$ErrorActionPreference = 'Stop'
$Root = Split-Path $PSScriptRoot -Parent
function Native([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed: $LASTEXITCODE" }
}
function Setup-Qt([string]$QtDir) {
    if (!$QtDir) { $QtDir = $env:QT_DIR }
    if (!$QtDir) { $QtDir = 'G:\ST TOOLS\Poligon_Eco\.local\qt-6.12.1' }
    if (Test-Path "$QtDir\bin\qmake.exe") { $env:Path = "$QtDir\bin;$env:Path" }
    $env:QMAKE = (Get-Command qmake.exe -ErrorAction Stop).Source
    $env:CL = "$env:CL /Zc:__cplusplus /permissive- /utf-8 /EHsc"
    $env:CARGO_TARGET_DIR = Join-Path $Root 'build\cargo'
    $env:PYTHONUTF8 = '1'
    Native qmake @('-query','QT_VERSION')
}
function Assert-Clean {
    $status = @(Native git @('status','--porcelain'))
    if ($status.Count) { throw 'Commit or remove working tree changes first.' }
}
