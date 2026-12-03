param(
    [ValidateSet('App', 'Installer')][string]$Stage = 'App',
    [string]$SignedApp
)
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$output = Join-Path $root 'dist/uiaccess'
New-Item -ItemType Directory -Force -Path $output | Out-Null

if ($Stage -eq 'App') {
    Push-Location $root
    try {
        cargo build --release --features uiaccess --target-dir target/uiaccess
        if ($LASTEXITCODE) { throw 'UIAccess app build failed' }
    } finally { Pop-Location }
    $candidate = Join-Path $output 'Wyndial.exe'
    Copy-Item (Join-Path $root 'target/uiaccess/release/wyndial.exe') $candidate -Force
    & (Join-Path $root 'scripts/Test-Release.ps1') -AppPath $candidate -UiAccess
    Write-Output "Unsigned UIAccess candidate requires trusted signing before installation: $candidate"
} else {
    if (-not $SignedApp) { throw '-SignedApp is required for the Installer stage' }
    $payload = (Resolve-Path -LiteralPath $SignedApp).Path
    & (Join-Path $root 'scripts/Test-Release.ps1') -AppPath $payload -UiAccess -RequireSignature
    $previousPayload = $env:WYNDIAL_APP_PAYLOAD
    Push-Location (Join-Path $root 'installer')
    try {
        $env:WYNDIAL_APP_PAYLOAD = $payload
        cargo build --release --features uiaccess --target-dir target/uiaccess
        if ($LASTEXITCODE) { throw 'UIAccess installer build failed' }
    } finally {
        $env:WYNDIAL_APP_PAYLOAD = $previousPayload
        Pop-Location
    }
    $setup = Join-Path $output 'Wyndial-UIAccess-Setup.exe'
    Copy-Item (Join-Path $root 'installer/target/uiaccess/release/wyndial-setup.exe') $setup -Force
    & (Join-Path $root 'scripts/Test-Release.ps1') -AppPath $payload -SetupPath $setup -UiAccess
    Write-Output "Installer embeds the verified signed payload and requires signing before release: $setup"
}
