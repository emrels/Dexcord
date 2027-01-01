# Sets the version of everything that is released together: the workspace, what
# its crates ask of each other, the plugins and the lock files.
param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent

if ($Version -notmatch '^\d+\.\d+\.\d+(-[A-Za-z0-9.-]+)?$') { throw "Not a version: $Version" }

# Only what the pattern matches changes: the rest of the file stays byte for byte.
function Set-InFile([string]$File, [string]$Pattern, [string]$Replacement) {
    $content = [IO.File]::ReadAllText($File)
    [IO.File]::WriteAllText($File, [regex]::Replace($content, $Pattern, $Replacement))
}

$own = '(?m)^version = "[^"]*"'
$plugins = @(Get-ChildItem (Join-Path $root 'plugins\*\Cargo.toml') | ForEach-Object FullName)
foreach ($manifest in @(Join-Path $root 'Cargo.toml') + $plugins) {
    Set-InFile $manifest $own "version = `"$Version`""
}
foreach ($crate in Get-ChildItem (Join-Path $root 'crates\*\Cargo.toml')) {
    Set-InFile $crate.FullName '(path = "\.\./[^"]+", version = )"[^"]*"' "`$1`"$Version`""
}

$locked = @((Join-Path $root 'Cargo.toml'), (Join-Path $root 'dev\Cargo.toml')) + $plugins
foreach ($manifest in $locked) {
    cargo update --workspace --manifest-path $manifest
    if ($LASTEXITCODE) { throw "Could not update the lock file of $manifest" }
}
