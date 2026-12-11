param([string]$Exe = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
if (-not $Exe) { $Exe = Join-Path $root 'rust\src-tauri\target\release\open-opgg.exe' }
$app = $null; $server = $null; $form = $null
$title = 'OpenOPGGTestGame'
$lock = Join-Path $env:TEMP 'opencode\focus-lock.txt'
$flag = Join-Path $env:TEMP 'opencode\focus-flag.txt'

Add-Type @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public class FGV {
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lp);
  public delegate bool EnumProc(IntPtr h, IntPtr lp);
  public static IntPtr Find(string title) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, lp) => { var sb = new StringBuilder(512); GetWindowText(h, sb, 512); if (sb.ToString() == title) { found = h; return false; } return true; }, IntPtr.Zero);
    return found;
  }
}
'@

function OverlayVisible {
  $h = [FGV]::Find('OP.GG Overlay')
  if ($h -eq [IntPtr]::Zero) { return $false }
  return [FGV]::IsWindowVisible($h)
}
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
  for ($i = 0; $i -lt 20; $i += 1) {
    try { Invoke-WebRequest 'http://127.0.0.1:9222/json' -UseBasicParsing -TimeoutSec 1 | Out-Null; Start-Sleep -Milliseconds 500 } catch { break }
  }
  Remove-Item $flag -Force -ErrorAction SilentlyContinue

  $env:MOCK_PHASE = 'InProgress'; $env:MOCK_QUEUE = '2400'; $env:MOCK_MAP = 'KIWI'; $env:MOCK_LCU_PORT = '29999'; $env:MOCK_LEVEL = '0'; $env:MOCK_DEAD = 'false'; $env:MOCK_LOCALE = 'en_US'
  $server = Start-Process -FilePath node -ArgumentList (Join-Path $root 'rust\tools\mock-lcu\server.mjs') -PassThru
  Start-Sleep -Seconds 2
  Set-Content $lock 'mock:1234:29999:token:https' -NoNewline
  $env:MAYHEM_TEST_FRAME = 'real'
  $form = Start-Process powershell.exe -ArgumentList '-NoProfile','-ExecutionPolicy','Bypass','-File',(Join-Path $PSScriptRoot 'show-ocr-test-window.ps1'),'-Title',$title -PassThru
  Start-Sleep -Seconds 2

  Set-Content $flag 'focused' -NoNewline
  $env:OPEN_OPGG_LCU_LOCKFILE = $lock
  $env:OPEN_OPGG_LIVE_URL = 'https://127.0.0.1:29999/liveclientdata/allgamedata'
  Remove-Item Env:OPEN_OPGG_HEADLESS -ErrorAction SilentlyContinue
  Remove-Item Env:OPEN_OPGG_MAYHEM_TEST_WINDOW -ErrorAction SilentlyContinue
  $env:OPEN_OPGG_LEAGUE_TITLE = $title
  $env:OPEN_OPGG_FORCE_FOCUS_FILE = $flag
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
  $app = Start-Process -FilePath $Exe -PassThru

  Start-Sleep -Seconds 10
  if (-not (OverlayVisible)) { throw 'overlay not visible while forced focused' }
  'FOCUS_SHOW_OK'

  Remove-Item $flag -Force
  Start-Sleep -Seconds 4
  if (OverlayVisible) { throw 'overlay still visible after forced focus removal' }
  'FOCUS_HIDE_OK'

  Set-Content $flag 'focused' -NoNewline
  Start-Sleep -Seconds 4
  if (-not (OverlayVisible)) { throw 'overlay did not return after forced focus' }
  'FOCUS_RETURN_OK'

  Remove-Item $flag -Force
  Start-Sleep -Seconds 4
  if (OverlayVisible) { throw 'overlay visible again after the second focus removal' }
  'FOCUS_HIDE_AGAIN_OK'

  'FOCUS_LIFECYCLE_OK'
}
finally {
  if ($app) { Stop-Tree $app.Id }
  if ($form) { Stop-Tree $form.Id }
  if ($server) { Stop-Tree $server.Id }
  Get-Process -Name 'open-opgg' -ErrorAction SilentlyContinue | Stop-Process -Force
  Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -match 'mock-lcu\\server.mjs' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
  Remove-Item $flag -Force -ErrorAction SilentlyContinue
}
