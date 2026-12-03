use crate::config::PinnedApp;

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM, TRUE, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumChildWindows, EnumWindows, GetAncestor, GetClassNameW,
    GetForegroundWindow, GetLastActivePopup, GetWindowLongPtrW, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
    PostMessageW, SetForegroundWindow, ShowWindow, SwitchToThisWindow, GA_ROOTOWNER,
    GWL_EXSTYLE, SW_RESTORE, SW_SHOW, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW,
};

#[derive(Debug, Clone)]
pub struct WindowItem {
    pub hwnd: isize,
    pub title: String,
    pub app_name: String,
    pub exe_path: String,
    pub aumid: Option<String>,
    pub icon_key: String,
    pub is_minimized: bool,
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn get_window_class(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let len = GetClassNameW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

pub fn get_window_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

fn get_process_info(pid: u32) -> (String, Option<String>) {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (String::new(), None);
        };

        let mut exe_buf = [0u16; 1024];
        let mut exe_len = exe_buf.len() as u32;
        let exe_path = if QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(exe_buf.as_mut_ptr()),
            &mut exe_len,
        )
        .is_ok()
        {
            String::from_utf16_lossy(&exe_buf[..exe_len as usize])
        } else {
            String::new()
        };

        let mut aumid_len = 0u32;
        let _ = GetApplicationUserModelId(handle, &mut aumid_len, PWSTR::null());
        let aumid = if aumid_len > 1 && aumid_len < 512 {
            let mut aumid_buf = vec![0u16; aumid_len as usize];
            if GetApplicationUserModelId(
                handle,
                &mut aumid_len,
                PWSTR(aumid_buf.as_mut_ptr()),
            )
            .0 == 0
            {
                let trimmed = aumid_buf
                    .iter()
                    .take_while(|&&c| c != 0)
                    .copied()
                    .collect::<Vec<u16>>();
                let s = String::from_utf16_lossy(&trimmed);
                if s.is_empty() { None } else { Some(s) }
            } else {
                None
            }
        } else {
            None
        };

        let _ = CloseHandle(handle);
        (exe_path, aumid)
    }
}

struct ChildPidSearch {
    host_pid: u32,
    found_pid: Option<u32>,
}

unsafe extern "system" fn enum_child_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = &mut *(lparam.0 as *mut ChildPidSearch);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid != 0 && pid != state.host_pid {
        state.found_pid = Some(pid);
        return BOOL(0);
    }
    TRUE
}

fn resolve_real_pid(hwnd: HWND, class_name: &str) -> u32 {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if class_name == "ApplicationFrameWindow" {
            let mut search = ChildPidSearch {
                host_pid: pid,
                found_pid: None,
            };
            let _ = EnumChildWindows(
                hwnd,
                Some(enum_child_proc),
                LPARAM(&mut search as *mut ChildPidSearch as isize),
            );
            if let Some(real) = search.found_pid {
                return real;
            }
        }
        pid
    }
}

fn pe_file_description(exe_path: &str) -> Option<String> {
    if exe_path.is_empty() {
        return None;
    }
    static DESC_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    let cache = DESC_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = exe_path.to_ascii_lowercase();
    if let Ok(guard) = cache.lock() {
        if let Some(found) = guard.get(&key) {
            return found.clone();
        }
    }

    let desc = query_pe_file_description(exe_path);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() > 128 {
            guard.clear();
        }
        guard.insert(key, desc.clone());
    }
    desc
}

