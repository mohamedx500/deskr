param(
    [string]$OutDir = "dist",
    [switch]$SkipSmoke,
    [switch]$RequireMsi
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot
try {
    $cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
    if (Test-Path $cargoBin) {
        $env:PATH = "$cargoBin;$env:PATH"
    }
    if (-not $env:CARGO_TARGET_DIR) {
        $env:CARGO_TARGET_DIR = Join-Path $env:USERPROFILE ".cache\deskr-target"
    }
    $argsList = @("xtask", "package", "--out-dir", $OutDir)
    if ($SkipSmoke) { $argsList += "--skip-smoke" }
    if ($RequireMsi) { $argsList += "--require-msi" }
    & cargo @argsList
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
} finally {
    Pop-Location
}
