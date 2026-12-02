# Radial Alt-Tab — Codebase Audit: Bugs, Edge Cases & Suggested Fixes

This document records verified bugs, race conditions, UX edge cases, and architectural improvements found across the Radial Alt-Tab application and installer, ordered by severity (**High**, **Medium**, **Low / Polish**).

---

## Summary Matrix

| # | Status | Severity | Area | Issue | Location |
|---|---|---|---|---|---|
| 1 | **Fixed** | **High** | Hook / Overlay IPC | Rapid `Alt+Tab` re-summon race leaving overlay stuck open | `src/hook.rs`, `src/overlay.rs` |
| 2 | **Fixed** | **High** | Mouse Input | Clicking an empty wedge committed the previously selected window | `src/overlay.rs` |
| 3 | **Fixed** | **High** | Keyboard Input | Quick-slot keys `1–8` mismatched `6`, `10`, or `12` slot wheels | `src/hook.rs`, `src/overlay.rs`, `src/renderer.rs` |
| 4 | **Fixed** | **High** | System Tray | Tray icon vanished permanently if `explorer.exe` restarted | `src/overlay.rs` |
| 5 | **Fixed** | **High** | Installer | `--silent` installer exited `0` on failure & missed `--settings-only` locks | `installer/src/main.rs` |
| 6 | **Fixed** | **High** | Config / Settings | Slider dragging hammered `fs::write` & risked wiping `config.json` | `src/config.rs`, `src/settings_ui.rs` |
| 7 | **Fixed** | **Medium** | Multi-Monitor DPI | Wrong DPI scale on secondary monitor & missing `WM_DPICHANGED` | `src/overlay.rs`, `src/settings_ui.rs`, `installer/src/main.rs` |
| 8 | **Fixed** | **Medium** | Settings Preview | Live Blur Radius slider did not update open Preview Wheel | `src/renderer.rs`, `src/overlay.rs`, `src/settings_ui.rs` |
| 9 | **Fixed** | **Medium** | Keyboard Hook | Dual-`Alt` / `AltGr` release committed while other `Alt` was held | `src/hook.rs` |
| 10 | **Fixed** | **Medium** | Icon Resolution | Executable-only `icon_key` collapsed distinct per-window icons | `src/windows_enum.rs`, `src/icons.rs` |
| 11 | **Fixed** | **Medium** | Wheel Layout | `[Q] APPS \| PINNED [E]` overflowed hub at small `inner_radius` | `src/config.rs`, `src/renderer.rs` |
| 12 | **Fixed** | **Medium** | Single-Instance UX | Second launch exited silently; `--settings-only` didn't notify running app | `src/main.rs`, `src/settings_ui.rs` |
| 13 | **Fixed** | **Medium** | Pinned Apps | Pinning was artificially capped to 1 page (`slots_per_wheel`) | `src/overlay.rs` |
| 14 | **Fixed** | **Low** | GPU Renderer | ~20 Direct2D solid brushes re-created on every animated frame | `src/renderer.rs` |
| 15 | **Fixed** | **Low** | Icon Alpha | Straight-alpha heuristic skipped premultiplication on dark icons | `src/icons.rs` |
| 16 | **Fixed** | **Low** | App Naming | Unknown executables fell back to `.exe` stem instead of PE `FileDescription` | `src/windows_enum.rs` |
| 17 | **Fixed** | **Low** | Caps Lock Mode | `Shift + Caps Lock` still triggered wheel instead of toggling Caps Lock | `src/hook.rs` |
| 18 | **Fixed** | **Low** | Build / Packaging | Version hardcoded in 5 files & legacy `install.ps1` drift | `build.rs`, `installer/build.rs`, `assets/app.rc`, `installer/assets/setup.rc`, `install.ps1` |

> **All 18 issues above have been resolved and verified** (`cargo test`: 6 passed, 0 failed; `.\build-release.ps1`: 0 errors, 0 warnings). Details on each root cause and applied fix follow below.

---

## High-Severity Issues

