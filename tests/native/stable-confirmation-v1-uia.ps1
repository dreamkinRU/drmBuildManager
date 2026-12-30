param([ValidateSet('snapshot','click','confirm')][string]$Action,[int]$AppPid)
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
# Snapshot and initial click are byte-identical to the accepted source helper.
if($Action -ne 'confirm'){
    # In current Builder releases the update button is in the collapsible menu.
    # The accepted source helper's ready action opens it when necessary.
    $originalAction=if($Action -eq 'snapshot'){'ready'}else{$Action}
    & (Join-Path $PSScriptRoot 'preview-uia-original.ps1') -Action $originalAction -AppPid $AppPid
    return
}
. (Join-Path $PSScriptRoot 'stable-confirmation-contract.ps1')
$inputPath=Join-Path $PSScriptRoot 'stable-confirmation-input.json'
$pin=Get-Content -LiteralPath $inputPath -Raw | ConvertFrom-Json
$version=[string]$pin.version; $source=[string]$pin.sourceSha
if($version -cnotmatch '^\d+\.\d+\.\d+$' -or $source -cnotmatch '^[a-f0-9]{40}$'){throw 'Invalid pinned Stable confirmation inputs'}
$receipt=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../../stable-confirmation.json'))
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root=[System.Windows.Automation.AutomationElement]::RootElement
$children=[System.Windows.Automation.TreeScope]::Children
$descendants=[System.Windows.Automation.TreeScope]::Descendants
$all=[System.Windows.Automation.Condition]::TrueCondition
function Name($element){try {$element.Current.Name}catch{''}}
function Button($element){try {$element.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button}catch{$false}}
function Enabled($element){try {$element.Current.IsEnabled}catch{$false}}
function InvokeButton($element){
    $pattern=$null
    if($element.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern,[ref]$pattern)){$pattern.Invoke();return}
    if($element.TryGetCurrentPattern([System.Windows.Automation.LegacyIAccessiblePattern]::Pattern,[ref]$pattern)){$pattern.DoDefaultAction();return}
    throw 'Stable confirmation button has no invoke pattern'
}
$windows=@($root.FindAll($children,$all) | Where-Object {$_.Current.ProcessId -eq $AppPid})
$rawNodes=@{}; $normalized=@()
for($i=0;$i -lt $windows.Count;$i++){
    $w=$windows[$i]
    $nodes=@($w; foreach($e in $w.FindAll($descendants,$all)){$e})
    $rawNodes[$i]=$nodes
    $view=@(for($j=0;$j -lt $nodes.Count;$j++){
        @{Index=$j;Name=(Name $nodes[$j]);Button=(Button $nodes[$j]);Enabled=(Enabled $nodes[$j])}
    })
    $normalized+=@{Index=$i;ProcessId=$w.Current.ProcessId;Nodes=$view}
}
$target=Find-StableConfirmation -Windows $normalized -AppPid $AppPid -ExpectedVersion $version -ExpectedSource $source
if($null -eq $target){
    @{confirmed=$false;windows=@($normalized|ForEach-Object {@{pid=$_.ProcessId;names=@($_.Nodes|ForEach-Object {$_.Name}|Where-Object {$_});buttons=@($_.Nodes|Where-Object {$_.Button -and $_.Enabled}|ForEach-Object {$_.Name})}})} | ConvertTo-Json -Compress -Depth 6
    exit
}
$window=$windows[$target.windowIndex];$accept=$rawNodes[$target.windowIndex][$target.acceptIndex];$cancel=$rawNodes[$target.windowIndex][$target.cancelIndex]
if($window.Current.ProcessId -ne $AppPid -or !(Button $accept) -or !(Enabled $accept) -or (Name $accept) -cne $target.acceptLabel -or !(Button $cancel) -or !(Enabled $cancel) -or (Name $cancel) -cne $target.cancelLabel){throw 'Stable dialog changed before confirmation'}
$proof=@{attempted=$true;appPid=$AppPid;dialogPid=$window.Current.ProcessId;ownedWindow=$true;exactText=$true;expectedVersion=$version;expectedSource=$source;channel='Stable';dialog='Подтверждение обновления приложения';message=$target.message;button=$target.acceptLabel;cancelButton=$target.cancelLabel;cancelCount=1;controlledDom=$true}
[IO.File]::WriteAllText($receipt,($proof | ConvertTo-Json -Compress -Depth 5),[Text.UTF8Encoding]::new($false))
InvokeButton $accept
'{"confirmed":true}'
