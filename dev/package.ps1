# Packs what runs Dexcord without build tools into one .zip: the programs, the
# script engine, the license and the example plugin. The programs are built with
# the C runtime inside them, which a clean Windows may not have. Build the engine
# first (dev/build-js.ps1).
param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent

# It names folders that are deleted below.
if ($Version -notmatch '^\d+\.\d+\.\d+(-[A-Za-z0-9.-]+)?$') { throw "Not a version: $Version" }
$engine = Join-Path $root 'target\dexjs.wasm'
if (-not (Test-Path $engine)) { throw 'Build the script engine first: dev/build-js.ps1' }

# A target of its own: these flags would rebuild all of the usual one, and a
# running Dexcord holds files there.
$target = Join-Path $root 'target\package-build'
$flags = $env:RUSTFLAGS
$env:RUSTFLAGS = '-C target-feature=+crt-static'
try {
    cargo build --manifest-path (Join-Path $root 'Cargo.toml') --release -p dexcli -p dexhost `
        --target-dir $target
    if ($LASTEXITCODE) { throw 'Could not build the programs' }
} finally {
    $env:RUSTFLAGS = $flags
}

$name = "dexcord-v$Version-windows-x64"
$out = Join-Path $root 'target\package'
$stage = Join-Path $out $name
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force (Join-Path $stage 'plugins') | Out-Null
foreach ($file in 'dexcli.exe', 'dexhost.dll') {
    Copy-Item (Join-Path $target "release\$file") $stage
}
Copy-Item $engine, (Join-Path $root 'LICENSE') $stage
Copy-Item -Recurse (Join-Path $root 'plugins\dexcord-keep-deleted') (Join-Path $stage 'plugins')
@"
Dexcord $Version

1. Keep this folder somewhere it can stay: the Start menu shortcut points here.
2. Open a terminal in this folder and run:   .\dexcli.exe setup
3. To add the example plugin:                .\dexcli.exe plugin install plugins\dexcord-keep-deleted
4. Quit Discord (from the tray too), then start Dexcord from the Start menu,
   or run:                                   .\dexcli.exe launch

To remove everything Dexcord put on this computer:   .\dexcli.exe uninstall --all

The programs are not signed, so Windows may warn that their publisher is unknown.
Help, source code and license (GPL-3.0): https://github.com/emrels/Dexcord
"@ | Set-Content -Encoding utf8 (Join-Path $stage 'START-HERE.txt')

$zip = Join-Path $out "$name.zip"
Compress-Archive -Path $stage -DestinationPath $zip -Force
# Not Get-FileHash: a Windows PowerShell started from another shell may not
# find it.
$stream = [IO.File]::OpenRead($zip)
try {
    $digest = [Security.Cryptography.SHA256]::Create().ComputeHash($stream)
} finally {
    $stream.Dispose()
}
Write-Host "Built $zip"
Write-Host "SHA-256: $(-join ($digest | ForEach-Object { $_.ToString('x2') }))"
