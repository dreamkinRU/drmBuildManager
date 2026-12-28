# Только точное подтверждение Stable в принадлежащем приложению окне.
function Find-StableConfirmation {
    param([object[]]$Windows,[int]$AppPid,[string]$ExpectedVersion,[string]$ExpectedSource)
    if($AppPid -le 0 -or $ExpectedVersion -cnotmatch '^\d+\.\d+\.\d+$' -or $ExpectedSource -cnotmatch '^[a-f0-9]{40}$') {
        throw 'Invalid Stable confirmation identity'
    }
    $expected="Канал Stable. Скачать и установить drmBuildManager $ExpectedVersion ($($ExpectedSource.Substring(0,12)))? Приложение перезапустится. Настройки, проекты и журналы сохранятся. ZIP не требуется."
    $owned=@($Windows | Where-Object { $_.ProcessId -eq $AppPid })
    $acceptLabel='Установить обновление'
    $cancelLabel='Отмена обновления'
    $acceptCount=0; $cancelCount=0; $targets=@()
    foreach($window in $owned){
        $nodes=@($window.Nodes)
        $names=@($nodes | ForEach-Object {$_.Name})
        $accept=@($nodes | Where-Object { $_.Button -eq $true -and $_.Enabled -eq $true -and $_.Name -ceq $acceptLabel })
        $cancel=@($nodes | Where-Object { $_.Button -eq $true -and $_.Enabled -eq $true -and $_.Name -ceq $cancelLabel })
        $acceptCount+=$accept.Count; $cancelCount+=$cancel.Count
        if($accept.Count -eq 1 -and $cancel.Count -eq 1 -and
           @($names | Where-Object {$_ -ceq 'Подтверждение обновления приложения'}).Count -ge 1 -and
           @($names | Where-Object {$_ -ceq $expected}).Count -eq 1){
            $targets+=@{windowIndex=$window.Index;acceptIndex=$accept[0].Index;cancelIndex=$cancel[0].Index;message=$expected;acceptLabel=$acceptLabel;cancelLabel=$cancelLabel}
        }
    }
    if($targets.Count -ne 1 -or $acceptCount -ne 1 -or $cancelCount -ne 1){return $null}
    return $targets[0]
}
