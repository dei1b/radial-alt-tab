#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod hook;
mod icons;
mod overlay;
mod renderer;
mod windows_enum;

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

fn main() {
    let preview = std::env::args().any(|a| a == "--preview");

    unsafe {
        // Ensure crisp rendering on high-DPI / multi-monitor setups
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        // Enforce single instance
        let mutex = CreateMutexW(None, false, w!("Local\\RadialAltTabSingleInstanceMutex"));
        if let Ok(handle) = mutex {
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return;
            }
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

            if let Err(e) = overlay::run_app(preview) {
                eprintln!("Radial Alt-Tab error: {e}");
            }

            CoUninitialize();
            let _ = CloseHandle(handle);
        }
    }
}
