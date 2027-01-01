use std::{mem::zeroed, ptr::{null, null_mut}, time::{Duration, Instant}};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::{Gdi::*, Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE}},
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};
use crate::{percent, reset_at, time_left, usage::Usage, wide};

fn color(hex: u32) -> u32 {
    ((hex & 255) << 16) | (hex & 0xff00) | ((hex >> 16) & 255)
}

unsafe fn rounded(dc: HDC, rect: RECT, radius: i32, fill: u32) {
    if rect.right <= rect.left || rect.bottom <= rect.top { return; }
    let region = CreateRoundRectRgn(rect.left, rect.top, rect.right, rect.bottom, radius, radius);
    let brush = CreateSolidBrush(color(fill));
    FillRgn(dc, region, brush);
    DeleteObject(brush);
    DeleteObject(region);
}

unsafe fn text(dc: HDC, value: &str, rect: RECT, size: i32, weight: i32, ink: u32, align: u32) {
    let font = CreateFontW(-size, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
    let previous = SelectObject(dc, font);
    SetTextColor(dc, color(ink));
    SetBkMode(dc, TRANSPARENT as i32);
    let mut rect = rect;
    DrawTextW(dc, wide(value).as_ptr(), -1, &mut rect, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | align);
    SelectObject(dc, previous);
    DeleteObject(font);
}

unsafe fn paint(window: HWND, usage: &Usage) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(window, &mut ps);
    let dpi = GetDpiForWindow(window).max(96) as i32;
    let s = |n| n * dpi / 96;
    let rect = |l, t, r, b| RECT { left: s(l), top: s(t), right: s(r), bottom: s(b) };
    let mut client: RECT = zeroed();
    GetClientRect(window, &mut client);
    let height = client.bottom.max(1);
    for y in 0..height {
        let blend = |a: u32, b: u32| (a * (height - y) as u32 + b * y as u32) / height as u32;
        let fill = (blend(29, 17) << 16) | (blend(38, 23) << 8) | blend(54, 34);
        let brush = CreateSolidBrush(color(fill));
        FillRect(dc, &RECT { left: 0, top: y, right: client.right, bottom: y + 1 }, brush);
        DeleteObject(brush);
    }
    rounded(dc, rect(16, 16, 20, 43), s(4), 0x55D9C2);
    text(dc, "CODEX MONITOR", rect(29, 10, 260, 27), s(10), 700, 0x66DCC8, DT_LEFT);
    text(dc, "Usage overview", rect(28, 25, 300, 50), s(20), 600, 0xF3F6FA, DT_LEFT);
    for (index, (label, period)) in [("5 Hour", usage.five_hour), ("Weekly", usage.weekly)].into_iter().enumerate() {
        let y = 60 + index as i32 * 88;
        let accent = match period.remaining {
            Some(0..=20) => 0xFF626E,
            Some(21..=50) => 0xFFC45A,
            Some(_) => 0x65DDA4,
            None => 0x8995A7,
        };
        rounded(dc, rect(12, y, 358, y + 80), s(14), 0x273244);
        text(dc, label, rect(24, y + 5, 210, y + 27), s(14), 600, 0xF0F4FA, DT_LEFT);
        text(dc, &percent(period), rect(225, y + 5, 346, y + 27), s(15), 700, accent, DT_RIGHT);
        rounded(dc, rect(24, y + 30, 346, y + 36), s(6), 0x3D495C);
        if let Some(p) = period.remaining.filter(|p| *p > 0) {
            rounded(dc, rect(24, y + 30, 24 + 322 * p as i32 / 100, y + 36), s(6), accent);
        }
        text(dc, &reset_at(period), rect(24, y + 39, 346, y + 57), s(12), 500, 0xD4DDE9, DT_LEFT);
        text(dc, &format!("Resets in {}", time_left(period)), rect(24, y + 57, 346, y + 74),
            s(11), 400, 0x99A9BC, DT_LEFT);
    }
    if let Some(status) = usage.status {
        text(dc, status, rect(18, 239, 354, 260), s(11), 400, 0xFFC45A, DT_LEFT);
    }
    EndPaint(window, &ps);
}

