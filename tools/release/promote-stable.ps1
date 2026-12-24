param([switch]$Publish, [string]$BackupDirectory, [string]$RequestPath='release/stable-request.json')
if ($Publish -and !$BackupDirectory) { throw 'Durable backup required' }
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
$repo=$env:GITHUB_REPOSITORY
if ($repo -ne 'dreamkinRU/drmBuildManager' -or $env:GITHUB_ACTOR -ne 'dreamkinRU') { throw 'Unauthorized promotion' }
$q=Get-Content -LiteralPath $RequestPath -Raw | ConvertFrom-Json
function Api($path) { gh api "repos/$repo/$path" | ConvertFrom-Json }
function Snapshot($tag) { $r=Api "releases/tags/$tag"; return ($r | ConvertTo-Json -Depth 30 -Compress) }
function Download($tag,$dir) { New-Item -ItemType Directory -Force $dir | Out-Null; gh release download $tag --repo $repo --dir $dir --pattern '*' ; ./tests/packaging/verify-update-manifest.ps1 -Destination $dir }
function Hash($p) { (Get-FileHash $p -Algorithm SHA256).Hash.ToLowerInvariant() }
function Upload($dir) { foreach($name in @('drmbuildmanager.exe','profile-drmbuildmanager.json','profile-drmllmstudio.json','update.json')) { gh release upload latest --repo $repo (Join-Path $dir $name) --clobber } }
function Compare($a,$b) { foreach($f in Get-ChildItem $a -File) { if ((Hash $f.FullName) -ne (Hash (Join-Path $b $f.Name))) { throw "Byte mismatch: $($f.Name)" } } }
foreach($id in $q.runs) { $run=Api "actions/runs/$id"; if($run.conclusion -ne 'success' -or $run.head_sha -ne $q.sourceSha) { throw "CI mismatch $id" } }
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
if((Snapshot latest) -ne $stable -or (Snapshot preview) -ne $preview -or (Api 'branches/main').commit.sha -ne $q.mainSha -or (Api 'branches/release%2Fstable-promotion').commit.sha -ne $env:GITHUB_SHA) { throw 'CAS mismatch' }
if ($Publish) {
 Compare baseline-channel $BackupDirectory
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
 -or $q.sourceSha -notmatch '^[a-f0-9]{40}
$preview=Snapshot preview
$old=$stable | ConvertFrom-Json
if($old.id -ne $q.stableId -or $old.prerelease -or $old.draft) { throw 'Stable identity mismatch' }
Download latest baseline-channel
Download preview candidate-channel
$m=Get-Content candidate-channel/update.json -Raw | ConvertFrom-Json
$b=Get-Content baseline-channel/update.json -Raw | ConvertFrom-Json
if($m.sourceSha -eq $q.sourceSha -and $m.version -eq $q.version -and (Hash candidate-channel/drmbuildmanager.exe) -eq $q.exeSha256 -and $b.version -eq $q.version) {
 Compare candidate-channel baseline-channel
 Write-Output 'Already promoted; no mutation'
 exit 0
}
if($m.sourceSha -ne $q.sourceSha -or $m.version -ne $q.version -or (Hash candidate-channel/drmbuildmanager.exe) -ne $q.exeSha256 -or $b.version -ne $q.baselineVersion -or (Hash baseline-channel/update.json) -ne $q.baselineManifestSha256) { throw 'Candidate or baseline CAS mismatch' }
$stable | Set-Content stable-backup.json
$preview | Set-Content preview-backup.json
if(!$Publish) { Write-Output 'Preflight PASS; no release mutation'; exit 0 }
if((Snapshot latest) -ne $stable -or (Snapshot preview) -ne $preview -or (Api 'branches/main').commit.sha -ne $q.mainSha -or (Api 'branches/release%2Fstable-promotion').commit.sha -ne $env:GITHUB_SHA) { throw 'CAS mismatch' }
if ($Publish) {
 Compare baseline-channel $BackupDirectory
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
 -or $q.mainSha -notmatch '^[a-f0-9]{40}
$preview=Snapshot preview
$old=$stable | ConvertFrom-Json
if($old.id -ne $q.stableId -or $old.prerelease -or $old.draft) { throw 'Stable identity mismatch' }
Download latest baseline-channel
Download preview candidate-channel
$m=Get-Content candidate-channel/update.json -Raw | ConvertFrom-Json
$b=Get-Content baseline-channel/update.json -Raw | ConvertFrom-Json
if($m.sourceSha -eq $q.sourceSha -and $m.version -eq $q.version -and (Hash candidate-channel/drmbuildmanager.exe) -eq $q.exeSha256 -and $b.version -eq $q.version) {
 Compare candidate-channel baseline-channel
 Write-Output 'Already promoted; no mutation'
 exit 0
}
if($m.sourceSha -ne $q.sourceSha -or $m.version -ne $q.version -or (Hash candidate-channel/drmbuildmanager.exe) -ne $q.exeSha256 -or $b.version -ne $q.baselineVersion -or (Hash baseline-channel/update.json) -ne $q.baselineManifestSha256) { throw 'Candidate or baseline CAS mismatch' }
$stable | Set-Content stable-backup.json
$preview | Set-Content preview-backup.json
if(!$Publish) { Write-Output 'Preflight PASS; no release mutation'; exit 0 }
if((Snapshot latest) -ne $stable -or (Snapshot preview) -ne $preview -or (Api 'branches/main').commit.sha -ne $q.mainSha -or (Api 'branches/release%2Fstable-promotion').commit.sha -ne $env:GITHUB_SHA) { throw 'CAS mismatch' }
if ($Publish) {
 Compare baseline-channel $BackupDirectory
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
 -or $q.exeSha256 -notmatch '^[a-f0-9]{64}
$preview=Snapshot preview
$old=$stable | ConvertFrom-Json
if($old.id -ne $q.stableId -or $old.prerelease -or $old.draft) { throw 'Stable identity mismatch' }
Download latest baseline-channel
Download preview candidate-channel
$m=Get-Content candidate-channel/update.json -Raw | ConvertFrom-Json
$b=Get-Content baseline-channel/update.json -Raw | ConvertFrom-Json
if($m.sourceSha -eq $q.sourceSha -and $m.version -eq $q.version -and (Hash candidate-channel/drmbuildmanager.exe) -eq $q.exeSha256 -and $b.version -eq $q.version) {
 Compare candidate-channel baseline-channel
 Write-Output 'Already promoted; no mutation'
 exit 0
}
if($m.sourceSha -ne $q.sourceSha -or $m.version -ne $q.version -or (Hash candidate-channel/drmbuildmanager.exe) -ne $q.exeSha256 -or $b.version -ne $q.baselineVersion -or (Hash baseline-channel/update.json) -ne $q.baselineManifestSha256) { throw 'Candidate or baseline CAS mismatch' }
$stable | Set-Content stable-backup.json
$preview | Set-Content preview-backup.json
if(!$Publish) { Write-Output 'Preflight PASS; no release mutation'; exit 0 }
if((Snapshot latest) -ne $stable -or (Snapshot preview) -ne $preview -or (Api 'branches/main').commit.sha -ne $q.mainSha -or (Api 'branches/release%2Fstable-promotion').commit.sha -ne $env:GITHUB_SHA) { throw 'CAS mismatch' }
if ($Publish) {
 Compare baseline-channel $BackupDirectory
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
 -or @($q.runs | Select-Object -Unique).Count -lt 3) { throw 'Invalid release request' }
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
 Write-Output 'Already promoted; no mutation'
 exit 0
}
if($m.sourceSha -ne $q.sourceSha -or $m.version -ne $q.version -or (Hash candidate-channel/drmbuildmanager.exe) -ne $q.exeSha256 -or $b.version -ne $q.baselineVersion -or (Hash baseline-channel/update.json) -ne $q.baselineManifestSha256) { throw 'Candidate or baseline CAS mismatch' }
$stable | Set-Content stable-backup.json
$preview | Set-Content preview-backup.json
if(!$Publish) { Write-Output 'Preflight PASS; no release mutation'; exit 0 }
if((Snapshot latest) -ne $stable -or (Snapshot preview) -ne $preview -or (Api 'branches/main').commit.sha -ne $q.mainSha -or (Api 'branches/release%2Fstable-promotion').commit.sha -ne $env:GITHUB_SHA) { throw 'CAS mismatch' }
if ($Publish) {
 Compare baseline-channel $BackupDirectory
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
