$ErrorActionPreference='Stop'
Get-Process -Name 'open-opgg' -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 700
$env:OPEN_OPGG_HEADLESS='1'
$env:OPEN_OPGG_BROWSER_ARGS='--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --disable-site-isolation-trials --renderer-process-limit=1 --disable-background-networking --disable-component-update --disable-breakpad --no-first-run --disable-sync --disable-extensions --js-flags=--max-old-space-size=256 --disable-backgrounding-occluded-windows --disable-renderer-backgrounding'
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9222'
$exe='D:\Projects\open-opgg\rust\src-tauri\target\release\open-opgg.exe'
$p=Start-Process -FilePath $exe -PassThru
Start-Sleep -Seconds 9
"PID=$($p.Id)"
"--- pages ---"
(Invoke-WebRequest -Uri 'http://127.0.0.1:9222/json' -UseBasicParsing).Content | ConvertFrom-Json | ForEach-Object { $_.title + ' | ' + $_.url }
"--- system-info ---"
node D:\Projects\open-opgg\rust\tools\cdp-call.mjs D:\Projects\open-opgg\rust\tools\call-system.json
"--- overlay enable (lazy, no page) ---"
node D:\Projects\open-opgg\rust\tools\cdp-call.mjs D:\Projects\open-opgg\rust\tools\call-overlay-on.json
Start-Sleep -Seconds 2
(Invoke-WebRequest -Uri 'http://127.0.0.1:9222/json' -UseBasicParsing).Content | ConvertFrom-Json | ForEach-Object { $_.title + ' | ' + $_.url }
"--- overlay toggle (show) ---"
node D:\Projects\open-opgg\rust\tools\cdp-call.mjs D:\Projects\open-opgg\rust\tools\call-overlay-toggle.json
Start-Sleep -Seconds 4
(Invoke-WebRequest -Uri 'http://127.0.0.1:9222/json' -UseBasicParsing).Content | ConvertFrom-Json | ForEach-Object { $_.title + ' | ' + $_.url }
"--- overlay DOM ---"
node D:\Projects\open-opgg\rust\tools\cdp-overlay-eval.mjs "JSON.stringify({h:location.hash,rootLen:(document.getElementById('root')||{}).innerHTML?document.getElementById('root').innerHTML.length:0})"
"--- overlay HUD mock (official panels + Augment cards) ---"
node D:\Projects\open-opgg\rust\tools\cdp-overlay-eval.mjs @D:\Projects\open-opgg\rust\tools\overlay-mock.js
Start-Sleep -Seconds 3
$hud = node D:\Projects\open-opgg\rust\tools\cdp-overlay-eval.mjs @D:\Projects\open-opgg\rust\tools\overlay-assert.js
$hud
if ($hud -notmatch "Titan's Resolve") { throw "overlay HUD did not render the mock augment cards" }
"--- overlay off ---"
node D:\Projects\open-opgg\rust\tools\cdp-call.mjs D:\Projects\open-opgg\rust\tools\call-overlay-off.json
"--- memory ---"
$procs=Get-CimInstance Win32_Process
$ids=New-Object System.Collections.Generic.HashSet[int]; [void]$ids.Add($p.Id)
$changed=$true
while($changed){ $changed=$false; foreach($q in $procs){ if($ids.Contains([int]$q.ParentProcessId) -and -not $ids.Contains([int]$q.ProcessId)){ [void]$ids.Add([int]$q.ProcessId); $changed=$true } } }
$ws=0; foreach($id in $ids){ $g=Get-Process -Id $id -ErrorAction SilentlyContinue; if($g){ $ws += $g.WorkingSet64 } }
"working_set_mb=$([math]::Round($ws/1MB,1)) procs=$($ids.Count)"
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
