$ErrorActionPreference='Stop'
$root=Join-Path $env:RUNNER_TEMP ('dbm-cmake-'+[guid]::NewGuid().ToString('N'))
$drive=$null
function Invoke-Checked { param([string]$Exe,[string[]]$Arguments)
  & $Exe @Arguments
  if ($LASTEXITCODE) { throw "$Exe failed: $LASTEXITCODE" }
}
try {
  New-Item -ItemType Directory -Force (Join-Path $root 'child') | Out-Null
  @'
cmake_minimum_required(VERSION 3.20)
project(outer NONE)
include(ExternalProject)
ExternalProject_Add(shader SOURCE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/child" INSTALL_COMMAND "")
'@ | Set-Content (Join-Path $root 'CMakeLists.txt')
  @'
cmake_minimum_required(VERSION 3.20)
project(shader NONE)
add_custom_target(shader ALL COMMAND ${CMAKE_COMMAND} -E touch "${CMAKE_CURRENT_BINARY_DIR}/shader.ok")
'@ | Set-Content (Join-Path $root 'child/CMakeLists.txt')
  Invoke-Checked cmake @('-S',$root,'-B',"$root/build",'-G','Ninja')
  Invoke-Checked cmake @('--build',"$root/build")
  foreach ($letter in @('Z','Y','X','W')) {
    if (!(Test-Path "${letter}:\\")) { $drive="${letter}:"; break }
  }
  if (!$drive) { throw 'No free drive' }
  Invoke-Checked subst.exe @($drive,$root)
  $alias="$drive\"
  $old=Get-Content (Join-Path $alias 'build/CMakeCache.txt') | Where-Object { $_ -like 'CMAKE_CACHEFILE_DIR:INTERNAL=*' }
  if ($old -notlike "*$($root.Replace('\','/'))*") { throw 'Original cache identity not verified' }
  Rename-Item (Join-Path $alias 'build') 'build.backup'
  Invoke-Checked cmake @('-S',$alias,'-B',(Join-Path $alias 'build'),'-G','Ninja')
  Invoke-Checked cmake @('--build',(Join-Path $alias 'build'))
  if (!(Test-Path (Join-Path $alias 'build.backup/CMakeCache.txt'))) { throw 'Backup missing' }
  if (!(Get-ChildItem (Join-Path $alias 'build') -Recurse -Filter shader.ok)) { throw 'Nested build missing' }
  Write-Host 'Real CMake/Ninja ExternalProject path migration PASS'
} finally {
  if ($drive) { & subst.exe $drive /d }
  if (Test-Path $root) { Remove-Item $root -Recurse -Force }
}
