param([string]$Extra)
$ErrorActionPreference='Stop'
Get-Process -Name 'open-opgg' -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 700
$base='--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --disable-site-isolation-trials --renderer-process-limit=1 --disable-background-networking --disable-component-update --disable-breakpad --no-first-run --disable-sync --disable-extensions --js-flags=--max-old-space-size=256'
$env:OPEN_OPGG_BROWSER_ARGS = ($base + ' ' + $Extra).Trim()
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9222'
$exe='D:\Projects\open-opgg\rust\src-tauri\target\debug\open-opgg.exe'
$p=Start-Process -FilePath $exe -PassThru
Start-Sleep -Seconds 9
$root=$p.Id
$procs=Get-CimInstance Win32_Process
$ids=New-Object System.Collections.Generic.HashSet[int]; [void]$ids.Add($root)
$changed=$true
while($changed){ $changed=$false; foreach($q in $procs){ if($ids.Contains([int]$q.ParentProcessId) -and -not $ids.Contains([int]$q.ProcessId)){ [void]$ids.Add([int]$q.ProcessId); $changed=$true } } }
function CpuSum { $s=0; foreach($id in $ids){ $g=Get-Process -Id $id -ErrorAction SilentlyContinue; if($g){ $s += [double]$g.CPU } }; return $s }
function WsSum { $s=0; foreach($id in $ids){ $g=Get-Process -Id $id -ErrorAction SilentlyContinue; if($g){ $s += $g.WorkingSet64 } }; return $s }
function PfSum { $s=0; foreach($id in $ids){ $g=Get-Process -Id $id -ErrorAction SilentlyContinue; if($g){ $s += $g.PrivateMemorySize64 } }; return $s }
$c0=CpuSum; $ws=WsSum; $pf=PfSum
Start-Sleep -Seconds 10
$c1=CpuSum; $delta=$c1-$c0
"VARIANT [$Extra] cpu_pct_4cores=$([math]::Round(($delta/10/4)*100,2)) working_set_mb=$([math]::Round($ws/1MB,1)) private_mb=$([math]::Round($pf/1MB,1)) procs=$($ids.Count)"
foreach($id in $ids){ Get-Process -Id $id -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue }
