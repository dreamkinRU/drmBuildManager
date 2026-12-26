param([Parameter(Mandatory=$true)][string]$Exe,[Parameter(Mandatory=$true)][string]$Evidence)
$ErrorActionPreference='Stop'
$stem=if ($env:DBM_CI_DIRTY_CASE -eq 'true') {'dirty-worktree-native'} elseif ($env:DBM_CI_VERSION_CASE -eq 'true') {'version-manager-native'} else {'native-window'}
$png=Join-Path (Resolve-Path $Evidence).Path "$stem.png"
$meta=Join-Path $Evidence "$stem-evidence.json"
$old=$env:DBM_CI_CAPTURE
$p=$null
try {
  $env:DBM_CI_CAPTURE=$png
  $resolved=(Resolve-Path $Exe).Path
  $p=Start-Process -FilePath $resolved -WorkingDirectory (Split-Path $resolved) -PassThru
  $deadline=(Get-Date).AddSeconds(3650)
  $nextSample=Get-Date
  $minFreeMiB=[long]::MaxValue
  $peakCompilerMiB=0
  $samples=0
  do {
    if($p.HasExited){throw "Native process exited: $($p.ExitCode)"}
    $err=[IO.Path]::ChangeExtension($png,'error.txt')
    if(Test-Path $err){throw (Get-Content $err -Raw)}
    if ((Get-Date) -ge $nextSample) {
      $os=Get-CimInstance Win32_OperatingSystem
      $freeMiB=[math]::Floor($os.FreePhysicalMemory / 1024)
      $compilers=@(Get-Process -Name cargo,rustc,ninja,cmake,cl,link,glslc -ErrorAction SilentlyContinue)
      $workingMiB=[math]::Round((($compilers | Measure-Object WorkingSet64 -Sum).Sum / 1MB),1)
      $minFreeMiB=[math]::Min($minFreeMiB,$freeMiB)
      $peakCompilerMiB=[math]::Max($peakCompilerMiB,$workingMiB)
      $samples++
      Write-Host "Build heartbeat: freeMiB=$freeMiB compilerWorkingSetMiB=$workingMiB processes=$($compilers.Count)"
      @{samples=$samples;minFreeMiB=$minFreeMiB;peakSampledCompilerWorkingSetMiB=$peakCompilerMiB;jobs=$env:BUILD_PARALLELISM}|ConvertTo-Json|Set-Content (Join-Path $Evidence "$stem-memory.json")
      $nextSample=(Get-Date).AddSeconds(30)
    }
    Start-Sleep -Milliseconds 500
  } until ((Test-Path $png) -or (Get-Date) -ge $deadline)
  if(!(Test-Path $png)){throw 'Internal CapturePreview timed out'}
  if ($env:DBM_CI_GUI_EVIDENCE) {
    if (!(Test-Path $env:DBM_CI_GUI_EVIDENCE)) { throw 'GUI evidence was not generated' }
    $gui=Get-Content $env:DBM_CI_GUI_EVIDENCE -Raw | ConvertFrom-Json
    if (!$gui.pass) { throw "GUI acceptance failed: $($gui.error); log=$($gui.events -join '; ')" }
    if ($gui.profile.id -eq 'drmllmstudio') {
      $root=$env:DBM_CI_GUI_WORKSPACE
      foreach($rel in @('apps/desktop/src-tauri/target/release/drmLLMstudio.exe','apps/desktop/src-tauri/binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe')) { if (!(Test-Path (Join-Path $root $rel))) { throw "Missing $rel" } }
      $studio=Get-Process drmLLMstudio -ErrorAction SilentlyContinue
      if (!$studio) { throw 'Studio process not running after GUI launch' }
      $studio | Stop-Process -Force
    } elseif ($gui.profile.id -eq 'drmllmstudio-modular-local') {
      $pin=Get-Content tools/modular/studio-preview-745.json -Raw | ConvertFrom-Json
      $root=$env:DBM_CI_GUI_WORKSPACE
      if ($gui.project.sha -ne $pin.sourceSha) { throw 'Local modular source mismatch' }
      $package=Join-Path $root 'target/dbm-modular-local/candidate'
      foreach ($property in $pin.assets.PSObject.Properties | Where-Object { $_.Name -match '^(ggml.*\.dll|llama.*\.dll|drm-stdio-local-worker\.exe|drm-shaders\.pack)
      $pin=Get-Content (Join-Path (Split-Path $resolved) 'profiles/drmllmstudio-modular-745/studio-preview-745.json') -Raw | ConvertFrom-Json
      $root=$env:DBM_CI_GUI_WORKSPACE
      if ($gui.project.sha -ne $pin.sourceSha -or (& git -C $root rev-parse HEAD).Trim() -ne $pin.sourceSha) { throw 'Modular pinned source mismatch' }
      $package=Join-Path $root 'target/dbm-modular-745/runtime-candidate'
      foreach ($property in $pin.assets.PSObject.Properties) {
        $asset=Get-Item -LiteralPath (Join-Path $package $property.Name)
        if ($asset.Length -ne $property.Value.size -or (Get-FileHash -LiteralPath $asset.FullName -Algorithm SHA256).Hash.ToLowerInvariant() -ne $property.Value.sha256) { throw "Modular pinned asset mismatch: $($property.Name)" }
      }
      $expected=(Resolve-Path (Join-Path $package 'drmLLMstudio.exe')).Path
      $deadline=(Get-Date).AddSeconds(30)
      $studio=$null
      do {
        $studio=Get-Process drmLLMstudio -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $expected -and $_.MainWindowHandle -ne 0 } | Select-Object -First 1
        if (!$studio) { Start-Sleep -Milliseconds 250 }
      } until ($studio -or (Get-Date) -ge $deadline)
      if (!$studio) { throw 'Pinned modular Studio process/window not observed' }
      try {
        Start-Sleep -Seconds 3
        $studio.Refresh()
        if ($studio.HasExited -or !$studio.MainWindowHandle) { throw 'Pinned modular Studio exited or window disappeared' }
        @{status='PASS';tag=$pin.tag;sourceSha=$pin.sourceSha;path=$expected;pid=$studio.Id;windowTitle=$studio.MainWindowTitle;windowHandle=$studio.MainWindowHandle.ToInt64();assetCount=@($pin.assets.PSObject.Properties).Count;sha256=(Get-FileHash -LiteralPath $expected -Algorithm SHA256).Hash.ToLowerInvariant()} | ConvertTo-Json | Set-Content (Join-Path $Evidence 'modular-native-launch.json')
      } finally { Stop-Process -Id $studio.Id -Force -ErrorAction SilentlyContinue }
    } else {
    $buildRoot=if($env:DBM_CI_DIRTY_CASE -eq 'true'){$gui.buildWorkspace}else{$env:DBM_CI_GUI_WORKSPACE}
    $marker=Join-Path $buildRoot 'gui-fixture-launched.txt'
    $launchDeadline=(Get-Date).AddSeconds(15)
    while (!(Test-Path $marker) -and (Get-Date) -lt $launchDeadline) { Start-Sleep -Milliseconds 150 }
    if (!(Test-Path $marker)) { throw 'Compiled GUI fixture EXE did not run' }
    if ((Get-Content $marker -Raw).Trim() -ne 'launched') { throw 'Fixture launch marker differs' }
    }
    $logDir=Join-Path (Split-Path $resolved) 'logs'
    $manifestFile=@(Get-ChildItem $logDir -Filter 'build-*.manifest.json' -File | Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1)
    if ($manifestFile.Count -ne 1) { throw 'Per-run manifest was not generated' }
    $manifest=Get-Content $manifestFile[0].FullName -Raw | ConvertFrom-Json
    if ($manifest.schemaVersion -ne 1 -or !$manifest.runId -or $manifest.status -ne 'PASS' -or $null -ne $manifest.error) { throw 'Per-run manifest is not a successful PASS record' }
    if ($manifest.source.workspace -ne $gui.project.workspace -or $manifest.source.origin -ne $gui.project.origin -or $manifest.source.branch -ne $gui.project.branch -or $manifest.source.sha -ne $gui.project.sha -or $manifest.source.dirty -ne $gui.project.dirty) { throw 'Per-run manifest source does not match GUI evidence' }
    $profilePath=Join-Path (Split-Path $resolved) "profiles/$($gui.profile.id)/profile.json"
    $profileHash=(Get-FileHash -LiteralPath $profilePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($manifest.profile.id -ne $gui.profile.id -or $manifest.profile.sha256 -ne $profileHash) { throw 'Per-run manifest profile hash mismatch' }
    $steps=@($manifest.steps)
    if ($steps.Count -ne $gui.profile.steps) { throw 'Per-run manifest step count mismatch' }
    foreach ($step in $steps) {
      if (($env:DBM_CI_SMART_SKIP -eq 'true' -and ($step.status -ne 'CACHED' -or $step.durationMs -ne 0)) -or ($env:DBM_CI_SMART_SKIP -ne 'true' -and $step.status -ne 'PASS') -or $null -eq $step.durationMs -or $step.durationMs -lt 0) { throw 'Per-run manifest contains a non-PASS step' }
      if ([string]::IsNullOrWhiteSpace($step.operation) -or [string]::IsNullOrWhiteSpace($step.cwd)) { throw 'Per-run manifest step metadata is incomplete' }
      if ($step.status -eq 'PASS' -and $step.operation -eq 'process' -and $step.exitCode -ne 0) { throw 'Per-run manifest process exit code is not zero' }
    }
    $artifacts=@($manifest.artifacts)
    if ($artifacts.Count -eq 0) { throw 'Per-run manifest has no artifacts' }
    if ($gui.profile.id -eq 'drmllmstudio-modular-745' -and $artifacts.Count -ne @($pin.assets.PSObject.Properties).Count) { throw 'Modular receipt inventory mismatch' }
    foreach ($artifact in $artifacts) {
      if (!(Test-Path -LiteralPath $artifact.path -PathType Leaf)) { throw "Manifest artifact is missing: $($artifact.path)" }
      $file=Get-Item -LiteralPath $artifact.path
      $hash=(Get-FileHash -LiteralPath $artifact.path -Algorithm SHA256).Hash.ToLowerInvariant()
      if ($file.Length -ne $artifact.bytes -or $artifact.sha256 -notmatch '^[0-9a-f]{64}$' -or $artifact.sha256 -ne $hash) { throw "Manifest artifact hash mismatch: $($artifact.path)" }
    }
    if (!(Test-Path -LiteralPath $manifest.log -PathType Leaf)) { throw 'Per-run manifest log is missing' }
    if ($manifest.productAcceptance -ne 'NOT RUN') { throw 'Per-run manifest overstates product acceptance' }
    if ($gui.profile.id -eq 'drmllmstudio' -and ($manifest.toolVersionsStatus -ne 'RECORDED' -or !$manifest.toolVersions)) { throw 'Effective toolchain receipt missing' }
    if ($env:DBM_CI_VERSION_CASE -eq 'true') {
      if ($gui.scenario -ne 'native-version-manager-git-update-build' -or !$gui.initialMismatch -or !$gui.postUpdateCompatible -or $gui.confirmations -ne 1 -or $gui.cancelConfirmations -ne 1 -or !$gui.cancelledWithoutChanges -or !$gui.staleShaRejected -or !$gui.technicalRefsCollapsed) { throw 'Version manager acceptance fields missing' }
      if ($gui.before.sha -eq $gui.after.sha) { throw 'SHA was not updated' }
      $sha=(& git -C $env:DBM_CI_GUI_WORKSPACE rev-parse HEAD).Trim()
      if($env:DBM_CI_DIRTY_CASE -eq 'true'){
        $original=$env:DBM_CI_GUI_WORKSPACE
        if(!$gui.before.dirty -or !$gui.originalAfter.dirty -or $sha -ne $gui.before.sha -or $gui.originalAfter.branch -ne $gui.before.branch){throw 'Original HEAD/branch/dirty state changed'}
        if($gui.buildWorkspace -eq $original -or (& git -C $gui.buildWorkspace rev-parse HEAD).Trim() -ne $gui.after.sha){throw 'Separate checkout missing or wrong SHA'}
        if((Get-Content (Join-Path $original 'main.rs') -Raw) -ne 'unstaged original'){throw 'Unstaged bytes changed'}
        if((& git -C $original show :main.rs) -ne 'staged original'){throw 'Staged bytes changed'}
        if((Get-Content (Join-Path $original 'notes.txt') -Raw) -ne 'untracked original'){throw 'Untracked bytes changed'}
        if(Test-Path (Join-Path $original 'gui-fixture-launched.txt')){throw 'Build touched original checkout'}
      }elseif ($sha -ne $gui.after.sha) { throw 'Git HEAD does not match GUI evidence' }
    }
    Write-Host "GUI acceptance PASS: $($gui.project.name) / profile $($gui.profile.id) / $($gui.progress)"
  }
  Add-Type -AssemblyName System.Drawing
  $bmp=[Drawing.Bitmap]::new($png)
  try {
    $colors=[Collections.Generic.HashSet[int]]::new()
    for($y=8;$y -lt $bmp.Height-8;$y+=8){for($x=8;$x -lt $bmp.Width-8;$x+=8){[void]$colors.Add($bmp.GetPixel($x,$y).ToArgb())}}
    if($colors.Count -lt 12){throw 'Native WebView image blank'}
    @{status='captured';source='WebView2 CapturePreview';width=$bmp.Width;height=$bmp.Height;colors=$colors.Count}|ConvertTo-Json|Set-Content $meta
  } finally {$bmp.Dispose()}
} catch {
  Remove-Item $png -ErrorAction SilentlyContinue
  @{status='unavailable';reason=$_.Exception.Message}|ConvertTo-Json|Set-Content $meta
  throw
} finally {
  $env:DBM_CI_CAPTURE=$old
  if($p -and !$p.HasExited){Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue}
}
 }) {
        $asset=Get-Item -LiteralPath (Join-Path $package $property.Name)
        if ($asset.Length -ne $property.Value.size -or (Get-FileHash -LiteralPath $asset.FullName).Hash.ToLowerInvariant() -ne $property.Value.sha256) { throw "Frozen artifact mismatch: $($property.Name)" }
      }
      $expected=(Resolve-Path (Join-Path $package 'drmLLMstudio.exe')).Path
      $deadline=(Get-Date).AddSeconds(30)
      do {
        $studio=Get-Process drmLLMstudio -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $expected -and $_.MainWindowHandle -ne 0 } | Select-Object -First 1
        if (!$studio) { Start-Sleep -Milliseconds 250 }
      } until ($studio -or (Get-Date) -ge $deadline)
      if (!$studio) { throw 'Locally compiled Studio process/window not observed' }
      try {
        Start-Sleep -Seconds 3
        $studio.Refresh()
        if ($studio.HasExited -or !$studio.MainWindowHandle) { throw 'Local Studio exited or window disappeared' }
        @{status='PASS';sourceSha=$pin.sourceSha;path=$expected;pid=$studio.Id;windowTitle=$studio.MainWindowTitle;sha256=(Get-FileHash $expected).Hash.ToLowerInvariant()} | ConvertTo-Json | Set-Content (Join-Path $Evidence 'local-modular-launch.json')
      } finally { Stop-Process -Id $studio.Id -Force -ErrorAction SilentlyContinue }
    } elseif ($gui.profile.id -eq 'drmllmstudio-modular-745') {
      $pin=Get-Content (Join-Path (Split-Path $resolved) 'profiles/drmllmstudio-modular-745/studio-preview-745.json') -Raw | ConvertFrom-Json
      $root=$env:DBM_CI_GUI_WORKSPACE
      if ($gui.project.sha -ne $pin.sourceSha -or (& git -C $root rev-parse HEAD).Trim() -ne $pin.sourceSha) { throw 'Modular pinned source mismatch' }
      $package=Join-Path $root 'target/dbm-modular-745/runtime-candidate'
      foreach ($property in $pin.assets.PSObject.Properties) {
        $asset=Get-Item -LiteralPath (Join-Path $package $property.Name)
        if ($asset.Length -ne $property.Value.size -or (Get-FileHash -LiteralPath $asset.FullName -Algorithm SHA256).Hash.ToLowerInvariant() -ne $property.Value.sha256) { throw "Modular pinned asset mismatch: $($property.Name)" }
      }
      $expected=(Resolve-Path (Join-Path $package 'drmLLMstudio.exe')).Path
      $deadline=(Get-Date).AddSeconds(30)
      $studio=$null
      do {
        $studio=Get-Process drmLLMstudio -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $expected -and $_.MainWindowHandle -ne 0 } | Select-Object -First 1
        if (!$studio) { Start-Sleep -Milliseconds 250 }
      } until ($studio -or (Get-Date) -ge $deadline)
      if (!$studio) { throw 'Pinned modular Studio process/window not observed' }
      try {
        Start-Sleep -Seconds 3
        $studio.Refresh()
        if ($studio.HasExited -or !$studio.MainWindowHandle) { throw 'Pinned modular Studio exited or window disappeared' }
        @{status='PASS';tag=$pin.tag;sourceSha=$pin.sourceSha;path=$expected;pid=$studio.Id;windowTitle=$studio.MainWindowTitle;windowHandle=$studio.MainWindowHandle.ToInt64();assetCount=@($pin.assets.PSObject.Properties).Count;sha256=(Get-FileHash -LiteralPath $expected -Algorithm SHA256).Hash.ToLowerInvariant()} | ConvertTo-Json | Set-Content (Join-Path $Evidence 'modular-native-launch.json')
      } finally { Stop-Process -Id $studio.Id -Force -ErrorAction SilentlyContinue }
    } else {
    $buildRoot=if($env:DBM_CI_DIRTY_CASE -eq 'true'){$gui.buildWorkspace}else{$env:DBM_CI_GUI_WORKSPACE}
    $marker=Join-Path $buildRoot 'gui-fixture-launched.txt'
    $launchDeadline=(Get-Date).AddSeconds(15)
    while (!(Test-Path $marker) -and (Get-Date) -lt $launchDeadline) { Start-Sleep -Milliseconds 150 }
    if (!(Test-Path $marker)) { throw 'Compiled GUI fixture EXE did not run' }
    if ((Get-Content $marker -Raw).Trim() -ne 'launched') { throw 'Fixture launch marker differs' }
    }
    $logDir=Join-Path (Split-Path $resolved) 'logs'
    $manifestFile=@(Get-ChildItem $logDir -Filter 'build-*.manifest.json' -File | Sort-Object LastWriteTimeUtc -Descending | Select-Object -First 1)
    if ($manifestFile.Count -ne 1) { throw 'Per-run manifest was not generated' }
    $manifest=Get-Content $manifestFile[0].FullName -Raw | ConvertFrom-Json
    if ($manifest.schemaVersion -ne 1 -or !$manifest.runId -or $manifest.status -ne 'PASS' -or $null -ne $manifest.error) { throw 'Per-run manifest is not a successful PASS record' }
    if ($manifest.source.workspace -ne $gui.project.workspace -or $manifest.source.origin -ne $gui.project.origin -or $manifest.source.branch -ne $gui.project.branch -or $manifest.source.sha -ne $gui.project.sha -or $manifest.source.dirty -ne $gui.project.dirty) { throw 'Per-run manifest source does not match GUI evidence' }
    $profilePath=Join-Path (Split-Path $resolved) "profiles/$($gui.profile.id)/profile.json"
    $profileHash=(Get-FileHash -LiteralPath $profilePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($manifest.profile.id -ne $gui.profile.id -or $manifest.profile.sha256 -ne $profileHash) { throw 'Per-run manifest profile hash mismatch' }
    $steps=@($manifest.steps)
    if ($steps.Count -ne $gui.profile.steps) { throw 'Per-run manifest step count mismatch' }
    foreach ($step in $steps) {
      if (($env:DBM_CI_SMART_SKIP -eq 'true' -and ($step.status -ne 'CACHED' -or $step.durationMs -ne 0)) -or ($env:DBM_CI_SMART_SKIP -ne 'true' -and $step.status -ne 'PASS') -or $null -eq $step.durationMs -or $step.durationMs -lt 0) { throw 'Per-run manifest contains a non-PASS step' }
      if ([string]::IsNullOrWhiteSpace($step.operation) -or [string]::IsNullOrWhiteSpace($step.cwd)) { throw 'Per-run manifest step metadata is incomplete' }
      if ($step.status -eq 'PASS' -and $step.operation -eq 'process' -and $step.exitCode -ne 0) { throw 'Per-run manifest process exit code is not zero' }
    }
    $artifacts=@($manifest.artifacts)
    if ($artifacts.Count -eq 0) { throw 'Per-run manifest has no artifacts' }
    if ($gui.profile.id -eq 'drmllmstudio-modular-745' -and $artifacts.Count -ne @($pin.assets.PSObject.Properties).Count) { throw 'Modular receipt inventory mismatch' }
    foreach ($artifact in $artifacts) {
      if (!(Test-Path -LiteralPath $artifact.path -PathType Leaf)) { throw "Manifest artifact is missing: $($artifact.path)" }
      $file=Get-Item -LiteralPath $artifact.path
      $hash=(Get-FileHash -LiteralPath $artifact.path -Algorithm SHA256).Hash.ToLowerInvariant()
      if ($file.Length -ne $artifact.bytes -or $artifact.sha256 -notmatch '^[0-9a-f]{64}$' -or $artifact.sha256 -ne $hash) { throw "Manifest artifact hash mismatch: $($artifact.path)" }
    }
    if (!(Test-Path -LiteralPath $manifest.log -PathType Leaf)) { throw 'Per-run manifest log is missing' }
    if ($manifest.productAcceptance -ne 'NOT RUN') { throw 'Per-run manifest overstates product acceptance' }
    if ($gui.profile.id -eq 'drmllmstudio' -and ($manifest.toolVersionsStatus -ne 'RECORDED' -or !$manifest.toolVersions)) { throw 'Effective toolchain receipt missing' }
    if ($env:DBM_CI_VERSION_CASE -eq 'true') {
      if ($gui.scenario -ne 'native-version-manager-git-update-build' -or !$gui.initialMismatch -or !$gui.postUpdateCompatible -or $gui.confirmations -ne 1 -or $gui.cancelConfirmations -ne 1 -or !$gui.cancelledWithoutChanges -or !$gui.staleShaRejected -or !$gui.technicalRefsCollapsed) { throw 'Version manager acceptance fields missing' }
      if ($gui.before.sha -eq $gui.after.sha) { throw 'SHA was not updated' }
      $sha=(& git -C $env:DBM_CI_GUI_WORKSPACE rev-parse HEAD).Trim()
      if($env:DBM_CI_DIRTY_CASE -eq 'true'){
        $original=$env:DBM_CI_GUI_WORKSPACE
        if(!$gui.before.dirty -or !$gui.originalAfter.dirty -or $sha -ne $gui.before.sha -or $gui.originalAfter.branch -ne $gui.before.branch){throw 'Original HEAD/branch/dirty state changed'}
        if($gui.buildWorkspace -eq $original -or (& git -C $gui.buildWorkspace rev-parse HEAD).Trim() -ne $gui.after.sha){throw 'Separate checkout missing or wrong SHA'}
        if((Get-Content (Join-Path $original 'main.rs') -Raw) -ne 'unstaged original'){throw 'Unstaged bytes changed'}
        if((& git -C $original show :main.rs) -ne 'staged original'){throw 'Staged bytes changed'}
        if((Get-Content (Join-Path $original 'notes.txt') -Raw) -ne 'untracked original'){throw 'Untracked bytes changed'}
        if(Test-Path (Join-Path $original 'gui-fixture-launched.txt')){throw 'Build touched original checkout'}
      }elseif ($sha -ne $gui.after.sha) { throw 'Git HEAD does not match GUI evidence' }
    }
    Write-Host "GUI acceptance PASS: $($gui.project.name) / profile $($gui.profile.id) / $($gui.progress)"
  }
  Add-Type -AssemblyName System.Drawing
  $bmp=[Drawing.Bitmap]::new($png)
  try {
    $colors=[Collections.Generic.HashSet[int]]::new()
    for($y=8;$y -lt $bmp.Height-8;$y+=8){for($x=8;$x -lt $bmp.Width-8;$x+=8){[void]$colors.Add($bmp.GetPixel($x,$y).ToArgb())}}
    if($colors.Count -lt 12){throw 'Native WebView image blank'}
    @{status='captured';source='WebView2 CapturePreview';width=$bmp.Width;height=$bmp.Height;colors=$colors.Count}|ConvertTo-Json|Set-Content $meta
  } finally {$bmp.Dispose()}
} catch {
  Remove-Item $png -ErrorAction SilentlyContinue
  @{status='unavailable';reason=$_.Exception.Message}|ConvertTo-Json|Set-Content $meta
  throw
} finally {
  $env:DBM_CI_CAPTURE=$old
  if($p -and !$p.HasExited){Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue}
}
