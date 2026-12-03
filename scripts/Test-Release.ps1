param(
    [Parameter(Mandatory)][string]$AppPath,
    [string]$SetupPath,
    [switch]$UiAccess,
    [switch]$RequireSignature
)
$ErrorActionPreference = 'Stop'
$mt = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\mt.exe" |
    Sort-Object FullName -Descending | Select-Object -First 1
if (-not $mt) { throw 'Windows SDK mt.exe is required for manifest verification' }

function Test-Executable([string]$Path, [string]$Level, [string]$Access) {
    $binary = Get-Item -LiteralPath $Path
    if ($binary.VersionInfo.ProductName -notlike 'Wyndial*') {
        throw "Unexpected product name in $Path"
    }
    $manifest = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString() + '.manifest')
    try {
        & $mt.FullName -nologo "-inputresource:$($binary.FullName);#1" "-out:$manifest"
        if ($LASTEXITCODE) { throw "Could not extract manifest from $Path" }
        [xml]$xml = Get-Content -LiteralPath $manifest -Raw
        $execution = $xml.SelectSingleNode("//*[local-name()='requestedExecutionLevel']")
        if (-not $execution -or $execution.level -ne $Level -or $execution.uiAccess -ne $Access) {
            throw "Expected level=$Level uiAccess=$Access in $Path"
        }
        if ($RequireSignature -and (Get-AuthenticodeSignature -FilePath $binary.FullName).Status -ne 'Valid') {
            throw "A valid, trusted Authenticode signature is required for $Path"
        }
    } finally {
        Remove-Item -LiteralPath $manifest -ErrorAction SilentlyContinue
    }
}
$appAccess = if ($UiAccess) { 'true' } else { 'false' }
Test-Executable $AppPath 'asInvoker' $appAccess
if ($SetupPath) {
    $setupLevel = if ($UiAccess) { 'requireAdministrator' } else { 'asInvoker' }
    Test-Executable $SetupPath $setupLevel 'false'
}
Write-Output 'Release metadata, manifests, and requested signatures passed verification.'