fn query_pe_file_description(exe_path: &str) -> Option<String> {
    unsafe {
        let wide_path = to_wide(exe_path);
        let size = GetFileVersionInfoSizeW(PCWSTR(wide_path.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(
            PCWSTR(wide_path.as_ptr()),
            0,
            size,
            buf.as_mut_ptr() as *mut c_void,
        )
        .is_err()
        {
            return None;
        }

        // Try translation table first, then fallback to English US Unicode (040904b0)
        let mut sub_blocks = vec!["\\StringFileInfo\\040904b0\\FileDescription".to_string()];
        let mut trans_ptr: *mut c_void = std::ptr::null_mut();
        let mut trans_len = 0u32;
        let trans_q = to_wide("\\VarFileInfo\\Translation");
        if VerQueryValueW(
            buf.as_ptr() as *const c_void,
            PCWSTR(trans_q.as_ptr()),
            &mut trans_ptr,
            &mut trans_len,
        )
        .as_bool()
            && !trans_ptr.is_null()
            && trans_len >= 4
        {
            let lang_cp = std::slice::from_raw_parts(trans_ptr as *const u16, 2);
            sub_blocks.insert(
                0,
                format!(
                    "\\StringFileInfo\\{:04x}{:04x}\\FileDescription",
                    lang_cp[0], lang_cp[1]
                ),
            );
        }

        for sub in sub_blocks {
            let sub_w = to_wide(&sub);
            let mut val_ptr: *mut c_void = std::ptr::null_mut();
            let mut val_len = 0u32;
            if VerQueryValueW(
                buf.as_ptr() as *const c_void,
                PCWSTR(sub_w.as_ptr()),
                &mut val_ptr,
                &mut val_len,
            )
            .as_bool()
                && !val_ptr.is_null()
                && val_len > 1
            {
                let slice = std::slice::from_raw_parts(val_ptr as *const u16, val_len as usize);
                let trimmed: Vec<u16> = slice.iter().take_while(|&&c| c != 0).copied().collect();
                let s = String::from_utf16_lossy(&trimmed).trim().to_string();
                if !s.is_empty() && !s.eq_ignore_ascii_case("Application Frame Host") {
                    return Some(s);
                }
            }
        }
        None
    }
}

fn friendly_app_name(exe_path: &str, aumid: Option<&str>, title: &str) -> String {
    let stem = Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");

    let lower = stem.to_ascii_lowercase();
    let mapped = match lower.as_str() {
        "windowsterminal" | "wt" => Some("Terminal"),
        "cmd" => Some("Command Prompt"),
        "powershell" | "pwsh" => Some("PowerShell"),
        "code" => Some("VS Code"),
        "code - insiders" => Some("VS Code Insiders"),
        "cursor" => Some("Cursor"),
        "antigravity" => Some("Antigravity"),
        "msedge" => Some("Edge"),
        "chrome" => Some("Chrome"),
        "brave" => Some("Brave"),
        "firefox" => Some("Firefox"),
        "opera" | "opera_gx" => Some("Opera"),
        "vivaldi" => Some("Vivaldi"),
        "arc" => Some("Arc"),
        "explorer" => Some("File Explorer"),
        "discord" => Some("Discord"),
        "spotify" => Some("Spotify"),
        "slack" => Some("Slack"),
        "ms-teams" | "teams" => Some("Teams"),
        "notepad" => Some("Notepad"),
        "notepad++" => Some("Notepad++"),
        "devenv" => Some("Visual Studio"),
        "rider64" => Some("Rider"),
        "idea64" => Some("IntelliJ IDEA"),
        "clion64" => Some("CLion"),
        "pycharm64" => Some("PyCharm"),
        "webstorm64" => Some("WebStorm"),
        "winword" => Some("Word"),
        "excel" => Some("Excel"),
        "powerpnt" => Some("PowerPoint"),
        "onenote" => Some("OneNote"),
        "outlook" | "olk" => Some("Outlook"),
        "systemsettings" => Some("Settings"),
        "calculatorapp" | "calc" => Some("Calculator"),
        "photos" | "photosapp" => Some("Photos"),
        "winstore.app" => Some("Microsoft Store"),
        "steam" | "steamwebhelper" => Some("Steam"),
        "obs64" => Some("OBS Studio"),
        "vlc" => Some("VLC"),
        "telegram" => Some("Telegram"),
        "whatsapp" => Some("WhatsApp"),
        "figma" => Some("Figma"),
        "notion" => Some("Notion"),
        "obsidian" => Some("Obsidian"),
        "postman" => Some("Postman"),
        "taskmgr" => Some("Task Manager"),
        "snippingtool" => Some("Snipping Tool"),
        "mspaint" => Some("Paint"),
        _ => None,
    };

    if let Some(name) = mapped {
        return name.to_string();
    }

    if lower != "applicationframehost" {
        if let Some(desc) = pe_file_description(exe_path) {
            return desc;
        }
    }

    if !stem.is_empty() && lower != "applicationframehost" {
        let mut chars = stem.chars();
        if let Some(first) = chars.next() {
            return format!("{}{}", first.to_uppercase(), chars.as_str());
        }
    }

    if let Some(id) = aumid {
        if let Some(pkg) = id.split('_').next() {
            if let Some(short) = pkg.rsplit('.').next() {
                if !short.is_empty() {
                    return short.to_string();
                }
            }
        }
    }

    title.to_string()
}

fn is_cloaked(hwnd: HWND) -> bool {
    unsafe {
        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        hr.is_ok() && cloaked != 0
    }
}

fn is_alt_tab_window(hwnd: HWND, own_hwnd: HWND) -> bool {
    unsafe {
        if hwnd == own_hwnd || !IsWindowVisible(hwnd).as_bool() {
            return false;
        }

        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOOLWINDOW.0) != 0 && (ex_style & WS_EX_APPWINDOW.0) == 0 {
            return false;
        }
        if (ex_style & WS_EX_NOACTIVATE.0) != 0 && (ex_style & WS_EX_APPWINDOW.0) == 0 {
            return false;
        }

        if is_cloaked(hwnd) {
            return false;
        }

        let title_len = GetWindowTextLengthW(hwnd);
        if title_len <= 0 {
            return false;
        }

        let class_name = get_window_class(hwnd);
        match class_name.as_str() {
            "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "Xaml_WindowedPopupClass"
            | "ForegroundStaging"
            | "ApplicationManager_DesktopShellWindow"
            | "MultitaskingViewFrame"
            | "TaskListThumbnailWnd"
            | "NotifyIconOverflowWindow" => return false,
            _ => {}
        }

        if (ex_style & WS_EX_APPWINDOW.0) == 0 {
            let mut walk = GetAncestor(hwnd, GA_ROOTOWNER);
            let mut last = HWND::default();
            while walk != last {
                last = walk;
                walk = GetLastActivePopup(walk);
                if IsWindowVisible(walk).as_bool() {
                    break;
                }
            }
            if walk != hwnd {
                return false;
            }
        }

        true
    }
}

struct EnumContext {
    own_hwnd: HWND,
    items: Vec<WindowItem>,
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumContext);
    if !is_alt_tab_window(hwnd, ctx.own_hwnd) {
        return TRUE;
    }

    let title = get_window_title(hwnd);
    if title.trim().is_empty() {
        return TRUE;
    }

    let class_name = get_window_class(hwnd);
    let pid = resolve_real_pid(hwnd, &class_name);
    let (exe_path, aumid) = get_process_info(pid);

    // Filter out pure ApplicationFrameHost windows with no hosted UWP content
    if class_name == "ApplicationFrameWindow"
        && exe_path.to_ascii_lowercase().ends_with("applicationframehost.exe")
        && aumid.is_none()
    {
        return TRUE;
    }

    let app_name = friendly_app_name(&exe_path, aumid.as_deref(), &title);

    let icon_key = if let Some(ref id) = aumid {
        format!("aumid:{}", id)
    } else if !exe_path.is_empty() {
        format!("window:{}:{}", exe_path.to_ascii_lowercase(), hwnd.0 as isize)
    } else {
        format!("hwnd:{}", hwnd.0 as isize)
    };

    ctx.items.push(WindowItem {
        hwnd: hwnd.0 as isize,
        title,
        app_name,
        exe_path,
        aumid,
        icon_key,
        is_minimized: IsIconic(hwnd).as_bool(),
    });

    TRUE
}