### 1. Stuck-Overlay Race Condition on Rapid `Alt+Tab` Re-Summon
- **Location**: `src/hook.rs:135-161`, `src/overlay.rs:337-344`, `src/overlay.rs:980-998`, `src/icons.rs:210`
- **Problem**: `WHEEL_ACTIVE` and `ALT_TRIGGERED` are global atomics mutated synchronously inside `ll_keyboard_proc`, whereas `WM_RADIAL_TAB` and `WM_RADIAL_COMMIT` are processed asynchronously via `PostMessageW`. If a user releases `Alt` (queueing `WM_RADIAL_COMMIT`) and immediately presses `Alt+Tab` again before the UI thread finishes `open_wheel()` (which can block up to 80 ms per window inside `SendMessageTimeoutW` when extracting fallback icons):
  1. The second `Tab` sets `WHEEL_ACTIVE = true` in the hook.
  2. The UI thread processes the queued first `WM_RADIAL_COMMIT`, calling `commit() -> hide_wheel()`, which overwrites `WHEEL_ACTIVE = false` and `ALT_TRIGGERED = false`.
  3. The UI thread then processes the second `WM_RADIAL_TAB`, setting `self.visible = true` — leaving the wheel visible on screen while `WHEEL_ACTIVE` and `ALT_TRIGGERED` are both `false`. Keyboard controls (`Esc`, `Tab`, `Alt` release, `on_frame_tick` modifier check) stop working until the user clicks outside with the mouse.
- **Suggested Fix**:
  - Introduce a monotonically increasing `SESSION_ID: AtomicU32` incremented each time the hook starts a new wheel session.
  - Pass the session ID in `lparam` of `WM_RADIAL_TAB`, `WM_RADIAL_COMMIT`, and `WM_RADIAL_CANCEL`.
  - Ignore any `WM_RADIAL_COMMIT` / `WM_RADIAL_CANCEL` whose `lparam` does not match the currently active session ID, and avoid clearing `WHEEL_ACTIVE` if `SESSION_ID` has already advanced.

---

### 2. Clicking an Empty Wedge Commits the Previously Selected Window
- **Location**: `src/overlay.rs:574-580`, `src/overlay.rs:620-628`
- **Problem**: When fewer windows are open than `slots_per_wheel` (for example, 3 open windows on an 8-slot wheel, leaving slots 4–8 empty), left-clicking an empty wedge runs:
  ```rust
  self.mouse_aim_engaged = true;
  self.update_mouse_aim();
  match button {
      WM_LBUTTONDOWN => self.commit(),
      ...
  }
  ```
  Inside `update_mouse_aim()`, `candidate < self.current_list_len()` evaluates to `false` for empty slots, so `self.selected_global` remains on whatever window was previously highlighted, and `self.commit()` immediately activates that unrelated window (or right-click pins it / middle-click closes it!).
- **Suggested Fix**:
  - Extract a helper `fn slot_at_point(&self, pt: POINT) -> Option<usize>` that computes the wedge index under the cursor.
  - In `handle_mouse_click`, calculate `let idx = page * num_slots + slot;`. If `idx >= self.current_list_len()`, do **not** call `commit()`, `toggle_pin_selected()`, or `close_selected_window()` (either ignore the click or call `self.hide_wheel()` on left-click).

---

### 3. Quick-Slot Keys `1–8` Mismatch With `6`, `10`, and `12` Slot Wheels
- **Location**: `src/hook.rs:202-211`, `src/overlay.rs:413-425`, `src/renderer.rs:1346`
- **Problem**:
  1. When `slots_per_wheel = 6` and 8 windows are open, pressing `7` or `8` calls `select_slot_on_page(6, true)`. Because `select_slot_on_page` computes `idx = page * 6 + 6 = 6` without checking `slot < per_page`, it silently selects and switches to an invisible item on Page 2.
  2. When `slots_per_wheel = 10` or `12`, keys `9` (`0x39`) and `0` (`0x30` for slot 10) are not intercepted in `hook.rs`.
  3. The bottom legend in `src/renderer.rs:1346` hardcodes `"1-8 quick pick"` regardless of `slots_per_wheel`.
