# Copyright (c) Tadeop. All rights reserved.
# Helonium v2.2 Cross-Platform Installer for Windows (PC / ARM64)

param(
    [string]$Version = "latest",
    [string]$FromLocal = "",
    [string]$Prefix = "$env:USERPROFILE\.helonium",
    [switch]$NoEditors,
    [switch]$NoPathModify
)

$ErrorActionPreference = "Stop"
$Repo = if ($env:HELO_REPO) { $env:HELO_REPO } else { "Codernic-dev/helonium.dev" }
$Token = if ($env:GITHUB_TOKEN) { $env:GITHUB_TOKEN } elseif ($env:GH_TOKEN) { $env:GH_TOKEN } else { "" }

$Arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant()
if ($Arch -eq "arm64") {
    throw "Prebuilt Windows ARM64 (aarch64-pc-windows-msvc) binaries are not yet published; please build from source with Cargo (`cargo build --release --bin helo --bin helo-host`)."
}
$Target = "x86_64-pc-windows-msvc"

function Assert-Checksum {
    param([string]$ArchivePath, [string]$SumsPath)
    if (-not (Test-Path $SumsPath)) {
        throw "Missing SHA256SUMS.txt ($SumsPath); refusing unverified install."
    }
    $base = [System.IO.Path]::GetFileName($ArchivePath)
    $match = Get-Content $SumsPath | Where-Object { $_ -match ("^([0-9a-fA-F]{64})\s+\*?" + [regex]::Escape($base) + "$") } | Select-Object -First 1
    if (-not ($match -and ($match -match "^([0-9a-fA-F]{64})"))) {
        throw "No SHA-256 checksum entry for $base in $SumsPath; refusing unverified install."
    }
    $expected = $Matches[1].ToLowerInvariant()
    $actual = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        throw "SHA-256 mismatch for $base (expected $expected, got $actual)"
    }
    Write-Host "Verified SHA-256: $actual"
}

