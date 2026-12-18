$ErrorActionPreference='Stop'
$root=$env:DBM_DEPENDENCIES
$name='libclang-18.1.1'
$dest=Join-Path $root $name
if(Test-Path (Join-Path $dest 'clang\native\libclang.dll')){exit 0}
$stage=Join-Path $root ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $stage | Out-Null
try {
 $archive=Join-Path $stage 'libclang.zip'
 [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
 $ProgressPreference='SilentlyContinue'
 Invoke-WebRequest -UseBasicParsing -Uri 'https://files.pythonhosted.org/packages/0b/2d/3f480b1e1d31eb3d6de5e3ef641954e5c67430d5ac93b7fa7e07589576c7/libclang-18.1.1-py2.py3-none-win_amd64.whl' -OutFile $archive
 if((Get-FileHash -Algorithm SHA256 $archive).Hash -ne '4dd2d3b82fab35e2bf9ca717d7b63ac990a3519c7e312f19fa8e86dcc712f7fb'){throw 'libclang SHA256 mismatch'}
 $source=Join-Path $stage 'out'
 Expand-Archive -LiteralPath $archive -DestinationPath $source
 $dll=Get-ChildItem -LiteralPath $source -Recurse -File | Where-Object {$_.Name -in @('libclang.dll','clang.dll')} | Select-Object -First 1
 if(!$dll){throw ('Compact archive missing clang DLL; files: '+((Get-ChildItem -LiteralPath $source -Recurse -File | Select-Object -ExpandProperty Name) -join ', '))}
 Write-Output ("Found clang library: "+$dll.FullName)
 $normalized=Join-Path $stage 'normalized'
 $native=Join-Path $normalized 'clang\native'
 New-Item -ItemType Directory -Path $native -Force | Out-Null
 Copy-Item -Path (Join-Path $dll.DirectoryName '*') -Destination $native -Recurse -Force
 if($dll.Name -eq 'clang.dll'){Copy-Item -LiteralPath (Join-Path $native 'clang.dll') -Destination (Join-Path $native 'libclang.dll')}
 $source=$normalized
 if(Test-Path $dest){Move-Item -LiteralPath $dest -Destination ($dest+'.incomplete-'+[guid]::NewGuid().ToString())}
 Move-Item -LiteralPath $source -Destination $dest
 Write-Output 'Compact libclang ready'
} finally {Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue}
$lib=Join-Path $dest 'clang\native\libclang.dll'
if(!(Test-Path $lib)){throw 'Normalized DLL missing'}
$env:LIBCLANG_PATH=Split-Path $lib
Write-Host "Compact DLL verified: $lib"
"LIBCLANG_PATH=$env:LIBCLANG_PATH" | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
