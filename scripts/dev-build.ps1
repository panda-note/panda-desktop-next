# Build Panda Desktop Next for local debug: Rust binary + App.tsx bundle next to the exe.
# Prefer `nsh run` for day-to-day UI work (it rebuilds the bundle as needed).
# Use this script when you need the Panda binary and `nsh/` under a fixed CARGO_TARGET_DIR.
#
# Requires nsh 0.7.x matching ext/nsvim-native's crates.io nsh-* versions (currently 0.7.2).
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not $env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR = 'D:\panda-next-debug'
}

$nshCandidates = @(
    "$env:LOCALAPPDATA\nsh-0.7.2\nsh\bin\nsh.exe",
    "$env:LOCALAPPDATA\nsh\nsh\bin\nsh.exe",
    (Get-Command nsh -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source)
) | Where-Object { $_ -and (Test-Path $_) }

$nsh = $nshCandidates | Select-Object -First 1
if (-not $nsh) {
    throw "nsh 0.7.x not found. Install from https://github.com/longbridge/nsh/releases/tag/v0.7.2"
}

$ver = & $nsh --version 2>&1 | Out-String
Write-Host "Using $nsh"
Write-Host $ver.Trim()
if ($ver -notmatch '0\.7\.') {
    Write-Warning "CLI is not 0.7.x; crates in ext/nsvim-native expect 0.7.2. Builds may fail with a Registry mismatch."
}

$out = Join-Path $env:CARGO_TARGET_DIR 'debug\nsh'
Write-Host "CARGO_TARGET_DIR=$($env:CARGO_TARGET_DIR)"
Write-Host "bundle output=-o $out"
& $nsh build -o $out
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
cargo build --locked -p nsvim-native --bin panda
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "exe: $(Join-Path $env:CARGO_TARGET_DIR 'debug\panda.exe')"
Get-ChildItem $out | Format-Table Name, Length, LastWriteTime -AutoSize
