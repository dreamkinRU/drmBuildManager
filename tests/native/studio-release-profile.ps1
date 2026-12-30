param([Parameter(Mandatory=$true)][string]$Exe,[Parameter(Mandatory=$true)][string]$Evidence)
$ErrorActionPreference='Stop'
$root=Join-Path $env:RUNNER_TEMP 'dbm-studio-release-profile'
$exePath=(Resolve-Path $Exe).Path
$evidencePath=(Resolve-Path $Evidence).Path
$workspace=Join-Path $root 'drmLLMstudio'
$config=Join-Path $root 'config'
New-Item -ItemType Directory -Force $root,$config | Out-Null
$sha='a65e58277d190c470e196ac12db78b3e630fcf2b'
# Exact Studio checkout only. No Cargo/npm/CMake commands and no artifacts downloaded.
& git clone --depth 1 --single-branch --branch v0.1.42 https://github.com/dreamkinRU/drmLLMstudio.git $workspace
if($LASTEXITCODE){throw 'Studio clone failed'}
& git -C $workspace fetch --depth 1 --no-tags origin refs/tags/v0.1.38:refs/tags/v0.1.38
if($LASTEXITCODE){throw 'Runtime tag fetch failed'}
& git -C $workspace switch -c main
if($LASTEXITCODE){throw 'Main checkout failed'}
if((& git -C $workspace rev-parse HEAD).Trim() -ne $sha){throw 'Wrong Studio release SHA'}
$names=@('DBM_CONFIG_DIR','DBM_CI_GUI_WORKSPACE','DBM_CI_GUI_EVIDENCE','DBM_CI_GUI_PROFILE','DBM_CI_VERSION_CASE','DBM_CI_DIRTY_CASE','DBM_CI_MATCHING_STAGED_CASE','DBM_CI_RESTART_CHECK','DBM_CI_PROFILE_READY_CASE','DBM_CI_CAPTURE')
$old=@{}
foreach($name in $names){$old[$name]=[Environment]::GetEnvironmentVariable($name,'Process')}
try {
  $env:DBM_CONFIG_DIR=$config
  $env:DBM_CI_GUI_WORKSPACE=$workspace
  foreach($name in @('DBM_CI_GUI_PROFILE','DBM_CI_VERSION_CASE','DBM_CI_DIRTY_CASE','DBM_CI_MATCHING_STAGED_CASE','DBM_CI_RESTART_CHECK','DBM_CI_CAPTURE')){
    [Environment]::SetEnvironmentVariable($name,$null,'Process')
  }
  foreach($mode in @('initial','restart')){
    $env:DBM_CI_PROFILE_READY_CASE=$mode
    $proof=Join-Path $evidencePath "studio-release-profile-$mode.json"
    $env:DBM_CI_GUI_EVIDENCE=$proof
    $p=Start-Process -FilePath $exePath -WorkingDirectory (Split-Path $exePath) -PassThru
    try {
      $deadline=(Get-Date).AddSeconds(90)
      while(!(Test-Path $proof) -and (Get-Date) -lt $deadline) {
        if($p.HasExited){throw "Builder exited early: $($p.ExitCode)"}
        Start-Sleep -Milliseconds 250
      }
      if(!(Test-Path $proof)){throw "No profile readiness evidence: $mode"}
      $result=Get-Content $proof -Raw | ConvertFrom-Json
      if(!$result.pass -or !$result.buildEnabled -or !$result.launchBlocked -or $result.sha -ne $sha -or $result.branch -ne 'main' -or $result.dirty -or $result.profile -ne "drmllmstudio-release-$sha"){throw "Studio profile regression: $($result | ConvertTo-Json -Compress)"}
      if((Resolve-Path $result.workspace).Path -ne (Resolve-Path $workspace).Path){throw 'Workspace switched'}
      if(@(& git -C $workspace worktree list --porcelain | Where-Object { $_ -like 'worktree *' }).Count -ne 1){throw 'Unexpected worktree'}
      if(@(& git -C $workspace status --porcelain).Count -ne 0){throw 'Studio source files changed'}
      Write-Host "Studio v0.1.42 / $mode / profile and Build enabled / Launch blocked until receipt: PASS"
    } finally { if(!$p.HasExited){Stop-Process -Id $p.Id -Force;$p.WaitForExit()} }
  }
  $generated=Get-Content (Join-Path $config "profiles/drmllmstudio-release-$sha/profile.json") -Raw | ConvertFrom-Json
  if($generated.releaseTag -ne 'v0.1.42' -or $generated.sourceSha -ne $sha){throw 'Profile source/tag mismatch'}
  foreach($step in @($generated.steps | Where-Object executable -eq 'cargo')){if($step.env.DRM_BUILD_RELEASE_TAG -ne 'v0.1.42'){throw 'Incorrect embedded EXE build tag'}}
  if(@($generated.steps | Where-Object { $_.component -eq 'worker' -and $_.executable -eq 'cargo' }).Count -ne 0){throw 'Worker rebuild requested'}
} finally {
  foreach($name in $names){[Environment]::SetEnvironmentVariable($name,$old[$name],'Process')}
}
