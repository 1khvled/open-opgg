param([string]$Exe = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
if (-not $Exe) { $Exe = Join-Path $root 'rust\src-tauri\target\release\open-opgg.exe' }
$frame = Join-Path $root 'docs\verify\mayhem-real-frame.png'
$call = Join-Path $PSScriptRoot 'call-mayhem-ocr-real.json'
$app = $null
try {
  Get-Process -Name 'open-opgg' -ErrorAction SilentlyContinue | Stop-Process -Force
  $env:OPEN_OPGG_HEADLESS = '1'
  $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'
  $app = Start-Process -FilePath $Exe -PassThru
  Start-Sleep -Seconds 10
  $result = node (Join-Path $PSScriptRoot 'cdp-call.mjs') $call
  $result
  foreach ($name in @('Growth Spurt', "Dawnbringer's Resolve", 'Recursion')) {
    if ($result -notmatch [regex]::Escape($name)) { throw "real frame missing $name" }
  }
  'REAL_FRAME_OK'
}
finally {
  if ($app) { & taskkill.exe /PID $app.Id /T /F 2>$null | Out-Null }
  Remove-Item Env:OPEN_OPGG_HEADLESS,Env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS -ErrorAction SilentlyContinue
}
