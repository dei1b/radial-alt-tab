use std::collections::HashMap;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassLongPtrW, SendMessageTimeoutW, GCLP_HICON, GCLP_HICONSM, HICON, ICON_BIG, ICON_SMALL2,
    SMTO_ABORTIFHUNG, WM_GETICON,
};

#[derive(Clone)]
pub struct IconData {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA pixels, top-down, stride = width * 4
    pub pixels: Vec<u8>,
}

// Shell extraction can block for hundreds of milliseconds. Keep COM objects and
// the decoded cache on one worker, and transfer only owned pixel buffers.
pub struct IconLoader {
    requests: std::sync::mpsc::Sender<(String, isize, String, Option<String>)>,
    results: std::sync::mpsc::Receiver<(String, Option<IconData>)>,
    pending: std::collections::HashSet<String>,
}

impl IconLoader {
    pub fn new() -> Self {
        let (requests, incoming) = std::sync::mpsc::channel::<(String, isize, String, Option<String>)>();
        let (outgoing, results) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
            unsafe {
                if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                    return;
                }
            }
            {
                let mut cache = IconCache::new();
                while let Ok((key, hwnd, path, aumid)) = incoming.recv() {
                    let data = cache.get_or_load(&key, hwnd, &path, aumid.as_deref()).cloned();
                    if outgoing.send((key, data)).is_err() {
                        break;
                    }
                }
            }
            unsafe { CoUninitialize(); }
        });
        Self { requests, results, pending: Default::default() }
    }

    pub fn request(&mut self, key: &str, hwnd: isize, path: &str, aumid: Option<&str>) {
        if self.pending.insert(key.to_owned())
            && self.requests.send((key.to_owned(), hwnd, path.to_owned(), aumid.map(str::to_owned))).is_err()
        {
            self.pending.remove(key);
        }
    }

    pub fn poll(&mut self) -> Option<(String, Option<IconData>)> {
        let result = self.results.try_recv().ok()?;
        self.pending.remove(&result.0);
        Some(result)
    }
}
pub struct IconCache {
    cache: HashMap<String, Option<IconData>>,
    wic: Option<IWICImagingFactory>,
}

impl IconCache {
    pub fn new() -> Self {
        let wic = unsafe {
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()
        };
        Self {
            cache: HashMap::new(),
            wic,
        }
    }

    pub fn get_or_load(
        &mut self,
        icon_key: &str,
        hwnd: isize,
        exe_path: &str,
        aumid: Option<&str>,
    ) -> Option<&IconData> {
        if self.cache.len() > 48 && !self.cache.contains_key(icon_key) {
            self.cache.clear();
        }
        if !self.cache.contains_key(icon_key) {
            let loaded = self.load_icon(hwnd, exe_path, aumid);
            self.cache.insert(icon_key.to_string(), loaded);
        }
        self.cache.get(icon_key).and_then(|v| v.as_ref())
    }

    fn load_icon(&self, hwnd_raw: isize, exe_path: &str, aumid: Option<&str>) -> Option<IconData> {
        // 0. UWP / Packaged App via shell:AppsFolder\<AUMID> (high-res crisp tile icon)
        if let Some(id) = aumid {
            let parse = format!("shell:AppsFolder\\{}", id);
            if let Some(data) = load_via_shell_item(&parse, 96) {
                return Some(data);
            }
        }

        // 1. Custom per-window HICON (PWAs, Electron, Java, Python) via WIC
        if hwnd_raw != 0 {
            if let Some(hicon) = get_custom_window_hicon(HWND(hwnd_raw as *mut _)) {
                if let Some(ref wic) = self.wic {
                    if let Some(data) = hicon_to_pbgra(wic, hicon) {
                        return Some(data);
                    }
                }
            }
        }

        // 2. Executable icon via IShellItemImageFactory (high-res 96x96!)
        if !exe_path.is_empty() {
            if let Some(data) = load_via_shell_item(exe_path, 96) {
                return Some(data);
            }
        }

        // 3. Fallback: window/class HICON via WIC
        if hwnd_raw != 0 {
            if let Some(hicon) = get_window_hicon(HWND(hwnd_raw as *mut _)) {
                if let Some(ref wic) = self.wic {
                    if let Some(data) = hicon_to_pbgra(wic, hicon) {
                        return Some(data);
                    }
                }
            }
        }

        None
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn load_via_shell_item(parsing_name: &str, size: i32) -> Option<IconData> {
    unsafe {
        let wide = to_wide(parsing_name);
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let hbitmap = factory
            .GetImage(
                SIZE { cx: size, cy: size },
                SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
            )
            .ok()?;

        let result = hbitmap_to_pbgra(hbitmap);
        let _ = DeleteObject(hbitmap);
        result
    }
}

fn hbitmap_to_pbgra(hbitmap: HBITMAP) -> Option<IconData> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(
            hbitmap,
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut BITMAP as *mut _),
        ) == 0
        {
            return None;
        }

