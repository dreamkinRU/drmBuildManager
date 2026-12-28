$ErrorActionPreference='Stop'
$uiaPath=Join-Path $PSScriptRoot '../native/stable-confirmation-uia.ps1'
$tokens=$null; $errors=$null
[System.Management.Automation.Language.Parser]::ParseFile($uiaPath,[ref]$tokens,[ref]$errors) | Out-Null
if($errors.Count -ne 0){throw 'Stable UIA syntax invalid'}
$uia=[IO.File]::ReadAllText($uiaPath)
if($uia.Contains('DBM_STABLE_CONFIRM_')){throw 'Stable confirmation must not depend on filtered DBM environment'}
if(!$uia.Contains('../../../stable-confirmation.json')){throw 'Stable confirmation receipt must be script-relative'}
. (Join-Path $PSScriptRoot '../native/stable-confirmation-contract.ps1')
$source='d70c12f704375a051e7c41ffad03bc6a6e75d248';$version='0.1.29';$pidFixture=6684
$message='Канал Stable. Скачать и установить drmBuildManager 0.1.29 (d70c12f70437)? Приложение перезапустится. Настройки, проекты и журналы сохранятся. ZIP не требуется.'
function Window($process,$text,$accept='Установить обновление',$cancel='Отмена обновления',$index=0){
    @{Index=$index;ProcessId=$process;Nodes=@(
        @{Index=0;Name='Подтверждение обновления приложения';Button=$false;Enabled=$true},
        @{Index=1;Name=$text;Button=$false;Enabled=$true},
        @{Index=2;Name=$accept;Button=$true;Enabled=$true},
        @{Index=3;Name=$cancel;Button=$true;Enabled=$true}
    )}
}
function Select-Fixture($windows){Find-StableConfirmation -Windows $windows -AppPid $pidFixture -ExpectedVersion $version -ExpectedSource $source}
$good=Window $pidFixture $message
$t=Select-Fixture @($good)
if($null -eq $t -or $t.acceptIndex -ne 2 -or $t.cancelIndex -ne 3){throw 'Exact observed dialog must be accepted'}
$cases=@(
    @{name='foreign process';windows=@((Window 99 $message))},
    @{name='wrong version';windows=@((Window $pidFixture ($message.Replace('0.1.29','0.1.28'))))},
    @{name='wrong source';windows=@((Window $pidFixture ($message.Replace('d70c12f70437','111111111111'))))},
    @{name='Preview';windows=@((Window $pidFixture ($message.Replace('Stable','Preview')) 'Перейти на Preview'))},
    @{name='generic legacy button';windows=@((Window $pidFixture $message 'Установить' 'Отмена'))},
    @{name='ambiguous owned window';windows=@($good,(Window $pidFixture $message 'Установить обновление' 'Отмена обновления' 1))},
    @{name='disabled affirmative';windows=@(@{Index=0;ProcessId=$pidFixture;Nodes=@($good.Nodes[0],$good.Nodes[1],@{Index=2;Name='Установить обновление';Button=$true;Enabled=$false},$good.Nodes[3])})},
    @{name='missing title';windows=@(@{Index=0;ProcessId=$pidFixture;Nodes=@($good.Nodes[1],$good.Nodes[2],$good.Nodes[3])})}
)
foreach($case in $cases){if($null -ne (Select-Fixture $case.windows)){throw "Unsafe confirmation: $($case.name)"}}
Write-Output 'Stable confirmation contract PASS: 1 exact logged dialog, 8 rejected variants'
