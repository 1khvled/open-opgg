param([string]$Exe = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
if (-not $Exe) { $Exe = Join-Path $root 'rust\src-tauri\target\release\open-opgg.exe' }
$app = $null; $server = $null; $form = $null; $notepad = $null
$title = 'OpenOPGGTestGame'
$lock = Join-Path $env:TEMP 'opencode\prodpath-lock.txt'
$shell = New-Object -ComObject WScript.Shell

Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public class FG2 {
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lp);
  public delegate bool EnumProc(IntPtr h, IntPtr lp);
  public static IntPtr FindByTitle(string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, lp) => {
      var sb = new StringBuilder(512);
      GetWindowText(h, sb, 512);
      if (sb.ToString() == title) { found = h; return false; }
      return true;
    }, IntPtr.Zero);
    return found;
  }
}
'@

function Stop-Tree($rootId) {
  if (-not $rootId) { return }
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

try {
  Get-Process -Name 'open-opgg' -ErrorAction SilentlyContinue | Stop-Process -Force
  Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'mock-lcu\\server.mjs' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  Get-Process -Name 'powershell' -ErrorAction SilentlyContinue | Where-Object { $_.MainWindowTitle -eq $title } | Stop-Process -Force -ErrorAction SilentlyContinue
  Get-Process -Name 'notepad' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
  for ($i = 0; $i -lt 20; $i += 1) {
    try { Invoke-WebRequest 'http://127.0.0.1:9222/json' -UseBasicParsing -TimeoutSec 1 | Out-Null; Start-Sleep -Milliseconds 500 } catch { break }
  }

  $env:MOCK_PHASE = 'InProgress'; $env:MOCK_QUEUE = '2400'; $env:MOCK_MAP = 'KIWI'; $env:MOCK_LCU_PORT = '29999'; $env:MOCK_LEVEL = '3'; $env:MOCK_DEAD = 'false'; $env:MOCK_LOCALE = 'en_US'
  $server = Start-Process -FilePath node -ArgumentList (Join-Path $root 'rust\tools\mock-lcu\server.mjs') -PassThru
  Start-Sleep -Seconds 2
  Set-Content $lock 'mock:1234:29999:token:https' -NoNewline

  $env:MAYHEM_TEST_FRAME = 'real'
  $form = Start-Process powershell.exe -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File',(Join-Path $PSScriptRoot 'show-ocr-test-window.ps1'),'-Title',$title -PassThru
  Start-Sleep -Seconds 2
  $fake = [FG2]::FindByTitle($title)
  if ($fake -eq [IntPtr]::Zero) { throw 'fake game window not found' }
  [void]$shell.AppActivate($form.Id)
  Start-Sleep -Seconds 1

  $env:OPEN_OPGG_LCU_LOCKFILE = $lock
  $env:OPEN_OPGG_LIVE_URL = 'https://127.0.0.1:29999/liveclientdata/allgamedata'
  Remove-Item Env:OPEN_OPGG_HEADLESS -ErrorAction SilentlyContinue
  Remove-Item Env:OPEN_OPGG_MAYHEM_TEST_WINDOW -ErrorAction SilentlyContinue
  Remove-Item Env:OPEN_OPGG_MAYHEM_TEST_HOOK -ErrorAction SilentlyContinue
  $env:OPEN_OPGG_LEAGUE_TITLE = $title
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
  $app = Start-Process -FilePath $Exe -PassThru

  $overlayReady = $false
  for ($i = 0; $i -lt 45; $i += 1) {
    Start-Sleep -Seconds 1
    if (-not (Get-Process -Id $app.Id -ErrorAction SilentlyContinue)) { throw 'app exited before the overlay appeared' }
    try {
      $pages = (Invoke-WebRequest 'http://127.0.0.1:9222/json' -UseBasicParsing).Content | ConvertFrom-Json
      if ($pages | Where-Object { $_.url -match 'overlay/index.html' }) { $overlayReady = $true; break }
    } catch {}
  }
  if (-not $overlayReady) { throw 'overlay did not auto-show on the fake game window' }
  [void]$shell.AppActivate($form.Id)
  Start-Sleep -Seconds 2

  $last = $null
  for ($i = 0; $i -lt 30; $i += 1) {
    Start-Sleep -Seconds 1
    $diagRaw = node (Join-Path $PSScriptRoot 'cdp-call.mjs') (Join-Path $PSScriptRoot 'call-mayhem-diagnostics.json')
    $diag = $diagRaw | ConvertFrom-Json
    $entries = @($diag.entries | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.event -eq 'ocr' })
    $last = $entries | Where-Object { $_.source -eq 'bitblt' -and $_.published -eq $true } | Select-Object -Last 1
    if ($last) { break }
  }
  $last | ConvertTo-Json -Compress
  if (-not $last) { throw 'production BitBlt capture never published' }
  if (@($last.hits).Count -ne 3) { throw 'production capture did not publish three cards' }
  'PRODUCTION_CAPTURE_OK'

  $hud = node (Join-Path $PSScriptRoot 'cdp-overlay-eval.mjs') ('@' + (Join-Path $PSScriptRoot 'overlay-assert.js'))
  $hud
  if ($hud -notmatch '"cards":true') { throw 'HUD cards missing after production capture' }
  'PRODUCTION_HUD_OK'

  $overlayHwnd = [FG2]::FindByTitle('OP.GG Overlay')
  if ($overlayHwnd -eq [IntPtr]::Zero -or -not [FG2]::IsWindowVisible($overlayHwnd)) { throw 'overlay not visible while the game is foreground' }
  'FOCUS_SHOW_OK'

  $notepad = Start-Process notepad -PassThru
  Start-Sleep -Seconds 1
  [void]$shell.AppActivate($notepad.Id)
  Start-Sleep -Seconds 3
  $overlayHwnd = [FG2]::FindByTitle('OP.GG Overlay')
  if ($overlayHwnd -ne [IntPtr]::Zero -and [FG2]::IsWindowVisible($overlayHwnd)) { throw 'overlay stayed visible while the game was backgrounded' }
  'FOCUS_HIDE_OK'

  [void]$shell.AppActivate($form.Id)
  Start-Sleep -Seconds 3
  $overlayHwnd = [FG2]::FindByTitle('OP.GG Overlay')
  if ($overlayHwnd -eq [IntPtr]::Zero -or -not [FG2]::IsWindowVisible($overlayHwnd)) { throw 'overlay did not return when the game was refocused' }
  'FOCUS_RETURN_OK'

  'PRODUCTION_PATH_OK'
}
finally {
  if ($app) { Stop-Tree $app.Id }
  if ($form) { Stop-Tree $form.Id }
  if ($server) { Stop-Tree $server.Id }
  if ($notepad) { Stop-Process -Id $notepad.Id -Force -ErrorAction SilentlyContinue }
  Get-Process -Name 'open-opgg' -ErrorAction SilentlyContinue | Stop-Process -Force
  Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'mock-lcu\\server.mjs' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  Get-Process -Name 'notepad' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
}
