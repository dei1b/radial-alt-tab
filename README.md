# Wyndial

Formerly Radial Alt-Tab.

A native, ultra-lightweight GTA-style radial weapon wheel `Alt+Tab` window switcher for Windows 10 & 11 — written in Rust with GPU-accelerated Direct3D 11, Direct2D 1.1, DirectWrite, and DirectComposition locked to your monitor's native refresh rate (VSync).

## Features
- **GTA Weapon-Wheel Layout**: Obsidian radial ring with luminous blue highlight sweep, directional inner hub glow, and smooth per-slot icon hover scaling.
- **Optional Live Window Preview**: Displays a floating GPU-rendered thumbnail card of the selected window with configurable size (`180`–`560` px) and placement (`follow` beside the active wedge, or anchored `right`/`left`/`top`/`bottom`).
- **Native VSync GPU Rendering**: Direct3D 11 + Direct2D 1.1 + DirectComposition flip-model swapchain locked to your monitor's refresh rate with low idle CPU usage and delayed release of full-screen GPU resources after the wheel closes.
- **In-App Settings UI**: Right-click the tray icon → **Settings...** to visually customize accent color (8 swatches), blur radius, backdrop dim, wheel size, slot count (`6`/`8`/`10`/`12`), window preview (toggle, size, position), trigger hotkey, mouse aim, sound effects, and Windows startup.
- **Optional GTA-Style Sound Effects**: Synthesized zero-dependency open, tick, tab, and select audio feedback with adjustable volume.
- **Customizable Trigger Hotkeys**: Choose between `Alt+Tab`, `Alt+` `, `Caps Lock`, or `Alt+Space`.
- **Subtle Desktop Blur**: Fast, tunable Gaussian blur behind the wheel so your open windows softly show through.
- **APPS & PINNED Modes**: Switch between live open windows (`Q`) and pinned favorite apps (`E`) — selecting an unrunning pinned app launches it.
- **High-DPI Icon Support**: Crisp icons for both classic Win32 and UWP / Microsoft Store apps (`IShellItemImageFactory` + WIC fallback).
- **Multi-Monitor & High-DPI Aware**: Appears on the monitor under your cursor with Per-Monitor DPI v2 scaling.

## Controls

| Action | Control |
|---|---|
| Open wheel & cycle forward | Hold `Alt` + tap `Tab` (or custom trigger hotkey) |
| Cycle backward | Hold `Alt` + `Shift+Tab` |
| GTA-style radial aim | Move mouse while holding trigger key |
| Switch to selected app | Release `Alt` (or Left-Click wedge) |
| Quick pick slot 1–8 | Press `1`–`8` while wheel is open |
| Switch between **APPS** and **PINNED** | Press `Q` / `E` (or click the tabs in the center hub) |
| Pin / Unpin selected app | Press `P` (or Right-Click wedge) |
| Close selected window | Press `W` or `Delete` (or Middle-Click wedge) |
| Cancel without switching | Press `Esc` |

## System Tray

Right-click the radial wheel icon in the Windows system tray to:
- **Show Radial Wheel** (interactive preview mode)
- **Settings...** (open the visual Settings window)
- **Open Config Folder** (`%APPDATA%\RadialAltTab\config.json`)
- **Reload Config**
- **Start with Windows** (toggle auto-start on login)
- **Exit Wyndial**

The configuration folder retains its original name for compatibility with existing installations.

## Configuration (`%APPDATA%\RadialAltTab\config.json`)

All options can be configured via **Tray → Settings...** or edited directly:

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
  "sound_enabled": true,
  "sound_volume": 0.45,
  "trigger_hotkey": "alt_tab",
  "preview_enabled": true,
  "preview_size": 320.0,
  "preview_position": "follow",
  "pinned": []
}
```

- `preview_enabled`: Show or hide the live thumbnail preview card while the wheel is open (default `true`).
- `preview_size`: Preview card width in DIPs, clamped to `180.0`–`560.0` (default `320.0`).
- `preview_position`: Card placement — `"follow"` (beside the selected wedge), `"right"`, `"left"`, `"top"`, or `"bottom"` (default `"follow"`).

## Build from Source

Requires Rust (`x86_64-pc-windows-msvc`) and Visual Studio Build Tools on Windows:

```powershell
.\build-release.ps1
```

Outputs `dist\Wyndial-Setup.exe` and `dist\Wyndial-Portable.exe`.

## Notes
- **Elevated (Administrator) windows**: Due to Windows UIPI security rules, if an Administrator window currently has focus, a non-elevated keyboard hook cannot intercept `Alt+Tab` while inside that window. Run the executable as Administrator if you frequently switch away from elevated terminals/tools.

## License

Wyndial is licensed under the [MIT License](LICENSE), allowing use, modification, redistribution, and commercial use with the required copyright and license notices. Third-party dependencies retain their respective licenses.

## Code signing policy

Release executables are unsigned. Public releases use the standard build. Signing and UIAccess deployment are paused.

- Maintainer and release approver — [dei1b](https://github.com/dei1b).
- Release artifacts are built from this repository using the [GitHub Actions release workflow](.github/workflows/release.yml).
- Each signed release will require maintainer approval and identify its source tag or commit.
- Signed artifacts will be identified in the corresponding GitHub release notes.

The standard build runs without UIAccess. The optional UIAccess release pipeline builds a trusted-signed installer for a protected Program Files installation. Enrollment, signing credentials, and verification on Windows are required before distributing that build. See [UIAccess release instructions](UIACCESS.md).

## Privacy

Wyndial processes window titles, executable paths, and icons locally to display the switcher. Pinned applications and preferences are stored in the local configuration file described above. The application includes no telemetry, analytics, or automatic update checks. Applications launched through pinned entries and Windows shell services follow their own network behavior.
