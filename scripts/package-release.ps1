# Copyright (c) Tadeop. All rights reserved.
# Windows release packager for Helonium v2.1 compiler binaries + full IDE/AI SDKs.

param(
    [string]$Version = "2.1.0",
    [string]$Target = "x86_64-pc-windows-msvc",
    [string]$OutDir = ""
)

$ErrorActionPreference = "Stop"
$Version = $Version.TrimStart("v")
$RootDir = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = Join-Path $RootDir "dist"
}

Push-Location $RootDir
try {
    Write-Host "Building Helonium v$Version release binaries for $Target..."
    & cargo build --release --target $Target --bin helo --bin helo-host
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }
    $MigrateManifest = Join-Path $RootDir "tools\helo-migrate\Cargo.toml"
    if (Test-Path $MigrateManifest) {
        & cargo build --release --manifest-path $MigrateManifest --target $Target
        if ($LASTEXITCODE -ne 0) {
            throw "helo-migrate build failed with exit code $LASTEXITCODE"
        }
    }

    $TargetBase = (cargo metadata --format-version=1 --no-deps | ConvertFrom-Json).target_directory
    if ([string]::IsNullOrWhiteSpace($TargetBase)) {
        $TargetBase = Join-Path $RootDir "target"
    }
    $BinDir = Join-Path $TargetBase "$Target\release"
    if (-not (Test-Path (Join-Path $BinDir "helo.exe"))) {
        $BinDir = Join-Path $TargetBase "release"
    }

    $PkgName = "helonium-$Version-$Target"
    $StageDir = Join-Path ([System.IO.Path]::GetTempPath()) ("helo-pkg-" + [System.Guid]::NewGuid().ToString("N"))
    $BundleDir = Join-Path $StageDir $PkgName

    New-Item -ItemType Directory -Force -Path (Join-Path $BundleDir "bin") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $BundleDir "editors") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $BundleDir "docs") | Out-Null
    New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

    Copy-Item (Join-Path $BinDir "helo.exe") (Join-Path $BundleDir "bin\helo.exe") -Force
    Copy-Item (Join-Path $BinDir "helo-host.exe") (Join-Path $BundleDir "bin\helo-host.exe") -Force
    $MigrateBase = $TargetBase
    if (Test-Path $MigrateManifest) {
        $MigrateBase = (cargo metadata --manifest-path $MigrateManifest --format-version=1 --no-deps | ConvertFrom-Json).target_directory
        if ([string]::IsNullOrWhiteSpace($MigrateBase)) {
            $MigrateBase = Join-Path $RootDir "tools\helo-migrate\target"
        }
    }
    $MigrateExe = Join-Path $MigrateBase "$Target\release\helo-migrate.exe"
    if (-not (Test-Path $MigrateExe)) { $MigrateExe = Join-Path $MigrateBase "release\helo-migrate.exe" }
    if (-not (Test-Path $MigrateExe)) { $MigrateExe = Join-Path $RootDir "tools\helo-migrate\target\$Target\release\helo-migrate.exe" }
    if (-not (Test-Path $MigrateExe)) { $MigrateExe = Join-Path $RootDir "tools\helo-migrate\target\release\helo-migrate.exe" }
    if (-not (Test-Path $MigrateExe)) {
        throw "helo-migrate.exe missing after cargo build"
    }
    Copy-Item $MigrateExe (Join-Path $BundleDir "bin\helo-migrate.exe") -Force
    Copy-Item (Join-Path $RootDir "LICENSE") (Join-Path $BundleDir "LICENSE") -Force

    foreach ($sub in @("antigravity-plugin", "claude-code", "neovim", "textmate", "vscode", "zed")) {
        $srcSub = Join-Path $RootDir "editors\$sub"
        if (Test-Path $srcSub) {
            $dstSub = Join-Path $BundleDir "editors\$sub"
            Copy-Item $srcSub $dstSub -Recurse -Force -Exclude "node_modules", "build"
        }
    }

    $tsDst = Join-Path $BundleDir "editors\tree-sitter"
    New-Item -ItemType Directory -Force -Path $tsDst | Out-Null
    foreach ($item in @("Cargo.toml", "grammar.js", "highlights.scm", "package.json", "tree-sitter.json", "bindings", "queries", "src")) {
        $srcItem = Join-Path $RootDir "editors\tree-sitter\$item"
        if (Test-Path $srcItem) {
            Copy-Item $srcItem (Join-Path $tsDst $item) -Recurse -Force
        }
    }

    $pkgsDst = Join-Path $BundleDir "packages"
    New-Item -ItemType Directory -Force -Path $pkgsDst | Out-Null
    Get-ChildItem -Path (Join-Path $RootDir "packages") -Directory -Filter "helo-*" -ErrorAction SilentlyContinue | ForEach-Object {
        $dstPkg = Join-Path $pkgsDst $_.Name
        Copy-Item $_.FullName $dstPkg -Recurse -Force -Exclude "target", ".git"
    }

    Copy-Item (Join-Path $RootDir "docs\public\llms.txt") (Join-Path $BundleDir "docs\llms.txt") -Force

    $readmeText = @"
Helonium v$Version ($Target) - Compiler & SDK Bundle
========================================================================

Contents:
  bin\helo.exe, bin\helo-host.exe  Native compiler, JIT, test runner, linter, Helonium UI & LSP
  bin\helo-migrate.exe             Rust-to-Helonium clean-architecture AST migrator
  packages\helo-*                  Official std packages (math, kernels, patterns, physics, compute, agent, ui)
  editors\vscode\                  VS Code / Cursor / Antigravity IDE extension + LSP
  editors\antigravity-plugin\      Global Antigravity plugin (skill + rules)
  editors\claude-code\             Global Claude Code skill
  editors\tree-sitter\             Tree-sitter grammar, C11 parser.c & queries
  editors\zed\, editors\neovim\    Zed & Neovim configs
  docs\llms.txt                    AI-ready Helonium v2.0 language reference
  LICENSE                          Apache-2.0 Open-Core License (https://github.com/Codernic-dev/helonium.dev)
"@
    Set-Content -Path (Join-Path $BundleDir "README-INSTALL.txt") -Value $readmeText -Encoding UTF8

    $ArchivePath = Join-Path $OutDir "$PkgName.zip"
    if (Test-Path $ArchivePath) { Remove-Item $ArchivePath -Force }
    Compress-Archive -Path $BundleDir -DestinationPath $ArchivePath -CompressionLevel Optimal

    $Hash = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLowerInvariant()
    $SumsPath = Join-Path $OutDir "SHA256SUMS.txt"
    $Existing = @()
    if (Test-Path $SumsPath) {
        $Existing = Get-Content $SumsPath | Where-Object { $_ -notmatch ("  " + [regex]::Escape("$PkgName.zip") + "$") }
    }
    $Existing += "$Hash  $PkgName.zip"
    Set-Content -Path $SumsPath -Value $Existing -Encoding ASCII

    if (Test-Path $StageDir) { Remove-Item $StageDir -Recurse -Force }
    Write-Host "Created: $ArchivePath"
    Write-Host "SHA256 : $Hash"
}
finally {
    Pop-Location
}
