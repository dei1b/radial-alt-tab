use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_LMENU, VK_LWIN,
    VK_RIGHT, VK_RMENU, VK_RWIN, VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, HHOOK,
    KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, WH_KEYBOARD_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};

pub const WM_RADIAL_TAB: u32 = WM_APP + 1;
pub const WM_RADIAL_COMMIT: u32 = WM_APP + 2;
pub const WM_RADIAL_CANCEL: u32 = WM_APP + 3;
pub const WM_RADIAL_SWITCH_MODE: u32 = WM_APP + 4;
pub const WM_RADIAL_SELECT_SLOT: u32 = WM_APP + 5;
pub const WM_RADIAL_TOGGLE_PIN: u32 = WM_APP + 6;
pub const WM_RADIAL_CLOSE_WINDOW: u32 = WM_APP + 7;
pub const WM_TRAY_ICON: u32 = WM_APP + 20;

static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static WHEEL_ACTIVE: AtomicBool = AtomicBool::new(false);
static ALT_TRIGGERED: AtomicBool = AtomicBool::new(false);

pub fn set_target_hwnd(hwnd: HWND) {
    TARGET_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
}

pub fn set_wheel_active(active: bool, alt_triggered: bool) {
    WHEEL_ACTIVE.store(active, Ordering::SeqCst);
    ALT_TRIGGERED.store(active && alt_triggered, Ordering::SeqCst);
}

#[allow(dead_code)]
pub fn is_wheel_active() -> bool {
    WHEEL_ACTIVE.load(Ordering::SeqCst)
}

pub fn is_alt_triggered() -> bool {
    ALT_TRIGGERED.load(Ordering::SeqCst)
}

pub struct KeyboardHook {
    hhook: HHOOK,
}

impl KeyboardHook {
    pub fn install(target_hwnd: HWND) -> Result<Self, String> {
        set_target_hwnd(target_hwnd);
        unsafe {
            let hhook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_keyboard_proc), None, 0)
                .map_err(|e| format!("SetWindowsHookExW failed: {e}"))?;
            Ok(Self { hhook })
        }
    }
}

impl Drop for KeyboardHook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWindowsHookEx(self.hhook);
        }
    }
}

fn is_key_pressed(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

unsafe extern "system" fn ll_keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        let vk = kb.vkCode as u16;
        let alt_down = (kb.flags.0 & LLKHF_ALTDOWN.0) != 0;

        let hwnd_raw = TARGET_HWND.load(Ordering::SeqCst);
        if hwnd_raw != 0 {
            let hwnd = HWND(hwnd_raw as *mut _);

            // Alt+Tab or Alt+Shift+Tab summon / cycle
            if vk == VK_TAB.0 && alt_down {
                let ctrl = is_key_pressed(VK_CONTROL.0);
                let win = is_key_pressed(VK_LWIN.0) || is_key_pressed(VK_RWIN.0);
                if !ctrl && !win {
                    if is_down {
                        let shift = is_key_pressed(VK_SHIFT.0);
                        WHEEL_ACTIVE.store(true, Ordering::SeqCst);
                        ALT_TRIGGERED.store(true, Ordering::SeqCst);
                        let _ = PostMessageW(
                            hwnd,
                            WM_RADIAL_TAB,
                            WPARAM(if shift { 1 } else { 0 }),
                            LPARAM(0),
                        );
                        return LRESULT(1);
                    } else if is_up && WHEEL_ACTIVE.load(Ordering::SeqCst) {
                        return LRESULT(1);
                    }
                }
            }

            // Releasing Alt commits selection if Alt triggered the wheel
            if (vk == VK_LMENU.0 || vk == VK_RMENU.0) && is_up {
                if WHEEL_ACTIVE.load(Ordering::SeqCst) && ALT_TRIGGERED.load(Ordering::SeqCst) {
                    WHEEL_ACTIVE.store(false, Ordering::SeqCst);
                    ALT_TRIGGERED.store(false, Ordering::SeqCst);
                    let _ = PostMessageW(hwnd, WM_RADIAL_COMMIT, WPARAM(0), LPARAM(0));
                }
                // Always pass modifier key-up through!
                return CallNextHookEx(None, code, wparam, lparam);
            }

            // Controls while wheel is active
            if WHEEL_ACTIVE.load(Ordering::SeqCst) {
                if vk == VK_ESCAPE.0 && is_down {
                    WHEEL_ACTIVE.store(false, Ordering::SeqCst);
                    ALT_TRIGGERED.store(false, Ordering::SeqCst);
                    let _ = PostMessageW(hwnd, WM_RADIAL_CANCEL, WPARAM(0), LPARAM(0));
                    return LRESULT(1);
                }

                if is_down {
                    match vk {
                        // Q -> APPS tab
                        0x51 => {
                            let _ = PostMessageW(hwnd, WM_RADIAL_SWITCH_MODE, WPARAM(0), LPARAM(0));
                            return LRESULT(1);
                        }
                        // E -> PINNED tab
                        0x45 => {
                            let _ = PostMessageW(hwnd, WM_RADIAL_SWITCH_MODE, WPARAM(1), LPARAM(0));
                            return LRESULT(1);
                        }
                        // P -> Pin / Unpin hovered app
                        0x50 => {
                            let _ = PostMessageW(hwnd, WM_RADIAL_TOGGLE_PIN, WPARAM(0), LPARAM(0));
                            return LRESULT(1);
                        }
                        // W or Delete -> Close hovered window
                        0x57 | 0x2E => {
                            if vk == 0x57 || vk == VK_DELETE.0 {
                                let _ = PostMessageW(
                                    hwnd,
                                    WM_RADIAL_CLOSE_WINDOW,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                                return LRESULT(1);
                            }
                        }
                        // 1..=8 quick slot select
                        0x31..=0x38 => {
                            let slot = (vk - 0x31) as usize;
                            let _ = PostMessageW(
                                hwnd,
                                WM_RADIAL_SELECT_SLOT,
                                WPARAM(slot),
                                LPARAM(0),
                            );
                            return LRESULT(1);
                        }
                        // Arrow keys for cycling
                        x if x == VK_RIGHT.0 || x == VK_DOWN.0 => {
                            let _ = PostMessageW(hwnd, WM_RADIAL_TAB, WPARAM(0), LPARAM(0));
                            return LRESULT(1);
                        }
                        x if x == VK_LEFT.0 || x == VK_UP.0 => {
                            let _ = PostMessageW(hwnd, WM_RADIAL_TAB, WPARAM(1), LPARAM(0));
                            return LRESULT(1);
                        }
                        // Tab without Alt (e.g. in Preview mode)
                        x if x == VK_TAB.0 => {
                            let shift = is_key_pressed(VK_SHIFT.0);
                            let _ = PostMessageW(
                                hwnd,
                                WM_RADIAL_TAB,
                                WPARAM(if shift { 1 } else { 0 }),
                                LPARAM(0),
                            );
                            return LRESULT(1);
                        }
                        _ => {}
                    }
                } else if is_up {
                    // Swallow key-up for our intercepted wheel hotkeys
                    match vk {
                        0x51 | 0x45 | 0x50 | 0x57 | 0x31..=0x38 => return LRESULT(1),
                        x if x == VK_ESCAPE.0
                            || x == VK_DELETE.0
                            || x == VK_TAB.0
                            || x == VK_LEFT.0
                            || x == VK_RIGHT.0
                            || x == VK_UP.0
                            || x == VK_DOWN.0 =>
                        {
                            return LRESULT(1);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    CallNextHookEx(None, code, wparam, lparam)
}
