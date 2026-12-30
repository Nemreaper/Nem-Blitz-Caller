param(
    [switch]$SkipTests,
    [string]$Version,
    [switch]$RequireInstaller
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
$PlistVersion = $Version -creplace '[-+].*\z', ''
if ($PlistVersion -cnotmatch '\A[0-9]+\.[0-9]+\.[0-9]+\z') {
    throw "Invalid numeric version '$PlistVersion' derived from '$Version'."
}

Push-Location $Root
try {
    if (-not $SkipTests) {
        Write-Host "Running unit and Lua 5.1 contract tests (NBC_REQUIRE_LUA51=1)..." -ForegroundColor Cyan
        $PrevRequireLua = $env:NBC_REQUIRE_LUA51
        $env:NBC_REQUIRE_LUA51 = "1"
        try {
            cargo test --locked
            if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }
        } finally {
            if ($null -eq $PrevRequireLua) {
                Remove-Item Env:NBC_REQUIRE_LUA51 -ErrorAction SilentlyContinue
            } else {
                $env:NBC_REQUIRE_LUA51 = $PrevRequireLua
            }
        }
    }

    Write-Host "Building release binary (static CRT + scrubbed paths)..." -ForegroundColor Cyan
    $CargoHome = if (-not [string]::IsNullOrWhiteSpace($env:CARGO_HOME)) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE ".cargo" }
    $RemapFlags = @(
        "--remap-path-prefix=$CargoHome=/cargo",
        "--remap-path-prefix=$($env:USERPROFILE)=/home",
        "--remap-path-prefix=$Root=/src",
        "-C", "link-arg=/PDBALTPATH:%_PDB%"
    )
    $TomlArray = ($RemapFlags | ForEach-Object { '"' + ($_ -replace '\\', '\\' -replace '"', '\"') + '"' }) -join ', '
    $CargoConfigArg = "target.x86_64-pc-windows-msvc.rustflags=[$TomlArray]"
    cargo build --release --locked --config $CargoConfigArg
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release --locked failed" }

    New-Item -ItemType Directory -Force -Path $Dist | Out-Null
    $ReleaseExe = Join-Path $Root "target\release\NemBlitzCaller.exe"

    # Verify zero local user-profile / username paths and zero dynamic VCRUNTIME140.dll refs leaked into the release binary.
    $ExeBytes = [System.IO.File]::ReadAllBytes($ReleaseExe)
    $ExeAscii = [System.Text.Encoding]::ASCII.GetString($ExeBytes)
    $ExeUtf16 = [System.Text.Encoding]::Unicode.GetString($ExeBytes)
    $LeakNeedles = @()
    if (-not [string]::IsNullOrWhiteSpace($env:USERPROFILE)) { $LeakNeedles += $env:USERPROFILE }
    if (-not [string]::IsNullOrWhiteSpace($env:USERNAME)) { $LeakNeedles += "Users\$($env:USERNAME)" }
    foreach ($Needle in ($LeakNeedles | Select-Object -Unique)) {
        $Pattern = [regex]::Escape($Needle)
        $AsciiHits = [regex]::Matches($ExeAscii, $Pattern, 'IgnoreCase').Count
        $Utf16Hits = [regex]::Matches($ExeUtf16, $Pattern, 'IgnoreCase').Count
        if ($AsciiHits -gt 0 -or $Utf16Hits -gt 0) {
            throw "Release binary $ReleaseExe leaked local user path '$Needle' (ASCII=$AsciiHits, UTF-16LE=$Utf16Hits)."
        }
    }
    $VcRuntimeHits = [regex]::Matches($ExeAscii, [regex]::Escape('VCRUNTIME140.dll'), 'IgnoreCase').Count
    if ($VcRuntimeHits -gt 0) {
        throw "Release binary $ReleaseExe references dynamic VCRUNTIME140.dll ($VcRuntimeHits hits); expected static CRT."
    }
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
    Copy-Item -Recurse -Force (Join-Path $Root "licenses") (Join-Path $DeskStage "licenses")
    Copy-Item -Recurse -Force (Join-Path $Root "addon\NemBlitzBridge") (Join-Path $DeskStage "NemBlitzBridge")

    $DeskZip = Join-Path $Dist "NemBlitzCaller-v$Version-windows-x64.zip"
    if (Test-Path $DeskZip) { Remove-Item -Force $DeskZip }
    Compress-Archive -Path (Join-Path $DeskStage "*") -DestinationPath $DeskZip -CompressionLevel Optimal

    # 2. Standalone CurseForge / Interface\AddOns zip (interface suffix derived from NemBlitzBridge.toc)
    $BridgeToc = Join-Path $Root "addon\NemBlitzBridge\NemBlitzBridge.toc"
    $TocRaw = (Get-Content -Path $BridgeToc -Raw).TrimStart([char]0xFEFF)
    $InterfaceMatch = [regex]::Match($TocRaw, '(?m)^##\s*Interface\s*:\s*([0-9]+)\b')
    if (-not $InterfaceMatch.Success) {
        throw "Could not extract '## Interface:' number from $BridgeToc."
    }
    $InterfaceVersion = $InterfaceMatch.Groups[1].Value
    $AddonZip = Join-Path $Dist "NemBlitzBridge-$InterfaceVersion.zip"
    if (Test-Path $AddonZip) { Remove-Item -Force $AddonZip }
    Compress-Archive -Path (Join-Path $Root "addon\NemBlitzBridge") -DestinationPath $AddonZip -CompressionLevel Optimal

    # 3. Per-user Windows Inno Setup installer (NemBlitzCaller.exe + README.txt only)
    $IsccCmd = Get-Command iscc -ErrorAction SilentlyContinue
    $IsccPath = $null
    if ($IsccCmd -and -not [string]::IsNullOrWhiteSpace($IsccCmd.Source) -and (Test-Path $IsccCmd.Source)) {
        $IsccPath = $IsccCmd.Source
    } else {
        $IsccCandidates = @(
            (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
            "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
            "C:\Program Files\Inno Setup 6\ISCC.exe"
        )
        foreach ($Candidate in $IsccCandidates) {
            if (-not [string]::IsNullOrWhiteSpace($Candidate) -and (Test-Path $Candidate)) {
                $IsccPath = $Candidate
                break
            }
        }
    }

    if (-not $IsccPath) {
        if ($RequireInstaller) {
            throw "ISCC.exe not found (Inno Setup 6 >= 6.3 required when -RequireInstaller is set)."
        }
        Write-Warning "ISCC.exe not found; skipping Windows Setup.exe installer build (install Inno Setup 6 or pass -RequireInstaller in CI)."
    } else {
        Write-Host "Building Windows Inno Setup installer via $IsccPath..." -ForegroundColor Cyan
        $InstallerStage = Join-Path $Stage "Installer"
        New-Item -ItemType Directory -Force -Path $InstallerStage | Out-Null
        Copy-Item -Force $ReleaseExe $InstallerStage
        Copy-Item -Force (Join-Path $Root "README.txt") $InstallerStage
        Copy-Item -Recurse -Force (Join-Path $Root "licenses") (Join-Path $InstallerStage "licenses")

        $AbsSourceDir = [System.IO.Path]::GetFullPath($InstallerStage)
        $AbsOutputDir = [System.IO.Path]::GetFullPath($Dist)
        $IssPath = [System.IO.Path]::GetFullPath((Join-Path $Root "Installer\Nem-Blitz-Caller.iss"))
        $AppVerNumeric = "$PlistVersion.0"
        $SetupExe = Join-Path $AbsOutputDir "NemBlitzCaller-v$Version-windows-x64-setup.exe"
        if (Test-Path $SetupExe) { Remove-Item -Force $SetupExe }

        & $IsccPath "/DAppVersion=$Version" "/DAppVerNumeric=$AppVerNumeric" "/DSourceDir=$AbsSourceDir" "/DOutputDir=$AbsOutputDir" $IssPath
        if ($LASTEXITCODE -ne 0) {
            throw "ISCC.exe failed with exit code $LASTEXITCODE"
        }
        if (-not (Test-Path $SetupExe) -or ((Get-Item $SetupExe).Length -le 0)) {
            throw "Expected installer artifact not found or empty: $SetupExe"
        }
    }

    Remove-Item -Recurse -Force $Stage

    Write-Host "Done! Artifacts in ${Dist}:" -ForegroundColor Green
    Get-ChildItem $Dist | Select-Object Name, Length, LastWriteTime | Format-Table -AutoSize
} finally {
    Pop-Location
}
