param([ValidateSet('snapshot','click','confirm')][string]$Action,[int]$AppPid)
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
# Never accept a generic confirmation without matching the release and channel.
foreach($window in $windows){
    if(!(Enabled $window)){ continue }
    $nodes=@(Nodes $window)
    $names=@($nodes|ForEach-Object { Name $_ })
    $text=$names -join ' '
    if($text -notmatch '0\.1\.4' -or $text -notmatch 'Preview' -or $text -notmatch 'Скачать и установить'){ continue }
    $ok=@($nodes | Where-Object { (Button $_) -and (Enabled $_) -and (Name $_) -match '^(OK|ОК|Да|Yes|Ок|Подтвердить)$' })
    if($ok.Count -eq 1){ InvokeButton $ok[0]; '{"confirmed":true}'; exit }
}
'{"confirmed":false}'
