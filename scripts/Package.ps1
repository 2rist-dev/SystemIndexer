param([string]$Version = 'local')
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
$Version = $Version -replace '[^a-zA-Z0-9._-]', '-'
New-Item -ItemType Directory -Force artifacts | Out-Null
$zip = "artifacts/SystemIndexer-$Version-windows-x64.zip"
Copy-Item README.md dist -Force
if (Test-Path CHANGELOG.md) { Copy-Item CHANGELOG.md dist -Force }
Compress-Archive -Path dist/* -DestinationPath $zip -Force
Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path $zip).Path)
try {
    foreach ($name in @('system-indexer.exe','system-indexer-gui.exe','Qt6Core.dll')) {
        if (!($archive.Entries | Where-Object FullName -eq $name)) { throw "Missing ZIP entry: $name" }
    }
} finally { $archive.Dispose() }
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $(Split-Path $zip -Leaf)" | Set-Content "$zip.sha256" -Encoding ASCII
