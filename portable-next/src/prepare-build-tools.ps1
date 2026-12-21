$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
function Stage([string]$name){Write-Output "DBM_PHASE:$name"}
Stage 'local cache and installed tools scan'
[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
function Ensure-Tool($exe,$folder,$relative,$url,$sha,$nested){
 $dest=Join-Path $env:DBM_DEPENDENCIES $folder
 Stage "checking ${exe}: portable cache and PATH"
 if(Test-Path (Join-Path $dest $relative)){Stage "${exe}: portable cache hit";return}
 if(Get-Command $exe -ErrorAction SilentlyContinue){Stage "${exe}: available on PATH";return}
 $stage=Join-Path $env:DBM_DEPENDENCIES ([guid]::NewGuid().ToString())
 New-Item -ItemType Directory -Path $stage | Out-Null
 try {
  $zip=Join-Path $stage 'tool.zip'
  Stage "${exe}: downloading pinned SHA256 archive"
  Invoke-WebRequest -UseBasicParsing -TimeoutSec 300 -Uri $url -OutFile $zip
  if((Get-FileHash -Algorithm SHA256 $zip).Hash -ne $sha){throw "$exe SHA256 mismatch"}
  $out=Join-Path $stage 'out'
  Write-Output "Verified $exe archive; extracting to $out"
  New-Item -ItemType Directory -Path $out | Out-Null
  Expand-Archive -LiteralPath $zip -DestinationPath $out
  $source=$out
  if($nested){$source=Join-Path $out $nested}
  if(!(Test-Path (Join-Path $source $relative))){throw "$exe missing from archive"}
  if(Test-Path $dest){$backup=$dest+".incomplete-"+[guid]::NewGuid().ToString(); Move-Item -LiteralPath $dest -Destination $backup; Write-Output "Preserved incomplete dependency: $backup"}
  Move-Item -LiteralPath $source -Destination $dest
  Write-Output "Ready: $dest"
 } catch {Write-Output ("Dependency failure: "+$_.ToString()+"; "+$_.ScriptStackTrace);throw} finally {Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue}
}
Stage 'Rust 1.100.1: checking installed toolchain'
$rust=Join-Path $env:DBM_DEPENDENCIES 'rust'
$portableRust=(Test-Path (Join-Path $rust 'bin\cargo.exe') -PathType Leaf) -and (Test-Path (Join-Path $rust 'bin\rustc.exe') -PathType Leaf) -and (Test-Path (Join-Path $rust 'lib\rustlib\x86_64-pc-windows-msvc\lib') -PathType Container)
if ($portableRust) {
    Stage 'Rust: portable cache hit; no download'
} elseif (!(Test-Path $rust) -and (Get-Command rustup.exe -ErrorAction SilentlyContinue)) {
    Stage 'Rust: rustup run 1.100.1 rustc --version (no network)'
    & rustup.exe run 1.100.1 rustc --version
    if($LASTEXITCODE -ne 0){
        Stage 'Rust: installing missing pinned 1.100.1 toolchain'
        & rustup.exe toolchain install 1.100.1 --profile minimal
        if($LASTEXITCODE -ne 0){throw 'Pinned Rust toolchain installation failed'}
    }
}
if(!$portableRust -and ((Test-Path $rust) -or !(Get-Command cargo.exe -ErrorAction SilentlyContinue) -or !(Get-Command rustc.exe -ErrorAction SilentlyContinue))){
 Stage 'Rust: downloading portable toolchain (local compiler missing)'
 $stage=Join-Path $env:DBM_DEPENDENCIES ([guid]::NewGuid().ToString())
 New-Item -ItemType Directory -Path $stage | Out-Null
 try {
  # A Windows 10 tar.exe may delegate XZ to an absent xz.exe. Use the gzip
  # distribution and the Windows system tar, never a tar found via PATH.
  $url='https://static.rust-lang.org/dist/rust-1.100.1-x86_64-pc-windows-msvc.tar.gz'
  $archive=Join-Path $stage 'rust.tar.gz'
  Stage 'Rust: obtaining SHA256 manifest'
  Invoke-WebRequest -UseBasicParsing -TimeoutSec 90 -Uri ($url+'.sha256') -OutFile ($archive+'.sha256')
  $sha=((Get-Content -LiteralPath ($archive+'.sha256') -Raw).Trim() -split '\s+')[0]
  if($sha -notmatch '^[a-fA-F0-9]{64}$'){throw 'Invalid Rust checksum'}
  Stage 'Rust: downloading pinned archive'
  Invoke-WebRequest -UseBasicParsing -TimeoutSec 600 -Uri $url -OutFile $archive
  if((Get-FileHash -Algorithm SHA256 $archive).Hash -ne $sha){throw 'Rust SHA256 mismatch'}
  Stage 'Rust: extracting verified gzip archive with Windows tar'
  $tar=Join-Path $env:SystemRoot 'System32\tar.exe'
  if(!(Test-Path -LiteralPath $tar -PathType Leaf)){throw 'Windows system tar.exe is missing (Windows 10 1803+ required)'}
  & $tar -xzf $archive -C $stage
  if($LASTEXITCODE -ne 0){throw "Rust gzip extraction failed (Windows tar exit code $LASTEXITCODE)"}
  $source=Join-Path $stage 'rust-1.100.1-x86_64-pc-windows-msvc'
  $prefix=Join-Path $stage 'prefix'
  New-Item -ItemType Directory -Path $prefix | Out-Null
  foreach($component in @('rustc','cargo','rust-std-x86_64-pc-windows-msvc')){
   $part=Join-Path $source $component
   if(!(Test-Path $part)){throw "Rust component missing: $component"}
   foreach($entry in Get-ChildItem -LiteralPath $part -Directory){
    Copy-Item -LiteralPath $entry.FullName -Destination $prefix -Recurse -Force
   }
  }
  if(!(Test-Path (Join-Path $prefix 'bin\cargo.exe')) -or !(Test-Path (Join-Path $prefix 'bin\rustc.exe'))){throw 'Rust toolchain incomplete'}
  $rustVersion=& (Join-Path $prefix 'bin\rustc.exe') --version
  if($LASTEXITCODE -ne 0 -or $rustVersion -notmatch '^rustc 1\.100\.1( |$)'){throw "Unexpected Rust compiler: $rustVersion"}
  $cargoVersion=& (Join-Path $prefix 'bin\cargo.exe') --version
  if($LASTEXITCODE -ne 0 -or $cargoVersion -notmatch '^cargo 1\.100\.1( |$)'){throw "Unexpected Cargo version: $cargoVersion"}
  if(!(Test-Path (Join-Path $prefix 'lib\rustlib\x86_64-pc-windows-msvc\lib') -PathType Container)){throw 'Rust target standard library incomplete'}
  if(Test-Path $rust){$backup=$rust+'.incomplete-'+[guid]::NewGuid().ToString(); Move-Item -LiteralPath $rust -Destination $backup; Write-Output "Preserved incomplete dependency: $backup"}
  Move-Item -LiteralPath $prefix -Destination $rust
 } finally {Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue}
}
Stage 'Rust: cache-first check complete'
if($env:DBM_NODE_VERSION){
    Stage 'Node: checking pinned version and local cache'
    $version=$env:DBM_NODE_VERSION.TrimStart('v')
    if($version -notmatch '^[0-9]+\.[0-9]+\.[0-9]+$'){throw 'Invalid Node version in profile'}
    $node=Join-Path $env:DBM_DEPENDENCIES 'node'
    $candidate=Join-Path $node 'node.exe'
    $installed=if(Test-Path $candidate){(& $candidate --version)}elseif(Get-Command node.exe -ErrorAction SilentlyContinue){(& node.exe --version)}else{''}
    if($installed -ne "v$version"){
        Stage "Node: downloading exact v$version (installed=$installed)"
        $name="node-v$version-win-x64"
        $base="https://nodejs.org/dist/v$version"
        $stage=Join-Path $env:DBM_DEPENDENCIES ([guid]::NewGuid().ToString())
        New-Item -ItemType Directory -Path $stage|Out-Null
        try{
            $archive=Join-Path $stage "$name.zip"
            $sums=Join-Path $stage 'SHASUMS256.txt'
            Stage 'Node: fetching SHA256 list'
            Invoke-WebRequest -UseBasicParsing -TimeoutSec 90 -Uri "$base/SHASUMS256.txt" -OutFile $sums
            $lines=@(Get-Content $sums | Where-Object {$_ -match "^[a-f0-9]{64}\s+$([regex]::Escape($name+'.zip'))$"})
            if($lines.Count -ne 1){throw 'Node archive checksum unavailable'}
            $sha=($lines[0] -split '\s+')[0]
            Stage "Node: downloading and verifying v$version archive"
            Invoke-WebRequest -UseBasicParsing -TimeoutSec 300 -Uri "$base/$name.zip" -OutFile $archive
            if((Get-FileHash $archive -Algorithm SHA256).Hash -ne $sha){throw 'Node SHA256 mismatch'}
            Stage 'Node: extracting verified archive'
            Expand-Archive -LiteralPath $archive -DestinationPath $stage
            $source=Join-Path $stage $name
            if((& (Join-Path $source 'node.exe') --version) -ne "v$version" -or !(Test-Path (Join-Path $source 'npm.cmd'))){throw 'Node archive incomplete'}
            if(Test-Path $node){Move-Item -LiteralPath $node -Destination ($node+'.previous-'+[guid]::NewGuid().ToString())}
            Move-Item -LiteralPath $source -Destination $node
        }finally{Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue}
    }else{Stage "Node v${version}: cache or PATH hit; no download"}
}
if($env:DBM_NATIVE_TOOLS -eq 'true'){
 Stage 'CMake/Ninja: checking installed binaries and cache'
Ensure-Tool 'cmake.exe' 'cmake' 'bin\cmake.exe' 'https://github.com/Kitware/CMake/releases/download/v4.1.3/cmake-4.1.3-windows-x86_64.zip' '010d496453fdc5d11f88dbbcc0a5e54c5db7d9e04e008f516087d9d163301d89' 'cmake-4.1.3-windows-x86_64'
Ensure-Tool 'ninja.exe' 'ninja' 'ninja.exe' 'https://github.com/ninja-build/ninja/releases/download/v1.13.1/ninja-win.zip' '26a40fa8595694dec2fad4911e62d29e10525d2133c9a4230b66397774ae25bf' ''
}
Stage 'all toolchain probes completed'
