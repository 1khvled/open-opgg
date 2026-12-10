param([string]$Exe = '', [string]$Locale = 'en_US', [switch]$Wgc, [switch]$Real)
$ErrorActionPreference = 'Stop'
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$mockDir = Join-Path $root 'rust\tools\mock-lcu'
if (-not $Exe) { $Exe = Join-Path $root 'rust\src-tauri\target\release\open-opgg.exe' }
$lock = Join-Path $env:TEMP 'opencode\mayhem-smoke-lockfile.txt'
$app = $null
$server = $null
$form = $null

function Stop-ProcessTree($rootId) {
  if (-not $rootId) { return }
  $all = Get-CimInstance Win32_Process
  $ids = New-Object System.Collections.Generic.HashSet[int]
  [void]$ids.Add([int]$rootId)
  $changed = $true
  while ($changed) {
    $changed = $false
    foreach ($proc in $all) {
      if ($ids.Contains([int]$proc.ParentProcessId) -and -not $ids.Contains([int]$proc.ProcessId)) {
        [void]$ids.Add([int]$proc.ProcessId)
        $changed = $true
      }
    }
  }
  foreach ($processId in $ids) { Stop-Process -Id $processId -Force -ErrorAction SilentlyContinue }
}

try {
  Get-Process -Name 'open-opgg' -ErrorAction SilentlyContinue | Stop-Process -Force
  Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'mock-lcu\server.mjs' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  Get-Process -Name 'powershell' -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -eq 'Mayhem OCR Test' } | Stop-Process -Force -ErrorAction SilentlyContinue
  # A previous WebView2 can keep the debug port for a moment; wait it out.
  for ($i = 0; $i -lt 20; $i += 1) {
    try { Invoke-WebRequest 'http://127.0.0.1:9222/json' -UseBasicParsing -TimeoutSec 1 | Out-Null; Start-Sleep -Milliseconds 500 } catch { break }
  }
  Remove-Item (Join-Path $mockDir 'phase.txt') -Force -ErrorAction SilentlyContinue

  $env:MOCK_PHASE = 'InProgress'
  $env:MOCK_QUEUE = '2400'
  $env:MOCK_MAP = 'KIWI'
  $env:MOCK_LCU_PORT = '29999'
  $env:MOCK_LEVEL = '3'
  $env:MOCK_DEAD = 'false'
  $env:MOCK_LOCALE = $Locale
  $env:MAYHEM_TEST_FRAME = if ($Real) { 'real' } elseif ($Locale -like 'fr*') { 'fr' } else { 'en' }
  if ($Wgc -or $Real) { $env:OPEN_OPGG_MAYHEM_FORCE_WGC = '1' } else { Remove-Item Env:OPEN_OPGG_MAYHEM_FORCE_WGC -ErrorAction SilentlyContinue }
  $server = Start-Process -FilePath node -ArgumentList (Join-Path $mockDir 'server.mjs') -PassThru
  Start-Sleep -Seconds 2

  Set-Content -Path $lock -Value 'mock:1234:29999:token:https' -NoNewline
  $form = Start-Process -FilePath powershell.exe -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File',(Join-Path $PSScriptRoot 'show-ocr-test-window.ps1') -PassThru
  Start-Sleep -Seconds 2

  $env:OPEN_OPGG_LCU_LOCKFILE = $lock
  $env:OPEN_OPGG_LIVE_URL = 'https://127.0.0.1:29999/liveclientdata/allgamedata'
  $env:OPEN_OPGG_MAYHEM_TEST_WINDOW = 'Mayhem OCR Test'
  $env:OPEN_OPGG_HEADLESS = '1'
  Remove-Item Env:OPEN_OPGG_MAYHEM_TEST_HOOK -ErrorAction SilentlyContinue
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'

  $app = Start-Process -FilePath $Exe -PassThru

  $hud = $null
  for ($i = 0; $i -lt 20; $i += 1) {
    Start-Sleep -Seconds 2
    try { $hud = node (Join-Path $PSScriptRoot 'cdp-overlay-eval.mjs') ('@' + (Join-Path $PSScriptRoot 'overlay-assert.js')) 2>$null } catch { $hud = $null }
    if ($hud -match "Titan's Resolve") { break }
  }
  $expected = if ($Real) { 'Growth Spurt' } elseif ($Locale -like 'fr*') { 'termination' } else { "Titan's Resolve" }
  if ($hud -notmatch [regex]::Escape($expected)) { throw "Mayhem OCR HUD did not render the three cards: $hud" }
  "HUD_OK $hud"

  $diagRaw = node (Join-Path $PSScriptRoot 'cdp-call.mjs') (Join-Path $PSScriptRoot 'call-mayhem-diagnostics.json')
  $diag = $null
  try { $diag = $diagRaw | ConvertFrom-Json } catch {}
  if (-not $diag -or -not $diag.entries -or $diag.entries.Count -eq 0) {
    throw "mayhem diagnostics empty: $diagRaw"
  }
  $lastDiag = $null
  try { $lastDiag = $diag.entries[-1] | ConvertFrom-Json } catch {}
  if (-not $lastDiag -or $lastDiag.event -ne 'ocr' -or -not $lastDiag.published -or -not $lastDiag.confident) {
    throw "last mayhem diagnostic is not a confident publish: $($diag.entries[-1])"
  }
  "DIAG source=$($lastDiag.source) capture_ms=$($lastDiag.capture_ms) ocr_ms=$($lastDiag.ocr_ms) total_ms=$($lastDiag.total_ms) hits=$($lastDiag.hits.Count)"

  # The skill panel needs a next ability level; level 3 with three ability
  # points makes it null. Nudge the mock to level 4 after the cards are up.
  curl.exe -s -k 'https://127.0.0.1:29999/__state?level=4' | Out-Null
  Start-Sleep -Seconds 2

  $panels = node (Join-Path $PSScriptRoot 'cdp-overlay-eval.mjs') ('@' + (Join-Path $PSScriptRoot 'overlay-panels.js'))
  "PANELS $panels"
  if ($panels -notmatch 'objets') { throw 'gold-diff panel missing' }
  if ($panels -notmatch 'Augmentation') { throw 'augment panel missing' }
  if ($panels -notmatch 'CS/Min') { throw 'benchmark panel missing' }

  $panelObject = $null
  try { $panelObject = ($panels | ConvertFrom-Json) | ConvertFrom-Json } catch {}
  if (-not $panelObject -or [int]$panelObject.itemIcons -lt 3) {
    throw "item-build panel did not render the champion's items: $panels"
  }
  if (-not $panelObject -or [int]$panelObject.skillVisible -lt 1) {
    throw "skill panel did not render a skill icon: $panels"
  }

  $procs = Get-CimInstance Win32_Process
  $ids = New-Object System.Collections.Generic.HashSet[int]
  [void]$ids.Add($app.Id)
  $changed = $true
  while ($changed) {
    $changed = $false
    foreach ($proc in $procs) {
      if ($ids.Contains([int]$proc.ParentProcessId) -and -not $ids.Contains([int]$proc.ProcessId)) {
        [void]$ids.Add([int]$proc.ProcessId)
        $changed = $true
      }
    }
  }
  $ws = 0
  foreach ($id in $ids) {
    $g = Get-Process -Id $id -ErrorAction SilentlyContinue
    if ($g) { $ws += $g.WorkingSet64 }
  }
  "WORKING_SET_MB=$([math]::Round($ws / 1MB, 1)) PROCS=$($ids.Count)"
  $shotName = if ($Real) { 'official-overlay-real.png' } elseif ($Locale -like 'fr*') { 'official-overlay-ocr-fr.png' } else { 'official-overlay-ocr.png' }
  $shot = Join-Path $root ('docs\verify\' + $shotName)
  node (Join-Path $PSScriptRoot 'cdp-screenshot.mjs') $shot

  curl.exe -s -k 'https://127.0.0.1:29999/__phase?value=EndOfGame' | Out-Null
  Start-Sleep -Seconds 6
  $pages = (Invoke-WebRequest -Uri 'http://127.0.0.1:9222/json' -UseBasicParsing).Content | ConvertFrom-Json
  if ($pages | Where-Object { $_.url -match 'overlay/index.html' }) { throw 'overlay did not auto-hide at EndOfGame' }
  'AUTO_HIDE_OK'
  $state = node (Join-Path $PSScriptRoot 'cdp-call.mjs') (Join-Path $PSScriptRoot 'call-overlay-status.json') | ConvertFrom-Json
  if ($state.visible -ne $false) { throw 'overlay status still reports visible after auto-hide' }
  'OVERLAY_STATE_OK'
  "MAYHEM_SMOKE_OK"
}
finally {
  if ($app) { Stop-ProcessTree $app.Id }
  if ($form) { Stop-ProcessTree $form.Id }
  if ($server) { Stop-ProcessTree $server.Id }
  Remove-Item $lock -Force -ErrorAction SilentlyContinue
  Remove-Item (Join-Path $mockDir 'phase.txt') -Force -ErrorAction SilentlyContinue
  Remove-Item Env:MOCK_PHASE,Env:MOCK_QUEUE,Env:MOCK_MAP,Env:MOCK_LCU_PORT,Env:MOCK_LEVEL,Env:MOCK_DEAD,Env:MOCK_LOCALE,Env:MAYHEM_TEST_FRAME,Env:OPEN_OPGG_MAYHEM_FORCE_WGC -ErrorAction SilentlyContinue
  Remove-Item Env:OPEN_OPGG_LCU_LOCKFILE,Env:OPEN_OPGG_LIVE_URL,Env:OPEN_OPGG_MAYHEM_TEST_WINDOW -ErrorAction SilentlyContinue
}
