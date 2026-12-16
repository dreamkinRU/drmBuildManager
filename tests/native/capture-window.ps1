param([Parameter(Mandatory=$true)][string]$Exe,[Parameter(Mandatory=$true)][string]$Evidence)
$ErrorActionPreference='Stop'
New-Item -ItemType Directory -Force $Evidence | Out-Null
$meta=Join-Path $Evidence 'native-window-evidence.json'
$p=$null
try {
  Add-Type -AssemblyName System.Drawing
  Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class NativeWindowBounds {
 [StructLayout(LayoutKind.Sequential)] public struct RECT {public int Left, Top, Right, Bottom;}
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
}
'@
  $resolved=(Resolve-Path $Exe).Path
  $p=Start-Process -FilePath $resolved -WorkingDirectory (Split-Path $resolved) -PassThru
  $deadline=(Get-Date).AddSeconds(30)
  do {
    Start-Sleep -Milliseconds 500
    $p.Refresh()
    if($p.HasExited){throw "Native GUI exited with code $($p.ExitCode)"}
  } until ($p.MainWindowHandle -ne 0 -or (Get-Date) -ge $deadline)
  if($p.MainWindowHandle -eq 0){throw 'Native GUI window not detected on CI runner'}
  Start-Sleep -Seconds 3
  $rect=New-Object NativeWindowBounds+RECT
  if(![NativeWindowBounds]::GetWindowRect($p.MainWindowHandle,[ref]$rect)){throw 'GetWindowRect failed'}
  $w=$rect.Right-$rect.Left; $h=$rect.Bottom-$rect.Top
  if($w -lt 200 -or $h -lt 200){throw "Invalid window bounds: $w x $h"}
  $bmp=New-Object System.Drawing.Bitmap($w,$h)
  $g=[System.Drawing.Graphics]::FromImage($bmp)
  try {
    $g.CopyFromScreen($rect.Left,$rect.Top,0,0,$bmp.Size)
    $colors=New-Object 'System.Collections.Generic.HashSet[int]'
    for($y=10;$y -lt $h;$y+=[Math]::Max(1,[int]($h/16))){
      for($x=10;$x -lt $w;$x+=[Math]::Max(1,[int]($w/16))){
        [void]$colors.Add($bmp.GetPixel($x,$y).ToArgb())
      }
    }
    if($colors.Count -lt 4){throw 'Screenshot is blank / not visually verifiable'}
    $bmp.Save((Join-Path $Evidence 'native-window.png'),[System.Drawing.Imaging.ImageFormat]::Png)
    @{status='captured';width=$w;height=$h;unique_sample_colors=$colors.Count;source='running Tauri window'} | ConvertTo-Json | Set-Content $meta
    Write-Host 'Native Tauri window screenshot captured'
  } finally {$g.Dispose();$bmp.Dispose()}
} catch {
  @{status='unavailable';reason=$_.Exception.Message;source='running Tauri window'} | ConvertTo-Json | Set-Content $meta
  Write-Warning "Native screenshot unavailable: $_"
} finally {if($p -and !$p.HasExited){Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue}}
