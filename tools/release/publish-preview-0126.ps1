param(
  [Parameter(Mandatory=$true)][ValidateSet('Backup','Publish')][string]$Phase,
  [Parameter(Mandatory=$true)][string]$BackupDirectory
)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Set-StrictMode -Version Latest
if ($PSVersionTable.PSVersion -lt [version]'7.3') { throw 'PowerShell 7.3+ required' }
$repo='dreamkinRU/drmBuildManager'
$source='02e21eabc6c3e4801e5a272eb6dc7e097a078aaf'
$main='8a8e6d9032e3411504249502e4a1c4cbbb3993d4'
$branch='release/preview-0126-candidate'
$stageHead='9a8b3c7da707b3e89b2a822864cc62f98bc5996c'
$builderTree='b205335463675cb57a4ffa8f93277709a38d8c0f'
$stageRun=52117377459
$fastRun=52117083243
$baseRun=52115851877
$version='0.1.26'
$exeSha='17d68d70821921907e2c91cb9f17308d03a4e8e1414a90bd7646f5a798a71212'
$oldTitle='drmBuildManager Preview v0.1.25'
$newTitle='drmBuildManager Preview v0.1.26'
$names=@('drmbuildmanager.exe','profile-drmbuildmanager.json','profile-drmllmstudio.json','update.json')
$old=@{
  'drmbuildmanager.exe'='fb52c35306175814333ac0081245fcc31a6d2a9c0be85d6a5499b3cf0d5b66bd'
  'profile-drmbuildmanager.json'='f11e7d65ba306ef9fffe45bb61310525c5a3c787e1ef82e874b88960a5f0aeda'
  'profile-drmllmstudio.json'='6223f31204a651bf1f92e835176e95ce6c83fd61c21a621a3669869161b2e60d'
  'update.json'='27f0fefab7bc632c8a951d227751723ffb9c356884d9a433b0a032f02ebad16c'
}
$stableIds=@{'drmbuildmanager.exe'=952221812;'profile-drmbuildmanager.json'=952221951;'profile-drmllmstudio.json'=952222043;'update.json'=952222110}
$previewIds=@{'drmbuildmanager.exe'=952164587;'profile-drmbuildmanager.json'=952164581;'profile-drmllmstudio.json'=952164582;'update.json'=952164586}
function Require([bool]$ok,[string]$why) { if (!$ok) { throw $why } }
function Api([string]$path) { gh api "repos/$repo/$path" | ConvertFrom-Json }
function Hash([string]$file) { (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant() }
function VerifyFiles([string]$dir,$expected) {
  foreach($name in $names) {
    $file=Join-Path $dir $name
    Require (Test-Path -LiteralPath $file -PathType Leaf) "File missing: $name"
    Require ((Hash $file) -eq $expected[$name]) "SHA256 mismatch: $name"
  }
}
function AssertRelease($r,[string]$tag,[long]$id,[string]$title,[bool]$pre,$expected,$ids=$null) {
  Require ($r.id -eq $id -and $r.tag_name -eq $tag -and $r.name -eq $title -and !$r.draft -and $r.prerelease -eq $pre) "Release identity drift: $tag"
  Require (@($r.assets).Count -eq 4 -and @($r.assets.name | Select-Object -Unique).Count -eq 4) "Asset count drift: $tag"
  foreach($a in $r.assets) {
    Require ($expected.ContainsKey($a.name) -and $a.digest -eq "sha256:$($expected[$a.name])") "Release digest drift: $tag/$($a.name)"
    if ($ids) { Require ($a.id -eq $ids[$a.name]) "Asset ID drift: $tag/$($a.name)" }
  }
}
function AssertStable {
  $s=Api 'releases/tags/latest'
  AssertRelease $s 'latest' 489324751 'drmBuildManager Stable v0.1.25' $false $old $stableIds
  Require (([datetime]$s.updated_at).ToUniversalTime() -eq ([datetime]'2026-12-27T12:48:17Z').ToUniversalTime()) 'Stable modification time drift'
}
function AssertOldPreview {
  $p=Api 'releases/tags/preview'
  AssertRelease $p 'preview' 491240609 $oldTitle $true $old $previewIds
  Require (([datetime]$p.updated_at).ToUniversalTime() -eq ([datetime]'2026-12-27T12:35:04Z').ToUniversalTime()) 'Preview modification time drift'
  return $p
}
function AssertRefs {
  Require ((Api 'branches/main').commit.sha -eq $main) 'Main moved'
  $pr=Api 'pulls/58'
  Require ($pr.draft -and $pr.state -eq 'open' -and $pr.head.sha -eq $source -and $pr.base.sha -eq $main) 'PR58 identity drift'
  $audit=Api 'pulls/57'
  Require ($audit.draft -and $audit.head.sha -eq 'cee1d06f5c1e39f8ef143b5d162e9cdb9caa7dd4') 'PR57 moved'
  Require ((Api "git/ref/heads/$branch").object.sha -eq $env:GITHUB_SHA) 'Release branch lease changed'
}
function AssertEvidence {
  $r=Api "actions/runs/$stageRun"
  Require ($r.head_sha -eq $stageHead -and $r.path.Split('@')[0] -eq '.github/workflows/preview-0126-candidate.yml' -and $r.event -eq 'push' -and $r.head_branch -eq $branch -and $r.conclusion -eq 'success') 'Candidate run provenance mismatch'
  $f=Api "actions/runs/$fastRun"
  Require ($f.head_sha -eq $source -and $f.conclusion -eq 'success' -and $f.path.Split('@')[0] -eq '.github/workflows/portable-next.yml' -and $f.event -eq 'pull_request' -and 58 -in $f.pull_requests.number) 'Scoped Fast provenance mismatch'
  $a=(Api "actions/runs/$stageRun/artifacts?per_page=100").artifacts
  Require (@($a|Where-Object {$_.id -eq 17979600772 -and $_.name -eq 'preview-v0126-candidate' -and !$_.expired -and $_.digest -eq 'sha256:55c5301d48518859a6ca8edadbf8446aae6195d734aef11f32c2014bfe55bfb6'}).Count -eq 1) 'Candidate artifact identity mismatch'
  Require (@($a|Where-Object {$_.id -eq 17978847965 -and $_.name -eq 'preview-v0126-receipt' -and !$_.expired -and $_.digest -eq 'sha256:8cf4bac379be6924c271fe7678e02ea2f051e5e77b06573306d62087a6dd3764'}).Count -eq 1) 'Receipt artifact identity mismatch'
}
function GetArtifact([long]$id,[string]$digest,[string]$dir,[string]$work) {
  # Copy raw gh stdout, not PowerShell text: verify the exact artifact archive.
  $zip=Join-Path $work "$id.zip"
  $psi=[Diagnostics.ProcessStartInfo]::new()
  $psi.FileName=(Get-Command gh -ErrorAction Stop).Source
  $psi.UseShellExecute=$false
  $psi.RedirectStandardOutput=$true
  $psi.ArgumentList.Add('api')
  $psi.ArgumentList.Add("repos/$repo/actions/artifacts/$id/zip")
  $process=[Diagnostics.Process]::Start($psi)
  $stream=[IO.File]::Create($zip)
  try { $process.StandardOutput.BaseStream.CopyTo($stream) } finally { $stream.Dispose() }
  $process.WaitForExit()
  Require ($process.ExitCode -eq 0) "Artifact download failed: $id"
  Require ((Hash $zip) -eq $digest) "Artifact archive digest mismatch: $id"
  Expand-Archive -LiteralPath $zip -DestinationPath $dir
}
Require ($env:GITHUB_ACTIONS -eq 'true' -and $env:GITHUB_REPOSITORY -eq $repo -and $env:GITHUB_ACTOR -eq 'dreamkinRU' -and $env:GITHUB_EVENT_NAME -eq 'push' -and $env:GITHUB_REF -eq "refs/heads/$branch") 'Owner-approved branch action required'
AssertRefs
AssertStable
$previous=AssertOldPreview
AssertEvidence
$verify=Join-Path $PSScriptRoot '../../tests/packaging/verify-update-manifest.ps1'
if ($Phase -eq 'Backup') {
  Require (!(Test-Path -LiteralPath $BackupDirectory)) 'Backup path already exists'
  New-Item -ItemType Directory -Path $BackupDirectory | Out-Null
  gh release download preview --repo $repo --dir $BackupDirectory
  VerifyFiles $BackupDirectory $old
  & $verify -Destination $BackupDirectory
  $previous | ConvertTo-Json -Depth 30 | Set-Content (Join-Path $BackupDirectory 'release-metadata.json') -Encoding utf8
  AssertRefs
  AssertStable
  $null=AssertOldPreview
  Write-Host 'Durable Preview v0.1.25 backup verified, 4/4 SHA256; no release mutation'
  exit 0
}

# Durable backup is supplied by the preceding read-only job.
VerifyFiles $BackupDirectory $old
& $verify -Destination $BackupDirectory
$meta=Get-Content (Join-Path $BackupDirectory 'release-metadata.json') -Raw | ConvertFrom-Json
AssertRelease $meta 'preview' 491240609 $oldTitle $true $old $previewIds
Require ($meta.updated_at -eq $previous.updated_at) 'Backup snapshot does not match live Preview'
$work=Join-Path $env:RUNNER_TEMP "preview-v0126-publish-$env:GITHUB_RUN_ID"
New-Item -ItemType Directory -Path $work | Out-Null
$candidate=Join-Path $work 'candidate'
$proof=Join-Path $work 'proof'
GetArtifact 17979600772 '55c5301d48518859a6ca8edadbf8446aae6195d734aef11f32c2014bfe55bfb6' $candidate $work
GetArtifact 17978847965 '8cf4bac379be6924c271fe7678e02ea2f051e5e77b06573306d62087a6dd3764' $proof $work
$receipt=Get-Content (Join-Path $proof 'candidate-receipt.json') -Raw | ConvertFrom-Json
Require ($receipt.sourceSha -eq $source -and $receipt.builderTree -eq $builderTree -and [long]$receipt.baseCI -eq $baseRun -and [long]$receipt.candidateCI -eq $fastRun -and $receipt.version -eq $version -and $receipt.exeSha256 -eq $exeSha -and $receipt.guiVersion -eq $version -and $receipt.guiVersionVerified -eq $true -and $receipt.rebuiltInStaging -eq $false -and $receipt.published -eq $false -and $receipt.exeArtifactId -eq 17979441490 -and $receipt.exeArtifactDigest -eq 'sha256:492f3087c9e4eb4c7af15ba5a2134740481f4c946f6729d194c9a39aca7f70dc') 'Candidate receipt mismatch'
Require (@($receipt.hashes).Count -eq 4 -and @($receipt.hashes.name | Select-Object -Unique).Count -eq 4) 'Receipt file count mismatch'
$new=@{}
foreach($h in $receipt.hashes){
  Require ($h.name -cin $names -and $h.sha256 -match '^[a-f0-9]{64}$') 'Invalid receipt entry'
  $new[$h.name]=$h.sha256
}
Require ($new['drmbuildmanager.exe'] -eq $exeSha -and $new['profile-drmbuildmanager.json'] -eq $old['profile-drmbuildmanager.json'] -and $new['profile-drmllmstudio.json'] -eq $old['profile-drmllmstudio.json'] -and $new['update.json'] -ne $old['update.json']) 'Candidate payload differs from intended change'
Require (@(Get-ChildItem -LiteralPath $candidate -File).Count -eq 4) 'Unexpected candidate files'
VerifyFiles $candidate $new
& $verify -Destination $candidate
$manifest=Get-Content (Join-Path $candidate 'update.json') -Raw | ConvertFrom-Json
Require ($manifest.version -eq $version -and $manifest.sourceSha -eq $source) 'Candidate version/source mismatch'
Write-Host "Candidate verified: SHA256 $exeSha; manifest $($new['update.json']); no build"

# Last CAS checks before writing only the existing Preview release.
AssertRefs
AssertStable
$null=AssertOldPreview
$mutated=$false
try {
  $mutated=$true
  # The identical profiles stay untouched; update manifest last.
  gh release upload preview --repo $repo (Join-Path $candidate 'drmbuildmanager.exe') --clobber
  AssertRefs
  AssertStable
  $mid=Api 'releases/tags/preview'
  $mixed=$old.Clone(); $mixed['drmbuildmanager.exe']=$new['drmbuildmanager.exe']
  AssertRelease $mid 'preview' 491240609 $oldTitle $true $mixed
  gh release upload preview --repo $repo (Join-Path $candidate 'update.json') --clobber
  gh release edit preview --repo $repo --prerelease --title $newTitle --notes "Исправление Source Guard, кандидат PR58 $source. EXE SHA256 $exeSha. Fast $fastRun; проверка кандидата $stageRun. Публикация без повторной сборки; физическая приёмка владельцем ожидается."
  $published=Join-Path $work 'published'
  gh release download preview --repo $repo --dir $published
  VerifyFiles $published $new
  & $verify -Destination $published
  $public=Api 'releases/tags/preview'
  AssertRelease $public 'preview' 491240609 $newTitle $true $new
  foreach($asset in $public.assets | Where-Object {$_.name -like 'profile-*'}) { Require ($asset.id -eq $previewIds[$asset.name]) 'Unchanged profile asset was replaced' }
  AssertStable
  AssertRefs
  $e2e=Join-Path $PSScriptRoot '../../tests/native/preview-update-e2e.mjs'
  $evidence=Join-Path (Get-Location).Path 'preview-update-evidence.json'
  node $e2e $BackupDirectory $published $evidence
  $result=Get-Content -LiteralPath $evidence -Raw | ConvertFrom-Json
  Require ($result.pass -eq $true -and $result.realButton -eq $true -and $result.from -eq '0.1.25' -and $result.to -eq $version -and $result.sourceSha -eq $source -and $result.allSha256 -eq $true -and $result.restartHealthAck -eq $true -and $result.settingsPreserved -eq $true -and $result.projectsPreserved -eq $true -and $result.logsPreserved -eq $true -and $result.unchangedMtime -eq $true -and $result.noFurtherUpdate -eq $true -and $result.stableFallback -eq $true) 'Incomplete real update receipt'
  AssertStable
  AssertRefs
  AssertRelease (Api 'releases/tags/preview') 'preview' 491240609 $newTitle $true $new
  @{version=$version;sourceSha=$source;exeSha256=$exeSha;manifestSha256=$new['update.json'];allFourSha256=$true;zeroRebuild=$true;stableUnchanged=$true;mainUnchanged=$true;previewReleaseId=491240609;fastRun=$fastRun;candidateRun=$stageRun} | ConvertTo-Json | Set-Content preview-publish-receipt.json -Encoding utf8
  Write-Host "PREVIEW v$version PUBLISHED AND REAL BUTTON UPDATE PASS; SHA256 4/4; no rebuild; Stable unchanged"
} catch {
  $originalError=$_
  if ($mutated) {
    try {
      # Do not overwrite any unexpected concurrent publication.
      $current=Api 'releases/tags/preview'
      Require ($current.id -eq 491240609 -and $current.tag_name -eq 'preview' -and $current.prerelease -and !$current.draft -and $current.name -in @($oldTitle,$newTitle)) 'Rollback release identity drift'
      foreach($asset in $current.assets) {
        Require ($old.ContainsKey($asset.name) -and $asset.digest -in @("sha256:$($old[$asset.name])","sha256:$($new[$asset.name])")) "Concurrent Preview write: $($asset.name)"
      }
      gh release upload preview --repo $repo (Join-Path $BackupDirectory 'drmbuildmanager.exe') --clobber
      gh release upload preview --repo $repo (Join-Path $BackupDirectory 'update.json') --clobber
      gh release edit preview --repo $repo --prerelease --title $meta.name --notes $meta.body
      $restored=Join-Path $work 'restored'
      gh release download preview --repo $repo --dir $restored
      VerifyFiles $restored $old
      & $verify -Destination $restored
      AssertRelease (Api 'releases/tags/preview') 'preview' 491240609 $oldTitle $true $old
      Write-Warning 'Preview v0.1.25 restored; all four SHA256 verified'
    } catch { Write-Warning "Rollback could not finish: $_. Durable backup is in this run's backup artifact." }
  }
  throw $originalError
}
