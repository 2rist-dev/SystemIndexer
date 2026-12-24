$ErrorActionPreference = 'Stop'
$Root = Split-Path $PSScriptRoot -Parent
function Native([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program failed: $LASTEXITCODE" }
}
function Find-Tool([string]$Name,[string[]]$Candidates) {
    foreach ($p in $Candidates) { if ($p -and (Test-Path -LiteralPath $p -PathType Leaf)) { return $p } }
    $cmd = Get-Command "$Name.exe" -CommandType Application -ErrorAction SilentlyContinue | Where-Object Source -NotLike '*\WindowsApps\*' | Select-Object -First 1
    if ($cmd) { return $cmd.Source }
    throw "Missing dependency: $Name"
}
function Setup-Scripts {
    $p = $null
    $launcher = Get-Command py.exe -ErrorAction SilentlyContinue
    if ($launcher) { $p = & $launcher.Source -3 -c 'import sys; print(sys.executable)' 2>$null; if ($LASTEXITCODE -ne 0) { $p = $null } }
    $script:PythonExe = Find-Tool python @($env:SYSTEMINDEXER_PYTHON,$p)
    $script:NodeExe = Find-Tool node @($env:SYSTEMINDEXER_NODE,"$env:ProgramFiles\nodejs\node.exe")
    Native $PythonExe @('--version')
    Native $NodeExe @('--version')
    $env:PYTHONUTF8 = '1'
}
function Setup-Qt([string]$QtDir) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (!(Test-Path $vswhere)) { throw 'vswhere.exe missing; install MSVC Build Tools' }
    $vs = Native $vswhere @('-latest','-products','*','-requires','Microsoft.VisualStudio.Component.VC.Tools.x86.x64','-property','installationPath')
    if (!$vs) { throw 'MSVC x64 tools missing' }
    $bat = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
    if ($env:SI_MSVC_READY -ne $bat -or !$env:VCToolsRedistDir) {
        $env:Path = (($env:Path -split ';' | Where-Object { $_.Trim() } | Select-Object -Unique) -join ';')
        $env:SI_VCVARS = $bat
        try { $lines = & cmd.exe /d /c 'call "%SI_VCVARS%" >nul && set'; $exit = $LASTEXITCODE } finally { Remove-Item Env:SI_VCVARS -ErrorAction SilentlyContinue }
        if ($exit -ne 0) { throw 'vcvars64 failed' }
        foreach ($line in $lines) { if ($line -match '^([^=]+)=(.*)$') { [Environment]::SetEnvironmentVariable($Matches[1],$Matches[2],'Process') } }
        $env:SI_MSVC_READY = $bat
    }
    $cargo = Find-Tool cargo @("$env:USERPROFILE\.cargo\bin\cargo.exe")
    $env:Path = "$(Split-Path $cargo);$env:Path"
    $candidates = @(); if ($QtDir) { $candidates += "$QtDir\bin\qmake.exe" } elseif ($env:QT_DIR) { $candidates += "$env:QT_DIR\bin\qmake.exe" }
    $candidates += 'G:\ST TOOLS\Poligon_Eco\.local\qt-6.12.1\bin\qmake.exe'
    $candidates += @(Get-ChildItem 'C:\Qt\*\msvc*64\bin\qmake.exe' -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | ForEach-Object FullName)
    $env:QMAKE = Find-Tool qmake $candidates
    $env:Path = "$(Split-Path $env:QMAKE);$env:Path"
    $env:Path = (($env:Path -split ';' | Where-Object { $_.Trim() } | Select-Object -Unique) -join ';')
    $env:CL = '/Zc:__cplusplus /permissive- /utf-8 /EHsc'
    $env:CARGO_TARGET_DIR = Join-Path $Root 'build\cargo'
    Native cargo @('--version')
    Native $env:QMAKE @('-query','QT_VERSION')
}
function Assert-Clean {
    $status = @(Native git @('status','--porcelain'))
    if ($status.Count) { throw 'Commit or remove working tree changes first.' }
}

function Assert-Version([string]$Expected) {
    $v = (Get-Content -LiteralPath "$Root/VERSION" -Raw).Trim()
    if ($Expected -and $Expected.TrimStart('v') -ne $v) { throw "Release version mismatch: $Expected vs $v" }
    foreach ($crate in @('core','gui')) {
        $actual = [regex]::Match((Get-Content "$Root/$crate/Cargo.toml" -Raw),'(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
        if ($actual -ne $v) { throw "Manifest version mismatch: $crate" }
    }
}