unsafe extern "system" fn tooltip_proc(window: HWND, message: u32, w: usize, l: isize) -> isize {
    match message {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let data = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Usage;
            if !data.is_null() { paint(window, &*data); }
            else { ValidateRect(window, null()); }
            0
        }
        _ => DefWindowProcW(window, message, w, l),
    }
}

pub struct Tooltip {
    window: HWND,
    owner: HWND,
    usage: Box<Usage>,
    entered: Option<Instant>,
    visible: bool,
}

impl Tooltip {
    pub unsafe fn new(owner: HWND) -> Option<Self> {
        let instance = GetModuleHandleW(null());
        let class_name = wide("CodexMonitorTooltip");
        let class = WNDCLASSW { lpfnWndProc: Some(tooltip_proc), hInstance: instance,
            lpszClassName: class_name.as_ptr(), ..zeroed() };
        RegisterClassW(&class);
        let window = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class_name.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, owner, null_mut(), instance, null());
        if window.is_null() { return None; }
        let no_border = DWMWA_COLOR_NONE;
        DwmSetWindowAttribute(window, DWMWA_BORDER_COLOR as u32,
            &no_border as *const u32 as _, size_of::<u32>() as u32);
        let mut usage = Box::new(Usage::default());
        SetWindowLongPtrW(window, GWLP_USERDATA, (&mut *usage as *mut Usage) as isize);
        Some(Self { window, owner, usage, entered: None, visible: false })
    }

    pub unsafe fn update(&mut self, usage: &Usage) {
        if self.usage.status.is_some() != usage.status.is_some() { self.hide(); }
        self.usage.five_hour = usage.five_hour;
        self.usage.weekly = usage.weekly;
        self.usage.status = usage.status;
        if self.visible { InvalidateRect(self.window, null(), 0); }
    }

    pub unsafe fn poll(&mut self) {
        let mut point = POINT { x: 0, y: 0 };
        let over = GetCursorPos(&mut point) != 0 && WindowFromPoint(point) == self.owner;
        if !over { self.hide(); return; }
        let entered = *self.entered.get_or_insert_with(Instant::now);
        if self.visible || entered.elapsed() < Duration::from_millis(600) { return; }
        let mut bounds: RECT = zeroed();
        if GetWindowRect(self.owner, &mut bounds) == 0 { return; }
        let s = |n| n * GetDpiForWindow(self.owner).max(96) as i32 / 96;
        let width = s(370);
        let height = s(if self.usage.status.is_some() { 270 } else { 240 });
        let monitor = MonitorFromWindow(self.owner, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 { return; }
        let x = (bounds.right - width).clamp(info.rcWork.left, (info.rcWork.right - width).max(info.rcWork.left));
        let y = (bounds.top - height - s(8)).max(info.rcWork.top);
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, s(20), s(20));
        if SetWindowRgn(self.window, region, 0) == 0 { DeleteObject(region); }
        SetWindowPos(self.window, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(self.window, null(), 0);
        self.visible = true;
    }

    pub unsafe fn hide(&mut self) {
        self.entered = None;
        if self.visible {
            let mut bounds: RECT = zeroed();
            let have_bounds = GetWindowRect(self.window, &mut bounds) != 0;
            ShowWindow(self.window, SW_HIDE);
            self.visible = false;
            if have_bounds {
                let desktop = GetDesktopWindow();
                MapWindowPoints(null_mut(), desktop, &mut bounds as *mut RECT as *mut POINT, 2);
                RedrawWindow(desktop, &bounds, null_mut(),
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_FRAME);
            }
        }
    }

    pub unsafe fn close(self) { DestroyWindow(self.window); }
}
