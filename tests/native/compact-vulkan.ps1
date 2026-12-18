$ErrorActionPreference='Stop'
$sdk=$env:VULKAN_SDK
if(!$sdk){throw 'SDK missing'}
$dest=Join-Path (Resolve-Path portable-dist).Path 'dependencies\vulkan'
New-Item -ItemType Directory -Force "$dest\Bin","$dest\Lib","$dest\Include" | Out-Null
Copy-Item "$sdk\Include\*" "$dest\Include" -Recurse -Force
Copy-Item "$sdk\Lib\vulkan-1.lib" "$dest\Lib"
foreach($dir in @('Lib\cmake','share','cmake')){
 if(Test-Path (Join-Path $sdk $dir)){
  $target=Join-Path $dest $dir
  New-Item -ItemType Directory -Force $target | Out-Null
  Copy-Item (Join-Path (Join-Path $sdk $dir) '*') $target -Recurse -Force
 }
}
$config=Get-ChildItem $dest -Recurse -File | Where-Object Name -Match '^spirv-headers(-config|config)\.cmake
Copy-Item "$sdk\Bin\glslc.exe" "$dest\Bin"
Get-ChildItem "$sdk\Bin" -File -Filter '*.dll' | Where-Object Name -Match 'shaderc|glslang|SPIRV' | Copy-Item -Destination "$dest\Bin"
$licenses=Get-ChildItem $sdk -Directory | Where-Object Name -Match 'license'
if(!$licenses){throw 'SDK license directory missing; redistribution blocked'}
$licenses | Copy-Item -Destination $dest -Recurse -Force
& "$dest\Bin\glslc.exe" --version
if($LASTEXITCODE){throw 'Compact shader compiler failed'}
$zip=Join-Path (Resolve-Path portable-dist).Path 'compact-vulkan-win-x64.zip'
Compress-Archive -Path "$dest\*" -DestinationPath $zip -Force
$hash=(Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
@{version='1.4.363.1';sha256=$hash;bytes=(Get-Item $zip).Length} | ConvertTo-Json | Set-Content "$zip.json"
"VULKAN_SDK=$dest" | Out-File $env:GITHUB_ENV -Append -Encoding utf8
"CMAKE_PREFIX_PATH=$dest" | Out-File $env:GITHUB_ENV -Append -Encoding utf8
Write-Output "Compact Vulkan bytes: $((Get-Item $zip).Length); SHA256: $hash"
 | Select-Object -First 1
if(!$config){throw 'SPIRV-Headers CMake configuration missing'}
Write-Output "SPIRV-Headers config: $($config.FullName)"
Copy-Item "$sdk\Bin\glslc.exe" "$dest\Bin"
Get-ChildItem "$sdk\Bin" -File -Filter '*.dll' | Where-Object Name -Match 'shaderc|glslang|SPIRV' | Copy-Item -Destination "$dest\Bin"
$licenses=Get-ChildItem $sdk -Directory | Where-Object Name -Match 'license'
if(!$licenses){throw 'SDK license directory missing; redistribution blocked'}
$licenses | Copy-Item -Destination $dest -Recurse -Force
& "$dest\Bin\glslc.exe" --version
if($LASTEXITCODE){throw 'Compact shader compiler failed'}
$zip=Join-Path (Resolve-Path portable-dist).Path 'compact-vulkan-win-x64.zip'
Compress-Archive -Path "$dest\*" -DestinationPath $zip -Force
$hash=(Get-FileHash $zip -Algorithm SHA256).Hash.ToLowerInvariant()
@{version='1.4.363.1';sha256=$hash;bytes=(Get-Item $zip).Length} | ConvertTo-Json | Set-Content "$zip.json"
"VULKAN_SDK=$dest" | Out-File $env:GITHUB_ENV -Append -Encoding utf8