pub fn enumerate_windows(own_hwnd: HWND) -> Vec<WindowItem> {
    unsafe {
        let mut ctx = EnumContext {
            own_hwnd,
            items: Vec::with_capacity(16),
        };
        let _ = EnumWindows(
            Some(enum_windows_proc),
            LPARAM(&mut ctx as *mut EnumContext as isize),
        );
        ctx.items
    }
}

pub fn activate_window(hwnd_raw: isize) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return;
        }

        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }

        let fg = GetForegroundWindow();
        let fg_thread = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let cur_thread = GetCurrentThreadId();
        let target_thread = GetWindowThreadProcessId(hwnd, None);

        let attached_fg = fg_thread != 0 && fg_thread != cur_thread
            && AttachThreadInput(cur_thread, fg_thread, true).as_bool();
        let attached_target = target_thread != 0 && target_thread != cur_thread
            && AttachThreadInput(cur_thread, target_thread, true).as_bool();

        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        SwitchToThisWindow(hwnd, true);

        if attached_target {
            let _ = AttachThreadInput(cur_thread, target_thread, false);
        }
        if attached_fg {
            let _ = AttachThreadInput(cur_thread, fg_thread, false);
        }
    }
}

pub fn close_window(hwnd_raw: isize) {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if IsWindow(hwnd).as_bool() {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn activate_or_launch_pinned(pinned: &PinnedApp, open_windows: &[WindowItem]) {
    // First check if a window matching this pinned app is already open
    for win in open_windows {
        let aumid_match = match (&pinned.aumid, &win.aumid) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        };
        let exe_match = !pinned.exe_path.is_empty()
            && !win.exe_path.is_empty()
            && pinned.exe_path.eq_ignore_ascii_case(&win.exe_path);

        if aumid_match || exe_match {
            activate_window(win.hwnd);
            return;
        }
    }

    // Not running: launch it!
    unsafe {
        let open_verb = to_wide("open");
        if let Some(ref aumid) = pinned.aumid {
            let target = to_wide("explorer.exe");
            let args = to_wide(&format!("shell:AppsFolder\\{}", aumid));
            ShellExecuteW(
                HWND::default(),
                PCWSTR(open_verb.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR(args.as_ptr()),
                PCWSTR::null(),
                SW_SHOW,
            );
        } else if !pinned.exe_path.is_empty() {
            let target = to_wide(&pinned.exe_path);
            ShellExecuteW(
                HWND::default(),
                PCWSTR(open_verb.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOW,
            );
        }
    }
}

#[cfg(test)]
mod latency_diagnostics {
    #[test]
    #[ignore = "Read-only live desktop enumeration and shell icon timing"]
    fn measure_enumeration_and_icons() {
        use super::*;
        use crate::icons::IconCache;
        use std::time::Instant;
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap(); }
        {
            let mut cache = IconCache::new();
            let mut loader = crate::icons::IconLoader::new();
            for run in 0..4 {
                let start = Instant::now();
                let items = enumerate_windows(HWND::default());
                let enumerated = start.elapsed();
                let queued = Instant::now();
                for item in &items {
                    loader.request(&item.icon_key, item.hwnd, &item.exe_path, item.aumid.as_deref());
                }
                println!("run={run} async_request_us={}", queued.elapsed().as_micros());
                let icons = Instant::now();
                for item in &items {
                    cache.get_or_load(&item.icon_key, item.hwnd, &item.exe_path, item.aumid.as_deref());
                }
                println!("run={run} windows={} enumeration_us={} icons_us={}", items.len(), enumerated.as_micros(), icons.elapsed().as_micros());
            }
        }
        unsafe { CoUninitialize(); }
    }
}