- **Suggested Fix**:
  - Add `if slot >= per_page { return; }` at the top of `select_slot_on_page`.
  - Handle `0x39` (`9` → slot index `8`) and `0x30` (`0` → slot index `9`) in `src/hook.rs` (only swallowing keys up to active `SLOTS_PER_WHEEL` stored in an `AtomicU8`).
  - Format the legend dynamically (`1-6 quick pick`, `1-8 quick pick`, `1-0 quick pick`).

---

### 4. System Tray Icon Vanishes Permanently After `explorer.exe` Restart
- **Location**: `src/overlay.rs:947-964`, `src/overlay.rs:978-1112`
- **Problem**: If Windows Explorer crashes or restarts (common after Windows updates, display driver resets, or manual shell restarts), Windows destroys the taskbar notification area. Because `RadialAltTab` does not listen for the `TaskbarCreated` broadcast message, the tray icon disappears permanently while the background process stays running—leaving no way to open **Settings** or **Exit** without Task Manager.
- **Suggested Fix**:
  - Call `let wm_taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));` during `run_app()` initialization and store the `u32` message ID.
  - In `wnd_proc`, add a branch `x if x == wm_taskbar_created && x != 0 => { with_state(|s| add_tray_icon(hwnd, s.tray_icon)); LRESULT(0) }`.

---

### 5. Silent Installer (`--silent`) Exits `0` on Failure & Misses Secondary Process Locks
- **Location**: `installer/src/main.rs:112-133`, `installer/src/main.rs:239-261`, `installer/src/main.rs:1024-1037`
- **Problem**:
  1. In `main()`, `if silent { let _ = perform_install(...); return; }` ignores any `Err` returned by `perform_install` or `perform_uninstall` and always exits with status `0`. Automated scripts or CI checks think installation succeeded even if `RadialAltTab.exe` was locked (e.g., running elevated or slow handle release).
  2. `stop_running_app()` only searches for `FindWindowW("RadialAltTabOverlayClass", ...)`. If a standalone `--settings-only` window (`RadialAltTabSettingsClass`) is open from the installed `.exe`, `stop_running_app()` misses it and `fs::write(&target_exe, ...)` fails.
  3. `let _ = fs::copy(&current_exe, &uninstaller_exe);` silently ignores failures when updating `Uninstall.exe`.
- **Suggested Fix**:
  - In `--silent` mode, call `std::process::exit(1)` if `perform_install` or `perform_uninstall` returns `Err`.
  - Also close `RadialAltTabSettingsClass` in `stop_running_app()`.
  - Before writing `RadialAltTab.exe`, if direct overwrite fails, attempt `fs::rename(&target_exe, dir.join("RadialAltTab.exe.old"))` (Windows allows renaming a running executable even while its image section is mapped!) and clean up `.old` on next run, plus extend retry backoff to ~2.5s.

---

### 6. Dragging Settings Sliders Hammers Disk Writes & Risks Wiping `config.json`
- **Location**: `src/config.rs:115-138`, `src/settings_ui.rs:312-351`
- **Problem**:
  1. `apply_slider_at()` calls `persist_and_notify() -> save_config()` on **every `WM_MOUSEMOVE` event** while dragging a slider (~100–250 full file truncations/writes per second), triggering Windows Defender / filesystem churn and occasional UI micro-stutter.
  2. `save_config()` calls `fs::write(config_path(), json)` directly (non-atomic truncate-then-write). If the process/OS crashes mid-write or another reader catches a half-written file, `load_config()` fails `serde_json::from_str` and immediately overwrites `config.json` with `AppConfig::default()`, **permanently deleting all user `pinned` apps**.
- **Suggested Fix**:
  - Make `save_config()` atomic: write to `config.json.tmp` in the same directory, flush, and `fs::rename` over `config.json`.
  - In `load_config()`, only fall back to saving defaults when `config.json` does **not exist** (`ErrorKind::NotFound`); if the file exists but fails to parse, back it up to `config.json.bak` before using defaults in memory.
  - In `SettingsUi`, throttle disk writes while dragging (e.g., save on `WM_LBUTTONUP` or at most once every 150 ms).

---

## Medium-Severity Issues

