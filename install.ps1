param(
    [switch]$Launch
)

$ErrorActionPreference = "Stop"

$appName = "Radial Alt-Tab"
$appId = "RadialAltTab"
$version = "0.1.0"
$publisher = "dei1b"

$repoDir = $PSScriptRoot
$sourceExe = Join-Path $repoDir "target\release\radial-alt-tab.exe"
if (!(Test-Path $sourceExe)) {
    $sourceExe = Join-Path $repoDir "RadialAltTab.exe"
}
if (!(Test-Path $sourceExe)) {
    throw "Built binary not found. Run 'cargo build --release' first."
}

$installDir = Join-Path $env:LOCALAPPDATA "Programs\$appId"
$targetExe = Join-Path $installDir "RadialAltTab.exe"
$iconPath = Join-Path $installDir "RadialAltTab.ico"
$uninstallScript = Join-Path $installDir "uninstall.ps1"

New-Item -ItemType Directory -Force -Path $installDir | Out-Null

# Stop existing installed instance if running
$existing = Get-Process -Name "RadialAltTab" -ErrorAction SilentlyContinue | Where-Object {
    try { $_.Path -eq $targetExe } catch { $false }
}
if ($existing) {
    $existing | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 300
}

Copy-Item -Path $sourceExe -Destination $targetExe -Force

# Generate crisp 64x64 radial wheel .ico for Start Menu & Windows Installed Apps
Add-Type -AssemblyName System.Drawing
$size = 64
$bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
$cx = ($size - 1) / 2.0
$cy = ($size - 1) / 2.0
for ($y = 0; $y -lt $size; $y++) {
    for ($x = 0; $x -lt $size; $x++) {
        $dx = $x - $cx
        $dy = $y - $cy
        $r = [Math]::Sqrt($dx * $dx + $dy * $dy)
        $angle = [Math]::Atan2($dy, $dx)
        if ($r -le 29.5 -and $r -ge 13.5) {
            $isWedge = ($angle -gt -0.45 -and $angle -lt 0.45)
            $edge = [Math]::Min([Math]::Min(29.5 - $r, $r - 13.5), 1.0)
            $edge = [Math]::Max($edge, 0.0)
            if ($isWedge) {
                $t = ($r - 13.5) / 16.0
                $cr = [int](65 + 75 * $t)
                $cg = [int](115 + 85 * $t)
                $cb = [int](175 + 70 * $t)
                $ca = [int](255 * $edge)
            } else {
                $cr = 26; $cg = 31; $cb = 42; $ca = [int](248 * $edge)
            }
            $bmp.SetPixel($x, $y, [System.Drawing.Color]::FromArgb($ca, $cr, $cg, $cb))
        } elseif ($r -lt 13.5) {
            $edge = [Math]::Min([Math]::Max(13.5 - $r, 0.0), 1.0)
            $bmp.SetPixel($x, $y, [System.Drawing.Color]::FromArgb([int](238 * $edge), 14, 16, 22))
        }
    }
}

$msPng = New-Object System.IO.MemoryStream
$bmp.Save($msPng, [System.Drawing.Imaging.ImageFormat]::Png)
$pngBytes = $msPng.ToArray()
$msPng.Dispose()
$bmp.Dispose()

# Write standard PNG-in-ICO container
$fs = [System.IO.File]::Create($iconPath)
$bw = New-Object System.IO.BinaryWriter($fs)
$bw.Write([UInt16]0)                  # Reserved
$bw.Write([UInt16]1)                  # Type = ICO
$bw.Write([UInt16]1)                  # Count = 1
$bw.Write([Byte]$size)                # Width
$bw.Write([Byte]$size)                # Height
$bw.Write([Byte]0)                    # ColorCount
$bw.Write([Byte]0)                    # Reserved
$bw.Write([UInt16]1)                  # Planes
$bw.Write([UInt16]32)                 # BitCount
$bw.Write([UInt32]$pngBytes.Length)   # BytesInRes
$bw.Write([UInt32]22)                 # ImageOffset (6 + 16)
$bw.Write($pngBytes)
$bw.Flush()
$bw.Dispose()
$fs.Dispose()

# Create uninstaller script
$uninstallBody = @"
`$ErrorActionPreference = 'SilentlyContinue'
Get-Process -Name 'RadialAltTab' | Stop-Process -Force
Start-Sleep -Milliseconds 300
Remove-Item -Force '$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Radial Alt-Tab.lnk'
Remove-ItemProperty -Path 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -Name '$appId'
Remove-Item -Recurse -Force 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$appId'
Start-Process -WindowStyle Hidden cmd.exe -ArgumentList '/c timeout /t 1 /nobreak >nul & rmdir /s /q "$installDir"'
"@
Set-Content -Path $uninstallScript -Value $uninstallBody -Encoding UTF8

# Create Start Menu shortcut
$startMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$shortcutPath = Join-Path $startMenuDir "$appName.lnk"
$wsh = New-Object -ComObject WScript.Shell
$sc = $wsh.CreateShortcut($shortcutPath)
$sc.TargetPath = $targetExe
$sc.WorkingDirectory = $installDir
$sc.IconLocation = "$iconPath,0"
$sc.Description = "GTA-style 144Hz radial Alt+Tab window switcher"
$sc.Save()

# Register in Windows Settings -> Apps -> Installed apps (HKCU Uninstall key)
$uninstallReg = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$appId"
New-Item -Path $uninstallReg -Force | Out-Null
$sizeKB = [int][Math]::Ceiling((Get-Item $targetExe).Length / 1KB)
Set-ItemProperty -Path $uninstallReg -Name "DisplayName" -Value $appName
Set-ItemProperty -Path $uninstallReg -Name "DisplayVersion" -Value $version
Set-ItemProperty -Path $uninstallReg -Name "Publisher" -Value $publisher
Set-ItemProperty -Path $uninstallReg -Name "InstallLocation" -Value $installDir
Set-ItemProperty -Path $uninstallReg -Name "DisplayIcon" -Value $iconPath
Set-ItemProperty -Path $uninstallReg -Name "UninstallString" -Value "powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$uninstallScript`""
Set-ItemProperty -Path $uninstallReg -Name "QuietUninstallString" -Value "powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File `"$uninstallScript`""
Set-ItemProperty -Path $uninstallReg -Name "EstimatedSize" -Type DWord -Value $sizeKB
Set-ItemProperty -Path $uninstallReg -Name "NoModify" -Type DWord -Value 1
Set-ItemProperty -Path $uninstallReg -Name "NoRepair" -Type DWord -Value 1
Set-ItemProperty -Path $uninstallReg -Name "InstallDate" -Value (Get-Date -Format "yyyyMMdd")

# If auto-start was enabled pointing to the old Desktop exe, update it to the installed exe
$runReg = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$existingRun = (Get-ItemProperty -Path $runReg -Name $appId -ErrorAction SilentlyContinue).$appId
if ($existingRun) {
    Set-ItemProperty -Path $runReg -Name $appId -Value "`"$targetExe`""
}

Write-Output "Installed successfully!"
Write-Output "  Executable : $targetExe"
Write-Output "  Start Menu : $shortcutPath"
Write-Output "  Registry   : $uninstallReg"

if ($Launch) {
    Start-Process -FilePath $targetExe
}
