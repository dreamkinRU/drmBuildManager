param([switch]$Publish,[string]$RequestPath='release/preview-request.json',[string]$Candidate='candidate-channel')
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Set-StrictMode -Version Latest
$repo='dreamkinRU/drmBuildManager'
if ($env:GITHUB_REPOSITORY -ne $repo -or $env:GITHUB_ACTOR -ne 'dreamkinRU' -or $env:GITHUB_REF -ne 'refs/heads/release/stable-promotion') { throw 'Preview publication restricted to owner and release branch' }
$q=Get-Content -LiteralPath $RequestPath -Raw | ConvertFrom-Json
$src='5e354e6ddc28a393d5bcede6844cb5042669fe28'
$main='bece263686ca62e02d5850cab0f64010c0c8d534'
$tree='72e4bc2a17b8d5d7956a41cbc67fe19dd188f690'
$exe='082d3524c1b3609be307bc67b0a27fcbe8f66910cc2915de7f8d33f990bdb2f3'
if ($q.version -ne '0.1.24' -or $q.sourceSha -ne $src -or $q.mainSha -ne $main -or $q.sourceTree -ne $tree -or $q.exeSha256 -ne $exe -or $q.stableId -ne 489324751 -or $q.previewId -ne 491240609 -or $q.baselineVersion -ne '0.1.23' -or $q.baselinePreviewManifestSha256 -ne '5f9c7e570479137dc1f297b640bce2f5c89cc3154e2f42b790462fe2b34d046a' -or $q.fastRun -ne 51997225196 -or $q.nativeRun -ne 51997225181 -or $q.mainFastRun -ne 52002129696 -or $q.publish -ne $true) { throw 'Pinned release request mismatch' }
function Api([string]$p) { $s=gh api "repos/$repo/$p"; if($LASTEXITCODE -ne 0){throw "API failed: $p"}; return ($s|ConvertFrom-Json) }
function Hash([string]$p) { return (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLowerInvariant() }
function Validate([string]$d) { ./tests/packaging/verify-update-manifest.ps1 -Destination $d; if($LASTEXITCODE -ne 0){throw "Invalid channel $d"} }
function Download([string]$d) { New-Item -ItemType Directory -Force $d|Out-Null; gh release download preview --repo $repo --dir $d --pattern '*'; if($LASTEXITCODE -ne 0){throw 'Preview download failed'}; Validate $d }
function Compare([string]$a,[string]$b) { foreach($n in $names){if((Hash (Join-Path $a $n)) -ne (Hash (Join-Path $b $n))){throw "Byte mismatch: $n"}} }
$names=@('drmbuildmanager.exe','profile-drmbuildmanager.json','profile-drmllmstudio.json','update.json')
if((Api 'git/ref/heads/main').object.sha -ne $main){throw 'Main moved'}
if((Api "git/commits/$src").tree.sha -ne $tree -or (Api "git/commits/$main").tree.sha -ne $tree){throw 'Source tree differs from merged main'}
$expectedRuns=@(
 @{id=51997225196;sha=$src;event='pull_request';path='.github/workflows/portable-next.yml'},
 @{id=51997225181;sha=$src;event='pull_request';path='.github/workflows/local-modular.yml'},
 @{id=52002129696;sha=$main;event='push';path='.github/workflows/portable-next.yml'}
)
foreach($check in $expectedRuns) {
 $run=Api "actions/runs/$($check.id)"
 if($run.conclusion -ne 'success' -or $run.head_sha -ne $check.sha -or $run.event -ne $check.event -or ($run.path -split '@')[0] -ne $check.path -or $run.head_repository.full_name -ne $repo){throw "CI mismatch: $($check.id)"}
}
$stable=Api 'releases/tags/latest'
if($stable.id -ne $q.stableId -or $stable.name -ne 'drmBuildManager Stable v0.1.23' -or $stable.draft -or $stable.prerelease){throw 'Stable baseline changed'}
$preview=Api 'releases/tags/preview'
if($preview.id -ne $q.previewId -or $preview.draft -or !$preview.prerelease){throw 'Preview identity changed'}
Validate $Candidate
$m=Get-Content (Join-Path $Candidate 'update.json') -Raw|ConvertFrom-Json
if($m.version -ne $q.version -or $m.sourceSha -ne $src -or (Hash (Join-Path $Candidate 'drmbuildmanager.exe')) -ne $exe){throw 'Candidate hash/source mismatch'}
if($preview.name -eq 'drmBuildManager Preview v0.1.24') {
 Download 'preview-existing'
 Compare $Candidate 'preview-existing'
 Write-Output 'Preview already published byte-for-byte, no writes'
 exit 0
}
if($preview.name -ne 'drmBuildManager Preview v0.1.23'){throw 'Unexpected Preview baseline'}
if(!$Publish){
 Download 'preview-baseline'
 $b=Get-Content 'preview-baseline/update.json' -Raw|ConvertFrom-Json
 if($b.version -ne $q.baselineVersion -or (Hash 'preview-baseline/update.json') -ne $q.baselinePreviewManifestSha256){throw 'Preview manifest baseline CAS mismatch'}
 New-Item -ItemType Directory -Force 'preview-backup'|Out-Null
 foreach($n in $names){Copy-Item (Join-Path 'preview-baseline' $n) (Join-Path 'preview-backup' $n)}
 $preview|ConvertTo-Json -Depth 30|Set-Content 'preview-backup/release-metadata.json'
 @{sourceSha=$src;mainSha=$main;sourceTree=$tree;exeSha256=$exe;previewPublication='BACKUP_PREPARED'}|ConvertTo-Json|Set-Content 'preview-evidence.json'
 Write-Output 'Preview preflight PASS. Previous Preview backed up; no release mutation'
 exit 0
}
if(!(Test-Path 'preview-backup/release-metadata.json')){throw 'Durable backup absent'}
$before=Get-Content 'preview-backup/release-metadata.json' -Raw|ConvertFrom-Json
if($before.id -ne $preview.id -or $before.updated_at -ne $preview.updated_at -or $before.name -ne $preview.name){throw 'Preview CAS metadata changed'}
Validate 'preview-backup'
if((Hash 'preview-backup/update.json') -ne $q.baselinePreviewManifestSha256){throw 'Backup hash mismatch'}
try {
 foreach($n in $names){gh release upload preview --repo $repo --clobber (Join-Path $Candidate $n);if($LASTEXITCODE -ne 0){throw "Failed to upload $n"}}
 gh release edit preview --repo $repo --draft=false --prerelease=true --title 'drmBuildManager Preview v0.1.24' --notes "Exact staged source: $src. Merged main $main (same tree $tree). EXE SHA-256 $exe. Fast #51997225196 PASS; Native #51997225181 PASS; main Fast #52002129696 PASS. Physical Windows 10 12/12 Smart Skip, 1887ms. No Studio rebuild."
 if($LASTEXITCODE -ne 0){throw 'Preview title update failed'}
 Download 'preview-published'
 Compare $Candidate 'preview-published'
 $after=Api 'releases/tags/preview'
 if($after.id -ne $preview.id -or $after.name -ne 'drmBuildManager Preview v0.1.24'){throw 'Preview postpublish identity mismatch'}
 if((Api 'releases/tags/latest').name -ne 'drmBuildManager Stable v0.1.23'){throw 'Stable changed during Preview publication'}
 @{sourceSha=$src;mainSha=$main;exeSha256=$exe;previewPublication='PASS';runId=$env:GITHUB_RUN_ID}|ConvertTo-Json|Set-Content 'preview-evidence.json'
 Write-Output 'Preview v0.1.24 published and verified byte-for-byte'
} catch {
 $failure=$_
 foreach($n in $names){gh release upload preview --repo $repo --clobber (Join-Path 'preview-backup' $n)}
 gh release edit preview --repo $repo --draft=false --prerelease=true --title $before.name --notes $before.body
 throw "Preview publication failure; rollback attempted: $failure"
}
