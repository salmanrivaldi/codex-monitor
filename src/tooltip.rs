use std::{mem::zeroed, ptr::{null, null_mut}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::{Gdi::*, Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE}},
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};
use crate::{datetime::Format, percent, reset_at, time_left, usage::Usage, wide};

struct TooltipData {
    usage: Usage,
    format: Format,
}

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

unsafe fn paint(window: HWND, usage: &Usage, format: Format) {
    let mut ps: PAINTSTRUCT = zeroed();
    let target = BeginPaint(window, &mut ps);
    let dpi = GetDpiForWindow(window).max(96) as i32;
    let s = |n| n * dpi / 96;
    let rect = |l, t, r, b| RECT { left: s(l), top: s(t), right: s(r), bottom: s(b) };
    let mut client: RECT = zeroed();
    GetClientRect(window, &mut client);
    let buffer = CreateCompatibleDC(target);
    let bitmap = CreateCompatibleBitmap(target, client.right.max(1), client.bottom.max(1));
    let previous = if !buffer.is_null() && !bitmap.is_null() { SelectObject(buffer, bitmap) } else { std::ptr::null_mut() };
    let dc = if previous.is_null() { target } else { buffer };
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
        text(dc, &reset_at(period, format), rect(24, y + 39, 346, y + 57), s(12), 500, 0xD4DDE9, DT_LEFT);
        text(dc, &format!("Resets in {}", time_left(period)), rect(24, y + 57, 346, y + 74),
            s(11), 400, 0x99A9BC, DT_LEFT);
    }
    if let Some(status) = usage.status {
        text(dc, status, rect(18, 239, 354, 260), s(11), 400, 0xFFC45A, DT_LEFT);
    }
    if dc == buffer && !buffer.is_null() {
        BitBlt(target, 0, 0, client.right, client.bottom, buffer, 0, 0, SRCCOPY);
        SelectObject(buffer, previous);
    }
    if !bitmap.is_null() { DeleteObject(bitmap); }
    if !buffer.is_null() { DeleteDC(buffer); }
    EndPaint(window, &ps);
}

unsafe extern "system" fn tooltip_proc(window: HWND, message: u32, w: usize, l: isize) -> isize {
    match message {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let data = GetWindowLongPtrW(window, GWLP_USERDATA) as *const TooltipData;
            if !data.is_null() { paint(window, &(*data).usage, (*data).format); }
            else { ValidateRect(window, null()); }
            0
        }
        _ => DefWindowProcW(window, message, w, l),
    }
}

pub struct Tooltip {
    window: HWND,
    owner: HWND,
    input: HWND,
    data: Box<TooltipData>,
    entered: Option<Instant>,
    visible: bool,
    fading_in: bool,
    alpha: f64,
    last_tick: Instant,
    minute: u64,
}

impl Tooltip {
    pub unsafe fn new(owner: HWND, input: HWND) -> Option<Self> {
        let instance = GetModuleHandleW(null());
        let class_name = wide("CodexMonitorTooltip");
        let class = WNDCLASSW { lpfnWndProc: Some(tooltip_proc), hInstance: instance,
            lpszClassName: class_name.as_ptr(), ..zeroed() };
        RegisterClassW(&class);
        let window = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            class_name.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, owner, null_mut(), instance, null());
        if window.is_null() { return None; }
        let no_border = DWMWA_COLOR_NONE;
        DwmSetWindowAttribute(window, DWMWA_BORDER_COLOR as u32,
            &no_border as *const u32 as _, size_of::<u32>() as u32);
        SetLayeredWindowAttributes(window, 0, 0, LWA_ALPHA);
        let mut data = Box::new(TooltipData { usage: Usage::default(), format: Format::default() });
        SetWindowLongPtrW(window, GWLP_USERDATA, (&mut *data as *mut TooltipData) as isize);
        Some(Self { window, owner, input, data, entered: None, visible: false, fading_in: false,
            alpha: 0.0, last_tick: Instant::now(), minute: 0 })
    }

    pub unsafe fn update(&mut self, usage: &Usage, format: Format) {
        let resized = self.data.usage.status.is_some() != usage.status.is_some();
        if resized { self.hide(); }
        let minute = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() / 60;
        let changed = self.data.usage.five_hour != usage.five_hour || self.data.usage.weekly != usage.weekly
            || self.data.usage.status != usage.status || self.data.format != format || self.minute != minute;
        self.minute = minute;
        self.data.usage.five_hour = usage.five_hour;
        self.data.usage.weekly = usage.weekly;
        self.data.usage.status = usage.status;
        self.data.format = format;
        if self.visible && changed { InvalidateRect(self.window, null(), 0); }
    }

    pub unsafe fn show_now(&mut self) {
        self.entered = Instant::now().checked_sub(Duration::from_millis(600));
        self.poll();
    }

    pub unsafe fn poll(&mut self) {
        let mut point = POINT { x: 0, y: 0 };
        let mut bounds: RECT = zeroed();
        let over = GetCursorPos(&mut point) != 0 && GetWindowRect(self.owner, &mut bounds) != 0
            && point.x >= bounds.left && point.x < bounds.right && point.y >= bounds.top && point.y < bounds.bottom
            && {
                let hit = WindowFromPoint(point);
                let taskbar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
                hit == self.owner || hit == self.input || hit == taskbar || (!taskbar.is_null() && IsChild(taskbar, hit) != 0)
            };
        if !over {
            self.hide();
            self.animate();
            return;
        }
        let entered = *self.entered.get_or_insert_with(Instant::now);
        if self.visible {
            self.fading_in = true;
            self.animate();
            return;
        }
        if entered.elapsed() < Duration::from_millis(600) { return; }
        let s = |n| n * GetDpiForWindow(self.owner).max(96) as i32 / 96;
        let width = s(370);
        let height = s(if self.data.usage.status.is_some() { 270 } else { 240 });
        let monitor = MonitorFromWindow(self.owner, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 { return; }
        let x = (bounds.right - width).clamp(info.rcWork.left, (info.rcWork.right - width).max(info.rcWork.left));
        let y = (bounds.top - height - s(8)).max(info.rcWork.top);
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, s(20), s(20));
        if SetWindowRgn(self.window, region, 0) == 0 { DeleteObject(region); }
        SetLayeredWindowAttributes(self.window, 0, 0, LWA_ALPHA);
        SetWindowPos(self.window, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        RedrawWindow(self.window, std::ptr::null(), std::ptr::null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
        self.visible = true;
        self.fading_in = true;
        self.alpha = 0.0;
        self.last_tick = Instant::now();
    }

    pub unsafe fn hide(&mut self) {
        self.entered = None;
        self.fading_in = false;
    }

    unsafe fn animate(&mut self) {
        if !self.visible { return; }
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_tick).as_secs_f64().min(0.05);
        self.last_tick = now;
        let previous = self.alpha;
        if self.fading_in {
            self.alpha = (self.alpha + elapsed / 0.18).min(1.0);
        } else {
            self.alpha = (self.alpha - elapsed / 0.14).max(0.0);
        }
        if self.alpha != previous {
            SetLayeredWindowAttributes(self.window, 0, (self.alpha * 255.0).round() as u8, LWA_ALPHA);
        }
        if self.alpha <= 0.0 && !self.fading_in {
            ShowWindow(self.window, SW_HIDE);
            self.visible = false;
        }
    }

    pub unsafe fn close(self) { DestroyWindow(self.window); }
}
