$ErrorActionPreference='Stop'
$p=Join-Path (Split-Path $PSScriptRoot -Parent) 'Release.ps1'
if (!(Test-Path -LiteralPath $p)) { throw 'Local Release.ps1 missing' }
$s=[IO.File]::ReadAllText($p)
if ($s -notmatch '(?m)^Assert-Version \$Version') {
 $needle='Set-Location $Root'
 if (!$s.Contains($needle)) { throw 'Unknown release script layout' }
 $s=$s.Replace($needle,$needle+"`r`n"+'Assert-Version $Version')
 [IO.File]::WriteAllText($p,$s,(New-Object Text.UTF8Encoding($true)))
}
