<#
.SYNOPSIS
Builds a release executable and stores a versioned copy with build info in dist\.
#>
param(
    [switch]$SkipTests,
    [switch]$SkipBuild,
    [switch]$AllowRebuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$version = (& (Join-Path $PSScriptRoot 'version.ps1')).Trim()
if ($LASTEXITCODE -ne 0 -or -not $version) {
    Write-Error 'Could not read application version from Cargo.toml.'
    exit 1
}

$distCheck = Join-Path $root 'dist'
$artifactCheck = Join-Path $distCheck "ik-llama-ui-v$version-windows-x64.exe"
if ((Test-Path $artifactCheck) -and -not $AllowRebuild) {
    Write-Error "Distribution v$version already exists: $artifactCheck. Bump the version first: .\scripts\version.ps1 -Bump patch (or minor/major), then run build-release.ps1 again. Use -AllowRebuild only to intentionally rebuild the same version."
    exit 1
}

Push-Location $root
try {
    $ErrorActionPreference = 'Continue'
    if (-not $SkipTests) {
        & cargo test --quiet
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
    if (-not $SkipBuild) {
        & cargo build --release
        if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    }
} finally {
    $ErrorActionPreference = 'Stop'
    Pop-Location
}

$exe = Join-Path $root 'target\release\ik-llama-ui.exe'
if (-not (Test-Path $exe)) {
    Write-Error "Release executable not found: $exe"
    exit 1
}

$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$artifactName = "ik-llama-ui-v$version-windows-x64.exe"
$artifact = Join-Path $dist $artifactName
Copy-Item -Path $exe -Destination $artifact -Force
$sha = (Get-FileHash -Path $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
$size = (Get-Item $artifact).Length

$ErrorActionPreference = 'Continue'
$gitHash = (& git -C $root rev-parse --short=7 HEAD 2>$null)
if ($LASTEXITCODE -ne 0 -or -not $gitHash) {
    $gitHash = 'unknown'
} else {
    $gitHash = $gitHash.Trim()
    $dirty = (& git -C $root status --porcelain --untracked-files=no 2>$null)
    if ($dirty) { $gitHash = "$gitHash-dirty" }
}
$ErrorActionPreference = 'Stop'

$builtAt = [DateTime]::UtcNow.ToString('yyyy-MM-dd HH:mm:ss')
$info = @(
    "ik Llama UI v$version"
    "Artifact: $artifactName"
    "Size: $size bytes"
    "SHA-256: $sha"
    "Git: $gitHash"
    "Packaged (UTC): $builtAt"
) -join [Environment]::NewLine
[System.IO.File]::WriteAllText((Join-Path $dist 'build-info.txt'), $info + [Environment]::NewLine, [System.Text.UTF8Encoding]::new($false))

Write-Host "Version: v$version"
Write-Host "Artifact: $artifact"
Write-Host "SHA-256: $sha"
exit 0
