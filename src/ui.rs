use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, FillRect, FrameRect, GetMonitorInfoW,
    GetSysColorBrush, InvalidateRect, MonitorFromWindow, SetBkMode, SetTextColor, DT_LEFT,
    DT_SINGLELINE, DT_VCENTER, HDC, HFONT, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, TRANSPARENT,
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW,
};
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, DRAWITEMSTRUCT, ICC_BAR_CLASSES, ICC_HOTKEY_CLASS, ICC_STANDARD_CLASSES,
    ICC_UPDOWN_CLASS, INITCOMMONCONTROLSEX, ODS_FOCUS,
};
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetDlgItem, GetForegroundWindow, GetWindowTextLengthW,
    GetWindowTextW, LoadCursorW, RegisterClassExW, SendMessageW, SetForegroundWindow,
    SetWindowTextW, ShowWindow, IDC_ARROW, SW_SHOW, WNDCLASSEXW, WS_CAPTION, WS_EX_CONTROLPARENT,
    WS_MINIMIZEBOX, WS_SYSMENU,
};

use crate::util::wide;

pub const IDOK: u16 = 1;
pub const IDCANCEL: u16 = 2;

const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_EX_CLIENTEDGE: u32 = 0x200;
const BS_PUSHBUTTON: u32 = 0;
const BS_DEFPUSHBUTTON: u32 = 1;
const BS_AUTOCHECKBOX: u32 = 3;
const BS_GROUPBOX: u32 = 7;
const BS_OWNERDRAW: u32 = 0xB;
const ES_AUTOHSCROLL: u32 = 0x80;
const ES_NUMBER: u32 = 0x2000;
const CBS_DROPDOWN: u32 = 2;
const CBS_DROPDOWNLIST: u32 = 3;
const CBS_HASSTRINGS: u32 = 0x200;
const TBS_NOTICKS: u32 = 0x10;
const UDS_SETBUDDYINT: u32 = 0x2;
const UDS_ALIGNRIGHT: u32 = 0x4;
const UDS_AUTOBUDDY: u32 = 0x10;
const UDS_ARROWKEYS: u32 = 0x20;
const UDS_NOTHOUSANDS: u32 = 0x80;

const WM_SETFONT: u32 = 0x30;
const BM_GETCHECK: u32 = 0xF0;
const BM_SETCHECK: u32 = 0xF1;
const CB_ADDSTRING: u32 = 0x143;
const CB_DELETESTRING: u32 = 0x144;
const CB_GETCURSEL: u32 = 0x147;
const CB_INSERTSTRING: u32 = 0x14A;
const CB_RESETCONTENT: u32 = 0x14B;
const CB_SETCURSEL: u32 = 0x14E;
const CB_GETCOUNT: u32 = 0x146;
const TBM_GETPOS: u32 = 0x400;
const TBM_SETPOS: u32 = 0x405;
const TBM_SETRANGE: u32 = 0x406;
const UDM_SETRANGE32: u32 = 0x46F;
const UDM_SETPOS32: u32 = 0x471;
const HKM_SETHOTKEY: u32 = 0x401;
const HKM_GETHOTKEY: u32 = 0x402;

pub const BN_CLICKED: u16 = 0;
pub const EN_CHANGE: u16 = 0x300;
pub const CBN_SELCHANGE: u16 = 1;
pub const CBN_EDITCHANGE: u16 = 5;

pub const WM_CTLCOLORSTATIC: u32 = 0x138;
pub const WM_CTLCOLORBTN: u32 = 0x135;
pub const WM_DRAWITEM: u32 = 0x2B;
pub const WM_HSCROLL: u32 = 0x114;
pub const WM_COMMAND: u32 = 0x111;
pub const WM_CLOSE: u32 = 0x10;

const COLOR_WINDOW: i32 = 5;
const COLOR_BTNFACE: i32 = 15;

const ROW_H: i32 = 24;

pub type WndProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

