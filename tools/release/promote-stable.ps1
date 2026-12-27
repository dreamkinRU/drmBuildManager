param([switch]$Publish, [string]$BackupDirectory, [string]$RequestPath='release/stable-request.json')
if ($Publish -and !$BackupDirectory) { throw 'Durable backup required' }
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$repo=$env:GITHUB_REPOSITORY
if ($repo -ne 'dreamkinRU/drmBuildManager' -or $env:GITHUB_ACTOR -ne 'dreamkinRU') { throw 'Unauthorized promotion' }
$q=Get-Content -LiteralPath $RequestPath -Raw | ConvertFrom-Json
if ($Publish -and $q.publish -ne $true) { throw 'Explicit publish approval required' }
function Api($path) { gh api "repos/$repo/$path" | ConvertFrom-Json }
function Snapshot($tag) {
 $r=Api "releases/tags/$tag"
 $assets=@(foreach($a in ($r.assets | Sort-Object name)) {
  [ordered]@{id=$a.id;name=$a.name;size=$a.size;digest=$a.digest;created_at=$a.created_at;updated_at=$a.updated_at}
 })
 $identity=[ordered]@{
  id=$r.id;tag_name=$r.tag_name;name=$r.name;body=$r.body;draft=$r.draft;prerelease=$r.prerelease
  target_commitish=$r.target_commitish;created_at=$r.created_at;published_at=$r.published_at;updated_at=$r.updated_at;assets=$assets
 }
 return ($identity | ConvertTo-Json -Depth 30 -Compress)
}
function Download($tag,$dir) { New-Item -ItemType Directory -Force $dir | Out-Null; gh release download $tag --repo $repo --dir $dir --pattern '*' ; ./tests/packaging/verify-update-manifest.ps1 -Destination $dir }
function Hash($p) { (Get-FileHash $p -Algorithm SHA256).Hash.ToLowerInvariant() }
function Upload($dir) { foreach($name in @('drmbuildmanager.exe','profile-drmbuildmanager.json','profile-drmllmstudio.json','update.json')) { gh release upload latest --repo $repo (Join-Path $dir $name) --clobber } }
function Compare($a,$b) { foreach($f in Get-ChildItem $a -File) { if ((Hash $f.FullName) -ne (Hash (Join-Path $b $f.Name))) { throw "Byte mismatch: $($f.Name)" } } }
if ($q.version -eq '0.1.24') {
 $head='5e354e6ddc28a393d5bcede6844cb5042669fe28'
 $merged='bece263686ca62e02d5850cab0f64010c0c8d534'
 $tree='72e4bc2a17b8d5d7956a41cbc67fe19dd188f690'
 $expectedRuns=@(
  @{id=51997225196;sha=$head;event='pull_request';path='.github/workflows/portable-next.yml'},
  @{id=51997225181;sha=$head;event='pull_request';path='.github/workflows/local-modular.yml'},
  @{id=52002129696;sha=$merged;event='push';path='.github/workflows/portable-next.yml'}
 )
 if ($q.sourceSha -ne $head -or $q.mainSha -ne $merged -or $q.exeSha256 -ne '082d3524c1b3609be307bc67b0a27fcbe8f66910cc2915de7f8d33f990bdb2f3' -or @($q.runs).Count -ne 3) { throw 'v0.1.24 release request is not the owner-accepted candidate' }
 if (@(Compare-Object @($q.runs | Sort-Object) @($expectedRuns | ForEach-Object { $_.id } | Sort-Object)).Count -ne 0) { throw 'Unexpected v0.1.24 release CI runs' }
 if ((Api "git/commits/$head").tree.sha -ne $tree -or (Api "git/commits/$merged").tree.sha -ne $tree -or (Api 'git/ref/heads/main').object.sha -ne $merged) { throw 'PR and merged main source trees differ or main moved' }
 foreach($check in $expectedRuns) {
  $run=Api "actions/runs/$($check.id)"
  if($run.conclusion -ne 'success' -or $run.head_repository.full_name -ne $repo -or $run.head_sha -ne $check.sha -or $run.event -ne $check.event -or ($run.path -split '@')[0] -ne $check.path) { throw "Exact v0.1.24 CI run mismatch $($check.id)" }
 }
} elseif ($q.version -eq '0.1.25') {
 # Exactly three distinct, independently PASSing evidence runs:
 # 1. accepted PR product regression (physical Windows candidate)
 # 2. merge-to-main full product regression with an identical Git tree
 # 3. Windows read-only exact-candidate Preview/manifest preflight
 # No Studio Production SKIPPED runs are accepted as PASS.
 $head='a8bb8ff768f1430554f94899d99a97aacd87915a'
 $merged='93f9c9c30c6a6d0d1ed4e54ed08d4e23160e49a4'
 $tree='b10cb3d076a2fe261dd7a70a07d8a4c2cfff899e'
 $acceptedExe='67d3b848d8ee1044bb2c9640b4abbde06e9a8b8012c175322912024034792519'
 $expectedRuns=@(
  @{id=52006621228;sha=$head;event='pull_request';path='.github/workflows/portable-next.yml'},
  @{id=52009028449;sha=$merged;event='push';path='.github/workflows/portable-next.yml'},
  @{id=52105413459;sha='48706704e2ea42109719b1ebf27698afd3550d2b';event='push';path='.github/workflows/preview-0125-preflight.yml'}
 )
 if ($q.sourceSha -ne $head -or $q.mainSha -ne $merged -or $q.exeSha256 -ne $acceptedExe -or @($q.runs).Count -ne 3) { throw 'v0.1.25 release request is not the Windows-accepted candidate' }
 if (@(Compare-Object @($q.runs | Sort-Object) @($expectedRuns | ForEach-Object { $_.id } | Sort-Object)).Count -ne 0) { throw 'Unexpected v0.1.25 release CI runs' }
 if ((Api "git/commits/$head").tree.sha -ne $tree -or (Api "git/commits/$merged").tree.sha -ne $tree -or (Api 'git/ref/heads/main').object.sha -ne $merged) { throw 'v0.1.25 accepted and main source trees differ, or main moved' }
 foreach($check in $expectedRuns) {
  $run=Api "actions/runs/$($check.id)"
  if($run.conclusion -ne 'success' -or $run.head_repository.full_name -ne $repo -or $run.head_sha -ne $check.sha -or $run.event -ne $check.event -or ($run.path -split '@')[0] -ne $check.path) { throw "Exact v0.1.25 CI run mismatch $($check.id)" }
 }
} else {
 foreach($id in $q.runs) {
  $run=Api "actions/runs/$id"
  if($run.conclusion -ne 'success' -or $run.head_repository.full_name -ne $repo) { throw "CI mismatch $id" }
  if($run.head_sha -ne $q.sourceSha) {
   $comparison=Api "compare/$($q.sourceSha)...$($run.head_sha)"
   if($comparison.status -ne 'ahead' -or $comparison.merge_base_commit.sha -ne $q.sourceSha -or @($comparison.files).Count -ne 1 -or $comparison.files[0].filename -ne '.github/workflows/studio-production.yml' -or $comparison.total_commits -ne 1) { throw "CI product inputs mismatch $id" }
  }
 }
}
if ($q.version -notmatch '^\d+\.\d+\.\d+$' -or $q.sourceSha -notmatch '^[a-f0-9]{40}$' -or $q.mainSha -notmatch '^[a-f0-9]{40}$' -or $q.exeSha256 -notmatch '^[a-f0-9]{64}$' -or @($q.runs | Select-Object -Unique).Count -lt 3) { throw 'Invalid release request' }
$stable=Snapshot latest
$preview=Snapshot preview
$old=$stable | ConvertFrom-Json
if($old.id -ne $q.stableId -or $old.prerelease -or $old.draft) { throw 'Stable identity mismatch' }
Download latest baseline-channel
Download preview candidate-channel
$m=Get-Content candidate-channel/update.json -Raw | ConvertFrom-Json
$b=Get-Content baseline-channel/update.json -Raw | ConvertFrom-Json
if($m.sourceSha -eq $q.sourceSha -and $m.version -eq $q.version -and (Hash candidate-channel/drmbuildmanager.exe) -eq $q.exeSha256 -and $b.version -eq $q.version) {
 Compare candidate-channel baseline-channel
 $stable | Set-Content stable-backup.json
 $preview | Set-Content preview-backup.json
 Write-Output 'Already promoted; no mutation'
 exit 0
}
if($m.sourceSha -ne $q.sourceSha -or $m.version -ne $q.version -or (Hash candidate-channel/drmbuildmanager.exe) -ne $q.exeSha256 -or $b.version -ne $q.baselineVersion -or (Hash baseline-channel/update.json) -ne $q.baselineManifestSha256) { throw 'Candidate or baseline CAS mismatch' }
$stable | Set-Content stable-backup.json
$preview | Set-Content preview-backup.json
if([version]$m.version -le [version]$b.version) { throw 'Downgrade forbidden' }
if(!$Publish) { Write-Output 'Preflight PASS; no release mutation'; exit 0 }
if((Snapshot latest) -ne $stable -or (Snapshot preview) -ne $preview -or (Api 'branches/main').commit.sha -ne $q.mainSha -or (Api 'git/ref/heads/release/stable-promotion').object.sha -ne $env:GITHUB_SHA) { throw 'CAS mismatch' }
if ($Publish) {
 Compare baseline-channel (Join-Path $BackupDirectory 'baseline-channel')
 if ((Get-Content (Join-Path $BackupDirectory 'stable-backup.json') -Raw).Trim() -ne $stable) { throw 'Durable backup metadata mismatch' }
}
try {
 Upload candidate-channel
 gh release edit latest --repo $repo --draft=false --prerelease=false --latest --title "drmBuildManager Stable v$($q.version)" --notes "Accepted source: $($q.sourceSha). Zero rebuild. CI: $($q.runs -join ', ')."
 Download latest published-channel
 Compare candidate-channel published-channel
 if((Snapshot preview) -ne $preview) { throw 'Preview changed' }
 node tests/native/stable-update-e2e.mjs baseline-channel published-channel stable-update-evidence.json
 @{builderCompilations=0;studioCompilations=0;sourceSha=$q.sourceSha;exeSha256=(Hash published-channel/drmbuildmanager.exe)} | ConvertTo-Json | Set-Content zero-rebuild-evidence.json
} catch {
 Upload baseline-channel
 gh release edit latest --repo $repo --draft=false --prerelease=false --latest --title $old.name --notes $old.body
 Download latest rollback-channel
 Compare baseline-channel rollback-channel
 throw
}
