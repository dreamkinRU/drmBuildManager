param([switch]$Publish, [string]$BackupDirectory, [string]$RequestPath='release/stable-request.json')
if ($Publish -and !$BackupDirectory) { throw 'Durable backup required' }
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$repo=$env:GITHUB_REPOSITORY
if ($repo -ne 'dreamkinRU/drmBuildManager' -or $env:GITHUB_ACTOR -ne 'dreamkinRU') { throw 'Unauthorized promotion' }
$q=Get-Content -LiteralPath $RequestPath -Raw | ConvertFrom-Json
$protected = $q.evidence.mode -ceq 'protected-preview-0129'
if ($null -ne $q.evidence.mode -and !$protected) { throw 'Unknown promotion evidence mode' }
if ($protected -and ($Publish -or $q.publish -ne $false)) { throw 'Protected Preview mode is read-only; publication forbidden' }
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
function Compare($a,$b) {
 $left=@(Get-ChildItem -LiteralPath $a -File | Sort-Object Name)
 $right=@(Get-ChildItem -LiteralPath $b -File | Sort-Object Name)
 if (@(Compare-Object -ReferenceObject @($left.Name) -DifferenceObject @($right.Name) -CaseSensitive).Count -ne 0) { throw 'Release asset file set mismatch' }
 foreach($file in $left) {
  if ((Hash $file.FullName) -ne (Hash (Join-Path $b $file.Name))) { throw "Byte mismatch: $($file.Name)" }
 }
}
# Future promotions require explicit, distinct evidence roles; historical requests are not reusable.
if ($q.version -notmatch '^\d+\.\d+\.\d+$' -or $q.sourceSha -notmatch '^[a-f0-9]{40}$' -or $q.mainSha -notmatch '^[a-f0-9]{40}$' -or $q.exeSha256 -notmatch '^[a-f0-9]{64}$' -or $q.previewManifestSha256 -notmatch '^[a-f0-9]{64}$' -or $q.baselineManifestSha256 -notmatch '^[a-f0-9]{64}$' -or !$q.previewId -or !$q.stableId) { throw 'Invalid release request' }
$ids=@($q.evidence.candidateFast,$q.evidence.mainFast,$q.evidence.delivery)
if (@($ids | Where-Object { $_ -is [long] -or $_ -is [int] }).Count -ne 3 -or @($ids | Select-Object -Unique).Count -ne 3 -or @($q.runs).Count -ne 3 -or @(Compare-Object @($ids | Sort-Object) @($q.runs | Sort-Object)).Count -ne 0) { throw 'Three distinct evidence roles required' }
if ((Api 'git/ref/heads/main').object.sha -ne $q.mainSha) { throw 'Main moved' }
if (!$protected) {
function ProductEntries($sha) {
 $tree=Api "git/trees/${sha}?recursive=1"
 if ($tree.truncated -ne $false -or !$tree.tree) { throw "Incomplete tree $sha" }
 return @($tree.tree | Where-Object { $_.type -ne 'tree' -and $_.path -notin @('ROADMAP.md','.github/workflows/studio-production.yml') } |
  ForEach-Object { "$($_.path) $($_.mode) $($_.type) $($_.sha)" } | Sort-Object)
}
$candidateEntries=ProductEntries $q.sourceSha
$mainEntries=ProductEntries $q.mainSha
if (@(Compare-Object -ReferenceObject $candidateEntries -DifferenceObject $mainEntries -CaseSensitive).Count -ne 0) { throw 'Candidate and main product inputs differ' }
function RequireRun($id,$sha,$event,$path) {
 $run=Api "actions/runs/$id"
 if ($run.status -ne 'completed' -or $run.conclusion -ne 'success' -or $run.head_repository.full_name -ne $repo -or $run.head_sha -ne $sha -or $run.event -ne $event -or ($run.path -split '@')[0] -ne $path) { throw "CI provenance mismatch $id" }
}
function RequireSteps($id,$jobName,$required) {
 $jobs=Api "actions/runs/$id/jobs"
 $job=@($jobs.jobs | Where-Object {$_.name -eq $jobName -and $_.conclusion -eq 'success'})
 if ($job.Count -ne 1) { throw "Required job missing: $jobName" }
 foreach($step in $required) { if (@($job[0].steps | Where-Object {$_.name -eq $step -and $_.conclusion -eq 'success'}).Count -ne 1) { throw "Required step missing: $step" } }
}
RequireRun $ids[0] $q.sourceSha 'pull_request' '.github/workflows/portable-next.yml'
RequireRun $ids[1] $q.mainSha 'push' '.github/workflows/portable-next.yml'
$fastSteps=@('Test deterministic One Click Update and fixture isolation','Test native build engine and process supervisor','Test direct app update channel and helper contracts')
RequireSteps $ids[0] 'fast' $fastSteps
RequireSteps $ids[1] 'fast' $fastSteps
$deliverySha=$q.evidence.deliverySha
if ($deliverySha -notmatch '^[a-f0-9]{40}$') { throw 'Invalid delivery SHA' }
RequireRun $ids[2] $deliverySha 'workflow_dispatch' '.github/workflows/studio-production.yml'
$deliveryEntries=ProductEntries $deliverySha
if (@(Compare-Object -ReferenceObject $candidateEntries -DifferenceObject $deliveryEntries -CaseSensitive).Count -ne 0) { throw 'Delivery product inputs differ' }
RequireSteps $ids[2] 'publish-preview' @('Stage verified Builder-only payload without compilation','Publish accepted prerelease only','Real published payload replacement and restart using production helper','Actual Stable to Preview network update in WebView2','Record zero rebuild delivery evidence')
$proofDir=Join-Path $env:RUNNER_TEMP ("preview-evidence-"+[guid]::NewGuid().ToString('N'))
$artifacts=Api "actions/runs/$($ids[2])/artifacts"
$matches=@($artifacts.artifacts | Where-Object { !$_.expired -and $_.name -like 'preview-network-update-evidence*' })
if ($matches.Count -ne 1) { throw 'Missing or ambiguous Preview delivery evidence artifact' }
gh run download $ids[2] --repo $repo --name $matches[0].name --dir $proofDir
$receipt=Get-Content (Join-Path $proofDir 'preview-update-evidence.json') -Raw | ConvertFrom-Json
$zero=Get-Content (Join-Path $proofDir 'zero-rebuild-evidence.json') -Raw | ConvertFrom-Json
if ($receipt.platform -ne 'win32' -or $receipt.pass -ne $true -or $receipt.publicPreview -ne $true -or $receipt.stableDiscovery -ne $true -or $receipt.explicitPreviewConsent -ne $true -or $receipt.explicitPreviewCancellation -ne $true -or $receipt.consentEvidence.attempted -ne $true -or $receipt.realButton -ne $true -or $receipt.allSha256 -ne $true -or $receipt.restartHealthAck -ne $true -or $receipt.unchangedMtime -ne $true -or $receipt.settingsPreserved -ne $true -or $receipt.projectsPreserved -ne $true -or $receipt.logsPreserved -ne $true -or $receipt.stableFallback -ne $true -or $receipt.noFurtherUpdate -ne $true -or $receipt.from -ne $q.baselineVersion -or $receipt.to -ne $q.version -or $receipt.sourceSha -ne $q.sourceSha) { throw 'Preview receipt mismatch' }
$allowed=@('drmbuildmanager.exe','profile-drmbuildmanager.json','profile-drmllmstudio.json')
$expectedChanged=@($q.evidence.changedFiles)
if ($expectedChanged.Count -lt 1 -or $expectedChanged -notcontains 'drmbuildmanager.exe' -or @($expectedChanged | Where-Object { $_ -notin $allowed }).Count -ne 0 -or @($expectedChanged | Select-Object -Unique).Count -ne $expectedChanged.Count -or @(Compare-Object @($expectedChanged | Sort-Object) @($receipt.changed | Sort-Object)).Count -ne 0) { throw 'Unexpected changed payload files in actual Windows upgrade' }
if ($zero.builderCompilations -ne 0 -or $zero.studioCompilations -ne 0 -or $zero.producerSha -ne $q.sourceSha -or $zero.deliverySha -ne $deliverySha -or $zero.exeSha256 -ne $q.exeSha256) { throw 'Zero rebuild receipt mismatch' }
}
$stable=Snapshot latest
$preview=Snapshot preview
$old=$stable | ConvertFrom-Json
if($old.id -ne $q.stableId -or $old.prerelease -or $old.draft) { throw 'Stable identity mismatch' }
Download latest baseline-channel
Download preview candidate-channel
$m=Get-Content candidate-channel/update.json -Raw | ConvertFrom-Json
$b=Get-Content baseline-channel/update.json -Raw | ConvertFrom-Json
if ($protected) {
 & python (Join-Path $PSScriptRoot 'protected_stable_preflight.py') --request $RequestPath --candidate-dir candidate-channel --baseline-dir baseline-channel
 if ($LASTEXITCODE -ne 0) { throw 'Protected Preview preflight failed' }
 if ((Snapshot latest) -ne $stable -or (Snapshot preview) -ne $preview -or (Api 'git/ref/heads/main').object.sha -ne $q.mainSha) { throw 'Protected Preview preflight CAS mismatch' }
}
& {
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
if ($protected) { throw 'Protected Preview mode cannot publish' }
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
