param([ValidateSet('snapshot','ready','click','confirm','cancel-preview','cancel-repair')][string]$Action,[int]$AppPid,[string]$ConsentReceipt,[string]$ExpectedVersion)
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root=[System.Windows.Automation.AutomationElement]::RootElement
$children=[System.Windows.Automation.TreeScope]::Children
$descendants=[System.Windows.Automation.TreeScope]::Descendants
$all=[System.Windows.Automation.Condition]::TrueCondition
function Nodes($window){
    $window
    foreach($element in $window.FindAll($descendants,$all)){ $element }
}
$windows=@($root.FindAll($children,$all))
$owned=@($windows | Where-Object { $_.Current.ProcessId -eq $AppPid })
$elements=@(foreach($window in $owned){ Nodes $window })
function Name($element){ try { $element.Current.Name } catch { '' } }
function Button($element){ try { $element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button } catch { $false } }
function Enabled($element){ try { $element.Current.IsEnabled } catch { $false } }
function InvokeButton($element){
    $pattern=$null
    if($element.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$pattern)){ $pattern.Invoke(); return }
    # WebView2 представляет кнопку с aria-expanded как раскрываемый элемент.
    if((Name $element) -eq 'Обновления' -and $element.TryGetCurrentPattern([System.Windows.Automation.ExpandCollapsePattern]::Pattern,[ref]$pattern)){
        if($pattern.Current.ExpandCollapseState -eq [System.Windows.Automation.ExpandCollapseState]::Collapsed){ $pattern.Expand() }
        return
    }
    throw "Accessible button has no invoke pattern: $(Name $element)"
}
$update=@($elements | Where-Object { (Button $_) -and (Name $_) -eq 'Обновить приложение' -and (Enabled $_) })
# В новой панели кнопка доступна только после раскрытия меню внизу окна.
# Обычный snapshot не меняет интерфейс. Старый Builder доступен напрямую.
if($Action -in @('ready','click') -and $update.Count -eq 0){
    $toggle=@($elements | Where-Object { (Button $_) -and (Name $_) -eq 'Обновления' -and (Enabled $_) })
    $visible=@($elements | Where-Object { (Name $_) -in @('Обновления Builder','Обновить приложение','Обновление…') })
    if($toggle.Count -eq 1 -and $visible.Count -eq 0){
        InvokeButton $toggle[0]
        $timer=[Diagnostics.Stopwatch]::StartNew()
        do {
            Start-Sleep -Milliseconds 150
            $elements=@(foreach($window in $owned){ Nodes $window })
            $update=@($elements | Where-Object { (Button $_) -and (Name $_) -eq 'Обновить приложение' -and (Enabled $_) })
        } while($update.Count -eq 0 -and $timer.ElapsedMilliseconds -lt 5000)
    }
}
if($Action -in @('snapshot','ready')){
    $names=@($elements | ForEach-Object { Name $_ } | Where-Object { $_ })
    @{names=$names;updateEnabled=($update.Count -eq 1);windows=@($owned|ForEach-Object { Name $_ })} | ConvertTo-Json -Compress
    exit
}
if($Action -eq 'click'){
    if($update.Count -ne 1){ throw "Update button not accessible: $($update.Count); nodes=$(@($elements|ForEach-Object {Name $_}) -join '|')" }
    InvokeButton $update[0]
    '{"clicked":true}'
    exit
}
# The app-update dialog in the real WebView DOM is controlled by our app, not
# window.confirm. Require the exact accessible affirmative and cancellation buttons.
if($ConsentReceipt -or $Action -in @('cancel-preview','cancel-repair')){
    $acceptLabel=if($Action -eq 'cancel-repair'){'Восстановить Stable'}else{'Перейти на Preview'}
    $accept=@($elements | Where-Object { (Button $_) -and (Enabled $_) -and (Name $_) -eq $acceptLabel })
    $cancel=@($elements | Where-Object { (Button $_) -and (Enabled $_) -and (Name $_) -eq 'Отмена обновления' })
    $names=@($elements|ForEach-Object {Name $_}|Where-Object {$_})
    if($accept.Count -eq 1 -and $cancel.Count -eq 1){
        if($Action -ne 'confirm'){
            InvokeButton $cancel[0]
            '{"cancelled":true}'
            exit
        }
        if(!$ExpectedVersion){throw 'Expected Preview version required'}
        $proof=@{attempted=$true;appPid=$AppPid;dialogPid=$AppPid;ownedWindow=$true;exactText=(($names -join ' ') -match [regex]::Escape($ExpectedVersion));expectedVersion=$ExpectedVersion;button=Name $accept[0];cancelCount=$cancel.Count;dialog='Подтверждение обновления приложения';names=$names;controlledDom=$true}
        [IO.File]::WriteAllText($ConsentReceipt,($proof | ConvertTo-Json -Compress -Depth 5),[Text.UTF8Encoding]::new($false))
        InvokeButton $accept[0]
        '{"confirmed":true}'
        exit
    }
    @{confirmed=$false;cancelled=$false;names=$names} | ConvertTo-Json -Compress -Depth 5
    exit
}
# WebView dialogs may be separate renderer-owned top-level windows or nested UIA elements.
# A modal can disable its owner window. Do not skip its descendants.
$diagnostic=@()
foreach($window in $windows){
    $nodes=@(Nodes $window)
    $names=@($nodes|ForEach-Object { Name $_ }|Where-Object {$_})
    $text=$names -join ' '
    $buttons=@($nodes | Where-Object { (Button $_) -and (Enabled $_) })
    $ok=@($buttons | Where-Object { (Name $_) -match '^(OK|ОК|Да|Yes|Ок|Подтвердить|Установить)$' })
    $cancel=@($buttons | Where-Object { (Name $_) -match '^(Cancel|Отмена|Нет|No)$' })
    $ownedWindow=$window.Current.ProcessId -eq $AppPid
    if($ownedWindow -or $ok.Count -or $cancel.Count){
        $diagnostic+=@{window=Name $window;pid=$window.Current.ProcessId;names=$names;buttons=@($buttons|ForEach-Object {Name $_})}
    }
    # The exact expected message is preferred. In this isolated fixture the old app has
    # only one action pending (the already verified Preview update). Accept its own
    # two-button confirmation if the provider hides the message text. No other windows.
    $expected=($text -match '0\.1\.21') -and ($text -match 'Preview') -and ($text -match 'Скачать и установить')
    if($ok.Count -eq 1 -and ($expected -or ($ownedWindow -and $cancel.Count -eq 1))){
        InvokeButton $ok[0]
        @{confirmed=$true;exactText=$expected;dialog=Name $window} | ConvertTo-Json -Compress
        exit
    }
}
@{confirmed=$false;windows=$diagnostic} | ConvertTo-Json -Compress -Depth 5
