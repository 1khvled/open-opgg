#Requires -Version 5.1
<#
.SYNOPSIS
    Launch Open OP.GG, prove a window appears, screenshot it, then stop only
    the process this script started.

.DESCRIPTION
    1. Starts rust\src-tauri\target\<debug|release>\open-opgg.exe
    2. Waits up to -TimeoutSeconds (default 20) for a top-level window titled
       "OP.GG" owned by that process.
    3. Captures it with rust\tools\capture-window.ps1 to
       docs\verify\rust-smoke.png (override with -OutFile).
    4. Re-checks that the process is still alive, tails
       %APPDATA%\open-opgg\logs\renderer.log, then stops ONLY the PID it
       started (never by image name, so a real OP.GG install is untouched).

    Because capture-window.ps1 finds its window by title, the script refuses
    to run if another process already owns a window titled "OP.GG" (unless
    -Force is passed) - otherwise the screenshot could show the other app.

.PARAMETER Configuration
    debug (default) or release. Ignored when -ExePath is given.

.PARAMETER ExePath
    Explicit path to the built open-opgg.exe.

.PARAMETER TimeoutSeconds
    Seconds to wait for the window. Default 20.

.PARAMETER OutFile
    Screenshot path. Default: <repo>\docs\verify\rust-smoke.png

.PARAMETER SkipCapture
    Do not screenshot (window + process checks only).

.PARAMETER KeepRunning
    Leave the started process running after the checks (default: stop it).

.PARAMETER Force
    Capture even if another window titled "OP.GG" already exists.

.EXAMPLE
    .\rust\tools\smoke-test.ps1

.EXAMPLE
    .\rust\tools\smoke-test.ps1 -Configuration release -TimeoutSeconds 30
#>
[CmdletBinding()]
param(
    [ValidateSet('debug', 'release')]
    [string]$Configuration = 'debug',
    [string]$ExePath = '',
    [int]$TimeoutSeconds = 20,
    [string]$OutFile = '',
    [switch]$SkipCapture,
    [switch]$KeepRunning,
    [switch]$Force
)

$ErrorActionPreference = 'Stop'
$code = 0
$proc = $null

function Write-Step {
    param([string]$Text)
    Write-Host ''
    Write-Host "==> $Text" -ForegroundColor Cyan
}

function Write-Ok {
    param([string]$Text)
    Write-Host "    [ok]   $Text" -ForegroundColor Green
}

function Write-Info {
    param([string]$Text)
    Write-Host "    [info] $Text" -ForegroundColor Gray
}

function Write-Warn {
    param([string]$Text)
    Write-Host "    [warn] $Text" -ForegroundColor Yellow
}


function Save-WindowPng {
    param([IntPtr]$Hwnd, [string]$Path)
    Add-Type -AssemblyName System.Drawing
    if (-not ('OpenOpggWin32' -as [type])) {
        Add-Type @'
using System;
using System.Runtime.InteropServices;
public class OpenOpggWin32 {
    public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
}
'@
    }
    [void][OpenOpggWin32]::SetForegroundWindow($Hwnd)
    Start-Sleep -Milliseconds 400
    $rect = New-Object OpenOpggWin32+RECT
    if (-not [OpenOpggWin32]::GetWindowRect($Hwnd, [ref]$rect)) { throw "GetWindowRect failed for hwnd $Hwnd" }
    $width = $rect.Right - $rect.Left
    $height = $rect.Bottom - $rect.Top
    if ($width -lt 1 -or $height -lt 1) { throw "window has no size (hwnd $Hwnd)" }
    $bmp = New-Object System.Drawing.Bitmap $width, $height
    $graphics = [System.Drawing.Graphics]::FromImage($bmp)
    $dc = $graphics.GetHdc()
    try {
        $null = [OpenOpggWin32]::PrintWindow($Hwnd, $dc, 2)
    } finally {
        $graphics.ReleaseHdc($dc)
        $graphics.Dispose()
    }
    $dir = Split-Path -Path $Path
    if ($dir -and -not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    try { $bmp.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png) } finally { $bmp.Dispose() }
    return $Path
}

$toolsDir = $PSScriptRoot
if (-not $toolsDir) { Write-Host 'ERROR: cannot resolve $PSScriptRoot' -ForegroundColor Red; exit 1 }
$rustDir = Split-Path -Path $toolsDir -Parent
$repoDir = Split-Path -Path $rustDir -Parent

