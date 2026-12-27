#Requires -Version 5.1
$ErrorActionPreference = "Stop"

$RootDir = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $RootDir

$BundleDir = Join-Path $RootDir "dist\laser-guard-portable"

Write-Host "==> Building Windows release binaries (lg-cli.exe + lg-gui.exe)..."
cargo build --release -p lg-cli -p lg-gui
if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }

Write-Host "==> Assembling portable bundle at $BundleDir..."
$Dirs = @(
    $BundleDir,
    (Join-Path $BundleDir "profiles"),
    (Join-Path $BundleDir "fixtures"),
    (Join-Path $BundleDir "data"),
    (Join-Path $BundleDir "logs\pending_sync"),
    (Join-Path $BundleDir "logs\synced")
)
foreach ($d in $Dirs) {
    New-Item -ItemType Directory -Force -Path $d | Out-Null
}

Copy-Item -Force (Join-Path $RootDir "target\release\lg-cli.exe") (Join-Path $BundleDir "lg-cli.exe")
Copy-Item -Force (Join-Path $RootDir "target\release\lg-gui.exe") (Join-Path $BundleDir "lg-gui.exe")
Copy-Item -Force (Join-Path $RootDir "profiles\*.toml") (Join-Path $BundleDir "profiles\")
Copy-Item -Force (Join-Path $RootDir "fixtures\*.nc") (Join-Path $BundleDir "fixtures\")
if (Test-Path (Join-Path $RootDir "scripts\install-termux.sh")) {
    Copy-Item -Force (Join-Path $RootDir "scripts\install-termux.sh") (Join-Path $BundleDir "install-termux.sh")
}

if (Get-Command git -ErrorAction SilentlyContinue) {
    Write-Host "==> Creating portable Git bundle (laser-guard.bundle)..."
    git bundle create (Join-Path $BundleDir "laser-guard.bundle") --all
}

Write-Host "==> Running portable self-test..."
$CliExe = Join-Path $BundleDir "lg-cli.exe"
$StatusOut = & $CliExe status --force-offline
if ($LASTEXITCODE -ne 0) { throw "lg-cli.exe self-test failed with exit code $LASTEXITCODE" }
$StatusText = $StatusOut -join "`n"
Write-Host $StatusText

if ($StatusText -notmatch "Portable Mode:\s+ACTIVE") {
    throw "Portable Mode did not activate inside bundle!"
}
if ($StatusText -notmatch "Runtime Mode:\s+OFFLINE") {
    throw "--force-offline did not report OFFLINE mode!"
}

Write-Host "==> Windows portable bundle verified successfully at $BundleDir!"
