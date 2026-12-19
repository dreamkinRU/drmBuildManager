$ErrorActionPreference = 'Stop'
$url = $env:DBM_UPDATE_URL
$path = $env:DBM_UPDATE_PATH
$prefix = 'https://github.com/dreamkinRU/drmBuildManager/releases/download/latest/'
if ([string]::IsNullOrWhiteSpace($url) -or !$url.StartsWith($prefix, [StringComparison]::Ordinal)) { throw 'Update URL is outside the fixed channel' }
if ([string]::IsNullOrWhiteSpace($path)) { throw 'Update destination is missing' }
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$partial = $path + '.part'
try {
    Invoke-WebRequest -Uri $url -OutFile $partial -UseBasicParsing -TimeoutSec 120
    Move-Item -LiteralPath $partial -Destination $path -Force
} finally {
    Remove-Item -LiteralPath $partial -Force -ErrorAction SilentlyContinue
}
