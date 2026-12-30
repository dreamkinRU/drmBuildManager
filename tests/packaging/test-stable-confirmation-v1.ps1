$ErrorActionPreference='Stop'
# Retain the proven old dialog contract and parse the neutral wrapper.
& (Join-Path $PSScriptRoot 'test-stable-confirmation.ps1')
$path=Join-Path $PSScriptRoot '../native/stable-confirmation-v1-uia.ps1'
$tokens=$null; $errors=$null
[System.Management.Automation.Language.Parser]::ParseFile($path,[ref]$tokens,[ref]$errors)|Out-Null
if($errors.Count){throw 'Stable v1 UIA syntax error'}
$script=[IO.File]::ReadAllText($path)
if(!$script.Contains('stable-confirmation-input.json') -or !$script.Contains('../../../stable-confirmation.json') -or !$script.Contains("'ready'") -or $script.Contains('DBM_STABLE_CONFIRM_')) {throw 'Stable v1 wrapper not bound to local pin or ready action'}
$plan=Get-Content (Join-Path $PSScriptRoot '../../release/stable-preflight-0138.json') -Raw | ConvertFrom-Json
. (Join-Path $PSScriptRoot '../native/stable-confirmation-contract.ps1')
$c=$plan.receipt.candidate
$version=$c.version;$source=$c.sourceSha;$process=6874
$message="Канал Stable. Скачать и установить drmBuildManager $version ($($source.Substring(0,12)))? Приложение перезапустится. Настройки, проекты и журналы сохранятся. ZIP не требуется."
$nodes=@(
  @{Index=0;Name='Подтверждение обновления приложения';Button=$false;Enabled=$true},
  @{Index=1;Name=$message;Button=$false;Enabled=$true},
  @{Index=2;Name='Установить обновление';Button=$true;Enabled=$true},
  @{Index=3;Name='Отмена обновления';Button=$true;Enabled=$true}
)
$w=@{Index=0;ProcessId=$process;Nodes=$nodes}
if($null -eq (Find-StableConfirmation -Windows @($w) -AppPid $process -ExpectedVersion $version -ExpectedSource $source)){throw 'Exact current Stable dialog rejected'}
$nodes[1].Name=$message.Replace($source.Substring(0,12),'000000000000')
if($null -ne (Find-StableConfirmation -Windows @($w) -AppPid $process -ExpectedVersion $version -ExpectedSource $source)){throw 'Foreign SHA accepted'}
Write-Output 'Stable v1 current candidate consent contract PASS'
