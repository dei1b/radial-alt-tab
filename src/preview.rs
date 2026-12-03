use std::collections::HashMap;
use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsHungAppWindow, IsIconic, IsWindow,
};

const PW_RENDERFULLCONTENT: u32 = 0x0000_0002;
const MAX_PREVIEW_WIDTH: u32 = 640;
const MAX_PREVIEW_HEIGHT: u32 = 480;
const MAX_CAPTURE_DIM: i32 = 8192;

#[link(name = "user32")]
extern "system" {
    fn PrintWindow(hwnd: *mut c_void, hdc_blt: *mut c_void, n_flags: u32) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewStatus {
    None,
    Ready,
    Minimized,
    Unavailable,
}

#[derive(Debug, Clone)]
pub struct PreviewImage {
    pub width: u32,
    pub height: u32,
    pub bgra_premul: Vec<u8>,
}

impl PreviewImage {
    pub fn aspect_ratio(&self) -> f32 {
        if self.height == 0 {
            16.0 / 9.0
        } else {
            self.width as f32 / self.height as f32
        }
    }
}

#[derive(Debug, Clone)]
pub struct CachedPreview {
    pub status: PreviewStatus,
    pub image: Option<PreviewImage>,
}

impl CachedPreview {
    fn ready(image: PreviewImage) -> Self {
        Self {
            status: PreviewStatus::Ready,
            image: Some(image),
        }
    }

    fn minimized() -> Self {
        Self {
            status: PreviewStatus::Minimized,
            image: None,
        }
    }

    fn unavailable() -> Self {
        Self {
            status: PreviewStatus::Unavailable,
            image: None,
        }
    }
}

pub struct PreviewCache {
    entries: HashMap<isize, CachedPreview>,
}

impl PreviewCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    pub fn get_or_capture(&mut self, hwnd: isize) -> &CachedPreview {
        self.entries
            .entry(hwnd)
            .or_insert_with(|| capture_window_preview(hwnd))
    }

    pub fn invalidate(&mut self, hwnd: isize) {
        self.entries.remove(&hwnd);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.entries.shrink_to_fit();
    }
}

impl Default for PreviewCache {
    fn default() -> Self {
        Self::new()
    }
}

/// Captures a live BGRA premultiplied thumbnail for a top-level window.
pub fn capture_window_preview(hwnd_raw: isize) -> CachedPreview {
    if hwnd_raw == 0 {
        return CachedPreview::unavailable();
    }

    let hwnd = HWND(hwnd_raw as *mut c_void);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return CachedPreview::unavailable();
        }
        if IsIconic(hwnd).as_bool() {
            return CachedPreview::minimized();
        }
        if IsHungAppWindow(hwnd).as_bool() {
            return CachedPreview::unavailable();
        }

        let mut win_rect = RECT::default();
        let has_win_rect = GetWindowRect(hwnd, &mut win_rect).is_ok();

        let mut ext_rect = RECT::default();
        let has_ext_rect = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut ext_rect as *mut RECT as *mut c_void,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok();

        let cap_rect = if has_win_rect {
            win_rect
        } else if has_ext_rect {
            ext_rect
        } else {
            return CachedPreview::unavailable();
        };

        let cap_w = cap_rect.right - cap_rect.left;
        let cap_h = cap_rect.bottom - cap_rect.top;
        if cap_w <= 0 || cap_h <= 0 || cap_w > MAX_CAPTURE_DIM || cap_h > MAX_CAPTURE_DIM {
            return CachedPreview::unavailable();
        }

        // Compute visible crop rect inside cap_rect using DWM extended frame bounds when valid
        let (crop_x, crop_y, crop_w, crop_h) = if has_win_rect && has_ext_rect {
            let ex_w = ext_rect.right - ext_rect.left;
            let ex_h = ext_rect.bottom - ext_rect.top;
            if ex_w > 0 && ex_h > 0 {
                let cx0 = (ext_rect.left - cap_rect.left).clamp(0, cap_w - 1);
                let cy0 = (ext_rect.top - cap_rect.top).clamp(0, cap_h - 1);
                let cx1 = (ext_rect.right - cap_rect.left).clamp(cx0 + 1, cap_w);
                let cy1 = (ext_rect.bottom - cap_rect.top).clamp(cy0 + 1, cap_h);
                (cx0 as u32, cy0 as u32, (cx1 - cx0) as u32, (cy1 - cy0) as u32)
            } else {
                return CachedPreview::unavailable();
            }
        } else {
            (0u32, 0u32, cap_w as u32, cap_h as u32)
        };

        if crop_w == 0 || crop_h == 0 {
            return CachedPreview::unavailable();
        }

        let screen_dc = GetDC(HWND::default());
        if screen_dc.is_invalid() {
            return CachedPreview::unavailable();
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_invalid() {
            ReleaseDC(HWND::default(), screen_dc);
            return CachedPreview::unavailable();
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: cap_w,
                biHeight: -cap_h, // Top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut c_void = std::ptr::null_mut();
        let Ok(dib) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(HWND::default(), screen_dc);
            return CachedPreview::unavailable();
        };

        if bits.is_null() {
            let _ = DeleteObject(dib);
            let _ = DeleteDC(mem_dc);
            ReleaseDC(HWND::default(), screen_dc);
            return CachedPreview::unavailable();
        }

        let old = SelectObject(mem_dc, dib);
        let buf_len = (cap_w as usize) * (cap_h as usize) * 4;
        let raw_mut = std::slice::from_raw_parts_mut(bits as *mut u8, buf_len);

        let mut captured = PrintWindow(hwnd.0, mem_dc.0, PW_RENDERFULLCONTENT) != 0
            && !is_region_all_black(raw_mut, cap_w as u32, crop_x, crop_y, crop_w, crop_h);

        if !captured {
            raw_mut.fill(0);
            captured = PrintWindow(hwnd.0, mem_dc.0, 0) != 0
                && !is_region_all_black(raw_mut, cap_w as u32, crop_x, crop_y, crop_w, crop_h);
        }

        let result = if captured {
            let mut img = crop_and_downscale_bgra(
                raw_mut,
                cap_w as u32,
                crop_x,
                crop_y,
                crop_w,
                crop_h,
                MAX_PREVIEW_WIDTH,
                MAX_PREVIEW_HEIGHT,
            );
            if normalize_captured_bgra(&mut img.bgra_premul) {
                CachedPreview::ready(img)
            } else {
                CachedPreview::unavailable()
            }
        } else {
            CachedPreview::unavailable()
        };

        SelectObject(mem_dc, old);
        let _ = DeleteObject(dib);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(HWND::default(), screen_dc);

        result
    }
}

