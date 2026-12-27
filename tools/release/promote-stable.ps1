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
 # 1. exact rebuilt PR candidate regression
 # 2. merge-to-main full product regression with an identical Git tree
 # 3. successful public Preview release and real v0.1.24 → v0.1.25 Windows button upgrade
 # No Studio Production SKIPPED runs are accepted as PASS.
 $head='6da26868bb3b3d4d59d3e0d4540058090accab53'
 $merged='e23daf200bd0be07669b7f23689d58daf5e27e3f'
 $tree='7ba4a55b89be8c84db3eca2a2d5860af9b929736'
 $acceptedExe='fb52c35306175814333ac0081245fcc31a6d2a9c0be85d6a5499b3cf0d5b66bd'
 $expectedRuns=@(
  @{id=52106702361;sha=$head;event='pull_request';path='.github/workflows/portable-next.yml'},
  @{id=52108157365;sha=$merged;event='push';path='.github/workflows/portable-next.yml'},
  @{id=52109170277;sha='ebce48ad3fdaf1d03ba74db710b23e35867697e1';event='push';path='.github/workflows/preview-0125-preflight.yml'}
 )
 if ($q.sourceSha -ne $head -or $q.mainSha -ne $merged -or $q.exeSha256 -ne $acceptedExe -or @($q.runs).Count -ne 3) { throw 'v0.1.25 release request is not the Windows-accepted candidate' }
 if (@(Compare-Object @($q.runs | Sort-Object) @($expectedRuns | ForEach-Object { $_.id } | Sort-Object)).Count -ne 0) { throw 'Unexpected v0.1.25 release CI runs' }
 if ((Api "git/commits/$head").tree.sha -ne $tree -or (Api "git/commits/$merged").tree.sha -ne $tree -or (Api 'git/ref/heads/main').object.sha -ne $merged) { throw 'v0.1.25 accepted and main source trees differ, or main moved' }
 foreach($check in $expectedRuns) {
  $run=Api "actions/runs/$($check.id)"
  if($run.conclusion -ne 'success' -or $run.head_repository.full_name -ne $repo -or $run.head_sha -ne $check.sha -or $run.event -ne $check.event -or ($run.path -split '@')[0] -ne $check.path) { throw "Exact v0.1.25 CI run mismatch $($check.id)" }
 }
 $proofDir=Join-Path $env:RUNNER_TEMP ("preview-evidence-"+[guid]::NewGuid().ToString('N'))
 gh run download 52109170277 --repo $repo --name preview-0125-update-evidence-52109170277 --dir $proofDir
 $receipt=Get-Content (Join-Path $proofDir 'preview-update-evidence.json') -Raw | ConvertFrom-Json
 if ($receipt.pass -ne $true -or $receipt.sourceSha -ne $head -or $receipt.from -ne '0.1.24' -or $receipt.to -ne '0.1.25' -or $receipt.realButton -ne $true -or $receipt.publicPreview -ne $true -or $receipt.allSha256 -ne $true -or $receipt.restartHealthAck -ne $true -or $receipt.unchangedMtime -ne $true -or $receipt.settingsPreserved -ne $true -or $receipt.projectsPreserved -ne $true -or $receipt.logsPreserved -ne $true -or $receipt.stableFallback -ne $true -or $receipt.noFurtherUpdate -ne $true -or $receipt.platform -ne 'win32') { throw 'Real Windows Preview update evidence incomplete' }
 if (@($receipt.changed).Count -ne 1 -or $receipt.changed[0] -ne 'drmbuildmanager.exe') { throw 'Unexpected Preview changed files' }
 if ($q.previewManifestSha256 -ne '27f0fefab7bc632c8a951d227751723ffb9c356884d9a433b0a032f02ebad16c' -or $q.previewId -ne 491240609) { throw 'Preview manifest or release identity not pinned' }
 Write-Output 'Real public Preview button upgrade evidence PASS'
 } elseif ($q.version -eq '0.1.27') {
 $accepted='e2b09bab9088652eb4bd564cb64941ec91a543ca'
 $gate='6176ee4d927ba088e00c47461b6d058bb89546ca'
 $delivery='6bd40689e8d5e020ae06627c4b0cf9848436b70d'
 $main='a6d79c859abc5c348ba59a7c5415da51f691d444'
 if ($q.sourceSha -ne $accepted -or $q.mainSha -ne $main -or $q.exeSha256 -ne '107742bddaeec57ea0a44e30c915d3ffa2404c77207d8a44a4d9f82b19a50cc2' -or $q.previewId -ne 491240609 -or $q.previewManifestSha256 -ne '042c494d711420ac0677af86944b96264ebefa6679406ba02e33a2f00b667e88') { throw 'Accepted v0.1.27 identity mismatch' }
 $expectedRuns=@(
  @{id=52128448539;sha=$accepted;event='pull_request';path='.github/workflows/portable-next.yml'},
  @{id=52132939586;sha=$gate;event='pull_request';path='.github/workflows/portable-next.yml'},
  @{id=52133262413;sha=$delivery;event='workflow_dispatch';path='.github/workflows/studio-production.yml'}
 )
 if (@($q.runs).Count -ne 3 -or @(Compare-Object @($q.runs | Sort-Object) @($expectedRuns | ForEach-Object {$_.id} | Sort-Object)).Count -ne 0) { throw 'CI identity mismatch' }
 foreach($check in $expectedRuns) {
  $run=Api "actions/runs/$($check.id)"
  if($run.conclusion -ne 'success' -or $run.head_repository.full_name -ne $repo -or $run.head_sha -ne $check.sha -or $run.event -ne $check.event -or ($run.path -split '@')[0] -ne $check.path) { throw 'CI provenance mismatch' }
 }
 if ((Api 'git/ref/heads/main').object.sha -ne $main) { throw 'Main moved' }
 # Compare endpoint trees, not the merge-base diff of a squash-merged PR.
 $left=Api "git/trees/${accepted}?recursive=1"
 $right=Api "git/trees/${delivery}?recursive=1"
 if ($left.truncated -ne $false -or $right.truncated -ne $false -or !$left.tree -or !$right.tree) { throw 'Incomplete source tree' }
 $leftEntries=@($left.tree | Where-Object {$_.type -ne 'tree' -and $_.path -cne '.github/workflows/studio-production.yml'} | ForEach-Object {"$($_.path) $($_.mode) $($_.type) $($_.sha)"})
 $rightEntries=@($right.tree | Where-Object {$_.type -ne 'tree' -and $_.path -cne '.github/workflows/studio-production.yml'} | ForEach-Object {"$($_.path) $($_.mode) $($_.type) $($_.sha)"})
 if (@(Compare-Object -ReferenceObject $leftEntries -DifferenceObject $rightEntries -CaseSensitive).Count -ne 0) { throw 'Product inputs changed' }
 Write-Output 'Exact endpoint product trees PASS'
 $doc=Api "compare/$delivery...$main"
 if ($doc.status -ne 'ahead' -or $doc.total_commits -ne 1 -or @($doc.files).Count -ne 1 -or $doc.files[0].filename -ne 'ROADMAP.md') { throw 'Acceptance commit mismatch' }
 $jobs=Api 'actions/runs/52133262413/jobs'
 $required=@('Stage verified Builder-only payload without compilation','Publish accepted prerelease only','Real published payload replacement and restart using production helper','Actual Stable to Preview network update in WebView2','Record zero rebuild delivery evidence')
 $job=@($jobs.jobs | Where-Object {$_.name -eq 'publish-preview' -and $_.conclusion -eq 'success'})
 if ($job.Count -ne 1) { throw 'Delivery job missing' }
 foreach($step in $required) { if (@($job[0].steps | Where-Object {$_.name -eq $step -and $_.conclusion -eq 'success'}).Count -ne 1) { throw "Delivery evidence missing: $step" } }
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
if ($q.version -in @('0.1.25','0.1.27')) {
 $previewMeta=$preview | ConvertFrom-Json
 if ($previewMeta.id -ne $q.previewId -or !$previewMeta.prerelease -or $previewMeta.draft -or $previewMeta.name -ne "drmBuildManager Preview v$($q.version)" -or (Hash candidate-channel/update.json) -ne $q.previewManifestSha256) { throw 'Public Preview identity or manifest drift' }
}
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
