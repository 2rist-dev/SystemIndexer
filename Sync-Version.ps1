. "$PSScriptRoot/scripts/Local.ps1"
Set-Location $Root
$version = '0.6.0-alpha.2.13-r5'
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
