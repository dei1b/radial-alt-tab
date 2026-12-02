use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, REG_VALUE_TYPE,
};

const RUN_KEY_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP_VALUE_NAME: &str = "RadialAltTab";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PinnedApp {
    pub name: String,
    pub exe_path: String,
    #[serde(default)]
    pub aumid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_slots")]
    pub slots_per_wheel: usize,
    #[serde(default = "default_outer_radius")]
    pub outer_radius: f32,
    #[serde(default = "default_inner_radius")]
    pub inner_radius: f32,
    #[serde(default = "default_accent_color")]
    pub accent_color: [u8; 3],
    #[serde(default = "default_backdrop_opacity")]
    pub backdrop_opacity: f32,
    #[serde(default = "default_true")]
    pub blur_backdrop: bool,
    /// Subtlety of desktop blur in pixels (0 = no blur, 8 = light/subtle, 20 = strong)
    #[serde(default = "default_blur_radius")]
    pub blur_radius: f32,
    #[serde(default = "default_true")]
    pub mouse_aim: bool,
    #[serde(default = "default_deadzone")]
    pub mouse_deadzone: f32,
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
    #[serde(default = "default_sound_volume")]
    pub sound_volume: f32,
    #[serde(default = "default_hotkey")]
    pub trigger_hotkey: String,
    #[serde(default)]
    pub pinned: Vec<PinnedApp>,
}

fn default_slots() -> usize {
    8
}
fn default_outer_radius() -> f32 {
    264.0
}
fn default_inner_radius() -> f32 {
    136.0
}
fn default_accent_color() -> [u8; 3] {
    [104, 162, 220]
}
fn default_backdrop_opacity() -> f32 {
    0.46
}
fn default_blur_radius() -> f32 {
    8.0
}
fn default_true() -> bool {
    true
}
fn default_deadzone() -> f32 {
    28.0
}
fn default_sound_volume() -> f32 {
    0.45
}
fn default_hotkey() -> String {
    "alt_tab".to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            slots_per_wheel: default_slots(),
            outer_radius: default_outer_radius(),
            inner_radius: default_inner_radius(),
            accent_color: default_accent_color(),
            backdrop_opacity: default_backdrop_opacity(),
            blur_backdrop: true,
            blur_radius: default_blur_radius(),
            mouse_aim: true,
            mouse_deadzone: default_deadzone(),
            sound_enabled: true,
            sound_volume: default_sound_volume(),
            trigger_hotkey: default_hotkey(),
            pinned: Vec::new(),
        }
    }
}

pub fn config_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("RadialAltTab")
    } else {
        PathBuf::from(".")
    }
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn load_config() -> AppConfig {
    let path = config_path();
    if let Ok(data) = fs::read_to_string(&path) {
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&data) {
            cfg.slots_per_wheel = cfg.slots_per_wheel.clamp(4, 12);
            cfg.outer_radius = cfg.outer_radius.clamp(180.0, 360.0);
            cfg.inner_radius = cfg.inner_radius.clamp(80.0, cfg.outer_radius - 60.0);
            cfg.backdrop_opacity = cfg.backdrop_opacity.clamp(0.10, 0.90);
            cfg.blur_radius = cfg.blur_radius.clamp(0.0, 36.0);
            cfg.sound_volume = cfg.sound_volume.clamp(0.0, 1.0);
            return cfg;
        }
    }
    let cfg = AppConfig::default();
    let _ = save_config(&cfg);
    cfg
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(config_path(), json).map_err(|e| e.to_string())
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn is_autostart_enabled() -> bool {
    unsafe {
        let key_path = to_wide(RUN_KEY_PATH);
        let value_name = to_wide(APP_VALUE_NAME);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_path.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut val_type = REG_VALUE_TYPE::default();
        let mut cb_data = 0u32;
        let exists = RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut val_type),
            None,
            Some(&mut cb_data),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        exists
    }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    unsafe {
        let key_path = to_wide(RUN_KEY_PATH);
        let value_name = to_wide(APP_VALUE_NAME);
        let mut hkey = HKEY::default();
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_path.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        )
        .ok()
        .map_err(|e| format!("RegOpenKeyExW failed: {e}"))?;

        let result = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\"", exe.to_string_lossy());
            let wide = to_wide(&cmd);
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(hkey, PCWSTR(value_name.as_ptr()), 0, REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("RegSetValueExW failed: {e}"))
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr()));
            Ok(())
        };

        let _ = RegCloseKey(hkey);
        result
    }
}

#[allow(dead_code)]
pub fn pwstr_to_string(ptr: PWSTR) -> String {
    unsafe {
        if ptr.0.is_null() {
            return String::new();
        }
        let mut len = 0;
        while *ptr.0.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr.0, len))
    }
}
