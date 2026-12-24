param([string]$Message)
. "$PSScriptRoot/scripts/Local.ps1"
Set-Location $Root
if ((Native git @('branch','--show-current')) -ne 'develop') { throw 'Push from develop only' }
if ($Message) {
    Native git @('add','-u')
    Native git @('diff','--cached','--stat')
    if ((Read-Host 'Commit staged changes? Type YES') -cne 'YES') { throw 'Cancelled' }
    Native git @('commit','-m',$Message)
}
Assert-Clean
Native git @('push','origin','develop')
