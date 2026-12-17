$ErrorActionPreference='Stop'
$root=(Resolve-Path portable-dist).Path
$studio=Join-Path $env:RUNNER_TEMP 'studio'
$profilePath=Join-Path $root 'profiles/drmllmstudio/profile.json'
if (!(Test-Path $profilePath)) { throw 'Pinned Studio profile was not staged' }
$pin=[string]((Get-Content $profilePath -Raw | ConvertFrom-Json).sourceSha)
if ($pin -cnotmatch '^[0-9a-f]{40}
git clone --no-checkout https://github.com/dreamkinRU/drmLLMstudio.git $studio
if ($LASTEXITCODE) { throw 'Studio clone failed' }
git -C $studio fetch origin refs/pull/193/head
git -C $studio checkout --detach $pin
if ($LASTEXITCODE) { throw "Pinned Studio checkout failed: $pin" }
$resolvedSha=(& git -C $studio rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0 -or $resolvedSha -ne $pin) { throw "Studio checkout drifted: expected $pin, actual $resolvedSha" }
Write-Host "Pinned Studio source verified: $resolvedSha"
rustup toolchain install 1.100.1 --profile minimal
if ($LASTEXITCODE) { throw 'Rust installation failed' }
$version='1.4.363.1'
$sdk="C:\VulkanSDK\$version"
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
) { throw 'Pinned Studio sourceSha is not a full lowercase Git SHA' }
git clone --no-checkout https://github.com/dreamkinRU/drmLLMstudio.git $studio
if ($LASTEXITCODE) { throw 'Studio clone failed' }
git -C $studio fetch origin refs/pull/193/head
git -C $studio checkout --detach ebc5c12791ef6d0352fb7776a4a15c0a955ea9fc
if ($LASTEXITCODE) { throw 'Pinned Studio checkout failed' }
rustup toolchain install 1.100.1 --profile minimal
if ($LASTEXITCODE) { throw 'Rust installation failed' }
$version='1.4.363.1'
$sdk="C:\VulkanSDK\$version"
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