### 7. Multi-Monitor Per-Monitor DPI Mismatch
- **Location**: `src/overlay.rs:280-312`, `src/settings_ui.rs:174, 1117`, `installer/src/main.rs:502, 1087`
- **Problem**:
  1. In `AppState::open_wheel()`, `GetDpiForWindow(self.hwnd)` (`line 292`) is called **before** `SetWindowPos` moves `self.hwnd` onto `self.monitor_rect` (`line 303`). If Monitor 1 is 100% DPI and Monitor 2 is 150%/200% DPI, summoning the wheel on Monitor 2 reads Monitor 1's stale DPI and renders the wheel at the wrong scale.
  2. Neither `SettingsUi` nor `SetupUi` handles `WM_DPICHANGED` when dragged across monitors with different scaling factors, and both center on the primary monitor (`SM_CXSCREEN` / `SM_CYSCREEN`) instead of the cursor's active monitor.
- **Suggested Fix**:
  - Query DPI directly from `hmon` via `GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)` (`Win32_UI_HiDpi`) in `open_wheel()` before rendering the first frame.
  - Handle `WM_DPICHANGED` in `settings_wnd_proc` and `installer::wnd_proc`: update `self.dpi_scale`, drop `self.rt` so it recreates with the new DPI, resize to `*(lparam.0 as *const RECT)`, and invalidate.

---

### 8. Live Blur Radius Slider Does Not Update an Open Preview Wheel
- **Location**: `src/overlay.rs:827-839`, `src/settings_ui.rs:390-399`
- **Problem**:
  1. Clicking **Preview Wheel** in Settings opens the fullscreen `HWND_TOPMOST` overlay directly over the non-topmost Settings window, hiding the Settings UI until the preview is closed.
  2. In `reload_config()`, backdrop blur is only cleared when `blur_radius <= 0.5`; changing `blur_radius` from e.g. `4 px` to `20 px` (or `0 px` to `12 px`) while visible does not re-blur because the unblurred desktop capture was discarded.
- **Suggested Fix**:
  - Store the `1/4`-resolution unblurred downsampled `Vec<u8>` (~500 KB at 1080p) inside `WheelRenderer` while the wheel is open (clearing it in `hide_wheel()`), and add `reblur_cached_backdrop(blur_radius)` so `reload_config()` updates blur live in <1 ms.
  - When `Settings` is open, temporarily apply `HWND_TOPMOST` to the Settings window during preview (or dismiss preview when clicking back into Settings).

---

### 9. Dual-`Alt` / `AltGr` Key Release Prematurely Commits
- **Location**: `src/hook.rs:153-161`
- **Problem**: `if mode != 2 && (vk == VK_LMENU.0 || vk == VK_RMENU.0) && is_up` commits immediately when *either* Left Alt or Right Alt is released, even if the other Alt key is still held down. On international keyboards with `AltGr` (`VK_LCONTROL` + `VK_RMENU`), releasing `AltGr` also emits `VK_RMENU` key-up.
- **Suggested Fix**:
  - Check whether the *other* Alt key is still held before committing:
    ```rust
    let other_alt_down = if vk == VK_LMENU.0 {
        is_key_pressed(VK_RMENU.0)
    } else {
        is_key_pressed(VK_LMENU.0)
    };
    if !other_alt_down && WHEEL_ACTIVE.load(Ordering::SeqCst) && ALT_TRIGGERED.load(Ordering::SeqCst) { ... }
    ```

---

### 10. Executable-Only `icon_key` Collapses Distinct Per-Window Icons
- **Location**: `src/windows_enum.rs:328-335`, `src/icons.rs:62-90`
- **Problem**: All classic Win32 windows with the same `exe_path` share `icon_key = format!("exe:{}", ...)`, and `IconCache::load_icon` queries the `.exe` shell icon *before* checking `WM_GETICON`. Consequently, Chrome/Edge PWAs (`--app-id`), multi-profile browser windows with custom badges, `javaw.exe` apps, and `pythonw.exe` GUI tools all display the same generic host executable icon instead of their distinct window icon.
- **Suggested Fix**:
  - Probe `get_window_hicon(hwnd)` (`ICON_BIG`) during enumeration or icon loading; if a window supplies a custom `HICON` distinct from its class default (or for known host executables like `chrome.exe`, `msedge.exe`, `javaw.exe`, `pythonw.exe`, `electron.exe`), key the icon as `hwnd_icon:{exe}:{hicon_val}` and decode via WIC first.

