param(
    [switch]$Launch,
    [switch]$Rebuild
)

$ErrorActionPreference = "Stop"

$repoDir = $PSScriptRoot
$setupExe = Join-Path $repoDir "dist\RadialAltTab-Setup.exe"

if ($Rebuild -or !(Test-Path $setupExe)) {
    & (Join-Path $repoDir "build-release.ps1")
}

$p = Start-Process -FilePath $setupExe -ArgumentList "--silent" -Wait -PassThru
if ($p.ExitCode -ne 0) {
    throw "RadialAltTab-Setup.exe --silent failed with exit code $($p.ExitCode)"
}

$targetExe = Join-Path $env:LOCALAPPDATA "Programs\RadialAltTab\RadialAltTab.exe"
Write-Output "Installed successfully: $targetExe"

if ($Launch) {
    Start-Process -FilePath $targetExe
}
