#Requires -Version 5.1
<#
.SYNOPSIS
    One-command release build for Open OP.GG (Rust / Tauri 2).

.DESCRIPTION
    1. Locates the installed OP.GG app.asar and extracts it once to a scratch
       directory (default D:\Projects\opgg-asar).
    2. Runs rust/tools/import-assets.mjs <extract-dir> <repo-dir> to rebuild
       rust/src-tauri/assets/renderer (decompresses the renderer .js files,
       patches index.html / overlay, copies shim.js).
    3. Installs the Tauri CLI (npm install in rust/) when node_modules is missing.
    4. Runs "tauri build" (NSIS target) and prints the installer path.

    The script only writes into the scratch extract dir, the gitignored
    assets/renderer tree, rust/node_modules and target/. It never deletes
    user data: an existing extract dir that is not an asar extraction is
    reported instead of removed.

.PARAMETER AsarPath
    Path to app.asar (file) or to the OP.GG install dir / resources dir.
    Default: %LOCALAPPDATA%\Programs\OP.GG\resources\app.asar

.PARAMETER ExtractDir
    Where the asar is extracted. Default: D:\Projects\opgg-asar

.PARAMETER RepoDir
    Repository root (contains rust\). Default: two levels above this script.

.PARAMETER SkipAssets
    Do not re-import the renderer (use when only Rust code changed).

.PARAMETER Reextract
    Force a fresh extraction even if the scratch dir looks complete.

.PARAMETER DebugBuild
    Build the debug profile (tauri build --debug) instead of release.

.PARAMETER AllowMissingWebView2
    Downgrade a missing WebView2 runtime from a hard error to a warning.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File rust\tools\build.ps1

.EXAMPLE
    .\rust\tools\build.ps1 -SkipAssets -AsarPath "D:\OP.GG\resources\app.asar"
#>
[CmdletBinding()]
param(
    [string]$AsarPath = '',
    [string]$ExtractDir = 'D:\Projects\opgg-asar',
    [string]$RepoDir = '',
    [switch]$SkipAssets,
    [switch]$Reextract,
    [switch]$DebugBuild,
    [switch]$AllowMissingWebView2
)

$ErrorActionPreference = 'Stop'
$script:Started = Get-Date

function Write-Step {
    param([string]$Text)
    Write-Host ''
    Write-Host "==> $Text" -ForegroundColor Cyan
}

function Write-Ok {
    param([string]$Text)
    Write-Host "    [ok]   $Text" -ForegroundColor Green
}

function Write-Note {
    param([string]$Text)
    Write-Host "    [info] $Text" -ForegroundColor Gray
}

function Write-Warn {
    param([string]$Text)
    Write-Host "    [warn] $Text" -ForegroundColor Yellow
}

function Stop-Build {
    param([string]$Text)
    Write-Host ''
    Write-Host "ERROR: $Text" -ForegroundColor Red
    exit 1
}

function Format-Size {
    param([long]$Bytes)
    if ($Bytes -ge 1GB) { return ('{0:N2} GB' -f ($Bytes / 1GB)) }
    if ($Bytes -ge 1MB) { return ('{0:N1} MB' -f ($Bytes / 1MB)) }
    if ($Bytes -ge 1KB) { return ('{0:N1} KB' -f ($Bytes / 1KB)) }
    return "$Bytes B"
}

# ---------------------------------------------------------------------------
# Paths
# ---------------------------------------------------------------------------
$toolsDir = $PSScriptRoot
if (-not $toolsDir) { Stop-Build 'Cannot resolve $PSScriptRoot (run this file, not a pasted snippet).' }
$rustDir = Split-Path -Path $toolsDir -Parent
if (-not $RepoDir) { $RepoDir = Split-Path -Path $rustDir -Parent }

if (-not (Test-Path -LiteralPath $RepoDir)) { Stop-Build "Repo directory not found: $RepoDir" }
$RepoDir = (Resolve-Path -LiteralPath $RepoDir).Path
$rustDir = (Resolve-Path -LiteralPath (Join-Path $RepoDir 'rust')).Path

$importScript = Join-Path $rustDir 'tools\import-assets.mjs'
$checkScript = Join-Path $rustDir 'tools\check-assets.mjs'
$rendererDir = Join-Path $rustDir 'src-tauri\assets\renderer'
$profileName = if ($DebugBuild) { 'debug' } else { 'release' }

Write-Host 'Open OP.GG - release build' -ForegroundColor White
Write-Note "repo       : $RepoDir"
Write-Note "rust       : $rustDir"
Write-Note "profile    : $profileName"

if (-not (Test-Path -LiteralPath $importScript)) {
    Stop-Build "Missing $importScript - wrong RepoDir? Pass -RepoDir <repo>."
}

# ---------------------------------------------------------------------------
# 1. Prerequisites
# ---------------------------------------------------------------------------
Write-Step 'Checking prerequisites'

$node = Get-Command node -ErrorAction SilentlyContinue
if (-not $node) {
    Stop-Build 'Node.js not found on PATH. Install Node 18+ (https://nodejs.org) and reopen the shell.'
}
$nodeVersion = ''
try { $nodeVersion = (& node -v 2>$null) } catch { $nodeVersion = '' }
$nodeMajor = 0
if ($nodeVersion -match 'v?(\d+)\.') { $nodeMajor = [int]$Matches[1] }
if ($nodeMajor -lt 18) {
    Stop-Build "Node 18+ required, found '$nodeVersion'. Upgrade Node.js (npx/asar and the Tauri CLI need it)."
}
Write-Ok "node $nodeVersion"

$npm = Get-Command npm -ErrorAction SilentlyContinue
if (-not $npm) { Stop-Build 'npm not found on PATH (it ships with Node.js; reinstall Node 18+).' }
Write-Ok "npm  $(& npm -v 2>$null)"

$cargo = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $cargo) {
    Stop-Build 'Rust toolchain not found (cargo). Install from https://rustup.rs or: winget install Rustlang.Rustup'
}
$cargoVersion = ''
try { $cargoVersion = ((& cargo -V 2>$null) -join ' ') } catch { $cargoVersion = 'unknown' }
Write-Ok "cargo $cargoVersion"

# WebView2 (needed to run the built app and for the smoke test).
$webview2 = $null
$wv2Id = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
foreach ($regRoot in @(
        "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$wv2Id",
        "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$wv2Id",
        "HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$wv2Id")) {
    try {
        $pv = (Get-ItemProperty -LiteralPath $regRoot -Name pv -ErrorAction Stop).pv
        if ($pv) { $webview2 = "runtime $pv"; break }
    } catch { }
}
if (-not $webview2) {
    foreach ($dir in @(
            (Join-Path ${env:ProgramFiles(x86)} 'Microsoft\EdgeWebView\Application'),
            (Join-Path $env:ProgramFiles 'Microsoft\EdgeWebView\Application'))) {
        if ($dir -and (Test-Path -LiteralPath $dir)) { $webview2 = "runtime folder $dir"; break }
    }
}
if ($webview2) {
    Write-Ok "WebView2 $webview2"
} elseif ($AllowMissingWebView2) {
    Write-Warn 'WebView2 runtime not detected. The build will work, the app will not start until it is installed.'
} else {
    Stop-Build ('WebView2 runtime not detected (Edge WebView2 ships with Edge/Windows 10+ but can be absent). ' +
        'Install Microsoft Edge WebView2 Runtime from https://developer.microsoft.com/microsoft-edge/webview2/ ' +
        'or re-run with -AllowMissingWebView2 to build anyway.')
}
# ---------------------------------------------------------------------------
# 2. Locate + extract app.asar
# ---------------------------------------------------------------------------
Write-Step 'Locating the installed OP.GG package'

