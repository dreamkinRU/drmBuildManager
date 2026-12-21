param(
  [Parameter(Mandatory=$true)][string]$Evidence,
  [Parameter(Mandatory=$true)][string]$Workspace,
  [switch]$VerifyPortableRuntime
)
$ErrorActionPreference='Stop'
Set-StrictMode -Version Latest
$root=(Resolve-Path $Evidence).Path
$report=Join-Path $root 'five-gate-acceptance.json'
$results=[ordered]@{source='real Windows GUI and immutable pinned source';gates=@();product_acceptance='PARTIAL';reason='Physical GPU inference is outside builder acceptance'}
$pinned=''
function Gate([string]$name,[scriptblock]$check) {
  try {
    & $check
    $results['gates']+=@{name=$name;status='PASS'}
    Write-Host "PASS $name"
  } catch {
    $results['gates']+=@{name=$name;status='FAIL';error=$_.Exception.Message}
    throw
  }
}
try {
  $profile=Get-Content (Join-Path $root 'profiles/drmllmstudio/profile.json') -Raw | ConvertFrom-Json
  $pinned=[string]$profile.sourceSha
  $gui=Get-Content (Join-Path $root 'studio-acceptance.json') -Raw | ConvertFrom-Json
  Gate 'G1 Pinned Git source' {
    if($pinned -cnotmatch '^[0-9a-f]{40}$'){throw 'Invalid pinned SHA'}
    $actual=(& git -C $Workspace rev-parse HEAD).Trim()
    if($LASTEXITCODE -ne 0 -or $actual -ne $pinned){throw "Studio Git SHA mismatch: expected $pinned, actual $actual"}
  }
  Gate 'G2 Real native GUI build terminal' {
    if($gui.pass -ne $true -or $gui.status -ne 'Готово' -or $gui.progress -ne '100%'){throw 'GUI did not report complete real build'}
    if($gui.profile.id -ne 'drmllmstudio' -or $gui.profile.sha -ne $pinned){throw 'GUI build profile differs from source'}
  }
  Gate 'G3 Live logging and build UX' {
    if($gui.liveLog -ne $true -or $gui.buildScreen -ne $true -or $gui.elapsedVisible -ne $true){throw 'Live compiler log, build page, or elapsed timer absent'}
    if(-not (($gui.events -join [Environment]::NewLine).Contains('Результат:'))){throw 'Native build output event missing'}
  }
  Gate 'G4 Portable desktop and worker' {
    foreach($path in @('apps/desktop/src-tauri/target/release/drmLLMstudio.exe','apps/desktop/src-tauri/binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe','apps/desktop/src-tauri/target/release/drm-stdio-local-worker.exe')){
      $file=Join-Path $Workspace $path
      if(!(Test-Path $file) -or (Get-Item $file).Length -lt 100000){throw "Missing or too small: $path"}
    }
  }
  Gate 'G5 Native launch and builder integrity' {
    $sidecar=Join-Path $Workspace 'apps/desktop/src-tauri/binaries/drm-stdio-local-worker-x86_64-pc-windows-msvc.exe'
    $runtime=Join-Path $Workspace 'apps/desktop/src-tauri/target/release/drm-stdio-local-worker.exe'
    if((Get-FileHash $sidecar).Hash -ne (Get-FileHash $runtime).Hash){throw 'Runtime worker differs from the built sidecar'}
    if(-not (($gui.events -join [Environment]::NewLine).Contains('Запущен '))){throw 'No native Studio launch event'}
    $builder=Join-Path $root 'drmbuildmanager.exe'
    if(!(Test-Path $builder -PathType Leaf)){throw 'Builder executable missing'}
    $staged=Get-Content (Join-Path $root 'evidence.json') -Raw | ConvertFrom-Json
    $expected=[string]$staged.sha256
    if($expected -cnotmatch '^[0-9A-Fa-f]{64}$'){throw 'Invalid staged builder SHA256'}
    $actual=(Get-FileHash -LiteralPath $builder -Algorithm SHA256).Hash
    if($actual -ne $expected){throw "Builder checksum mismatch: expected $expected, actual $actual"}
    $results['builderSha256']=$actual
  }
  # Export the exact binaries validated above, without rebuilding or modifying Studio.
  $delivery=Join-Path $root 'studio-delivery'
  New-Item -ItemType Directory -Force $delivery | Out-Null
  $sources=@(
    (Join-Path $Workspace 'apps/desktop/src-tauri/target/release/drmLLMstudio.exe'),
    (Join-Path $Workspace 'apps/desktop/src-tauri/target/release/drm-stdio-local-worker.exe')
  )
  if($sources.Count -ne 2){throw 'Expected desktop and worker for portable delivery'}
  $manifest=@(foreach($source in $sources){
    $name=[IO.Path]::GetFileName($source)
    $destination=Join-Path $delivery $name
    Copy-Item -LiteralPath $source -Destination $destination -Force
    $hash=(Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash
    if((Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash -ne $hash){throw "Delivery hash mismatch: $name"}
    @{name=$name;bytes=(Get-Item -LiteralPath $destination).Length;sha256=$hash}
  })
  @{sourceSha=$pinned;builderSha256=$results['builderSha256'];files=$manifest;product_acceptance='PARTIAL'} | ConvertTo-Json -Depth 5 | Set-Content (Join-Path $delivery 'manifest.json') -Encoding UTF8
  if($VerifyPortableRuntime){
    $exe=Join-Path $delivery 'drmLLMstudio.exe'
    $self=Start-Process -FilePath $exe -ArgumentList '--self-check' -WorkingDirectory $delivery -PassThru
    if(!$self.WaitForExit(60000)){Stop-Process -Id $self.Id -Force;throw 'Studio self-check timed out'}
    if($self.ExitCode -ne 0){throw "Studio self-check failed: $($self.ExitCode)"}
    $model=Join-Path $root 'reference-acceptance.gguf'
    $url='https://huggingface.co/ggml-org/tiny-llamas/resolve/def3e2dd70df35ecbf6403ea347de4c5977220c1/stories260K.gguf'
    Invoke-WebRequest -Uri $url -OutFile $model -TimeoutSec 60
    if((Get-Item $model).Length -ne 1185376 -or (Get-FileHash $model).Hash -ne '047bf46455a544931cff6fef14d7910154c56afbc23ab1c5e56a72e69912c04b'){throw 'Reference GGUF SHA256 mismatch'}
    $runtimeReport=Join-Path $root 'studio-product-acceptance.txt'
    $env:DRM_LOCAL_ACCEPT_REPORT=Join-Path $root 'studio-worker-acceptance.txt'
    try {
      $args=@('--product-acceptance', ('"'+$model+'"'), ('"'+$runtimeReport+'"'))
      $run=Start-Process -FilePath $exe -ArgumentList $args -WorkingDirectory $delivery -PassThru
      if(!$run.WaitForExit(180000)){Stop-Process -Id $run.Id -Force;throw 'Studio Portable runtime acceptance timed out'}
      if($run.ExitCode -ne 0){throw "Studio Portable runtime acceptance failed: $($run.ExitCode)"}
      if(!(Test-Path $runtimeReport)){throw 'Missing Studio product acceptance report'}
      $content=Get-Content $runtimeReport -Raw
      if(!$content.StartsWith('PASS installed_cpu_gguf=1') -or !$content.Contains('warm_model_reuse=1')){throw 'Studio Portable runtime CPU evidence missing'}
      $results['studioPortableCpu']='PASS'
      Write-Host $content
    } finally {Remove-Item Env:DRM_LOCAL_ACCEPT_REPORT -ErrorAction SilentlyContinue;Remove-Item $model -Force -ErrorAction SilentlyContinue}
  }else{$results['studioPortableCpu']='NOT RUN'}
  $results['delivery']=$manifest
  $results['gate_result']='PASS'
} catch {
  $results['gate_result']='FAIL'
  $results['failure']=$_.Exception.Message
  Write-Error "Acceptance rejected: $($results['failure'])" -ErrorAction Continue
} finally {
  $results['pinnedStudioSha']=$pinned
  $results | ConvertTo-Json -Depth 10 | Set-Content -Path $report -Encoding UTF8
}
if($results['gate_result'] -ne 'PASS'){throw "Five-gate production evidence failed: $($results['failure'])"}
Write-Host 'Five native gates PASS; physical Vulkan GGUF acceptance still PARTIAL.'