/// Returns true if every pixel in the specified cropped rectangle has R=0, G=0, B=0.
fn is_region_all_black(
    src: &[u8],
    src_stride_px: u32,
    crop_x: u32,
    crop_y: u32,
    crop_w: u32,
    crop_h: u32,
) -> bool {
    let stride = src_stride_px as usize;
    let x0 = crop_x as usize;
    let y0 = crop_y as usize;
    let w = crop_w as usize;
    let h = crop_h as usize;

    for y in y0..(y0 + h) {
        let row_start = (y * stride + x0) * 4;
        let row_end = row_start + w * 4;
        if row_end > src.len() {
            break;
        }
        for px in src[row_start..row_end].chunks_exact(4) {
            if (px[0] | px[1] | px[2]) != 0 {
                return false;
            }
        }
    }
    true
}

/// Computes target dimensions fitting within `(max_w, max_h)` while preserving aspect ratio.
pub fn fit_dimensions(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 || max_w == 0 || max_h == 0 {
        return (1, 1);
    }
    if src_w <= max_w && src_h <= max_h {
        return (src_w, src_h);
    }
    let scale = (max_w as f32 / src_w as f32).min(max_h as f32 / src_h as f32);
    let dst_w = ((src_w as f32 * scale).round() as u32).clamp(1, max_w);
    let dst_h = ((src_h as f32 * scale).round() as u32).clamp(1, max_h);
    (dst_w, dst_h)
}

