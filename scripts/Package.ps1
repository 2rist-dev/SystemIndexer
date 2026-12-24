param([Parameter(Mandatory=$true)][string]$Version)
$ErrorActionPreference = 'Stop'
& "$PSScriptRoot/../Package.ps1" -Version $Version