pub fn init_common_controls() {
    let icc = INITCOMMONCONTROLSEX {
        dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_STANDARD_CLASSES | ICC_BAR_CLASSES | ICC_UPDOWN_CLASS | ICC_HOTKEY_CLASS,
    };
    unsafe { InitCommonControlsEx(&icc) };
}

pub struct Form {
    pub hwnd: HWND,
    font: HFONT,
    pub s: f32,
    next_id: u16,
    colors: Vec<(u16, u32)>,
    custom: [u32; 16],
}

impl Form {
    pub fn create(class: &str, title: &str, w: i32, h: i32, proc_: WndProc) -> Option<Form> {
        unsafe {
            let cls = wide(class);
            let mut wc: WNDCLASSEXW = std::mem::zeroed();
            wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
            wc.lpfnWndProc = Some(proc_);
            wc.hInstance = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
            wc.lpszClassName = cls.as_ptr();
            wc.hbrBackground = GetSysColorBrush(COLOR_WINDOW);
            wc.hIcon = windows_sys::Win32::UI::WindowsAndMessaging::LoadImageW(
                wc.hInstance,
                1 as _,
                windows_sys::Win32::UI::WindowsAndMessaging::IMAGE_ICON,
                0,
                0,
                windows_sys::Win32::UI::WindowsAndMessaging::LR_DEFAULTSIZE
                    | windows_sys::Win32::UI::WindowsAndMessaging::LR_SHARED,
            ) as _;
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            RegisterClassExW(&wc);

            let dpi = GetDpiForSystem().max(96);
            let s = dpi as f32 / 96.0;
            let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let mut r = RECT {
                left: 0,
                top: 0,
                right: (w as f32 * s).round() as i32,
                bottom: (h as f32 * s).round() as i32,
            };
            AdjustWindowRectExForDpi(&mut r, style, 0, WS_EX_CONTROLPARENT, dpi);
            let (ww, wh) = (r.right - r.left, r.bottom - r.top);
            let mon = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(mon, &mut mi);
            let wk = mi.rcWork;
            let x = wk.left + ((wk.right - wk.left) - ww).max(0) / 2;
            let y = wk.top + ((wk.bottom - wk.top) - wh).max(0) / 2;
            let t = wide(title);
            let hwnd = CreateWindowExW(
                WS_EX_CONTROLPARENT,
                cls.as_ptr(),
                t.as_ptr(),
                style,
                x,
                y,
                ww,
                wh,
                null_mut(),
                null_mut(),
                wc.hInstance,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let face = wide("Segoe UI");
            let font = CreateFontW(
                -((9.0 * dpi as f32 / 72.0).round() as i32),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                face.as_ptr(),
            );
            SendMessageW(hwnd, WM_SETFONT, font as usize, 0);
            Some(Form {
                hwnd,
                font,
                s,
                next_id: 100,
                colors: Vec::new(),
                custom: [0x00FF_FFFF; 16],
            })
        }
    }

    pub fn show(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_SHOW);
            SetForegroundWindow(self.hwnd);
        }
    }

    fn sc(&self, v: i32) -> i32 {
        (v as f32 * self.s).round() as i32
    }

    #[allow(clippy::too_many_arguments)]
    pub fn raw(
        &mut self,
        id: Option<u16>,
        class: &str,
        text: &str,
        style: u32,
        ex: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) -> u16 {
        let id = id.unwrap_or_else(|| {
            self.next_id += 1;
            self.next_id
        });
        unsafe {
            let c = wide(class);
            let t = wide(text);
            let h = CreateWindowExW(
                ex,
                c.as_ptr(),
                t.as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                self.sc(x),
                self.sc(y),
                self.sc(w),
                self.sc(h),
                self.hwnd,
                id as usize as _,
                null_mut(),
                null(),
            );
            SendMessageW(h, WM_SETFONT, self.font as usize, 1);
        }
        id
    }

    pub fn item(&self, id: u16) -> HWND {
        unsafe { GetDlgItem(self.hwnd, id as i32) }
    }

    fn send(&self, id: u16, msg: u32, wp: usize, lp: isize) -> isize {
        unsafe { SendMessageW(self.item(id), msg, wp, lp) }
    }

    pub fn group(&mut self, text: &str, x: i32, y: i32, w: i32, h: i32) {
        self.raw(None, "BUTTON", text, BS_GROUPBOX, 0, x, y, w, h);
    }

    pub fn label(&mut self, text: &str, x: i32, y: i32, w: i32) -> u16 {
        self.raw(None, "STATIC", text, 0, 0, x, y + 4, w, 18)
    }

    pub fn check(&mut self, text: &str, checked: bool, x: i32, y: i32, w: i32) -> u16 {
        let id = self.raw(
            None,
            "BUTTON",
            text,
            BS_AUTOCHECKBOX | WS_TABSTOP,
            0,
            x,
            y + 2,
            w,
            20,
        );
        self.set_check(id, checked);
        id
    }

    pub fn button(
        &mut self,
        id: Option<u16>,
        text: &str,
        default: bool,
        x: i32,
        y: i32,
        w: i32,
    ) -> u16 {
        let st = if default {
            BS_DEFPUSHBUTTON
        } else {
            BS_PUSHBUTTON
        };
        self.raw(id, "BUTTON", text, st | WS_TABSTOP, 0, x, y, w, 26)
    }

    pub fn edit(&mut self, text: &str, x: i32, y: i32, w: i32) -> u16 {
        self.raw(
            None,
            "EDIT",
            text,
            ES_AUTOHSCROLL | WS_TABSTOP,
            WS_EX_CLIENTEDGE,
            x,
            y,
            w,
            ROW_H,
        )
    }

    pub fn number(&mut self, val: i32, min: i32, max: i32, x: i32, y: i32, w: i32) -> u16 {
        let id = self.raw(
            None,
            "EDIT",
            &val.to_string(),
            ES_NUMBER | WS_TABSTOP,
            WS_EX_CLIENTEDGE,
            x,
            y,
            w,
            ROW_H,
        );
        let ud = self.raw(
            None,
            "msctls_updown32",
            "",
            UDS_SETBUDDYINT | UDS_ALIGNRIGHT | UDS_AUTOBUDDY | UDS_ARROWKEYS | UDS_NOTHOUSANDS,
            0,
            0,
            0,
            0,
            0,
        );
        self.send(ud, UDM_SETRANGE32, min as usize, max as isize);
        self.send(ud, UDM_SETPOS32, 0, val as isize);
        id
    }

    pub fn combo(
        &mut self,
        items: &[String],
        sel: usize,
        editable: bool,
        x: i32,
        y: i32,
        w: i32,
    ) -> u16 {
        let st = if editable {
            CBS_DROPDOWN | ES_AUTOHSCROLL
        } else {
            CBS_DROPDOWNLIST
        };
        let id = self.raw(
            None,
            "COMBOBOX",
            "",
            st | CBS_HASSTRINGS | WS_VSCROLL | WS_TABSTOP,
            0,
            x,
            y,
            w,
            300,
        );
        self.set_items(id, items, sel);
        id
    }

    pub fn slider(&mut self, min: i32, max: i32, pos: i32, x: i32, y: i32, w: i32) -> u16 {
        let id = self.raw(
            None,
            "msctls_trackbar32",
            "",
            TBS_NOTICKS | WS_TABSTOP,
            0,
            x,
            y,
            w,
            ROW_H,
        );
        let range = ((max as u32 & 0xFFFF) << 16 | (min as u32 & 0xFFFF)) as isize;
        self.send(id, TBM_SETRANGE, 1, range);
        self.send(id, TBM_SETPOS, 1, pos as isize);
        id
    }

    pub fn hotkey(&mut self, hk: Option<(u32, u32)>, x: i32, y: i32, w: i32) -> u16 {
        let id = self.raw(
            None,
            "msctls_hotkey32",
            "",
            WS_TABSTOP,
            WS_EX_CLIENTEDGE,
            x,
            y,
            w,
            ROW_H,
        );
        self.set_hotkey(id, hk);
        id
    }

    pub fn color(&mut self, colorref: u32, x: i32, y: i32, w: i32) -> u16 {
        let id = self.raw(
            None,
            "BUTTON",
            "",
            BS_OWNERDRAW | WS_TABSTOP,
            0,
            x,
            y,
            w,
            26,
        );
        self.colors.push((id, colorref));
        id
    }

    pub fn checked(&self, id: u16) -> bool {
        self.send(id, BM_GETCHECK, 0, 0) == 1
    }

    pub fn set_check(&self, id: u16, on: bool) {
        self.send(id, BM_SETCHECK, on as usize, 0);
    }

    pub fn text(&self, id: u16) -> String {
        unsafe {
            let h = self.item(id);
            let n = GetWindowTextLengthW(h).max(0) as usize;
            let mut buf = vec![0u16; n + 1];
            let got = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
            String::from_utf16_lossy(&buf[..got])
        }
    }

    pub fn set_text(&self, id: u16, text: &str) {
        let t = wide(text);
        unsafe { SetWindowTextW(self.item(id), t.as_ptr()) };
    }

    pub fn number_value(&self, id: u16) -> Option<i32> {
        self.text(id).trim().parse().ok()
    }

    pub fn set_number(&self, id: u16, v: i32) {
        self.set_text(id, &v.to_string());
    }

    pub fn combo_sel(&self, id: u16) -> Option<usize> {
        let r = self.send(id, CB_GETCURSEL, 0, 0);
        (r >= 0).then_some(r as usize)
    }

    pub fn set_combo_sel(&self, id: u16, sel: usize) {
        self.send(id, CB_SETCURSEL, sel, 0);
    }

    pub fn set_items(&self, id: u16, items: &[String], sel: usize) {
        self.send(id, CB_RESETCONTENT, 0, 0);
        for it in items {
            let w = wide(it);
            self.send(id, CB_ADDSTRING, 0, w.as_ptr() as isize);
        }
        if !items.is_empty() {
            self.set_combo_sel(id, sel.min(items.len() - 1));
        }
    }

    pub fn rename_item(&self, id: u16, idx: usize, text: &str) {
        let count = self.send(id, CB_GETCOUNT, 0, 0).max(0) as usize;
        if idx >= count {
            return;
        }
        let sel = self.combo_sel(id);
        let w = wide(text);
        self.send(id, CB_DELETESTRING, idx, 0);
        self.send(id, CB_INSERTSTRING, idx, w.as_ptr() as isize);
        if let Some(s) = sel {
            self.set_combo_sel(id, s);
        }
    }

    pub fn slider_pos(&self, id: u16) -> i32 {
        self.send(id, TBM_GETPOS, 0, 0) as i32
    }

    pub fn set_slider(&self, id: u16, pos: i32) {
        self.send(id, TBM_SETPOS, 1, pos as isize);
    }

    pub fn hotkey_value(&self, id: u16) -> Option<(u32, u32)> {
        let v = self.send(id, HKM_GETHOTKEY, 0, 0) as u32;
        let vk = v & 0xFF;
        if vk == 0 {
            return None;
        }
        let f = (v >> 8) & 0xFF;
        let mut mods = 0;
        if f & 0x1 != 0 {
            mods |= 0x4;
        }
        if f & 0x2 != 0 {
            mods |= 0x2;
        }
        if f & 0x4 != 0 {
            mods |= 0x1;
        }
        Some((mods, vk))
    }

    pub fn set_hotkey(&self, id: u16, hk: Option<(u32, u32)>) {
        let v = match hk {
            Some((mods, vk)) => {
                let mut f = 0;
                if mods & 0x4 != 0 {
                    f |= 0x1;
                }
                if mods & 0x2 != 0 {
                    f |= 0x2;
                }
                if mods & 0x1 != 0 {
                    f |= 0x4;
                }
                if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E) {
                    f |= 0x8;
                }
                (f << 8) | (vk & 0xFF)
            }
            None => 0,
        };
        self.send(id, HKM_SETHOTKEY, v as usize, 0);
    }

    pub fn color_of(&self, id: u16) -> Option<u32> {
        self.colors.iter().find(|c| c.0 == id).map(|c| c.1)
    }

    pub fn set_color(&mut self, id: u16, c: u32) {
        if let Some(e) = self.colors.iter_mut().find(|e| e.0 == id) {
            e.1 = c;
        }
        unsafe { InvalidateRect(self.item(id), null(), 1) };
    }

    pub fn is_color(&self, id: u16) -> bool {
        self.colors.iter().any(|c| c.0 == id)
    }

    pub fn pick_color(&mut self, id: u16) -> bool {
        let Some(cur) = self.color_of(id) else {
            return false;
        };
        let mut cc: CHOOSECOLORW = unsafe { std::mem::zeroed() };
        cc.lStructSize = std::mem::size_of::<CHOOSECOLORW>() as u32;
        cc.hwndOwner = self.hwnd;
        cc.rgbResult = cur;
        cc.lpCustColors = self.custom.as_mut_ptr();
        cc.Flags = CC_RGBINIT | CC_FULLOPEN;
        if unsafe { ChooseColorW(&mut cc) } != 0 {
            self.set_color(id, cc.rgbResult);
            true
        } else {
            false
        }
    }

    pub fn enable(&self, id: u16, on: bool) {
        unsafe {
            windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow(self.item(id), on as i32)
        };
    }

    pub fn ctl_color(&self, wp: WPARAM) -> LRESULT {
        unsafe {
            SetBkMode(wp as HDC, TRANSPARENT as _);
            GetSysColorBrush(COLOR_WINDOW) as LRESULT
        }
    }

    pub fn draw_item(&self, lp: LPARAM) -> bool {
        unsafe {
            let d = &*(lp as *const DRAWITEMSTRUCT);
            let Some(c) = self.color_of(d.CtlID as u16) else {
                return false;
            };
            let r = d.rcItem;
            FillRect(d.hDC, &r, GetSysColorBrush(COLOR_BTNFACE));
            let frame = CreateSolidBrush(0x00A0_A0A0);
            FrameRect(d.hDC, &r, frame);
            let pad = self.sc(4);
            let sw = RECT {
                left: r.left + pad,
                top: r.top + pad,
                right: r.left + pad + (r.bottom - r.top - 2 * pad) * 2,
                bottom: r.bottom - pad,
            };
            let fill = CreateSolidBrush(c);
            FillRect(d.hDC, &sw, fill);
            FrameRect(d.hDC, &sw, frame);
            DeleteObject(fill);
            DeleteObject(frame);
            let hex = format!(
                "#{:02X}{:02X}{:02X}",
                c & 0xFF,
                (c >> 8) & 0xFF,
                (c >> 16) & 0xFF
            );
            let mut tr = RECT {
                left: sw.right + pad * 2,
                ..r
            };
            SetBkMode(d.hDC, TRANSPARENT as _);
            SetTextColor(d.hDC, 0x0020_2020);
            let old = windows_sys::Win32::Graphics::Gdi::SelectObject(d.hDC, self.font);
            let mut t: Vec<u16> = hex.encode_utf16().collect();
            DrawTextW(
                d.hDC,
                t.as_mut_ptr(),
                t.len() as i32,
                &mut tr,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            windows_sys::Win32::Graphics::Gdi::SelectObject(d.hDC, old);
            if d.itemState & ODS_FOCUS != 0 {
                let mut fr = r;
                fr.left += 1;
                fr.top += 1;
                fr.right -= 1;
                fr.bottom -= 1;
                windows_sys::Win32::Graphics::Gdi::DrawFocusRect(d.hDC, &fr);
            }
            true
        }
    }

    pub fn destroy(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
                self.hwnd = null_mut();
            }
        }
    }
}

impl Drop for Form {
    fn drop(&mut self) {
        self.destroy();
        unsafe { DeleteObject(self.font) };
    }
}

pub fn split_command(wp: WPARAM) -> (u16, u16) {
    ((wp & 0xFFFF) as u16, ((wp >> 16) & 0xFFFF) as u16)
}
