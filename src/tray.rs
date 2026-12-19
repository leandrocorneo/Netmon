use std::ffi::c_void;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, GetDC, GetDIBits, ReleaseDC, BITMAPINFO,
    BITMAPINFOHEADER, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, GetIconInfo, GetSystemMetrics, LoadImageW, HICON, ICONINFO,
    IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXSMICON, WM_APP,
};

use crate::monitor::Health;
use crate::util::copy_wide;

pub const WM_TRAY: u32 = WM_APP + 1;
const TRAY_ID: u32 = 1;

pub struct Tray {
    hwnd: HWND,
    icons: [HICON; 4],
    current: usize,
}

fn icon_index(h: Health) -> usize {
    match h {
        Health::Ok => 0,
        Health::Degraded => 1,
        Health::Down => 2,
        Health::Paused | Health::Starting => 3,
    }
}

impl Tray {
    pub fn new(hwnd: HWND) -> Tray {
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
        let colors = [0xFF0A_AC23u32, 0xFFFB_B315, 0xFFDC_3C3D, 0xFF8A_8A8A];
        Tray {
            hwnd,
            icons: match unsafe { base_pixels(size) } {
                Some(base) => colors.map(|c| unsafe { icon_with_dot(&base, size, c) }),
                None => colors.map(|c| unsafe { make_icon(size, c) }),
            },
            current: 3,
        }
    }

    fn base(&self) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_ID;
        nid
    }

    pub fn add(&self, tip: &str) {
        let mut nid = self.base();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = self.icons[self.current];
        copy_wide(&mut nid.szTip, tip);
        unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
    }

    pub fn update(&mut self, health: Health, tip: &str) {
        self.current = icon_index(health);
        let mut nid = self.base();
        nid.uFlags = NIF_ICON | NIF_TIP;
        nid.hIcon = self.icons[self.current];
        copy_wide(&mut nid.szTip, tip);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    }

    pub fn notify(&self, title: &str, msg: &str, warning: bool) {
        let mut nid = self.base();
        nid.uFlags = NIF_INFO;
        copy_wide(&mut nid.szInfoTitle, title);
        copy_wide(&mut nid.szInfo, msg);
        nid.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    }

    pub fn remove(&self) {
        let nid = self.base();
        unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.remove();
        for i in self.icons {
            unsafe { DestroyIcon(i) };
        }
    }
}

unsafe fn base_pixels(size: i32) -> Option<Vec<u32>> {
    let hinst = GetModuleHandleW(std::ptr::null());
    let h = LoadImageW(hinst, 1 as _, IMAGE_ICON, size, size, LR_DEFAULTCOLOR) as HICON;
    if h.is_null() {
        return None;
    }
    let mut ii: ICONINFO = std::mem::zeroed();
    let ok = GetIconInfo(h, &mut ii) != 0;
    DestroyIcon(h);
    if !ok {
        return None;
    }
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = size;
    bmi.bmiHeader.biHeight = -size;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    let mut px = vec![0u32; (size * size) as usize];
    let dc = GetDC(null_mut());
    let lines = if ii.hbmColor.is_null() {
        0
    } else {
        GetDIBits(
            dc,
            ii.hbmColor,
            0,
            size as u32,
            px.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    ReleaseDC(null_mut(), dc);
    if !ii.hbmColor.is_null() {
        DeleteObject(ii.hbmColor);
    }
    if !ii.hbmMask.is_null() {
        DeleteObject(ii.hbmMask);
    }
    if lines != size {
        return None;
    }
    if px.iter().all(|p| p >> 24 == 0) {
        px.iter_mut().for_each(|p| *p |= 0xFF00_0000);
    }
    Some(px)
}

fn blend(dst: u32, src: u32, a: f32) -> u32 {
    let da = (dst >> 24) as f32 / 255.0;
    let oa = da + (1.0 - da) * a;
    let col = |sh: u32| -> u32 {
        if oa <= 0.0 {
            0
        } else {
            let d = ((dst >> sh) & 0xFF) as f32 * da;
            let s = ((src >> sh) & 0xFF) as f32 * a;
            ((s + d * (1.0 - a)) / oa).round().min(255.0) as u32
        }
    };
    ((oa * 255.0).round() as u32) << 24 | col(16) << 16 | col(8) << 8 | col(0)
}

unsafe fn icon_with_dot(base: &[u32], size: i32, argb: u32) -> HICON {
    let mut px = base.to_vec();
    let n = size as f32;
    let r = n * 0.25;
    let ring = (n / 16.0).max(1.0);
    let (cx, cy) = (n - r, n - r);
    for y in 0..size {
        for x in 0..size {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let outer = (r + 0.5 - d).clamp(0.0, 1.0);
            if outer <= 0.0 {
                continue;
            }
            let i = (y * size + x) as usize;
            px[i] = blend(px[i], 0xFF10_1010, outer);
            let inner = (r - ring + 0.5 - d).clamp(0.0, 1.0);
            if inner > 0.0 {
                px[i] = blend(px[i], argb, inner);
            }
        }
    }
    icon_from_pixels(&px, size)
}

unsafe fn icon_from_pixels(src: &[u32], size: i32) -> HICON {
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = size;
    bmi.bmiHeader.biHeight = -size;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    let screen = GetDC(null_mut());
    let mut bits: *mut c_void = null_mut();
    let color = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    ReleaseDC(null_mut(), screen);
    if color.is_null() || bits.is_null() {
        return null_mut();
    }
    std::slice::from_raw_parts_mut(bits as *mut u32, src.len()).copy_from_slice(src);
    let row_bytes = (((size + 15) / 16) * 2) as usize;
    let mask_bits = vec![0u8; row_bytes * size as usize];
    let mask = CreateBitmap(size, size, 1, 1, mask_bits.as_ptr() as *const c_void);
    let ii = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: color,
    };
    let icon = CreateIconIndirect(&ii);
    DeleteObject(mask);
    DeleteObject(color);
    icon
}

unsafe fn make_icon(size: i32, argb: u32) -> HICON {
    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = size;
    bmi.bmiHeader.biHeight = -size;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    let screen = GetDC(null_mut());
    let mut bits: *mut c_void = null_mut();
    let color = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    ReleaseDC(null_mut(), screen);
    if color.is_null() || bits.is_null() {
        return null_mut();
    }
    let px = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
    let n = size as f32;
    let radius = n * 0.22;
    let dark = 0xFF10_1010u32;
    let m = n * 0.18;
    let inner = n - 2.0 * m;
    let bw = inner / 7.0;
    let bars = [(0.0, 0.30), (2.0, 0.55), (4.0, 0.78), (6.0, 1.0)];
    for y in 0..size {
        for x in 0..size {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let cx = fx.clamp(radius, n - radius);
            let cy = fy.clamp(radius, n - radius);
            let inside = (fx - cx).powi(2) + (fy - cy).powi(2) <= radius * radius;
            let mut c = if inside { argb } else { 0 };
            if inside {
                for (slot, frac) in bars {
                    let x0 = m + bw * slot;
                    let top = n - m - inner * frac;
                    if fx >= x0 && fx < x0 + bw && fy >= top && fy < n - m {
                        c = dark;
                    }
                }
            }
            px[(y * size + x) as usize] = c;
        }
    }
    let row_bytes = (((size + 15) / 16) * 2) as usize;
    let mask_bits = vec![0u8; row_bytes * size as usize];
    let mask = CreateBitmap(size, size, 1, 1, mask_bits.as_ptr() as *const c_void);
    let ii = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: color,
    };
    let icon = CreateIconIndirect(&ii);
    DeleteObject(mask);
    DeleteObject(color);
    icon
}
