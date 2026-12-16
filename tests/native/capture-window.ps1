param([Parameter(Mandatory=$true)][string]$Exe,[Parameter(Mandatory=$true)][string]$Evidence)
$ErrorActionPreference='Stop'
$png=Join-Path (Resolve-Path $Evidence).Path 'native-window.png'
$meta=Join-Path $Evidence 'native-window-evidence.json'
$old=$env:DBM_CI_CAPTURE
$p=$null
try {
  $env:DBM_CI_CAPTURE=$png
  $resolved=(Resolve-Path $Exe).Path
  $p=Start-Process -FilePath $resolved -WorkingDirectory (Split-Path $resolved) -PassThru
  $deadline=(Get-Date).AddSeconds(135)
  do {
    if($p.HasExited){throw "Native process exited: $($p.ExitCode)"}
    $err=[IO.Path]::ChangeExtension($png,'error.txt')
    if(Test-Path $err){throw (Get-Content $err -Raw)}
    Start-Sleep -Milliseconds 500
  } until ((Test-Path $png) -or (Get-Date) -ge $deadline)
  if(!(Test-Path $png)){throw 'Internal CapturePreview timed out'}
  if ($env:DBM_CI_GUI_EVIDENCE) {
    if (!(Test-Path $env:DBM_CI_GUI_EVIDENCE)) { throw 'GUI evidence was not generated' }
    $gui=Get-Content $env:DBM_CI_GUI_EVIDENCE -Raw | ConvertFrom-Json
    if (!$gui.pass) { throw "GUI acceptance failed: $($gui.error); log=$($gui.events -join '; ')" }
    $marker=Join-Path $env:DBM_CI_GUI_WORKSPACE 'gui-fixture-launched.txt'
    $launchDeadline=(Get-Date).AddSeconds(15)
    while (!(Test-Path $marker) -and (Get-Date) -lt $launchDeadline) { Start-Sleep -Milliseconds 150 }
    if (!(Test-Path $marker)) { throw 'Compiled GUI fixture EXE did not run' }
    if ((Get-Content $marker -Raw).Trim() -ne 'launched') { throw 'Fixture launch marker differs' }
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
