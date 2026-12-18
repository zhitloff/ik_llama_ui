<#
.SYNOPSIS
Shows or updates the application version in Cargo.toml.
.EXAMPLE
.\scripts\version.ps1
.\scripts\version.ps1 -Bump minor
.\scripts\version.ps1 -Set 0.2.0
#>
param(
    [string]$Set,
    [ValidateSet('major', 'minor', 'patch')]
    [string]$Bump
)

$ErrorActionPreference = 'Stop'
if ($Set -and $Bump) {
    Write-Error 'Use either -Set or -Bump, not both.'
    exit 1
}

$root = Split-Path -Parent $PSScriptRoot
$cargoToml = Join-Path $root 'Cargo.toml'
$raw = [System.IO.File]::ReadAllText($cargoToml)
$newline = if ($raw.Contains("`r`n")) { "`r`n" } else { "`n" }
$lines = $raw -split "`r?`n"
$inPackage = $false
$versionIndex = -1
$current = $null

for ($i = 0; $i -lt $lines.Length; $i++) {
    $line = $lines[$i]
    if ($line -match '^\s*\[([^\]]+)\]\s*$') {
        $inPackage = ($Matches[1].Trim() -eq 'package')
        continue
    }
    if ($inPackage -and $line -match '^\s*version\s*=\s*"([^"]+)"') {
        $versionIndex = $i
        $current = $Matches[1]
        break
    }
}

if (-not $current) {
    Write-Error 'Could not find [package] version in Cargo.toml.'
    exit 1
}

if (-not $Set -and -not $Bump) {
    Write-Output $current
    exit 0
}

$core = ($current -split '[-+]')[0]
$parts = $core -split '\.'
if ($parts.Length -ne 3) {
    Write-Error "Unsupported version format: $current"
    exit 1
}
$major = [int]$parts[0]
$minor = [int]$parts[1]
$patch = [int]$parts[2]

if ($Set) {
    if ($Set -notmatch '^\d+\.\d+\.\d+([+-][0-9A-Za-z.-]+)?$') {
        Write-Error "Version must look like 0.2.0 or 0.2.0-beta.1: $Set"
        exit 1
    }
    $next = $Set
} else {
    switch ($Bump) {
        'major' { $major++; $minor = 0; $patch = 0 }
        'minor' { $minor++; $patch = 0 }
        'patch' { $patch++ }
    }
    $next = "$major.$minor.$patch"
}

$lines[$versionIndex] = $lines[$versionIndex] -replace '"[^"]+"', ('"' + $next + '"')
[System.IO.File]::WriteAllText($cargoToml, ($lines -join $newline), [System.Text.UTF8Encoding]::new($false))

Push-Location $root
try {
    $ErrorActionPreference = 'Continue'
    & cargo check --quiet
    $code = $LASTEXITCODE
} finally {
    $ErrorActionPreference = 'Stop'
    Pop-Location
}
if ($code -ne 0) {
    Write-Error 'cargo check failed after updating the version.'
    exit $code
}

Write-Output $next
