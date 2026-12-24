param(
    [switch]$SkipTests,
    [string]$Version
)

$ErrorActionPreference = "Stop"
$Root = $PSScriptRoot
$Dist = Join-Path $Root "dist"
$Stage = Join-Path $Dist "_stage"

if ([string]::IsNullOrWhiteSpace($Version)) {
    if (-not [string]::IsNullOrWhiteSpace($env:VERSION)) {
        $Version = $env:VERSION
    } else {
        $CargoToml = Join-Path $Root "Cargo.toml"
        $VersionMatch = Get-Content -Path $CargoToml | Select-String -Pattern '^version = "([^"]+)"$' -CaseSensitive | Select-Object -First 1
        if (-not $VersionMatch) {
            throw "Could not extract version from $CargoToml."
        }
        $Version = $VersionMatch.Matches[0].Groups[1].Value
    }
}
$Version = $Version.Trim() -creplace '\Av', ''
if ($Version -cnotmatch '\A[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?\z') {
    throw "Invalid version '$Version': expected 3-component ASCII SemVer (e.g. 0.8.0 or 0.8.0-rc.1)."
}

Push-Location $Root
try {
    if (-not $SkipTests) {
        Write-Host "Running unit tests..." -ForegroundColor Cyan
        cargo test
        if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }
    }

    Write-Host "Building release binary (static CRT)..." -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }

    New-Item -ItemType Directory -Force -Path $Dist | Out-Null
    $ReleaseExe = Join-Path $Root "target\release\NemBlitzCaller.exe"
    $DistExe = Join-Path $Dist "NemBlitzCaller.exe"
    try {
        Copy-Item -Force $ReleaseExe $DistExe -ErrorAction Stop
    } catch {
        Write-Warning "dist\NemBlitzCaller.exe is currently open; skipped overwriting it (zip still uses the fresh release exe)."
    }

    # 1. Desktop portable bundle (includes optional addon folder + README)
    if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
    $DeskStage = Join-Path $Stage "NemBlitzCaller"
    New-Item -ItemType Directory -Force -Path $DeskStage | Out-Null
    Copy-Item -Force $ReleaseExe $DeskStage
    Copy-Item -Force (Join-Path $Root "README.txt") $DeskStage
    Copy-Item -Recurse -Force (Join-Path $Root "addon\NemBlitzBridge") (Join-Path $DeskStage "NemBlitzBridge")

    $DeskZip = Join-Path $Dist "NemBlitzCaller-v$Version-windows-x64.zip"
    if (Test-Path $DeskZip) { Remove-Item -Force $DeskZip }
    Compress-Archive -Path (Join-Path $DeskStage "*") -DestinationPath $DeskZip -CompressionLevel Optimal

    # 2. Standalone CurseForge / Interface\AddOns zip
    $AddonZip = Join-Path $Dist "NemBlitzBridge-120107.zip"
    if (Test-Path $AddonZip) { Remove-Item -Force $AddonZip }
    Compress-Archive -Path (Join-Path $Root "addon\NemBlitzBridge") -DestinationPath $AddonZip -CompressionLevel Optimal

    Remove-Item -Recurse -Force $Stage

    Write-Host "Done! Artifacts in ${Dist}:" -ForegroundColor Green
    Get-ChildItem $Dist | Select-Object Name, Length, LastWriteTime | Format-Table -AutoSize
} finally {
    Pop-Location
}
