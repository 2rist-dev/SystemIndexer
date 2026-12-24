param([string]$Version = (Get-Content -LiteralPath "$PSScriptRoot/VERSION" -Raw).Trim())
. "$PSScriptRoot/scripts/Local.ps1"
Set-Location $Root
if ($Version -notmatch '^\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?$') { throw 'Invalid version' }
[IO.File]::WriteAllText((Join-Path $Root "VERSION"),$Version+"`n",(New-Object Text.UTF8Encoding($false)))
foreach ($crate in @('core','gui')) {
    $manifest = Join-Path $Root "$crate/Cargo.toml"
    $text = [IO.File]::ReadAllText($manifest)
    $text = [regex]::Replace($text,'(?m)^version = "[^"]+"',('version = "'+$Version+'"'))
    [IO.File]::WriteAllText($manifest,$text,(New-Object Text.UTF8Encoding($false)))
}
foreach ($crate in @('core','gui')) {
    $lock = Join-Path $Root "$crate/Cargo.lock"
    if (!(Test-Path $lock)) { Native cargo @('generate-lockfile','--manifest-path',"$crate/Cargo.toml"); continue }
    $name = if ($crate -eq 'core') { 'system-indexer' } else { 'system-indexer-gui' }
    $s = [IO.File]::ReadAllText($lock)
    $pattern = '(?m)(^name = "' + $name + '"\r?\nversion = ")[^"]+("\r?$)'
    $s = [regex]::Replace($s,$pattern,('${1}'+$version+'${2}'))
    [IO.File]::WriteAllText($lock,$s,(New-Object Text.UTF8Encoding($false)))
    Native cargo @('metadata','--locked','--no-deps','--format-version','1','--manifest-path',"$crate/Cargo.toml") | Out-Null
}