if (-not $OutFile) { $OutFile = Join-Path $repoDir 'docs\verify\rust-smoke.png' }
$OutFile = [System.IO.Path]::GetFullPath($OutFile)

Write-Host "Open OP.GG smoke test ($Configuration)" -ForegroundColor White

try {
    # -- executable ------------------------------------------------------
    Write-Step 'Resolving the executable'
    if (-not $ExePath) {
        $ExePath = Join-Path $rustDir "src-tauri\target\$Configuration\open-opgg.exe"
    }
    if (-not (Test-Path -LiteralPath $ExePath)) {
        $targetDir = Join-Path $rustDir "src-tauri\target\$Configuration"
        $alt = Get-ChildItem -LiteralPath $targetDir -Filter *.exe -File -ErrorAction SilentlyContinue |
            Where-Object { $_.Name -notmatch '-(build|script)' } |
            Sort-Object LastWriteTime -Descending | Select-Object -First 1
        $hint = if ($alt) { " Found instead: $($alt.FullName)" } else { '' }
        throw "Executable not found: $ExePath.$hint Build first: cargo build, or rust\tools\build.ps1 -DebugBuild"
    }
    $exeItem = Get-Item -LiteralPath $ExePath
    Write-Ok "$($exeItem.FullName) ($([int]($exeItem.Length / 1MB)) MB, $($exeItem.LastWriteTime))"

    # -- conflicting window ---------------------------------------------
    Write-Step 'Checking for an existing OP.GG window'
    $conflicts = @()
    foreach ($other in @(Get-Process -ErrorAction SilentlyContinue)) {
        try {
            if ($other.Id -ne $PID -and $other.MainWindowTitle -eq 'OP.GG') { $conflicts += $other }
        } catch {
            # system processes can refuse window enumeration; ignore them
        }
    }
    if ($conflicts.Count -gt 0) {
        $names = ($conflicts | ForEach-Object { "$($_.ProcessName) (PID $($_.Id))" }) -join ', '
        if (-not $Force) {
            throw ("Another window titled 'OP.GG' is already open: $names. " +
                'capture-window.ps1 selects windows by title, so the screenshot could show that app. ' +
                'Close it, or re-run with -Force.')
        }
        Write-Warn "another 'OP.GG' window exists ($names) - capturing anyway (-Force)"
    } else {
        Write-Ok 'no other window titled OP.GG'
    }

    # -- start -----------------------------------------------------------
    Write-Step 'Starting the app'
    $proc = Start-Process -FilePath $exeItem.FullName -WorkingDirectory $exeItem.DirectoryName -PassThru
    Write-Ok "started PID $($proc.Id)"

    # -- wait for window -------------------------------------------------
    Write-Step "Waiting up to ${TimeoutSeconds}s for the 'OP.GG' window"
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $title = ''
    while ($sw.Elapsed.TotalSeconds -lt $TimeoutSeconds) {
        Start-Sleep -Milliseconds 250
        if ($proc.HasExited) { break }
        try {
            $proc.Refresh()
            if ($proc.MainWindowHandle -ne [IntPtr]::Zero) {
                $title = $proc.MainWindowTitle
                if ($title -eq 'OP.GG') { break }
            }
        } catch {
            break
        }
    }
    $sw.Stop()

    if ($proc.HasExited) {
        throw "process exited during startup after $([int]$sw.Elapsed.TotalSeconds)s (exit code $($proc.ExitCode)). Check WebView2 and the console output."
    }
    if ($title -ne 'OP.GG') {
        throw ("no window titled 'OP.GG' after $([int]$sw.Elapsed.TotalSeconds)s " +
            "(last title: '$title', hwnd: $($proc.MainWindowHandle)).")
    }
    Write-Ok "window up after $([math]::Round($sw.Elapsed.TotalSeconds, 1))s (hwnd $($proc.MainWindowHandle))"
    Start-Sleep -Milliseconds 1500
    if ($proc.HasExited) { throw "process exited while the renderer was loading (exit code $($proc.ExitCode))." }
    Write-Info 'renderer given 1.5s to paint before the screenshot'
    # -- screenshot ------------------------------------------------------
    if ($SkipCapture) {
        Write-Warn 'capture skipped (-SkipCapture)'
    } else {
        Write-Step 'Capturing the window'
        $capture = Join-Path $toolsDir 'capture-window.ps1'
        $captured = $false

        if (Test-Path -LiteralPath $capture) {
            Write-Info "capture-window.ps1 -Title 'OP.GG' -Out $OutFile"
            # stderr from the child arrives as ErrorRecords; keep them non-terminating
            $savedEap = $ErrorActionPreference
            $ErrorActionPreference = 'Continue'
            try {
                $captureOutput = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $capture -Title 'OP.GG' -Out $OutFile 2>&1
                $captureCode = $LASTEXITCODE
            } finally {
                $ErrorActionPreference = $savedEap
            }
            foreach ($line in @($captureOutput)) {
                if ($line -is [System.Management.Automation.ErrorRecord]) { Write-Warn $line.ToString() }
                elseif ($line) { Write-Info ([string]$line) }
            }
            $captured = ($captureCode -eq 0) -and (Test-Path -LiteralPath $OutFile)
            if (-not $captured) {
                Write-Warn ("capture-window.ps1 could not grab the window (exit $captureCode): it looks windows up " +
                    'by title only and passes an empty class name, which finds nothing on this machine.')
            }
        } else {
            Write-Warn "missing capture helper: $capture"
        }

        if (-not $captured) {
            Write-Info 'falling back to a PID-targeted PrintWindow capture'
            $null = Save-WindowPng -Hwnd $proc.MainWindowHandle -Path $OutFile
            $captured = Test-Path -LiteralPath $OutFile
        }
        if (-not $captured) { throw "no screenshot could be written to $OutFile" }

        $png = Get-Item -LiteralPath $OutFile
        if ($png.Length -lt 10KB) {
            Write-Warn ("screenshot is only $([int]($png.Length / 1KB)) KB - the WebView may not have painted " +
                '(PrintWindow and hardware-accelerated WebView2 sometimes return a blank frame)')
        } else {
            Write-Ok "screenshot $($png.FullName) ($([int]($png.Length / 1KB)) KB)"
        }
    }

    # -- still alive? ----------------------------------------------------
    Write-Step 'Verifying the process is still alive'
    Start-Sleep -Milliseconds 500
    $proc.Refresh()
    if ($proc.HasExited) {
        throw "process exited right after the window appeared (exit code $($proc.ExitCode))."
    }
    Write-Ok "PID $($proc.Id) alive, working set $([int]($proc.WorkingSet64 / 1MB)) MB"
}
catch {
    Write-Host ''
    Write-Host ('SMOKE TEST FAILED: ' + $_.Exception.Message) -ForegroundColor Red
    $code = 1
}
finally {
    if ($proc) {
        # -- renderer log -------------------------------------------------
        Write-Step 'renderer.log (tail)'
        $logPath = Join-Path $env:APPDATA 'open-opgg\logs\renderer.log'
        if (Test-Path -LiteralPath $logPath) {
            $logItem = Get-Item -LiteralPath $logPath
            Write-Info "$logPath ($([int]($logItem.Length / 1KB)) KB, last write $($logItem.LastWriteTime))"
            try {
                Get-Content -LiteralPath $logPath -Tail 15 -ErrorAction Stop | ForEach-Object { Write-Host "    $_" }
            } catch {
                Write-Warn "could not read renderer.log: $($_.Exception.Message)"
            }
        } else {
            Write-Warn "no renderer log at $logPath (the renderer has not called the bridge yet)"
        }

        # -- stop only our PID -------------------------------------------
        if ($KeepRunning) {
            Write-Info "leaving PID $($proc.Id) running (-KeepRunning)"
        } elseif ($proc.HasExited) {
            Write-Info "process already exited (exit code $($proc.ExitCode))"
        } else {
            Write-Step "Stopping PID $($proc.Id) only"
            $closed = $proc.CloseMainWindow()
            $exited = $false
            if ($closed) { $exited = $proc.WaitForExit(5000) }
            if (-not $exited) {
                Write-Info 'window did not close in 5s; Stop-Process -Id'
                Stop-Process -Id $proc.Id -ErrorAction SilentlyContinue
                $null = $proc.WaitForExit(3000)
            }
            if ($proc.HasExited) {
                Write-Ok "stopped (exit code $($proc.ExitCode))"
            } else {
                Write-Warn "PID $($proc.Id) is still running - stop it manually"
            }
        }
    }
}

Write-Host ''
if ($code -eq 0) {
    Write-Host 'SMOKE TEST PASSED' -ForegroundColor Green
} else {
    Write-Host 'SMOKE TEST FAILED' -ForegroundColor Red
}
exit $code