/// Crops `[crop_x..crop_x+crop_w, crop_y..crop_y+crop_h]` from a top-down 32-bit BGRA buffer
/// and downscales cleanly using separable area-weighted resampling when larger than `(max_w, max_h)`.
pub fn crop_and_downscale_bgra(
    src: &[u8],
    src_stride_px: u32,
    crop_x: u32,
    crop_y: u32,
    crop_w: u32,
    crop_h: u32,
    max_w: u32,
    max_h: u32,
) -> PreviewImage {
    let (dst_w, dst_h) = fit_dimensions(crop_w, crop_h, max_w, max_h);
    let stride = src_stride_px as usize;
    let cx = crop_x as usize;
    let cy = crop_y as usize;
    let cw = crop_w as usize;
    let ch = crop_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;

    // Fast path: no downscaling needed, just copy cropped rectangle
    if dw == cw && dh == ch {
        let mut out = vec![0u8; dw * dh * 4];
        for y in 0..dh {
            let src_off = ((cy + y) * stride + cx) * 4;
            let dst_off = y * dw * 4;
            out[dst_off..dst_off + dw * 4].copy_from_slice(&src[src_off..src_off + dw * 4]);
        }
        return PreviewImage {
            width: dst_w,
            height: dst_h,
            bgra_premul: out,
        };
    }

    // Pass 1 (horizontal): cw x ch -> dw x ch
    let mut temp = vec![0u8; dw * ch * 4];
    let x_ratio = cw as f32 / dw as f32;
    for y in 0..ch {
        let src_row = ((cy + y) * stride + cx) * 4;
        let dst_row = y * dw * 4;
        for dx in 0..dw {
            let x_start = dx as f32 * x_ratio;
            let x_end = (dx + 1) as f32 * x_ratio;
            let sx0 = (x_start.floor() as usize).min(cw - 1);
            let sx1 = (x_end.ceil() as usize).clamp(sx0 + 1, cw);

            let mut acc_b = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_r = 0.0f32;
            let mut acc_a = 0.0f32;
            let mut w_sum = 0.0f32;

            for sx in sx0..sx1 {
                let left = (sx as f32).max(x_start);
                let right = ((sx + 1) as f32).min(x_end);
                let weight = (right - left).max(0.0);
                if weight <= 0.0 {
                    continue;
                }
                let off = src_row + sx * 4;
                acc_b += src[off] as f32 * weight;
                acc_g += src[off + 1] as f32 * weight;
                acc_r += src[off + 2] as f32 * weight;
                acc_a += src[off + 3] as f32 * weight;
                w_sum += weight;
            }

            let inv = if w_sum > 0.0 { 1.0 / w_sum } else { 0.0 };
            let out_off = dst_row + dx * 4;
            temp[out_off] = (acc_b * inv + 0.5).clamp(0.0, 255.0) as u8;
            temp[out_off + 1] = (acc_g * inv + 0.5).clamp(0.0, 255.0) as u8;
            temp[out_off + 2] = (acc_r * inv + 0.5).clamp(0.0, 255.0) as u8;
            temp[out_off + 3] = (acc_a * inv + 0.5).clamp(0.0, 255.0) as u8;
        }
    }

    // Pass 2 (vertical): dw x ch -> dw x dh
    let mut out = vec![0u8; dw * dh * 4];
    let y_ratio = ch as f32 / dh as f32;
    for dy in 0..dh {
        let y_start = dy as f32 * y_ratio;
        let y_end = (dy + 1) as f32 * y_ratio;
        let sy0 = (y_start.floor() as usize).min(ch - 1);
        let sy1 = (y_end.ceil() as usize).clamp(sy0 + 1, ch);
        let dst_row = dy * dw * 4;

        for dx in 0..dw {
            let mut acc_b = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_r = 0.0f32;
            let mut acc_a = 0.0f32;
            let mut w_sum = 0.0f32;

            for sy in sy0..sy1 {
                let top = (sy as f32).max(y_start);
                let bottom = ((sy + 1) as f32).min(y_end);
                let weight = (bottom - top).max(0.0);
                if weight <= 0.0 {
                    continue;
                }
                let off = (sy * dw + dx) * 4;
                acc_b += temp[off] as f32 * weight;
                acc_g += temp[off + 1] as f32 * weight;
                acc_r += temp[off + 2] as f32 * weight;
                acc_a += temp[off + 3] as f32 * weight;
                w_sum += weight;
            }

            let inv = if w_sum > 0.0 { 1.0 / w_sum } else { 0.0 };
            let out_off = dst_row + dx * 4;
            out[out_off] = (acc_b * inv + 0.5).clamp(0.0, 255.0) as u8;
            out[out_off + 1] = (acc_g * inv + 0.5).clamp(0.0, 255.0) as u8;
            out[out_off + 2] = (acc_r * inv + 0.5).clamp(0.0, 255.0) as u8;
            out[out_off + 3] = (acc_a * inv + 0.5).clamp(0.0, 255.0) as u8;
        }
    }

    PreviewImage {
        width: dst_w,
        height: dst_h,
        bgra_premul: out,
    }
}