        let width = bm.bmWidth.max(1) as u32;
        let height = bm.bmHeight.unsigned_abs().max(1);

        let hdc = CreateCompatibleDC(None);
        if hdc.is_invalid() {
            return None;
        }

        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let rows = GetDIBits(
            hdc,
            hbitmap,
            0,
            height,
            Some(pixels.as_mut_ptr() as *mut _),
            &mut bi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(hdc);

        if rows == 0 {
            return None;
        }

        // Check whether alpha channel is populated; IShellItemImageFactory returns straight alpha,
        // so premultiply BGRA unconditionally whenever alpha is present.
        let mut any_alpha = false;
        for chunk in pixels.chunks_exact(4) {
            if chunk[3] != 0 {
                any_alpha = true;
                break;
            }
        }

        if any_alpha {
            for chunk in pixels.chunks_exact_mut(4) {
                let a = chunk[3] as u32;
                chunk[0] = ((chunk[0] as u32 * a + 127) / 255) as u8;
                chunk[1] = ((chunk[1] as u32 * a + 127) / 255) as u8;
                chunk[2] = ((chunk[2] as u32 * a + 127) / 255) as u8;
            }
        } else {
            // Legacy 24-bit bitmap with zeroed alpha byte: make opaque
            for chunk in pixels.chunks_exact_mut(4) {
                chunk[3] = 255;
            }
        }

        Some(IconData {
            width,
            height,
            pixels,
        })
    }
}

pub fn get_window_hicon(hwnd: HWND) -> Option<HICON> {
    unsafe {
        for kind in [ICON_BIG, ICON_SMALL2] {
            let mut result: usize = 0;
            let ok = SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                WPARAM(kind as usize),
                LPARAM(96),
                SMTO_ABORTIFHUNG,
                35,
                Some(&mut result),
            );
            if ok.0 != 0 && result != 0 {
                return Some(HICON(result as *mut _));
            }
        }

        let cls = GetClassLongPtrW(hwnd, GCLP_HICON);
        if cls != 0 {
            return Some(HICON(cls as *mut _));
        }
        let cls_sm = GetClassLongPtrW(hwnd, GCLP_HICONSM);
        if cls_sm != 0 {
            return Some(HICON(cls_sm as *mut _));
        }
        None
    }
}

pub fn get_custom_window_hicon(hwnd: HWND) -> Option<HICON> {
    unsafe {
        let mut result: usize = 0;
        let ok = SendMessageTimeoutW(
            hwnd,
            WM_GETICON,
            WPARAM(ICON_BIG as usize),
            LPARAM(96),
            SMTO_ABORTIFHUNG,
            35,
            Some(&mut result),
        );
        if ok.0 != 0 && result != 0 {
            return Some(HICON(result as *mut _));
        }
        None
    }
}

fn hicon_to_pbgra(wic: &IWICImagingFactory, hicon: HICON) -> Option<IconData> {
    unsafe {
        let bmp = wic.CreateBitmapFromHICON(hicon).ok()?;
        let converter = wic.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &bmp,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;

        let mut width = 0u32;
        let mut height = 0u32;
        converter.GetSize(&mut width, &mut height).ok()?;
        if width == 0 || height == 0 {
            return None;
        }
        let stride = width * 4;
        let mut pixels = vec![0u8; (stride * height) as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut pixels).ok()?;
        Some(IconData {
            width,
            height,
            pixels,
        })
    }
}
