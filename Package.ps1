param([Parameter(Mandatory=$true)][ValidatePattern('^v?[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?$')][string]$Version)
. "$PSScriptRoot/scripts/Local.ps1"
Set-Location $Root
$tag = 'v' + $Version.TrimStart('v')
$stage = Join-Path $Root 'build/portable'
foreach ($file in @('system-indexer.exe','system-indexer-gui.exe','Qt6Core.dll','Qt6Qml.dll','platforms/qwindows.dll')) { if (!(Test-Path "$stage/$file" -PathType Leaf)) { throw "Missing $file; run Build.ps1" } }
New-Item -ItemType Directory -Force build/artifacts | Out-Null
$zip = Join-Path $Root "build/artifacts/SystemIndexer-$tag-windows-x64.zip"
Compress-Archive -Path "$stage/*" -DestinationPath $zip -Force
Add-Type -AssemblyName System.IO.Compression.FileSystem
$a = [IO.Compression.ZipFile]::OpenRead($zip)
try { foreach ($file in @('system-indexer.exe','system-indexer-gui.exe','Qt6Core.dll','Qt6Qml.dll','platforms/qwindows.dll')) { if (!($a.Entries | Where-Object { $_.FullName.Replace('\','/') -eq $file })) { throw "Missing ZIP entry $file" } } } finally { $a.Dispose() }
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $(Split-Path $zip -Leaf)" | Set-Content "$zip.sha256" -Encoding ASCII
Write-Host $zip
