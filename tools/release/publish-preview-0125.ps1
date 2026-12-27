param(
  [switch]$Publish,
  [string]$BackupDirectory = '',
  [string]$WorkDirectory = ''
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest
if ($PSVersionTable.PSVersion -lt [version]'7.3') { throw 'PowerShell 7.3+ required for native command failure handling' }

# Pinned one-off Preview operation. Default invocation is PRE-FLIGHT ONLY.
$repo = 'dreamkinRU/drmBuildManager'
$version = '0.1.25'
$source = 'a8bb8ff768f1430554f94899d99a97aacd87915a'
$main = '93f9c9c30c6a6d0d1ed4e54ed08d4e23160e49a4'
$gitTree = 'b10cb3d076a2fe261dd7a70a07d8a4c2cfff899e'
$builderTree = '2cf87700d9384a22f098f81050fec5b08f3b6ed8'
$exeSha = '67d3b848d8ee1044bb2c9640b4abbde06e9a8b8012c175322912024034792519'
$prRun = 52006621228
$mainRun = 52009028449
$exeArtifact = 'builder-release-exe-2cf87700d9384a22f098f81050fec5b08f3b6ed8'
$names = @('drmbuildmanager.exe','profile-drmbuildmanager.json','profile-drmllmstudio.json','update.json')
$profileHashes = @{
  'profile-drmbuildmanager.json' = 'f11e7d65ba306ef9fffe45bb61310525c5a3c787e1ef82e874b88960a5f0aeda'
  'profile-drmllmstudio.json' = '6223f31204a651bf1f92e835176e95ce6c83fd61c21a621a3669869161b2e60d'
}
function Require([bool]$ok, [string]$why) { if (!$ok) { throw $why } }
function Api([string]$path) { gh api "repos/$repo/$path" | ConvertFrom-Json }
function Hash([string]$file) { (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant() }
function VerifyReleaseFiles([string]$directory, $release) {
  Require (@($release.assets).Count -eq 4) 'Release asset count changed'
  $actualNames = @($release.assets | ForEach-Object { $_.name } | Sort-Object)
  $expectedNames = @($names | Sort-Object)
  Require (@(Compare-Object -ReferenceObject $expectedNames -DifferenceObject $actualNames).Count -eq 0) 'Unexpected release asset names'
  foreach ($asset in $release.assets) {
    $file = Join-Path $directory $asset.name
    Require (Test-Path -LiteralPath $file -PathType Leaf) "Asset missing: $($asset.name)"
    Require ((Hash $file) -eq ($asset.digest -replace '^sha256:', '').ToLowerInvariant()) "Asset digest mismatch: $($asset.name)"
  }
}
Require ([bool](Get-Command gh -ErrorAction SilentlyContinue)) 'Install and authenticate GitHub CLI (gh)'
if ($Publish) {
  $trustedActions = ($env:GITHUB_ACTIONS -eq 'true' -and
    $env:GITHUB_REPOSITORY -eq $repo -and
    $env:GITHUB_ACTOR -eq 'dreamkinRU' -and
    $env:GITHUB_REF -eq 'refs/heads/release/preview-0125-exact-candidate')
  if (!$trustedActions) {
    Require ((gh api user | ConvertFrom-Json).login -eq 'dreamkinRU') 'Owner GitHub login is required'
  }
  Require (-not [string]::IsNullOrWhiteSpace($BackupDirectory)) '-Publish requires a durable BackupDirectory'
  Require (!(Test-Path -LiteralPath $BackupDirectory)) 'BackupDirectory must not already exist'
}
$pr = Api "actions/runs/$prRun"
$merged = Api "actions/runs/$mainRun"
Require ($pr.conclusion -eq 'success' -and $pr.head_sha -eq $source -and $pr.event -eq 'pull_request') 'Accepted PR CI mismatch'
Require ($merged.conclusion -eq 'success' -and $merged.head_sha -eq $main -and $merged.event -eq 'push') 'Merged main CI mismatch'
Require ((Api "git/commits/$source").tree.sha -eq $gitTree) 'Accepted source Git tree mismatch'
Require ((Api "git/commits/$main").tree.sha -eq $gitTree) 'Merged source Git tree mismatch'
Require ((Api 'branches/main').commit.sha -eq $main) 'Main SHA changed'
$preview = Api 'releases/tags/preview'
$stable = Api 'releases/tags/latest'
Require ($preview.name -eq 'drmBuildManager Preview v0.1.24' -and $preview.prerelease -eq $true -and $preview.draft -eq $false) 'Unexpected current Preview'
Require ($stable.id -eq 489324751 -and $stable.name -eq 'drmBuildManager Stable v0.1.24' -and $stable.prerelease -eq $false) 'Unexpected current Stable'
if (!$WorkDirectory) { $WorkDirectory = Join-Path ([IO.Path]::GetTempPath()) ("dbm-preview-0125-" + [guid]::NewGuid().ToString('N')) }
Require (!(Test-Path -LiteralPath $WorkDirectory)) 'WorkDirectory must not already exist'
$builder = Join-Path $WorkDirectory 'builder'
$evidence = Join-Path $WorkDirectory 'evidence'
$baseline = Join-Path $WorkDirectory 'baseline'
$backup = if ($Publish) { $BackupDirectory } else { Join-Path $WorkDirectory 'preview-backup' }
$candidate = Join-Path $WorkDirectory 'candidate'
$profiles = Join-Path $WorkDirectory 'profiles'
foreach ($dir in @($builder,$evidence,$baseline,$backup,$candidate,$profiles)) { New-Item -ItemType Directory -Force $dir | Out-Null }
gh run download $prRun --repo $repo --name $exeArtifact --dir $builder
gh run download $prRun --repo $repo --name native-regression-evidence --dir $evidence
gh release download latest --repo $repo --dir $baseline
gh release download preview --repo $repo --dir $backup
VerifyReleaseFiles $baseline $stable
VerifyReleaseFiles $backup $preview
$verify = Join-Path $PSScriptRoot '../../tests/packaging/verify-update-manifest.ps1'
& $verify -Destination $baseline
& $verify -Destination $backup
Require ((Hash (Join-Path $baseline 'update.json')) -eq 'fb2841c0c97c74c4e1f9b29ab81445b0ee032e3d519b68c9e98ce46ae8eb1383') 'Stable baseline manifest CAS mismatch'
Require ((Hash (Join-Path $builder 'drmbuildmanager.exe')) -eq $exeSha) 'Accepted EXE SHA256 mismatch'
Require ((Get-Content (Join-Path $builder 'sha256.txt') -Raw).Trim().ToLowerInvariant() -eq $exeSha) 'Artifact checksum mismatch'
$manifest = Get-Content (Join-Path $evidence 'release-manifest.json') -Raw | ConvertFrom-Json
Require ($manifest.sourceSha -eq $source -and $manifest.builderTree -eq $builderTree -and $manifest.builderSha256.ToLowerInvariant() -eq $exeSha) 'CI native manifest mismatch'
# Native evidence is read-only: do not modify it or substitute CI data.
$expectedPaths = @{
  'drmbuildmanager.exe' = $exeSha
  'profiles/drmbuildmanager/profile.json' = $profileHashes['profile-drmbuildmanager.json']
  'profiles/drmllmstudio/profile.json' = $profileHashes['profile-drmllmstudio.json']
}
Require (@($manifest.files).Count -eq 3) 'CI release manifest file count mismatch'
Require (@($manifest.files | ForEach-Object { $_.path } | Select-Object -Unique).Count -eq 3) 'Duplicate native manifest paths'
foreach ($file in $manifest.files) {
  Require ($expectedPaths.ContainsKey($file.path)) "Unexpected native manifest path: $($file.path)"
  Require ($file.sha256.ToLowerInvariant() -eq $expectedPaths[$file.path]) "CI release manifest SHA mismatch: $($file.path)"
}
foreach ($name in $profileHashes.Keys) {
  Require ((Hash (Join-Path $baseline $name)) -eq $profileHashes[$name]) "Accepted profile mismatch: $name"
}
foreach ($kind in @('drmbuildmanager','drmllmstudio')) {
  $dir = Join-Path $profiles $kind
  New-Item -ItemType Directory -Force $dir | Out-Null
  Copy-Item (Join-Path $baseline "profile-$kind.json") (Join-Path $dir 'profile.json')
}
$stage = Join-Path $PSScriptRoot '../../tests/packaging/stage-update.ps1'
& $stage -Destination $evidence -Output $candidate -SourceSha $source -Version $version -BuilderOutput $builder -ProfilesRoot $profiles
& $verify -Destination $candidate
Require ((Hash (Join-Path $candidate 'drmbuildmanager.exe')) -eq $exeSha) 'Staged EXE changed'
$candidateManifest = Get-Content -LiteralPath (Join-Path $candidate 'update.json') -Raw | ConvertFrom-Json
Require ($candidateManifest.version -eq $version -and $candidateManifest.sourceSha -eq $source) 'Candidate update identity mismatch'
Require (@($candidateManifest.files).Count -eq 3) 'Candidate asset count mismatch'
Require (@($candidateManifest.files | Where-Object { $_.asset -eq 'drmbuildmanager.exe' -and $_.sha256 -eq $exeSha }).Count -eq 1) 'Candidate manifest EXE mismatch'
Write-Output "PREFLIGHT PASS: $version, accepted EXE=$exeSha. No rebuild or GitHub mutation."
Write-Output "Candidate: $candidate"
if (!$Publish) { exit 0 }

# Check release identity again immediately before the first write.
Require ((Api 'branches/main').commit.sha -eq $main) 'Main moved before upload'
Require ((Api 'releases/tags/latest').updated_at -eq $stable.updated_at) 'Stable moved before upload'
Require ((Api 'releases/tags/preview').updated_at -eq $preview.updated_at) 'Preview moved before upload'
Require ((Api 'releases/tags/preview').id -eq $preview.id) 'Preview identity moved before upload'
$candidateAssets = @($names | ForEach-Object { Join-Path $candidate $_ })
$backupAssets = @($names | ForEach-Object { Join-Path $backup $_ })
$mutated = $false
try {
  $mutated = $true
  gh release upload preview --repo $repo @candidateAssets --clobber
  gh release edit preview --repo $repo --prerelease --title "drmBuildManager Preview v$version" --notes "Windows 10 accepted candidate $source. Merged main $main. EXE SHA256 $exeSha. Fast CI $prRun, $mainRun. Zero rebuild."
  $published = Join-Path $WorkDirectory 'published'
  New-Item -ItemType Directory -Force $published | Out-Null
  gh release download preview --repo $repo --dir $published
  foreach ($name in $names) { Require ((Hash (Join-Path $candidate $name)) -eq (Hash (Join-Path $published $name))) "Published asset differs: $name" }
  & $verify -Destination $published
  Require ((Api 'releases/tags/latest').updated_at -eq $stable.updated_at) 'Stable mutated while publishing Preview'
  Write-Output "PREVIEW v$version PUBLISHED AND VERIFIED; Stable unchanged."
} catch {
  $errorToThrow = $_
  if ($mutated) {
    try {
      gh release upload preview --repo $repo @backupAssets --clobber
      gh release edit preview --repo $repo --prerelease --title $preview.name --notes $preview.body
      Write-Warning "Preview rolled back from durable backup $backup"
    } catch { Write-Warning "ROLLBACK FAILED. Restore manually from $backup : $_" }
  }
  throw $errorToThrow
}