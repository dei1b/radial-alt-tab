use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU8, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_LMENU,
    VK_LWIN, VK_MENU, VK_OEM_3, VK_RIGHT, VK_RMENU, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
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
pub const WM_RADIAL_RELOAD_CONFIG: u32 = WM_APP + 8;
pub const WM_RADIAL_OPEN_PREVIEW: u32 = WM_APP + 9;
pub const WM_RADIAL_OPEN_SETTINGS: u32 = WM_APP + 10;
pub const WM_TRAY_ICON: u32 = WM_APP + 20;

static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static WHEEL_ACTIVE: AtomicBool = AtomicBool::new(false);
static ALT_TRIGGERED: AtomicBool = AtomicBool::new(false);
static SESSION_ID: AtomicU32 = AtomicU32::new(0);
/// 0 = alt_tab, 1 = alt_grave, 2 = caps_lock, 3 = alt_space
static TRIGGER_MODE: AtomicU8 = AtomicU8::new(0);
static SLOTS_PER_WHEEL: AtomicU8 = AtomicU8::new(8);

pub fn set_target_hwnd(hwnd: HWND) {
    TARGET_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
}

pub fn set_trigger_hotkey(mode: &str) {
    let code = match mode {
        "alt_grave" => 1,
        "caps_lock" => 2,
        "alt_space" => 3,
        _ => 0,
    };
    TRIGGER_MODE.store(code, Ordering::Relaxed);
}

pub fn set_slots_per_wheel(slots: usize) {
    SLOTS_PER_WHEEL.store(slots.clamp(4, 12) as u8, Ordering::Relaxed);
}

pub fn is_trigger_modifier_held() -> bool {
    match TRIGGER_MODE.load(Ordering::Relaxed) {
        2 => is_key_pressed(VK_CAPITAL.0),
        _ => is_key_pressed(VK_MENU.0),
    }
}

pub fn current_session_id() -> u32 {
    SESSION_ID.load(Ordering::SeqCst)
}

pub fn start_manual_session() -> u32 {
    let sid = SESSION_ID.fetch_add(1, Ordering::SeqCst).wrapping_add(1).max(1);
    if sid == 1 && SESSION_ID.load(Ordering::SeqCst) == 0 {
        SESSION_ID.store(1, Ordering::SeqCst);
    }
    ALT_TRIGGERED.store(false, Ordering::SeqCst);
    WHEEL_ACTIVE.store(true, Ordering::SeqCst);
    sid
}

pub fn clear_wheel_if_session(expected_session: u32) {
    if expected_session == 0 || SESSION_ID.load(Ordering::SeqCst) == expected_session {
        WHEEL_ACTIVE.store(false, Ordering::SeqCst);
        ALT_TRIGGERED.store(false, Ordering::SeqCst);
    }
}

pub fn is_alt_triggered() -> bool {
    ALT_TRIGGERED.load(Ordering::SeqCst)
}

fn begin_or_get_hook_session() -> u32 {
    if !WHEEL_ACTIVE.swap(true, Ordering::SeqCst) {
        let next = SESSION_ID.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        let sid = if next == 0 {
            SESSION_ID.store(1, Ordering::SeqCst);
            1
        } else {
            next
        };
        ALT_TRIGGERED.store(true, Ordering::SeqCst);
        sid
    } else {
        ALT_TRIGGERED.store(true, Ordering::SeqCst);
        SESSION_ID.load(Ordering::SeqCst)
    }
}

