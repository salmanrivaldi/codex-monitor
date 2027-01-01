use std::{mem::zeroed, ptr::{null, null_mut}, time::{Duration, Instant}};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{GetStockObject, GetSysColorBrush, SetBkMode, MonitorFromWindow, GetMonitorInfoW,
        MONITORINFO, MONITOR_DEFAULTTOPRIMARY, COLOR_INFOBK, DEFAULT_GUI_FONT, TRANSPARENT},
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};
use crate::wide;

unsafe extern "system" fn tooltip_proc(window: HWND, message: u32, w: usize, l: isize) -> isize {
    if message == WM_CTLCOLORSTATIC {
        SetBkMode(w as _, TRANSPARENT as i32);
        return GetSysColorBrush(COLOR_INFOBK) as isize;
    }
    DefWindowProcW(window, message, w, l)
}

pub struct Tooltip {
    window: HWND,
    label: HWND,
    owner: HWND,
    text: String,
    entered: Option<Instant>,
    visible: bool,
}

impl Tooltip {
    pub unsafe fn new(owner: HWND) -> Option<Self> {
        let instance = GetModuleHandleW(null());
        let class_name = wide("CodexMonitorTooltip");
        let class = WNDCLASSW { lpfnWndProc: Some(tooltip_proc), hInstance: instance,
            hbrBackground: GetSysColorBrush(COLOR_INFOBK), lpszClassName: class_name.as_ptr(),
            ..zeroed() };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class_name.as_ptr(), null(), WS_POPUP | WS_BORDER,
            0, 0, 1, 1, owner, null_mut(), instance, null(),
        );
        if window.is_null() { return None; }
        let label = CreateWindowExW(0, wide("STATIC").as_ptr(), null(), WS_CHILD | WS_VISIBLE,
            0, 0, 1, 1, window, null_mut(), instance, null());
        if label.is_null() { DestroyWindow(window); return None; }
        SendMessageW(label, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as usize, 0);
        Some(Self { window, label, owner, text: String::new(), entered: None, visible: false })
    }

    pub unsafe fn update(&mut self, text: String) {
        if self.text == text { return; }
        self.text = text;
        let display = self.text.replace('\n', "\r\n");
        SetWindowTextW(self.label, wide(&display).as_ptr());
    }

    pub unsafe fn poll(&mut self) {
        let mut point = POINT { x: 0, y: 0 };
        let over = GetCursorPos(&mut point) != 0 && WindowFromPoint(point) == self.owner;
        if !over { self.hide(); return; }
        let entered = *self.entered.get_or_insert_with(Instant::now);
        if self.visible || entered.elapsed() < Duration::from_millis(600) { return; }
        let mut bounds: RECT = zeroed();
        if GetWindowRect(self.owner, &mut bounds) == 0 { return; }
        let scale = |n| n * GetDpiForWindow(self.owner).max(96) as i32 / 96;
        let width = scale(350);
        let height = scale(150);
        let monitor = MonitorFromWindow(self.owner, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 { return; }
        let x = (bounds.right - width).clamp(info.rcWork.left, (info.rcWork.right - width).max(info.rcWork.left));
        let y = (bounds.top - height - scale(6)).max(info.rcWork.top);
        SetWindowPos(self.label, null_mut(), scale(12), scale(10), width - scale(24), height - scale(20),
            SWP_NOZORDER | SWP_NOACTIVATE);
        SetWindowPos(self.window, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        self.visible = true;
    }

    pub unsafe fn hide(&mut self) {
        self.entered = None;
        if self.visible {
            ShowWindow(self.window, SW_HIDE);
            self.visible = false;
        }
    }

    pub unsafe fn close(self) { DestroyWindow(self.window); }
}