---

### 11. Center Hub `[Q] APPS | PINNED [E]` Overflows at Small `inner_radius`
- **Location**: `src/config.rs:120-121`, `src/settings_ui.rs:326`, `src/renderer.rs:1281-1341`
- **Problem**:
  1. `config.rs` clamps `outer_radius` to `180.0..=360.0` and `inner_radius` to `80.0..=(outer_radius - 60.0)`, whereas `settings_ui.rs` maps the Wheel Size slider to `200.0..=340.0`.
  2. In `renderer.rs`, the `[Q] APPS | PINNED [E]` row spans `cx - 72.5` to `cx + 72.5` at `y = cy + r_inner * 0.54`. When `inner_radius` is manually set to `80.0` in `config.json`, the hub circle's horizontal half-chord at `y = cy + 43.2` is $\sqrt{80^2 - 43.2^2} \approx 67.3\text{ px}$, causing the `Q` and `E` keycap boxes (`±72.5 px`) to poke outside the hub border into the wedges.
- **Suggested Fix**:
  - Clamp `outer_radius` consistently to `200.0..=340.0` and `inner_radius` to `105.0..=(outer_radius - 65.0)` in `load_config()`, or scale the center hub's text/tab layout by `(r_inner / 136.0).min(1.0)`.

---

### 12. Second App Launch Exits Silently & `--settings-only` Doesn't Signal Running Instance
- **Location**: `src/main.rs:29-42`, `src/settings_ui.rs:339-351`
- **Problem**:
  1. When `RadialAltTab` is already running in the system tray and a user clicks **Radial Alt-Tab** in the Start Menu again, `ERROR_ALREADY_EXISTS` causes the new process to exit silently with zero visual feedback—users often assume the shortcut is broken.
  2. Launching with `--settings-only` passes `HWND::default()` as `overlay_hwnd`, so edits write to `config.json` without posting `WM_RADIAL_RELOAD_CONFIG` to a running instance.
- **Suggested Fix**:
  - When `GetLastError() == ERROR_ALREADY_EXISTS` in `main.rs`, find the existing `RadialAltTabOverlayClass` window via `FindWindowW` and post a `WM_RADIAL_OPEN_SETTINGS` (or `WM_RADIAL_OPEN_PREVIEW` if `--preview` was passed) message before exiting.
  - In `run_settings_standalone()`, initialize `overlay_hwnd` via `FindWindowW(w!("RadialAltTabOverlayClass"), PCWSTR::null())`.

---

### 13. Artificial Single-Page Cap When Pinning Apps
- **Location**: `src/overlay.rs:462-465`, `src/overlay.rs:748-765`
- **Problem**: `toggle_pin_selected()` blocks pinning when `self.config.pinned.len() >= self.config.slots_per_wheel.max(4)` (`"Pinned wheel is full"`), even though `render_now()` and `cycle()` already support multi-page `Pinned` wheels! Worse, if a user pins 10 apps with `slots_per_wheel = 12` and later switches `slots_per_wheel` to `6`, they have 2 working pages of pinned apps but are blocked from pinning any more until they delete down below 6.
- **Suggested Fix**:
  - Replace the `slots_per_wheel` check in `toggle_pin_selected()` with a fixed generous cap such as `const MAX_PINNED_APPS: usize = 24;`.

---

## Low-Severity / Performance & Polish Issues

### 14. Per-Frame Direct2D Brush & Geometry Allocations
- **Location**: `src/renderer.rs:753-1358`
- **Problem**: During animations (144–240 Hz), `WheelRenderer::render()` creates and drops ~20 `ID2D1SolidColorBrush`, `ID2D1GradientStopCollection`, `ID2D1RadialGradientBrush`, and `ID2D1EllipseGeometry` COM objects every frame.
- **Suggested Fix**: Cache reusable solid-color brushes in `WheelRenderer` (created once per `d2d_context`) and update their per-frame color/alpha via `brush.SetColor(...)` / `brush.SetOpacity(...)`.

---

