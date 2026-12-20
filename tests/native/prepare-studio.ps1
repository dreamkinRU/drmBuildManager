$ErrorActionPreference='Stop'
$root=(Resolve-Path portable-dist).Path
$studio=Join-Path $env:RUNNER_TEMP 'studio'
$profilePath=Join-Path $root 'profiles/drmllmstudio/profile.json'
if (!(Test-Path $profilePath)) { throw 'Pinned Studio profile was not staged' }
$pin=[string]((Get-Content $profilePath -Raw | ConvertFrom-Json).sourceSha)
if ($pin -cnotmatch '^[0-9a-f]{40}$') { throw 'Pinned Studio sourceSha is not a full lowercase Git SHA' }
$mirror=Join-Path $env:RUNNER_TEMP 'studio-git.git'
if (Test-Path (Join-Path $mirror 'HEAD')) {
  git clone --no-checkout $mirror $studio
  if ($LASTEXITCODE) { throw 'Studio clone from cached mirror failed' }
  git -C $studio remote set-url origin https://github.com/dreamkinRU/drmLLMstudio.git
} else {
  git clone --no-checkout --bare https://github.com/dreamkinRU/drmLLMstudio.git $mirror
  if ($LASTEXITCODE) { throw 'Studio mirror clone failed' }
  git clone --no-checkout $mirror $studio
  if ($LASTEXITCODE) { throw 'Studio clone failed' }
  git -C $studio remote set-url origin https://github.com/dreamkinRU/drmLLMstudio.git
}
git -C $studio fetch origin --prune --tags
if ($LASTEXITCODE) { throw 'Studio ref fetch failed' }
& git -C $studio cat-file -e "${pin}^{commit}" 2>$null
if ($LASTEXITCODE) {
  git -C $studio fetch origin $pin
  if ($LASTEXITCODE) { throw "Pinned Studio commit fetch failed: $pin" }
}
git -C $studio checkout --detach $pin
if ($LASTEXITCODE) { throw "Pinned Studio checkout failed: $pin" }
$resolvedSha=(& git -C $studio rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $resolvedSha -ne $pin) { throw "Studio checkout drifted: expected $pin, actual $resolvedSha" }
Write-Host "Pinned Studio source verified: $resolvedSha"
rustup run 1.100.1 rustfmt --version
if ($LASTEXITCODE) {
  rustup toolchain install 1.100.1 --profile minimal --component rustfmt
  if ($LASTEXITCODE) { throw 'Rust installation failed' }
}
$version='1.4.363.1'
$sdk="C:\VulkanSDK\$version"
$compact=Join-Path $root 'dependencies\vulkan'
$zip=Join-Path $root 'compact-vulkan-win-x64.zip'
if ((Test-Path "$compact\Bin\glslc.exe") -and (Test-Path "$compact\Lib\vulkan-1.lib") -and (Test-Path "$compact\Include\vulkan\vulkan.h") -and (Test-Path $zip) -and (Test-Path "$zip.json")) {
  $manifest=Get-Content "$zip.json" -Raw | ConvertFrom-Json
  if ($manifest.version -eq $version -and (Get-FileHash $zip -Algorithm SHA256).Hash -eq $manifest.sha256) {
    $sdk=$compact
    Write-Host 'Using cached compact Vulkan SDK'
  }
}
if (!(Test-Path "$sdk\Bin\glslc.exe")) {
  $installer=Join-Path $env:RUNNER_TEMP 'vulkan-sdk.exe'
  if (!(Test-Path $installer)) { Invoke-WebRequest "https://sdk.lunarg.com/sdk/download/$version/windows/vulkansdk-windows-X64-$version.exe" -OutFile $installer -TimeoutSec 300 }
  if ((Get-FileHash $installer -Algorithm SHA256).Hash.ToLowerInvariant() -ne 'c02932bd9a968b22d404536108adaacac908c081cd6b0113f5bfefc523dd0a6a') { throw 'SDK hash mismatch' }
  $p=Start-Process $installer -ArgumentList @('--accept-licenses','--default-answer','--confirm-command','install') -Wait -PassThru
  if ($p.ExitCode) { throw 'SDK install failed' }
}
if (!(Test-Path "$sdk\Bin\glslc.exe")) { throw 'Vulkan compiler missing' }
if (!(Get-Command ninja -ErrorAction SilentlyContinue)) { choco install ninja -y; if ($LASTEXITCODE) { throw 'Ninja installation failed' } }
"VULKAN_SDK=$sdk" >> $env:GITHUB_ENV
"$sdk\Bin" >> $env:GITHUB_PATH
"DBM_CI_GUI_WORKSPACE=$studio" >> $env:GITHUB_ENV
"DBM_CI_GUI_EVIDENCE=$root\studio-acceptance.json" >> $env:GITHUB_ENV
Remove-Item "$root\projects.json","$root\native-window.png","$root\native-window.error.txt" -ErrorAction SilentlyContinue
