param([Parameter(Mandatory=$true)][string]$Exe,[Parameter(Mandatory=$true)][string]$Evidence)
$ErrorActionPreference='Stop'
New-Item -ItemType Directory -Force $Evidence | Out-Null
$meta=Join-Path $Evidence 'native-window-evidence.json'
$p=$null
try {
  Add-Type -AssemblyName System.Drawing
  Add-Type -AssemblyName System.Windows.Forms
  Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class NativeWindowBounds {
 [StructLayout(LayoutKind.Sequential)] public struct RECT {public int Left, Top, Right, Bottom;}
 [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
 [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int command);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
 [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr after, int x, int y, int width, int height, uint flags);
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
  [void][NativeWindowBounds]::ShowWindow($p.MainWindowHandle,9)
  $work=[System.Windows.Forms.Screen]::PrimaryScreen.WorkingArea
  $windowW=[Math]::Min(1200,[int]$work.Width)
  $windowH=[Math]::Min(780,[int]$work.Height)
  if($windowW -lt 850 -or $windowH -lt 600){throw "CI desktop too small: $windowW x $windowH"}
  [void][NativeWindowBounds]::SetWindowPos($p.MainWindowHandle,[IntPtr]::Zero,[int]$work.Left,[int]$work.Top,$windowW,$windowH,0x0040)
  [void][NativeWindowBounds]::SetForegroundWindow($p.MainWindowHandle)
  Start-Sleep -Seconds 4
  $rect=New-Object NativeWindowBounds+RECT
  if(![NativeWindowBounds]::GetWindowRect($p.MainWindowHandle,[ref]$rect)){throw 'GetWindowRect failed'}
  $w=$rect.Right-$rect.Left; $h=$rect.Bottom-$rect.Top
  if($w -lt 200 -or $h -lt 200){throw "Invalid window bounds: $w x $h"}
  $bmp=New-Object System.Drawing.Bitmap($w,$h)
  $g=[System.Drawing.Graphics]::FromImage($bmp)
  try {
    $g.CopyFromScreen($rect.Left,$rect.Top,0,0,$bmp.Size)
    # Ignore taskbar/borders and require actual rendered UI in the window center.
    # A black window with a colorful taskbar must NEVER be accepted.
    $colors=New-Object 'System.Collections.Generic.HashSet[int]'
    $bright=0
    $samples=0
    for($y=[int]($h*.12);$y -lt [int]($h*.78);$y+=8){
      for($x=[int]($w*.12);$x -lt [int]($w*.88);$x+=8){
        $pixel=$bmp.GetPixel($x,$y)
        [void]$colors.Add($pixel.ToArgb())
        if([Math]::Max($pixel.R,[Math]::Max($pixel.G,$pixel.B)) -ge 110){$bright++}
        $samples++
      }
    }
    if($colors.Count -lt 12 -or $bright -lt 12){
      throw "Native window content is blank: colors=$($colors.Count) bright_samples=$bright/$samples"
    }
    $bmp.Save((Join-Path $Evidence 'native-window.png'),[System.Drawing.Imaging.ImageFormat]::Png)
    @{status='captured';width=$w;height=$h;unique_sample_colors=$colors.Count;source='running Tauri window'} | ConvertTo-Json | Set-Content $meta
    Write-Host 'Native Tauri window screenshot captured'
  } finally {$g.Dispose();$bmp.Dispose()}
} catch {
  @{status='unavailable';reason=$_.Exception.Message;source='running Tauri window'} | ConvertTo-Json | Set-Content $meta
  Write-Warning "Native screenshot unavailable: $_"
} finally {if($p -and !$p.HasExited){Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue}}
