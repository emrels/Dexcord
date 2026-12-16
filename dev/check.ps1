<#
.SYNOPSIS
Dexcord quality gate script. Runs all checks required before commit.

.DESCRIPTION
This script runs:
1. cargo fmt --check (formatting)
2. cargo clippy --all-targets -- -D warnings (linting)
3. cargo build --workspace (build product)
4. cargo test --manifest-path dev/Cargo.toml (run tests in dev/, if any)

All checks must pass. Never weaken, skip, or silence a check to make it pass.
#>

param(
    [switch]$Verbose,
    [switch]$SkipTests
)

$ErrorActionPreference = "Stop"

function Write-Status {
    param([string]$Message)
    Write-Host "=== $Message ===" -ForegroundColor Cyan
}

function Write-ErrorDetail {
    param([string]$Message)
    Write-Host "ERROR: $Message" -ForegroundColor Red
}

function Write-Success {
    param([string]$Message)
    Write-Host "SUCCESS: $Message" -ForegroundColor Green
}

# Run a native command and capture output. Native commands write progress to
# stderr; with $ErrorActionPreference = "Stop" Windows PowerShell would turn
# that into a terminating error, so temporarily relax it while invoking.
function Invoke-Cargo {
    param([string[]]$CargoArgs)

    $previous = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        $output = & cargo @CargoArgs 2>&1
        $exitCode = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $previous
    }

    [pscustomobject]@{ Output = $output; ExitCode = $exitCode }
}

$repoRoot = Split-Path -Parent $MyInvocation.MyCommand.Definition | Split-Path -Parent
Push-Location $repoRoot
try {
    Write-Status "Dexcord Quality Gate"
    Write-Host "Repository: $repoRoot"

    # 1. Format check
    Write-Status "1/4: cargo fmt --check"
    $fmt = Invoke-Cargo @("fmt", "--check", "--all")
    if ($fmt.ExitCode -ne 0) {
        Write-ErrorDetail "Format check failed:"
        Write-Host $fmt.Output
        exit 1
    }
    Write-Success "Format check passed"

    # 2. Clippy
    Write-Status "2/4: cargo clippy --all-targets -- -D warnings"
    $clippyArgs = @("clippy", "--all-targets", "--", "-D", "warnings")
    $clippy = Invoke-Cargo $clippyArgs
    if ($clippy.ExitCode -ne 0) {
        Write-ErrorDetail "Clippy failed:"
        Write-Host $clippy.Output
        exit 1
    }
    Write-Success "Clippy passed"

    # 3. Build
    Write-Status "3/4: cargo build --workspace"
    $build = Invoke-Cargo @("build", "--workspace")
    if ($build.ExitCode -ne 0) {
        Write-ErrorDetail "Build failed:"
        Write-Host $build.Output
        exit 1
    }
    Write-Success "Build passed"

    # 4. Tests (in dev/)
    if (-not $SkipTests) {
        Write-Status "4/4: cargo test --manifest-path dev/Cargo.toml"
        $devManifest = Join-Path $repoRoot "dev/Cargo.toml"
        if (-not (Test-Path $devManifest)) {
            Write-Host "No dev/Cargo.toml found, skipping tests" -ForegroundColor Yellow
        } else {
            $test = Invoke-Cargo @("test", "--manifest-path", "dev/Cargo.toml")
            if ($test.ExitCode -ne 0) {
                Write-ErrorDetail "Tests failed:"
                Write-Host $test.Output
                exit 1
            }
            Write-Success "Tests passed"
        }
    } else {
        Write-Host "Skipping tests (--SkipTests specified)" -ForegroundColor Yellow
    }

    Write-Success "All quality checks passed!"
}
finally {
    Pop-Location
}
