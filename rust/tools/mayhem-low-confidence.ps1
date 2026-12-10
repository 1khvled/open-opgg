param([string]$Exe = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
if (-not $Exe) { $Exe = Join-Path $root 'rust\src-tauri\target\release\open-opgg.exe' }
$app = $null; $server = $null; $form = $null
try {
  Get-Process -Name 'open-opgg' -ErrorAction SilentlyContinue | Stop-Process -Force
  Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'mock-lcu\server.mjs' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  Get-Process -Name 'powershell' -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -eq 'Mayhem OCR Test' } | Stop-Process -Force
  # A previous WebView2 can keep the debug port for a moment; wait it out.
  for ($i = 0; $i -lt 20; $i += 1) {
    try { Invoke-WebRequest 'http://127.0.0.1:9222/json' -UseBasicParsing -TimeoutSec 1 | Out-Null; Start-Sleep -Milliseconds 500 } catch { break }
  }
  $mockDir = Join-Path $root 'rust\tools\mock-lcu'
  Remove-Item (Join-Path $mockDir 'phase.txt') -Force -ErrorAction SilentlyContinue
  $env:MOCK_PHASE = 'InProgress'; $env:MOCK_QUEUE = '2400'; $env:MOCK_MAP = 'KIWI'; $env:MOCK_LCU_PORT = '29999'; $env:MOCK_LEVEL = '3'; $env:MOCK_DEAD = 'false'; $env:MOCK_LOCALE = 'en_US'
  $server = Start-Process -FilePath node -ArgumentList (Join-Path $mockDir 'server.mjs') -PassThru
  Start-Sleep -Seconds 2
  $lock = Join-Path $env:TEMP 'opencode\lowconf-lock.txt'
  Set-Content $lock 'mock:1234:29999:token:https' -NoNewline
  $env:MAYHEM_TEST_FRAME = 'two'
  $form = Start-Process powershell.exe -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File',(Join-Path $PSScriptRoot 'show-ocr-test-window.ps1') -PassThru
  Start-Sleep -Seconds 2
  $env:OPEN_OPGG_LCU_LOCKFILE = $lock
  $env:OPEN_OPGG_LIVE_URL = 'https://127.0.0.1:29999/liveclientdata/allgamedata'
  $env:OPEN_OPGG_HEADLESS = '1'
  $env:OPEN_OPGG_MAYHEM_TEST_WINDOW = 'Mayhem OCR Test'
  Remove-Item Env:OPEN_OPGG_MAYHEM_FORCE_WGC -ErrorAction SilentlyContinue
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
  $phase = curl.exe -s -k -u 'riot:token' 'https://127.0.0.1:29999/lol-gameflow/v1/gameflow-phase'
  "MOCK_PHASE=$phase"
  if ($phase -notmatch 'InProgress') { throw 'mock LCU did not start in InProgress' }

  $app = Start-Process -FilePath $Exe -PassThru
  $overlayReady = $false
  for ($i = 0; $i -lt 30; $i += 1) {
    Start-Sleep -Seconds 1
    if (-not (Get-Process -Id $app.Id -ErrorAction SilentlyContinue)) { throw 'app exited before the overlay appeared' }
    try {
      $pages = (Invoke-WebRequest 'http://127.0.0.1:9222/json' -UseBasicParsing).Content | ConvertFrom-Json
      if ($pages | Where-Object { $_.url -match 'overlay/index.html' }) { $overlayReady = $true; break }
    } catch {}
  }
  if (-not $overlayReady) { throw 'overlay did not auto-show' }
  Start-Sleep -Seconds 4

  $last = $null
  $attempts = @()
  for ($i = 0; $i -lt 15; $i += 1) {
    Start-Sleep -Seconds 1
    $diagRaw = node (Join-Path $PSScriptRoot 'cdp-call.mjs') (Join-Path $PSScriptRoot 'call-mayhem-diagnostics.json')
    $diag = $diagRaw | ConvertFrom-Json
    $attempts = @($diag.entries | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.event -eq 'ocr' })
    $last = $attempts | Where-Object { $_.published -eq $false -and $_.reason -eq 'fewer-than-3' } | Select-Object -Last 1
    if ($last) { break }
  }
  $last | ConvertTo-Json -Compress
  if (-not $last) { throw 'low-confidence attempt was not rejected correctly' }
  $hud = node (Join-Path $PSScriptRoot 'cdp-overlay-eval.mjs') ('@' + (Join-Path $PSScriptRoot 'overlay-assert.js'))
  $hud
  if ($hud -match '"cards":true') { throw 'two-card frame wrongly published augment cards' }
  $framed = $attempts | Where-Object { $_.frame -and (Test-Path $_.frame) } | Select-Object -Last 1
  if (-not $framed) { throw 'failure crop was not saved' }
  'LOW_CONFIDENCE_OK'

  curl.exe -s -k 'https://127.0.0.1:29999/__phase?value=EndOfGame' | Out-Null
  Start-Sleep -Seconds 5
  $pages = (Invoke-WebRequest 'http://127.0.0.1:9222/json' -UseBasicParsing).Content | ConvertFrom-Json
  if ($pages | Where-Object { $_.url -match 'overlay/index.html' }) { throw 'overlay did not auto-hide' }
  'AUTO_HIDE_OK'
  $state = node (Join-Path $PSScriptRoot 'cdp-call.mjs') (Join-Path $PSScriptRoot 'call-overlay-status.json') | ConvertFrom-Json
  if ($state.visible -ne $false) { throw 'overlay status still reports visible after auto-hide' }
  'OVERLAY_STATE_OK'
}
finally {
  foreach ($rootId in @($app.Id, $form.Id, $server.Id)) {
    if (-not $rootId) { continue }
    $all = Get-CimInstance Win32_Process
    $ids = New-Object System.Collections.Generic.HashSet[int]
    [void]$ids.Add([int]$rootId)
    $changed = $true
    while ($changed) {
      $changed = $false
      foreach ($proc in $all) {
        if ($ids.Contains([int]$proc.ParentProcessId) -and -not $ids.Contains([int]$proc.ProcessId)) {
          [void]$ids.Add([int]$proc.ProcessId); $changed = $true
        }
      }
    }
    foreach ($processId in $ids) { Stop-Process -Id $processId -Force -ErrorAction SilentlyContinue }
  }
  Remove-Item (Join-Path $root 'rust\tools\mock-lcu\phase.txt') -Force -ErrorAction SilentlyContinue
  Remove-Item (Join-Path $env:TEMP 'opencode\lowconf-lock.txt') -Force -ErrorAction SilentlyContinue
  Remove-Item Env:MOCK_PHASE,Env:MOCK_QUEUE,Env:MOCK_MAP,Env:MOCK_LCU_PORT,Env:MOCK_LEVEL,Env:MOCK_DEAD,Env:MOCK_LOCALE,Env:MAYHEM_TEST_FRAME -ErrorAction SilentlyContinue
}