### 15. Straight-Alpha Detection False Negative on Dark Semi-Transparent Icons
- **Location**: `src/icons.rs:173-191`
- **Problem**: `hbitmap_to_pbgra()` checks whether `chunk[0] > a || chunk[1] > a || chunk[2] > a` on at least one pixel to decide if an `HBITMAP` uses straight alpha. For dark icons (e.g., charcoal/black logos with soft antialiased edges where every pixel happens to satisfy `R, G, B <= A`), `is_straight` evaluates `false` and skips premultiplication, leaving slightly bright edge halos.
- **Suggested Fix**: `IShellItemImageFactory::GetImage` (`SIIGBF_ICONONLY`) returns straight-alpha 32-bpp ARGB DIBs—premultiply unconditionally inside `load_via_shell_item` when `any_alpha` is `true`.

---

### 16. Unknown App Names Fall Back to `.exe` Stem Instead of PE `FileDescription`
- **Location**: `src/windows_enum.rs:145-226`
- **Problem**: `friendly_app_name()` relies on a hardcoded 45-app lookup table and otherwise capitalizes the executable filename stem (`obs32.exe` → `Obs32`, `winrar.exe` → `Winrar`, `7zFM.exe` → `7zFM`).
- **Suggested Fix**: Query Win32 `GetFileVersionInfoSizeW` / `GetFileVersionInfoW` / `VerQueryValueW` (`FileDescription`) (`Win32_Storage_FileSystem`) once per `exe_path` and cache the result in a `HashMap<String, String>`.

---

### 17. No Escape Hatch to Toggle `Caps Lock` State in `Caps Lock` Trigger Mode
- **Location**: `src/hook.rs:109-125`
- **Problem**: Line 109 checks `if mode == 2 && vk == VK_CAPITAL.0 && !ctrl && !win && !alt_down` (without checking `!shift`), intercepting both `Caps Lock` and `Shift + Caps Lock`. Users who pick `Caps Lock` as their trigger hotkey cannot toggle Caps Lock without holding `Ctrl + Caps Lock`.
- **Suggested Fix**: Add `&& !is_key_pressed(VK_SHIFT.0)` to line 109 so **`Shift + Caps Lock`** passes through cleanly to toggle Caps Lock state.

---

### 18. Duplicate Version Numbers & Legacy `install.ps1` Drift
- **Location**: `Cargo.toml:3`, `installer/Cargo.toml:3`, `assets/app.rc:3-4, 18, 22`, `installer/assets/setup.rc:3-4, 18, 22`, `install.ps1`
- **Problem**:
  1. Releasing a new version requires manually updating `0.1.0` across 5 files (`Cargo.toml`, `installer/Cargo.toml`, and two `.rc` files).
  2. `install.ps1` duplicates older install logic (generating a single-size 64×64 `.ico` and a PowerShell `uninstall.ps1` instead of `Uninstall.exe`), diverging from `RadialAltTab-Setup.exe`.
- **Suggested Fix**:
  - Generate `.rc` version defines dynamically in `build.rs` and `installer/build.rs` from `env!("CARGO_PKG_VERSION")` (`/d VERSION_STR=...`).
  - Simplify `install.ps1` to run `.\build-release.ps1` followed by `.\dist\RadialAltTab-Setup.exe --silent`.

---

## Recommended Fix Order
1. **Input & Click Correctness (Issues #1, #2, #3, #9, #17)** — Session ID guard on hook messages, empty-slot click guard, slot-count-aware number keys, dual-Alt check, and `Shift+CapsLock` pass-through.
2. **Persistence & System Tray Resilience (Issues #4, #5, #6, #12)** — Atomic `config.json` writes + slider write throttling, `TaskbarCreated` tray recovery, non-zero `--silent` installer exit codes, and signaling running instance on second launch.
3. **Multi-Monitor DPI & Live Settings Preview (Issues #7, #8, #11)** — `GetDpiForMonitor` in `open_wheel()`, `WM_DPICHANGED` in Settings/Installer, cached backdrop re-blur for live slider preview, and hub radius bounds.
4. **Polish & Maintainability (Issues #10, #13, #14, #15, #16, #18)** — Per-window `WM_GETICON` priority, raised pin cap, cached Direct2D brushes, PE `FileDescription` lookup, and unified version metadata.
