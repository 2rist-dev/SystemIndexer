param([Parameter(Mandatory=$true)][ValidatePattern('^v?[0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?$')][string]$Version,[string]$QtDir,[switch]$BuildOnly)
. "$PSScriptRoot/scripts/Local.ps1"
Set-Location $Root
$tag = 'v' + $Version.TrimStart('v')
Assert-Clean
if ((Native git @('branch','--show-current')) -ne 'develop') { throw 'Release from develop only' }
$commit = Native git @('rev-parse','HEAD')
& "$Root/Test.ps1" -QtDir $QtDir
& "$Root/Build.ps1" -QtDir $QtDir
& "$Root/Package.ps1" -Version $tag
Assert-Clean
if ((Native git @('rev-parse','HEAD')) -ne $commit) { throw 'HEAD changed during build' }
if ($BuildOnly) { return }
$remote = Native git @('remote','get-url','origin')
if ($remote -notmatch '^https://github\.com/2rist-dev/SystemIndexer(?:\.git)?$') { throw 'Unexpected origin' }
$secret = $null
$tokenPath = 'G:\Я Разработчик\Мои Dev Аккаунты\Токены\SystemIndexer Local CI.txt'
if (Test-Path -LiteralPath $tokenPath -PathType Leaf) { $token = [IO.File]::ReadAllText($tokenPath).Trim() } else { $token = '' }
if (!$token) {
    $secret = Read-Host 'GitHub token' -AsSecureString
    $ptr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secret)
    try { $token = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($ptr).Trim() } finally { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($ptr) }
}
if ($token -notmatch '^[A-Za-z0-9_]+$') { throw 'Invalid token format' }
$headers = @{ Authorization = "Bearer $token"; Accept = 'application/vnd.github+json'; 'X-GitHub-Api-Version' = '2022-11-28' }
$api = 'https://api.github.com/repos/2rist-dev/SystemIndexer'
try {
    $repo = Invoke-RestMethod -Uri $api -Headers $headers
    if ($repo.full_name -ne '2rist-dev/SystemIndexer') { throw 'Unexpected repository' }
    Native git @('fetch','origin','--tags')
    Native git @('merge-base','--is-ancestor','origin/main',$commit)
    $existing = @(Native git @('tag','--list',$tag))
    if ($existing.Count) { if ((Native git @('rev-list','-n','1',$tag)) -ne $commit) { throw 'Tag points to different commit' } }
    else { Native git @('tag','-a',$tag,'-m',"SystemIndexer $tag") }
    Native git @('push','--atomic','origin',"${commit}:refs/heads/main",'develop',"refs/tags/$tag")
    $release = $null
    try { $release = Invoke-RestMethod -Uri "$api/releases/tags/$tag" -Headers $headers } catch { if (!$_.Exception.Response -or [int]$_.Exception.Response.StatusCode -ne 404) { throw } }
    if (!$release) {
        $body = @{tag_name=$tag;name="SystemIndexer $tag";draft=$true;prerelease=$tag.Contains('-');generate_release_notes=$true} | ConvertTo-Json
        $release = Invoke-RestMethod -Method Post -Uri "$api/releases" -Headers $headers -ContentType 'application/json' -Body $body
    }
    if (!$release.draft) { throw 'Release already published; refusing to overwrite' }
    $upload = $release.upload_url -replace '\{.*$',''
    if ($upload -notmatch '^https://uploads\.github\.com/repos/2rist-dev/SystemIndexer/releases/[0-9]+/assets$') { throw 'Unexpected upload URL' }
    $zip = Join-Path $Root "build/artifacts/SystemIndexer-$tag-windows-x64.zip"
    foreach ($file in @($zip,"$zip.sha256")) {
        $name = Split-Path $file -Leaf
        foreach ($asset in @($release.assets | Where-Object { $_.name -eq $name })) { Invoke-RestMethod -Method Delete -Uri "$api/releases/assets/$($asset.id)" -Headers $headers | Out-Null }
        $asset = Invoke-RestMethod -Method Post -Uri "${upload}?name=$([Uri]::EscapeDataString($name))" -Headers $headers -ContentType 'application/octet-stream' -InFile $file
        if ($asset.state -ne 'uploaded' -or $asset.size -ne (Get-Item $file).Length) { throw 'Asset upload verification failed' }
    }
    $published = Invoke-RestMethod -Method Patch -Uri "$api/releases/$($release.id)" -Headers $headers -ContentType 'application/json' -Body '{"draft":false}'
    Write-Host $published.html_url
} finally { $headers.Clear(); $token = $null; if ($secret) { $secret.Dispose() } }
