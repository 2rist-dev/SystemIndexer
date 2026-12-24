param([string]$QtDir)
$ErrorActionPreference = 'Stop'
& "$PSScriptRoot/../Test.ps1" -QtDir $QtDir
& "$PSScriptRoot/../Build.ps1" -QtDir $QtDir