function Resolve-AsarPath {
    param([string]$Candidate)
    if (-not $Candidate) { return $null }
    if (-not (Test-Path -LiteralPath $Candidate)) { return $null }
    if (Test-Path -LiteralPath $Candidate -PathType Container) {
        $inner = Join-Path $Candidate 'resources\app.asar'
        if (Test-Path -LiteralPath $inner) { return (Resolve-Path -LiteralPath $inner).Path }
        $inner = Join-Path $Candidate 'app.asar'
        if (Test-Path -LiteralPath $inner) { return (Resolve-Path -LiteralPath $inner).Path }
        return $null
    }
    return (Resolve-Path -LiteralPath $Candidate).Path
}

$asarCandidates = @()
if ($AsarPath) {
    $asarCandidates += $AsarPath
} else {
    if ($env:LOCALAPPDATA) { $asarCandidates += (Join-Path $env:LOCALAPPDATA 'Programs\OP.GG\resources\app.asar') }
    if (${env:ProgramFiles(x86)}) { $asarCandidates += (Join-Path ${env:ProgramFiles(x86)} 'OP.GG\resources\app.asar') }
    if ($env:ProgramFiles) { $asarCandidates += (Join-Path $env:ProgramFiles 'OP.GG\resources\app.asar') }
}

$asarFile = $null
foreach ($candidate in $asarCandidates) {
    $resolved = Resolve-AsarPath $candidate
    if ($resolved) { $asarFile = $resolved; break }
}
if (-not $asarFile) {
    $tried = ($asarCandidates | Where-Object { $_ }) -join "`n         "
    Stop-Build ("OP.GG app.asar not found. Looked for:`n         " + $tried +
        "`n         Install OP.GG for Desktop, or pass -AsarPath <app.asar | OP.GG folder>.")
}
Write-Ok "asar $asarFile ($(Format-Size (Get-Item -LiteralPath $asarFile).Length))"

$extractMarker = Join-Path $ExtractDir 'assets\react\index.html'

function Test-AsarExtract {
    param([string]$Dir)
    return ((Test-Path -LiteralPath (Join-Path $Dir 'package.json')) -and
            (Test-Path -LiteralPath (Join-Path $Dir 'assets')))
}

if ($Reextract -and (Test-Path -LiteralPath $ExtractDir) -and (Test-AsarExtract $ExtractDir)) {
    Write-Note "-Reextract: removing previous asar extraction at $ExtractDir"
    Remove-Item -LiteralPath $ExtractDir -Recurse -Force
}

$needsExtract = $Reextract -or (-not (Test-Path -LiteralPath $extractMarker))

if (-not $needsExtract) {
    Write-Ok "already extracted: $ExtractDir"
} else {
    if (Test-Path -LiteralPath $ExtractDir) {
        if (-not (Test-AsarExtract $ExtractDir)) {
            Stop-Build ("Extract dir already exists and does not look like an asar extraction: $ExtractDir`n" +
                '         Refusing to delete it. Move it away or pass -ExtractDir <another empty path>.')
        }
        Write-Warn "extraction at $ExtractDir is incomplete - re-extracting"
        Remove-Item -LiteralPath $ExtractDir -Recurse -Force
    }

    $parent = Split-Path -Path $ExtractDir -Parent
    if ($parent -and -not (Test-Path -LiteralPath $parent)) {
        New-Item -ItemType Directory -Force -Path $parent | Out-Null
    }
    Write-Note 'first run: extracting app.asar (~210 MB, can take several minutes)...'
    & npx -y '@electron/asar@3.4.1' extract $asarFile $ExtractDir
    if ($LASTEXITCODE -ne 0) {
        Stop-Build "asar extraction failed (exit $LASTEXITCODE). Check network access for npx and the asar path."
    }
    if (-not (Test-Path -LiteralPath $extractMarker)) {
        Stop-Build ("Extraction finished but '$extractMarker' is missing. " +
            'This OP.GG build does not have the expected assets\react layout; update import-assets.mjs / this script.')
    }
    Write-Ok "extracted to $ExtractDir"
}

# ---------------------------------------------------------------------------
# 3. Import renderer assets
# ---------------------------------------------------------------------------
Write-Step 'Importing renderer assets'

