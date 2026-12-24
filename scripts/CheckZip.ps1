param([Parameter(Mandatory=$true)][string]$Path)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$a = [IO.Compression.ZipFile]::OpenRead($Path)
try {
    $seen = @{}
    foreach ($e in $a.Entries) {
        $n = $e.FullName.Replace('\','/')
        if ($n -match '(^/|:|(^|/)\.\.(/|$)|(^|/)(\.git|\.github|Data|target|qmltooling|\.env|credentials)(/|$)|\.(sqlite3?|db|log|pdb|rs|ps1|pem|key)$|(^|/)[^/]*(token|secret)[^/]*$)') { throw "Forbidden ZIP entry: $n" }
        if ($seen.ContainsKey($n)) { throw "Duplicate ZIP entry: $n" }; $seen[$n] = $true
    }
    foreach ($n in @('system-indexer.exe','system-indexer-gui.exe','Qt6Core.dll','Qt6Qml.dll','platforms/qwindows.dll','msvcp140.dll','vcruntime140.dll','vcruntime140_1.dll')) { if (!$seen.ContainsKey($n)) { throw "Missing ZIP entry: $n" } }
} finally { $a.Dispose() }
Write-Host 'PACKAGE CLEAN'