/// Normalizes a captured 32-bit BGRA buffer into valid premultiplied BGRA for Direct2D.
///
/// - Returns `false` if the capture is empty or completely black (`R=G=B=0` everywhere).
/// - If GDI/PrintWindow left alpha=0 on opaque pixels (either all alpha=0 or mixed DWM+GDI
///   where visible RGB pixels have alpha=0), forces `alpha=255` across the image so opaque
///   window surfaces never render invisible.
/// - Otherwise clamps `B, G, R <= A` to guarantee valid premultiplied BGRA.
pub fn normalize_captured_bgra(bgra: &mut [u8]) -> bool {
    if bgra.len() < 4 || bgra.len() % 4 != 0 {
        return false;
    }

    let mut any_nonblack = false;
    let mut any_visible_zero_alpha = false;
    let mut any_nonzero_alpha = false;

    for px in bgra.chunks_exact(4) {
        let has_rgb = (px[0] | px[1] | px[2]) != 0;
        let a = px[3];
        if has_rgb {
            any_nonblack = true;
            if a == 0 {
                any_visible_zero_alpha = true;
            }
        }
        if a != 0 {
            any_nonzero_alpha = true;
        }
    }

    if !any_nonblack {
        return false;
    }

    if !any_nonzero_alpha || any_visible_zero_alpha {
        for px in bgra.chunks_exact_mut(4) {
            px[3] = 255;
        }
    } else {
        for px in bgra.chunks_exact_mut(4) {
            let a = px[3];
            if px[0] > a {
                px[0] = a;
            }
            if px[1] > a {
                px[1] = a;
            }
            if px[2] > a {
                px[2] = a;
            }
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_dimensions_preserves_aspect_and_caps_bounds() {
        assert_eq!(fit_dimensions(1920, 1080, 640, 480), (640, 360));
        assert_eq!(fit_dimensions(1080, 1920, 640, 480), (270, 480));
        assert_eq!(fit_dimensions(400, 300, 640, 480), (400, 300));
        assert_eq!(fit_dimensions(2560, 1440, 640, 480), (640, 360));
    }

    #[test]
    fn downscale_averages_2x2_block_and_crops_cleanly() {
        // 4x4 buffer where inner 2x2 is solid (B=40, G=80, R=120, A=255) and outer border is red
        let mut src = vec![0u8; 4 * 4 * 4];
        for y in 0..4 {
            for x in 0..4 {
                let off = (y * 4 + x) * 4;
                if (1..=2).contains(&x) && (1..=2).contains(&y) {
                    src[off] = 40;
                    src[off + 1] = 80;
                    src[off + 2] = 120;
                    src[off + 3] = 255;
                } else {
                    src[off] = 0;
                    src[off + 1] = 0;
                    src[off + 2] = 255;
                    src[off + 3] = 255;
                }
            }
        }

        // Crop inner 2x2 and downscale to 1x1
        let img = crop_and_downscale_bgra(&src, 4, 1, 1, 2, 2, 1, 1);
        assert_eq!(img.width, 1);
        assert_eq!(img.height, 1);
        assert_eq!(img.bgra_premul, vec![40, 80, 120, 255]);
    }

    #[test]
    fn normalize_fixes_zero_alpha_and_mixed_gdi_alpha() {
        // Pure GDI capture (all alpha == 0)
        let mut gdi = vec![10, 20, 30, 0, 40, 50, 60, 0];
        assert!(normalize_captured_bgra(&mut gdi));
        assert_eq!(gdi, vec![10, 20, 30, 255, 40, 50, 60, 255]);

        // Mixed DWM titlebar (a=255) + GDI client area (a=0, rgb!=0)
        let mut mixed = vec![200, 200, 200, 255, 10, 20, 30, 0];
        assert!(normalize_captured_bgra(&mut mixed));
        assert_eq!(mixed, vec![200, 200, 200, 255, 10, 20, 30, 255]);
    }

    #[test]
    fn normalize_clamps_premul_and_rejects_all_black() {
        let mut all_black = vec![0, 0, 0, 0, 0, 0, 0, 255];
        assert!(!normalize_captured_bgra(&mut all_black));

        // Valid alpha with slightly out-of-range channel gets clamped to premultiplied invariant
        let mut semi = vec![0, 0, 0, 0, 200, 100, 50, 128];
        assert!(normalize_captured_bgra(&mut semi));
        assert_eq!(semi, vec![0, 0, 0, 0, 128, 100, 50, 128]);
    }

    #[test]
    fn capture_zero_hwnd_returns_unavailable() {
        let mut cache = PreviewCache::new();
        let res = cache.get_or_capture(0);
        assert_eq!(res.status, PreviewStatus::Unavailable);
        assert!(res.image.is_none());
        cache.clear();
    }
}
