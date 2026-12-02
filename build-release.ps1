$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$dist = Join-Path $root "dist"

Write-Host "==> 1/2 Building Radial Alt-Tab (release)..." -ForegroundColor Cyan
Push-Location $root
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "Main app build failed" }
Pop-Location

Write-Host "==> 2/2 Building RadialAltTab-Setup.exe (release)..." -ForegroundColor Cyan
Push-Location (Join-Path $root "installer")
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "Installer build failed" }
Pop-Location

New-Item -ItemType Directory -Force -Path $dist | Out-Null
$setupOut = Join-Path $dist "RadialAltTab-Setup.exe"
$portableOut = Join-Path $dist "RadialAltTab-Portable.exe"

Copy-Item (Join-Path $root "installer\target\release\radial-alt-tab-setup.exe") $setupOut -Force
Copy-Item (Join-Path $root "target\release\radial-alt-tab.exe") $portableOut -Force

Write-Host ""
Write-Host "Release artifacts ready:" -ForegroundColor Green
Get-Item $setupOut, $portableOut | ForEach-Object {
    Write-Host ("  {0,-28} {1,6:N1} KB" -f $_.Name, ($_.Length / 1KB))
}
