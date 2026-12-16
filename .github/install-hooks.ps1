<#
.SYNOPSIS
Installs Dexcord git hooks (pre-commit) locally.

.DESCRIPTION
Creates a pre-commit hook that runs the quality gate before each commit.
Run this script once after cloning the repository.
Works on Windows (PowerShell), Git Bash, WSL, Linux, macOS.
#>

$ErrorActionPreference = "Stop"

function Write-Status {
    param([string]$Message)
    Write-Host "=== $Message ===" -ForegroundColor Cyan
}

function Write-Success {
    param([string]$Message)
    Write-Host "SUCCESS: $Message" -ForegroundColor Green
}

function Write-ErrorDetail {
    param([string]$Message)
    Write-Host "ERROR: $Message" -ForegroundColor Red
}

# Find repo root
$repoRoot = git rev-parse --show-toplevel 2>$null
if (-not $repoRoot) {
    Write-ErrorDetail "Not in a git repository"
    exit 1
}

$hooksDir = Join-Path $repoRoot ".git\hooks"
$preCommitHook = Join-Path $hooksDir "pre-commit"
$sourceHookPs = Join-Path $repoRoot ".github\pre-commit-hook.ps1"
$sourceHookSh = Join-Path $repoRoot ".github\pre-commit-hook.sh"

if (-not (Test-Path $sourceHookPs) -or -not (Test-Path $sourceHookSh)) {
    Write-ErrorDetail "Source hooks not found in .github/"
    exit 1
}

# Create hooks directory if it doesn't exist
if (-not (Test-Path $hooksDir)) {
    New-Item -ItemType Directory -Path $hooksDir | Out-Null
}

# Create pre-commit hook (POSIX shell - works everywhere including Git Bash on Windows)
$hookContent = Get-Content $sourceHookSh -Raw

# Write the hook
Set-Content -Path $preCommitHook -Value $hookContent -Encoding ascii -NoNewline

# Make executable
& git update-index --chmod=+x "$preCommitHook" 2>$null

Write-Success "Pre-commit hook installed at $preCommitHook"
Write-Host ""
Write-Host "The hook will run these checks before each commit:"
Write-Host "  1. cargo fmt --check --all"
Write-Host "  2. cargo clippy --all-targets -- -D warnings"
Write-Host "  3. cargo build --workspace"
Write-Host "  4. cargo test --manifest-path dev/Cargo.toml"
Write-Host ""
Write-Host "To skip the hook for a specific commit, use:"
Write-Host "  git commit --no-verify"
Write-Host ""
Write-Host "To run checks manually without committing:"
Write-Host "  .\dev\check.ps1"
Write-Host ""
Write-Host "The hook uses the POSIX shell version (.github/pre-commit-hook.sh) which works on:"
Write-Host "  - Windows (Git Bash, PowerShell via sh.exe)"
Write-Host "  - WSL / Linux / macOS (native bash/sh)"