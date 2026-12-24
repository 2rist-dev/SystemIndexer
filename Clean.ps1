[CmdletBinding(SupportsShouldProcess=$true)]
param([switch]$Apply,[switch]$AllBuildCache)
. "$PSScriptRoot/scripts/Local.ps1"
$paths = @('core/target','gui/target')
if ($AllBuildCache) { $paths += 'build/cargo' }
foreach ($rel in $paths) {
    $p = Join-Path $Root $rel
    if (!(Test-Path -LiteralPath $p)) { continue }
    $item = Get-Item -LiteralPath $p -Force
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Refusing link: $p" }
    $parent = $item.Parent
    while ($parent) { if ($parent.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Refusing linked parent' }; $parent = $parent.Parent }
    if (@(Get-ChildItem -LiteralPath $p -Force -Recurse -Attributes ReparsePoint).Count) { throw "Refusing tree with links: $p" }
    if ($Apply -and $PSCmdlet.ShouldProcess($p,'Delete build cache')) { Remove-Item -LiteralPath $p -Recurse -Force } else { Write-Host "Would remove $p" }
}
