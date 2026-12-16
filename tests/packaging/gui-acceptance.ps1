param([Parameter(Mandatory=$true)][string]$Root,[Parameter(Mandatory=$true)][string]$Evidence)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root=(Resolve-Path $Root).Path
New-Item -ItemType Directory -Force $Evidence | Out-Null
$p=Start-Process -FilePath (Join-Path $root 'DrmBuildManager.Gui.exe') -WorkingDirectory $root -PassThru
try {
  $deadline=(Get-Date).AddSeconds(45)
  do { Start-Sleep -Milliseconds 500; $p.Refresh(); if($p.HasExited){throw 'GUI exited prematurely'} } until($p.MainWindowHandle -ne 0 -or (Get-Date) -gt $deadline)
  if($p.MainWindowHandle -eq 0){throw 'GUI window missing'}
  $el=[System.Windows.Automation.AutomationElement]::FromHandle($p.MainWindowHandle)
  $condition=New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty,'Предпросмотр плана')
  $button=$el.FindFirst([System.Windows.Automation.TreeScope]::Descendants,$condition)
  if(!$button){throw 'Plan button missing'}
  $deadline=(Get-Date).AddSeconds(30)
  while(!$button.Current.IsEnabled -and (Get-Date) -lt $deadline){Start-Sleep -Milliseconds 250}
  if(!$button.Current.IsEnabled){throw 'Plan button disabled'}
  $button.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  Start-Sleep -Seconds 3
  $texts=$el.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
  $values=foreach($item in $texts){$pattern=$null;if($item.TryGetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern,[ref]$pattern)){$pattern.Current.Value}}
  $joined=$values -join [Environment]::NewLine
  Set-Content -LiteralPath (Join-Path $Evidence 'gui-values.txt') -Value $joined
  if($joined -notmatch '> plan' -or $joined -notmatch '"status"\s*:\s*"PASS"'){throw 'GUI plan result not confirmed'}
  $rect=$el.Current.BoundingRectangle
  if($rect.Width -lt 100 -or $rect.Height -lt 100){throw 'Invalid window bounds'}
  $bitmap=New-Object System.Drawing.Bitmap([int]$rect.Width,[int]$rect.Height)
  $graphics=[System.Drawing.Graphics]::FromImage($bitmap)
  try {$graphics.CopyFromScreen([int]$rect.X,[int]$rect.Y,0,0,$bitmap.Size);$bitmap.Save((Join-Path (Resolve-Path $Evidence).Path 'gui.png'),[System.Drawing.Imaging.ImageFormat]::Png)} finally {$graphics.Dispose();$bitmap.Dispose()}
  Write-Output 'PASS actual GUI window and plan invocation'
} finally {if(!$p.HasExited){Stop-Process -Id $p.Id -Force}}
