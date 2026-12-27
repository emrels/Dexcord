# Builds the JavaScript engine plugins run in (crates/dexjs) and puts it at
# target/dexjs.wasm and next to the built programs. Needs the wasm32-wasip1
# target and wasm-tools; downloads the WASI SDK once, to compile QuickJS, and
# checks it against its digest. -Lint also runs Clippy on the engine.
param([switch]$Lint)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent

$version = '35'
$name = "wasi-sdk-$version.0-x86_64-windows"
$digest = '1b7b1a913800d15a033e70ec0d2ea5809023e683e08d0d57fd88c752545935ab'

if (-not $env:WASI_SDK) {
    $cache = Join-Path $env:LOCALAPPDATA 'dexcord-build'
    $sdk = Join-Path $cache $name
    if (-not (Test-Path (Join-Path $sdk 'bin\clang.exe'))) {
        New-Item -ItemType Directory -Force $cache | Out-Null
        $archive = Join-Path $cache "$name.tar.gz"
        if (-not (Test-Path $archive)) {
            Write-Host "Downloading $name..."
            curl.exe --fail --location --silent --show-error --output "$archive.part" `
                "https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-$version/$name.tar.gz"
            if ($LASTEXITCODE) { throw 'Could not download the WASI SDK' }
            Move-Item "$archive.part" $archive
        }
        # Not Get-FileHash: a Windows PowerShell started from another shell may
        # not find it.
        $stream = [IO.File]::OpenRead($archive)
        try {
            $bytes = [Security.Cryptography.SHA256]::Create().ComputeHash($stream)
        } finally {
            $stream.Dispose()
        }
        $actual = -join ($bytes | ForEach-Object { $_.ToString('x2') })
        if ($actual -ne $digest) {
            Remove-Item $archive
            throw "The WASI SDK does not match its digest: $actual"
        }
        # Windows' own tar: the one of Git Bash reads 'C:' as a host name.
        & "$env:SystemRoot\System32\tar.exe" -xzf $archive -C $cache
        if ($LASTEXITCODE) { throw 'Could not unpack the WASI SDK' }
        Remove-Item $archive
    }
    $env:WASI_SDK = $sdk
}

$crate = Join-Path $root 'crates\dexjs'
$target = Join-Path $crate 'target'
if ($Lint) {
    cargo clippy --manifest-path (Join-Path $crate 'Cargo.toml') --release --locked `
        --target wasm32-wasip1 --target-dir $target -- -D warnings
    if ($LASTEXITCODE) { throw 'Clippy refused the engine' }
}
cargo build --manifest-path (Join-Path $crate 'Cargo.toml') --release --locked `
    --target wasm32-wasip1 --target-dir $target
if ($LASTEXITCODE) { throw 'Could not build the engine' }

New-Item -ItemType Directory -Force (Join-Path $root 'target') | Out-Null
$out = Join-Path $root 'target\dexjs.wasm'
wasm-tools component new (Join-Path $target 'wasm32-wasip1\release\dexjs.wasm') `
    --adapt "wasi_snapshot_preview1=$(Join-Path $crate 'adapter.wat')" -o $out
if ($LASTEXITCODE) { throw 'Could not make a component of the engine' }
wasm-tools validate $out
if ($LASTEXITCODE) { throw 'The engine is not a valid component' }
foreach ($profile in 'debug', 'release') {
    $dir = Join-Path $root "target\$profile"
    New-Item -ItemType Directory -Force $dir | Out-Null
    Copy-Item $out $dir
}
Write-Host "Built $out"
