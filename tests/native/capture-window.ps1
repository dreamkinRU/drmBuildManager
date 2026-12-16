param([Parameter(Mandatory=$true)][string]$Exe,[Parameter(Mandatory=$true)][string]$Evidence)
$ErrorActionPreference='Stop'
New-Item -ItemType Directory -Force $Evidence | Out-Null
$meta=Join-Path $Evidence 'native-window-evidence.json'
$p=$null
$old=$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
$socket=$null
$oldFolder=$env:WEBVIEW2_USER_DATA_FOLDER
$env:WEBVIEW2_USER_DATA_FOLDER=Join-Path $env:RUNNER_TEMP ('dbm-webview-'+[Guid]::NewGuid().ToString())
try {
  $listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0)
  $listener.Start()
  $port=$listener.LocalEndpoint.Port
  $listener.Stop()
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS="--remote-debugging-port=$port --remote-debugging-address=127.0.0.1"
  $resolved=(Resolve-Path $Exe).Path
  $p=Start-Process -FilePath $resolved -WorkingDirectory (Split-Path $resolved) -PassThru
  $deadline=(Get-Date).AddSeconds(60)
  $target=$null
  $lastError='No endpoint response'
  $pages=@()
  do {
    if($p.HasExited){throw "Native process exited: $($p.ExitCode)"}
    try {
      $pages=Invoke-RestMethod "http://127.0.0.1:$port/json/list" -TimeoutSec 2
      $target=$pages | Where-Object {$_.type -eq 'page' -and $_.url -match 'tauri\.localhost|tauri://|localhost'} | Select-Object -First 1
    } catch {$lastError=$_.Exception.Message}
    if(!$target){Start-Sleep -Milliseconds 500}
  } until ($target -or (Get-Date) -ge $deadline)
  if(!$target){throw "Tauri WebView2 target not found: $lastError; targets=$($pages|ConvertTo-Json -Compress -Depth 4)"}
  $socket=[Net.WebSockets.ClientWebSocket]::new()
  $cts=[Threading.CancellationTokenSource]::new([TimeSpan]::FromSeconds(60))
  $socket.ConnectAsync([Uri]$target.webSocketDebuggerUrl,$cts.Token).GetAwaiter().GetResult()
  $script:seq=0
  function Invoke-CDP($method,$parameters){
    $script:seq++
    $id=$script:seq
    $data=[Text.Encoding]::UTF8.GetBytes((@{id=$id;method=$method;params=$parameters}|ConvertTo-Json -Compress -Depth 10))
    $socket.SendAsync([ArraySegment[byte]]::new($data),[Net.WebSockets.WebSocketMessageType]::Text,$true,$cts.Token).GetAwaiter().GetResult()
    do {
      $stream=[IO.MemoryStream]::new()
      try {
        do {
          $buf=[byte[]]::new(65536)
          $r=$socket.ReceiveAsync([ArraySegment[byte]]::new($buf),$cts.Token).GetAwaiter().GetResult()
          if($r.MessageType -eq [Net.WebSockets.WebSocketMessageType]::Close){throw 'CDP socket closed'}
          $stream.Write($buf,0,$r.Count)
        } until($r.EndOfMessage)
        $reply=[Text.Encoding]::UTF8.GetString($stream.ToArray())|ConvertFrom-Json
      } finally {$stream.Dispose()}
    } until($reply.id -eq $id)
    if($reply.error){throw ($reply.error|ConvertTo-Json -Compress)}
    return $reply.result
  }
  $probe=Invoke-CDP 'Runtime.evaluate' @{expression="(async()=>{await document.fonts.ready; const b=document.querySelector('#heroBrowse'); const t=window.__TAURI__; return {title:document.title,ready:document.readyState,button:!!b&&b.getBoundingClientRect().width>0,bridge:!!t,runtime:t?await t.core.invoke('runtime_info'):null,width:innerWidth,height:innerHeight}})()";awaitPromise=$true;returnByValue=$true}
  $v=$probe.result.value
  if(!$v -or !$v.button -or !$v.bridge -or !$v.runtime){throw 'Native DOM or IPC readiness failed'}
  $shot=Invoke-CDP 'Page.captureScreenshot' @{format='png';fromSurface=$true;captureBeyondViewport=$false}
  $png=Join-Path $Evidence 'native-window.png'
  [IO.File]::WriteAllBytes($png,[Convert]::FromBase64String($shot.data))
  Add-Type -AssemblyName System.Drawing
  $bmp=[Drawing.Bitmap]::new((Resolve-Path $png).Path)
  try {
    $colors=[Collections.Generic.HashSet[int]]::new()
    for($y=8;$y -lt $bmp.Height-8;$y+=8){for($x=8;$x -lt $bmp.Width-8;$x+=8){[void]$colors.Add($bmp.GetPixel($x,$y).ToArgb())}}
    if($colors.Count -lt 12){throw 'Native WebView image blank'}
    @{status='captured';source='running Tauri WebView2 surface';width=$bmp.Width;height=$bmp.Height;colors=$colors.Count;probe=$v}|ConvertTo-Json -Depth 10|Set-Content $meta
  } finally {$bmp.Dispose()}
  Write-Host 'Native WebView2 screenshot and IPC probe PASS'
} catch {
  Remove-Item (Join-Path $Evidence 'native-window.png') -ErrorAction SilentlyContinue
  @{status='unavailable';reason=$_.Exception.Message}|ConvertTo-Json|Set-Content $meta
  throw
} finally {
  if($socket){$socket.Dispose()}
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=$old
  $env:WEBVIEW2_USER_DATA_FOLDER=$oldFolder
  if($p -and !$p.HasExited){Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue}
}
