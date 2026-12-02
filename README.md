# Radial Alt-Tab

A native, ultra-lightweight GTA-style radial weapon wheel `Alt+Tab` window switcher for Windows 10 & 11 — written in Rust with GPU-accelerated Direct3D 11, Direct2D 1.1, DirectWrite, and DirectComposition locked to your monitor's native refresh rate (60/120/144/240 Hz VSync).

## Features
- **GTA Weapon-Wheel Layout**: 8-wedge obsidian radial ring with luminous blue highlight sweep, directional inner hub glow, and smooth per-slot icon hover scaling.
- **Native 144 Hz+ GPU Rendering**: Direct3D 11 + Direct2D 1.1 + DirectComposition flip-model swapchain locked to hardware VSync (`Present(1, 0)` + `DwmFlush`) with **0% idle CPU** and **~1.8 MB idle Working Set**.
- **Subtle Desktop Blur**: Fast, tunable Gaussian blur behind the wheel so your open windows softly show through.
- **APPS & PINNED Modes**: Switch between live open windows (`Q`) and pinned favorite apps (`E`) — selecting an unrunning pinned app launches it.
- **High-DPI Icon Support**: Crisp icons for both classic Win32 and UWP / Microsoft Store apps (`IShellItemImageFactory` + WIC fallback).
- **Multi-Monitor & High-DPI Aware**: Appears on the monitor under your cursor with Per-Monitor DPI v2 scaling.

## Controls

| Action | Control |
|---|---|
| Open wheel & cycle forward | Hold `Alt` + tap `Tab` |
| Cycle backward | Hold `Alt` + `Shift+Tab` |
| GTA-style radial aim | Move mouse while holding `Alt` |
| Switch to selected app | Release `Alt` (or Left-Click wedge) |
| Quick pick slot 1–8 | Press `1`–`8` while wheel is open |
| Switch between **APPS** and **PINNED** | Press `Q` / `E` (or click the tabs in the center hub) |
| Pin / Unpin selected app | Press `P` (or Right-Click wedge) |
| Close selected window | Press `W` or `Delete` (or Middle-Click wedge) |
| Cancel without switching | Press `Esc` |

## System Tray

Right-click the radial wheel icon in the Windows system tray to:
- **Show Radial Wheel** (interactive preview mode)
- **Open Config Folder** (`%APPDATA%\RadialAltTab\config.json`)
- **Reload Config**
- **Start with Windows** (toggle auto-start on login)
- **Exit Radial Alt-Tab**

## Customization (`%APPDATA%\RadialAltTab\config.json`)

```json
{
  "slots_per_wheel": 8,
  "outer_radius": 264.0,
  "inner_radius": 136.0,
  "accent_color": [104, 162, 220],
  "backdrop_opacity": 0.46,
  "blur_backdrop": true,
  "blur_radius": 8.0,
  "mouse_aim": true,
  "mouse_deadzone": 28.0,
  "pinned": []
}
```

## Build from Source

Requires Rust (`x86_64-pc-windows-msvc`) and Visual Studio Build Tools on Windows:

```powershell
cargo build --release
```

Output binary: `target\release\radial-alt-tab.exe`

## Notes
- **Elevated (Administrator) windows**: Due to Windows UIPI security rules, if an Administrator window currently has focus, a non-elevated keyboard hook cannot intercept `Alt+Tab` while inside that window. Run the executable as Administrator if you frequently switch away from elevated terminals/tools.