fn quick_slot_for_vk(vk: u16, slots_limit: usize) -> Option<usize> {
    let slot = match vk {
        0x31..=0x39 => (vk - 0x31) as usize,
        0x30 => 9,
        _ => return None,
    };
    if slot < slots_limit {
        Some(slot)
    } else {
        None
    }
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
            let mode = TRIGGER_MODE.load(Ordering::Relaxed);
            let slots_limit = SLOTS_PER_WHEEL.load(Ordering::Relaxed) as usize;
            let ctrl = is_key_pressed(VK_CONTROL.0);
            let win = is_key_pressed(VK_LWIN.0) || is_key_pressed(VK_RWIN.0);
            let shift = is_key_pressed(VK_SHIFT.0);

            // Caps Lock trigger mode (mode == 2): Shift+CapsLock passes through to toggle Caps Lock!
            if mode == 2 && vk == VK_CAPITAL.0 && !ctrl && !win && !alt_down && !shift {
                if is_down {
                    if !WHEEL_ACTIVE.load(Ordering::SeqCst) {
                        let sid = begin_or_get_hook_session();
                        let _ = PostMessageW(hwnd, WM_RADIAL_TAB, WPARAM(0), LPARAM(sid as isize));
                    }
                    return LRESULT(1);
                } else if is_up {
                    if WHEEL_ACTIVE.load(Ordering::SeqCst) && ALT_TRIGGERED.load(Ordering::SeqCst) {
                        let sid = SESSION_ID.load(Ordering::SeqCst);
                        WHEEL_ACTIVE.store(false, Ordering::SeqCst);
                        ALT_TRIGGERED.store(false, Ordering::SeqCst);
                        let _ = PostMessageW(hwnd, WM_RADIAL_COMMIT, WPARAM(0), LPARAM(sid as isize));
                    }
                    return LRESULT(1);
                }
            }

            // Alt-based triggers: Alt+Tab (0), Alt+` (1), Alt+Space (3)
            let is_alt_trigger_key = match mode {
                0 => vk == VK_TAB.0,
                1 => vk == VK_OEM_3.0,
                3 => vk == VK_SPACE.0,
                _ => false,
            };

            if is_alt_trigger_key && alt_down && !ctrl && !win {
                if is_down {
                    let sid = begin_or_get_hook_session();
                    let _ = PostMessageW(
                        hwnd,
                        WM_RADIAL_TAB,
                        WPARAM(if shift { 1 } else { 0 }),
                        LPARAM(sid as isize),
                    );
                    return LRESULT(1);
                } else if is_up && WHEEL_ACTIVE.load(Ordering::SeqCst) {
                    return LRESULT(1);
                }
            }

            // Releasing Alt commits selection only when BOTH Alt keys are released (handles Dual-Alt & AltGr)
            if mode != 2 && (vk == VK_LMENU.0 || vk == VK_RMENU.0) && is_up {
                let other_alt_down = if vk == VK_LMENU.0 {
                    is_key_pressed(VK_RMENU.0)
                } else {
                    is_key_pressed(VK_LMENU.0)
                };
                if !other_alt_down
                    && WHEEL_ACTIVE.load(Ordering::SeqCst)
                    && ALT_TRIGGERED.load(Ordering::SeqCst)
                {
                    let sid = SESSION_ID.load(Ordering::SeqCst);
                    WHEEL_ACTIVE.store(false, Ordering::SeqCst);
                    ALT_TRIGGERED.store(false, Ordering::SeqCst);
                    let _ = PostMessageW(hwnd, WM_RADIAL_COMMIT, WPARAM(0), LPARAM(sid as isize));
                }
                // Always pass modifier key-up through!
                return CallNextHookEx(None, code, wparam, lparam);
            }

            // Controls while wheel is active
            if WHEEL_ACTIVE.load(Ordering::SeqCst) {
                let sid = SESSION_ID.load(Ordering::SeqCst);

                if vk == VK_ESCAPE.0 && is_down {
                    WHEEL_ACTIVE.store(false, Ordering::SeqCst);
                    ALT_TRIGGERED.store(false, Ordering::SeqCst);
                    let _ = PostMessageW(hwnd, WM_RADIAL_CANCEL, WPARAM(0), LPARAM(sid as isize));
                    return LRESULT(1);
                }

                if is_down {
                    if let Some(slot) = quick_slot_for_vk(vk, slots_limit) {
                        let _ = PostMessageW(hwnd, WM_RADIAL_SELECT_SLOT, WPARAM(slot), LPARAM(0));
                        return LRESULT(1);
                    }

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
                        // Arrow keys for cycling
                        x if x == VK_RIGHT.0 || x == VK_DOWN.0 => {
                            let _ = PostMessageW(hwnd, WM_RADIAL_TAB, WPARAM(0), LPARAM(sid as isize));
                            return LRESULT(1);
                        }
                        x if x == VK_LEFT.0 || x == VK_UP.0 => {
                            let _ = PostMessageW(hwnd, WM_RADIAL_TAB, WPARAM(1), LPARAM(sid as isize));
                            return LRESULT(1);
                        }
                        // Tab without Alt (works in Preview mode or CapsLock mode)
                        x if x == VK_TAB.0 => {
                            let _ = PostMessageW(
                                hwnd,
                                WM_RADIAL_TAB,
                                WPARAM(if shift { 1 } else { 0 }),
                                LPARAM(sid as isize),
                            );
                            return LRESULT(1);
                        }
                        _ => {}
                    }
                } else if is_up {
                    if quick_slot_for_vk(vk, slots_limit).is_some() {
                        return LRESULT(1);
                    }
                    // Swallow key-up for our intercepted wheel hotkeys
                    match vk {
                        0x51 | 0x45 | 0x50 | 0x57 => return LRESULT(1),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_slot_respects_slots_per_wheel() {
        assert_eq!(quick_slot_for_vk(0x31, 6), Some(0));
        assert_eq!(quick_slot_for_vk(0x36, 6), Some(5));
        assert_eq!(quick_slot_for_vk(0x37, 6), None);
        assert_eq!(quick_slot_for_vk(0x38, 6), None);
        assert_eq!(quick_slot_for_vk(0x39, 10), Some(8));
        assert_eq!(quick_slot_for_vk(0x30, 10), Some(9));
        assert_eq!(quick_slot_for_vk(0x30, 8), None);
    }

    #[test]
    fn session_id_guards_against_stale_clears() {
        let s1 = start_manual_session();
        let s2 = start_manual_session();
        assert!(s2 > s1);
        assert!(WHEEL_ACTIVE.load(Ordering::SeqCst));

        // Stale session s1 must not deactivate active session s2
        clear_wheel_if_session(s1);
        assert!(WHEEL_ACTIVE.load(Ordering::SeqCst));

        clear_wheel_if_session(s2);
        assert!(!WHEEL_ACTIVE.load(Ordering::SeqCst));
    }
}
