param([ValidateSet('snapshot','click','confirm')][string]$Action,[int]$AppPid,[string]$ConsentReceipt,[string]$ExpectedVersion)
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
    if($element.TryGetCurrentPattern([System.Windows.Automation.LegacyIAccessiblePattern]::Pattern,[ref]$pattern)){ $pattern.DoDefaultAction(); return }
    throw "Accessible button has no invoke pattern: $(Name $element)"
}
$update=@($elements | Where-Object { (Button $_) -and (Name $_) -eq 'Обновить приложение' -and (Enabled $_) })
if($Action -eq 'snapshot'){
    $names=@($elements | ForEach-Object { Name $_ } | Where-Object { $_ })
    @{names=$names;updateEnabled=($update.Count -gt 0);windows=@($owned|ForEach-Object { Name $_ })} | ConvertTo-Json -Compress
    exit
}
if($Action -eq 'click'){
    if($update.Count -ne 1){ throw "Update button not accessible: $($update.Count); nodes=$(@($elements|ForEach-Object {Name $_}) -join '|')" }
    InvokeButton $update[0]
    '{"clicked":true}'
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
    if($ConsentReceipt){
        if(!$ExpectedVersion){ throw 'Expected Preview version required' }
        $expected=($text -match [regex]::Escape($ExpectedVersion)) -and ($text -match 'Перейти на Preview') -and ($text -match 'Скачать и установить')
    }
    if($ok.Count -eq 1 -and ($expected -or ($ownedWindow -and $cancel.Count -eq 1))){
        if($ConsentReceipt){
            # Persist the selected real dialog/button BEFORE invoking: WebView may destroy
            # the owner while InvokePattern is returning. This is intent evidence, not
            # installation success; the caller must independently verify the new EXE.
            $proof=@{attempted=$true;appPid=$AppPid;dialogPid=$window.Current.ProcessId;ownedWindow=$ownedWindow;exactText=$expected;expectedVersion=$ExpectedVersion;button=Name $ok[0];cancelCount=$cancel.Count;dialog=Name $window;names=$names}
            [IO.File]::WriteAllText($ConsentReceipt,($proof | ConvertTo-Json -Compress -Depth 5),[Text.UTF8Encoding]::new($false))
        }
        InvokeButton $ok[0]
        @{confirmed=$true;exactText=$expected;dialog=Name $window} | ConvertTo-Json -Compress
        exit
    }
}
@{confirmed=$false;windows=$diagnostic} | ConvertTo-Json -Compress -Depth 5