if ($SkipAssets) {
    Write-Warn "-SkipAssets: keeping the existing $rendererDir"
    if (-not (Test-Path -LiteralPath (Join-Path $rendererDir 'index.html'))) {
        Stop-Build 'assets\renderer is empty but -SkipAssets was passed. Re-run without -SkipAssets.'
    }
} else {
    Write-Note "node tools/import-assets.mjs `"$ExtractDir`" `"$RepoDir`""
    Push-Location -LiteralPath $rustDir
    try {
        & node $importScript $ExtractDir $RepoDir
        $importCode = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    if ($importCode -ne 0) {
        Stop-Build "import-assets.mjs failed (exit $importCode). Nothing was built."
    }
    Write-Ok "renderer imported to $rendererDir"

    if (Test-Path -LiteralPath $checkScript) {
        & node $checkScript $RepoDir
        if ($LASTEXITCODE -ne 0) {
            Stop-Build 'Imported renderer is incomplete (see check-assets.mjs table above).'
        }
    }
}
# ---------------------------------------------------------------------------
# 4. Tauri CLI
# ---------------------------------------------------------------------------
Write-Step 'Preparing the Tauri CLI'

$tauriCli = Join-Path $rustDir 'node_modules\@tauri-apps\cli'
if (-not (Test-Path -LiteralPath $tauriCli)) {
    Write-Note 'installing build tooling (npm install in rust/)...'
    Push-Location -LiteralPath $rustDir
    try {
        & npm install --no-audit --no-fund
        $installCode = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    if ($installCode -ne 0) { Stop-Build "npm install failed (exit $installCode)." }
    if (-not (Test-Path -LiteralPath $tauriCli)) {
        Stop-Build "npm install finished but $tauriCli is still missing. Delete rust\node_modules and retry."
    }
    Write-Ok 'Tauri CLI installed'
} else {
    Write-Ok 'Tauri CLI already installed'
}

# ---------------------------------------------------------------------------
# 5. Build
# ---------------------------------------------------------------------------
Write-Step "Building ($profileName, NSIS)"

Push-Location -LiteralPath $rustDir
try {
    if ($DebugBuild) {
        & npm run tauri -- build --debug
    } else {
        & npm run build
    }
    $buildCode = $LASTEXITCODE
} finally {
    Pop-Location
}
if ($buildCode -ne 0) {
    Stop-Build ("tauri build failed (exit $buildCode). Common causes: another cargo process holds the target lock " +
        '("Blocking waiting for file lock"), or a frontendDist file is missing (run without -SkipAssets).')
}
Write-Ok 'build finished'

# ---------------------------------------------------------------------------
# 6. Report outputs
# ---------------------------------------------------------------------------
$targetDir = Join-Path $rustDir "src-tauri\target\$profileName"
$appExe = Join-Path $targetDir 'open-opgg.exe'
$nsisDir = Join-Path $targetDir 'bundle\nsis'

$installer = $null
if (Test-Path -LiteralPath $nsisDir) {
    $installer = Get-ChildItem -LiteralPath $nsisDir -Filter *.exe -File -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
}

Write-Host ''
Write-Host 'Build output' -ForegroundColor White
if (Test-Path -LiteralPath $appExe) {
    Write-Host ('  app exe    : ' + $appExe + ' (' + (Format-Size (Get-Item -LiteralPath $appExe).Length) + ')')
} else {
    Write-Warn "expected app exe not found: $appExe"
}

if ($installer) {
    Write-Host ('  installer  : ' + $installer.FullName + ' (' + (Format-Size $installer.Length) + ')') -ForegroundColor Green
    Write-Host ('  silent install: "' + $installer.FullName + '" /S')
} else {
    Write-Warn "no NSIS installer under $nsisDir"
    Stop-Build 'Check bundle.active / bundle.targets in src-tauri\tauri.conf.json (should be ["nsis"]) and the build log.'
}

$elapsed = (Get-Date) - $script:Started
Write-Host ''
Write-Host ('Done in ' + [int]$elapsed.TotalMinutes + ' min ' + $elapsed.Seconds + ' s.') -ForegroundColor Green
Write-Host 'Next: .\rust\tools\smoke-test.ps1 -Configuration release'