$WorkDir = Join-Path ([System.IO.Path]::GetTempPath()) ("helo-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $WorkDir | Out-Null

try {
    $ArchivePath = ""
    if (-not [string]::IsNullOrWhiteSpace($FromLocal)) {
        if (-not (Test-Path $FromLocal)) { throw "Local archive not found: $FromLocal" }
        $ArchivePath = (Resolve-Path $FromLocal).Path
        $SumsCandidate = Join-Path (Split-Path -Parent $ArchivePath) "SHA256SUMS.txt"
        Assert-Checksum -ArchivePath $ArchivePath -SumsPath $SumsCandidate
    }
    else {
        $Headers = @{ "User-Agent" = "helonium-installer" }
        if ($Token) { $Headers["Authorization"] = "Bearer $Token" }

        $Tag = if ($Version -eq "latest") { "latest" } else { "v" + $Version.TrimStart("v") }
        $ApiUrl = if ($Tag -eq "latest") { "https://api.github.com/repos/$Repo/releases/latest" } else { "https://api.github.com/repos/$Repo/releases/tags/$Tag" }

        $Release = Invoke-RestMethod -Uri $ApiUrl -Headers $Headers
        $PlainVer = $Release.tag_name.TrimStart("v")
        $ArchiveName = "helonium-$PlainVer-$Target.zip"
        $ArchiveAsset = $Release.assets | Where-Object { $_.name -eq $ArchiveName } | Select-Object -First 1
        if (-not $ArchiveAsset) {
            throw "Release $($Release.tag_name) does not contain asset $ArchiveName"
        }

        $ArchivePath = Join-Path $WorkDir $ArchiveName
        $SumsPath = Join-Path $WorkDir "SHA256SUMS.txt"
        $DlHeaders = @{ "User-Agent" = "helonium-installer" }
        if ($Token) {
            $DlHeaders["Authorization"] = "Bearer $Token"
            $DlHeaders["Accept"] = "application/octet-stream"
            $AssetUrl = $ArchiveAsset.url
        } else {
            $AssetUrl = $ArchiveAsset.browser_download_url
        }

        Write-Host "Downloading $ArchiveName ($($Release.tag_name))..."
        Invoke-WebRequest -Uri $AssetUrl -Headers $DlHeaders -OutFile $ArchivePath

        $SumsAsset = $Release.assets | Where-Object { $_.name -eq "SHA256SUMS.txt" } | Select-Object -First 1
        if (-not $SumsAsset) {
            throw "Release $($Release.tag_name) is missing SHA256SUMS.txt; refusing unverified install."
        }
        $SumsUrl = if ($Token) { $SumsAsset.url } else { $SumsAsset.browser_download_url }
        Invoke-WebRequest -Uri $SumsUrl -Headers $DlHeaders -OutFile $SumsPath
        Assert-Checksum -ArchivePath $ArchivePath -SumsPath $SumsPath
    }

    $ExtractDir = Join-Path $WorkDir "extract"
    Expand-Archive -Path $ArchivePath -DestinationPath $ExtractDir -Force
    $BundleRoot = (Get-ChildItem -Path $ExtractDir -Directory | Select-Object -First 1).FullName

    New-Item -ItemType Directory -Force -Path $Prefix | Out-Null
    foreach ($sub in @("bin", "packages", "editors", "docs")) {
        $dst = Join-Path $Prefix $sub
        if (Test-Path $dst) { Remove-Item $dst -Recurse -Force }
        $src = Join-Path $BundleRoot $sub
        if (Test-Path $src) { Copy-Item $src $dst -Recurse -Force }
    }
    $readmeSrc = Join-Path $BundleRoot "README-INSTALL.txt"
    if (Test-Path $readmeSrc) { Copy-Item $readmeSrc (Join-Path $Prefix "README-INSTALL.txt") -Force }

    if (-not $NoEditors -and (Test-Path (Join-Path $Prefix "editors"))) {
        $VscodeSrc = Join-Path $Prefix "editors\vscode"
        foreach ($ideDir in @(
            (Join-Path $env:USERPROFILE ".vscode\extensions"),
            (Join-Path $env:USERPROFILE ".cursor\extensions"),
            (Join-Path $env:USERPROFILE ".antigravity\extensions")
        )) {
            $parent = Split-Path -Parent $ideDir
            if ((Test-Path $parent) -or $ideDir.EndsWith(".vscode\extensions")) {
                New-Item -ItemType Directory -Force -Path $ideDir | Out-Null
                $dest = Join-Path $ideDir "helonium.helonium-language-support-2.3.1"
                if (Test-Path $dest) { Remove-Item $dest -Recurse -Force }
                Copy-Item $VscodeSrc $dest -Recurse -Force
                Write-Host "Installed Helonium IDE extension -> $dest"
            }
        }

        $AgySrc = Join-Path $Prefix "editors\antigravity-plugin"
        if (Test-Path $AgySrc) {
            $AgyDest = Join-Path $env:USERPROFILE ".gemini\config\plugins\helonium"
            New-Item -ItemType Directory -Force -Path (Split-Path -Parent $AgyDest) | Out-Null
            if (Test-Path $AgyDest) { Remove-Item $AgyDest -Recurse -Force }
            Copy-Item $AgySrc $AgyDest -Recurse -Force
            Write-Host "Installed Antigravity Helonium plugin -> $AgyDest"
        }

        $ClaudeSrc = Join-Path $Prefix "editors\claude-code\skills\helonium"
        if (Test-Path $ClaudeSrc) {
            $ClaudeDest = Join-Path $env:USERPROFILE ".claude\skills\helonium"
            New-Item -ItemType Directory -Force -Path (Split-Path -Parent $ClaudeDest) | Out-Null
            if (Test-Path $ClaudeDest) { Remove-Item $ClaudeDest -Recurse -Force }
            Copy-Item $ClaudeSrc $ClaudeDest -Recurse -Force
            Write-Host "Installed Claude Code Helonium skill -> $ClaudeDest"
        }
    }

    $BinDir = Join-Path $Prefix "bin"
    if (-not $NoPathModify) {
        $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
        $Entries = if ($UserPath) { $UserPath -split ";" } else { @() }
        if ($Entries -notcontains $BinDir) {
            $NewPath = if ([string]::IsNullOrWhiteSpace($UserPath)) { $BinDir } else { "$UserPath;$BinDir" }
            [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
            Write-Host "Added $BinDir to User PATH (restart terminal to pick up PATH changes)."
        }
    }

    Write-Host "`nHelonium installed cleanly into: $Prefix"
    Write-Host "Verify with: `"$BinDir\helo.exe`" --version"
}
finally {
    if (Test-Path $WorkDir) { Remove-Item $WorkDir -Recurse -Force }
}
