<#
.SYNOPSIS
Dexcord pre-commit hook - runs quality gate before each commit.
Installs automatically via `.\.github\install-hooks.ps1` or manually copy to .git/hooks/pre-commit

.DESCRIPTION
This hook runs the same checks as CI:
1. cargo fmt --check --all
2. cargo clippy --all-targets -- -D warnings
3. cargo build --workspace
4. cargo test --manifest-path dev/Cargo.toml

If any check fails, the commit is aborted.
#>

param(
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

# Find repo root (where .git is)
$repoRoot = git rev-parse --show-toplevel 2>$null
if (-not $repoRoot) {
    Write-ErrorDetail "Not in a git repository"
    exit 1
}

Push-Location $repoRoot
try {
    Write-Status "Dexcord Pre-Commit Hook"
    Write-Host "Repository: $repoRoot"

    # 1. Format check
    Write-Status "1/4: cargo fmt --check"
    $fmt = Invoke-Cargo @("fmt", "--check", "--all")
    if ($fmt.ExitCode -ne 0) {
        Write-ErrorDetail "Format check failed. Run 'cargo fmt --all' to fix."
        Write-Host $fmt.Output
        exit 1
    }
    Write-Success "Format check passed"

    # 2. Clippy
    Write-Status "2/4: cargo clippy --all-targets -- -D warnings"
    $clippyArgs = @("clippy", "--all-targets", "--", "-D", "warnings")
    $clippy = Invoke-Cargo $clippyArgs
    if ($clippy.ExitCode -ne 0) {
        Write-ErrorDetail "Clippy failed. Fix the warnings above."
        Write-Host $clippy.Output
        exit 1
    }
    Write-Success "Clippy passed"

    # 3. Build
    Write-Status "3/4: cargo build --workspace"
    $build = Invoke-Cargo @("build", "--workspace")
    if ($build.ExitCode -ne 0) {
        Write-ErrorDetail "Build failed."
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
                Write-ErrorDetail "Tests failed."
                Write-Host $test.Output
                exit 1
            }
            Write-Success "Tests passed"
        }
    } else {
        Write-Host "Skipping tests (use --no-verify to skip this hook)" -ForegroundColor Yellow
    }

    Write-Success "All pre-commit checks passed!"
}
finally {
    Pop-Location
}