#![windows_subsystem = "windows"]

mod usage;
mod settings;
mod taskbar;

use std::{
    cell::RefCell,
    mem::zeroed,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver},
    time::{SystemTime, UNIX_EPOCH},
};
use usage::{Period, Usage};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, SYSTEMTIME, WPARAM},
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime}},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

struct App {
    updates: Receiver<Usage>,
    usage: Usage,
    positioned: Option<(i32, i32, i32, i32)>,
    settings: settings::Settings,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn time_left(period: Period) -> String {
    let Some(reset) = period.reset else { return "—".into() };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let seconds = reset.saturating_sub(now);
    if seconds <= 0 {
        return "awaiting reset".into();
    }
    if seconds < 60 {
        return "<1 min".into();
    }
    let minutes = seconds / 60;
    let hours = minutes / 60;
    if hours >= 24 {
        format!("{} days {} hr", hours / 24, hours % 24)
    } else if hours > 0 {
        format!("{hours} hr {} min", minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

fn percent(period: Period) -> String {
    period.remaining.map_or_else(|| "—".into(), |p| format!("{p}%"))
}

fn reset_at(period: Period) -> String {
    let Some(unix) = period.reset else { return "—".into() };
    let Some(ticks) = unix.checked_add(11_644_473_600).and_then(|n| n.checked_mul(10_000_000)) else {
        return "—".into();
    };
    let filetime = windows_sys::Win32::Foundation::FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    unsafe {
        let mut utc: SYSTEMTIME = zeroed();
        let mut local: SYSTEMTIME = zeroed();
        if FileTimeToSystemTime(&filetime, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) == 0
        {
            return "—".into();
        }
        let day = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]
            .get(local.wDayOfWeek as usize).unwrap_or(&"");
        format!("{day}, {:02}/{:02}/{} at {:02}:{:02}",
            local.wDay, local.wMonth, local.wYear, local.wHour, local.wMinute)
    }
}

unsafe fn update_position(window: HWND, app: &mut App) {
    let taskbar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
    let mut bar: RECT = zeroed();
    let monitor = MonitorFromWindow(taskbar, MONITOR_DEFAULTTOPRIMARY);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    let mut foreground: RECT = zeroed();
    let active = GetForegroundWindow();
    let full_screen = !active.is_null() && active != window && active != taskbar
        && GetWindowRect(active, &mut foreground) != 0
        && GetMonitorInfoW(monitor, &mut info) != 0
        && foreground.left == info.rcMonitor.left && foreground.top == info.rcMonitor.top
        && foreground.right == info.rcMonitor.right && foreground.bottom == info.rcMonitor.bottom;
    if taskbar.is_null() || IsWindowVisible(taskbar) == 0 || GetWindowRect(taskbar, &mut bar) == 0
        || full_screen || bar.bottom - bar.top < 26
        || info.cbSize != 0 && GetMonitorInfoW(monitor, &mut info) != 0
            && (bar.top < info.rcMonitor.top || bar.bottom > info.rcMonitor.bottom + 2)
    {
        ShowWindow(window, SW_HIDE);
        app.positioned = None;
        return;
    }
    let dpi = GetDpiForWindow(taskbar).max(96) as i32;
    let scale = |n| n * dpi / 96;
    let width = scale(app.settings.overlay_width());
    let height = (bar.bottom - bar.top - 4).min(scale(44));
    let tray = FindWindowExW(taskbar, null_mut(), wide("TrayNotifyWnd").as_ptr(), null());
    let mut tray_rect: RECT = zeroed();
    let tray_left = if !tray.is_null() && GetWindowRect(tray, &mut tray_rect) != 0
        && tray_rect.left > bar.left && tray_rect.left <= bar.right
    {
        tray_rect.left
    } else {
        bar.right - scale(250)
    };
    let right_limit = taskbar::available_right(taskbar, bar, bar.left + scale(60), tray_left,
        width + scale(8 + app.settings.offset()));
    let x = (right_limit - width - scale(8 + app.settings.offset())).max(bar.left + scale(60));
    let y = bar.top + (bar.bottom - bar.top - height) / 2;
    if x + width > right_limit || height < 22 {
        ShowWindow(window, SW_HIDE);
        app.positioned = None;
    } else if app.positioned != Some((x, y, width, height)) {
        SetWindowPos(window, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        app.positioned = Some((x, y, width, height));
    } else {
        taskbar::raise_if_behind(window, taskbar, x + width / 2, y + height / 2);
    }
}

unsafe fn paint(window: HWND) {
    let mut paint: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(window, &mut paint);
    let mut rect: RECT = zeroed();
    GetClientRect(window, &mut rect);
    let settings = APP.with(|state| state.borrow().as_ref().unwrap().settings);
    let brush = CreateSolidBrush(0x00FF00FF);
    FillRect(dc, &rect, brush);
    DeleteObject(brush);
    let dpi = GetDpiForWindow(window).max(96) as i32;
    let row_height = rect.bottom / 2;
    let font_size = (settings.font_size() * dpi / 96).min((row_height - 2).max(1));
    let font = CreateFontW(-font_size, 0, 0, 0, settings.weight(), 0, 0, 0,
        1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
    let previous = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, if settings.light { 0x00282623 } else { 0x00F7F5F2 });
    APP.with(|state| {
        let state = state.borrow();
        let Some(app) = state.as_ref() else { return };
        for (index, (label, period)) in [("5 Hour", app.usage.five_hour), ("Weekly", app.usage.weekly)].into_iter().enumerate() {
            let text = wide(&format!("{label}   "));
            let mut row = RECT {
                left: 8 * dpi / 96, top: row_height * index as i32,
                right: rect.right - 4, bottom: row_height * (index as i32 + 1),
            };
            DrawTextW(dc, text.as_ptr(), -1, &mut row,
                DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
            let mut extent: windows_sys::Win32::Foundation::SIZE = zeroed();
            GetTextExtentPoint32W(dc, text.as_ptr(), (text.len() - 1) as i32, &mut extent);
            row.left += extent.cx;
            let color = match period.remaining {
                Some(0..=20) => 0x004B4BFF,
                Some(21..=50) => 0x0026BFFF,
                Some(_) => 0x0064D66A,
                None => 0x00F7F5F2,
            };
            SetTextColor(dc, color);
            let remaining = wide(&percent(period));
            DrawTextW(dc, remaining.as_ptr(), -1, &mut row, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
            GetTextExtentPoint32W(dc, remaining.as_ptr(), (remaining.len() - 1) as i32, &mut extent);
            row.left += extent.cx;
            SetTextColor(dc, if settings.light { 0x00282623 } else { 0x00F7F5F2 });
            DrawTextW(dc, wide(&format!(" · {}", time_left(period))).as_ptr(), -1, &mut row,
                DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
        }
    });
    if !previous.is_null() {
        SelectObject(dc, previous);
    }
    DeleteObject(font);
    EndPaint(window, &paint);
}

unsafe fn details(window: HWND) {
    let usage = APP.with(|state| state.borrow().as_ref().unwrap().usage.clone());
    let format_period = |label, period| format!(
        "{label} — {} remaining\nResets in {}\n{}",
        percent(period), time_left(period), reset_at(period)
    );
    let mut body = format!("{}\n\n{}", format_period("5 Hour", usage.five_hour), format_period("Weekly", usage.weekly));
    if let Some(status) = usage.status {
        body.push_str(&format!("\n\n{status}"));
    }
    MessageBoxW(window, wide(&body).as_ptr(), wide("Codex usage - local time").as_ptr(),
        MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND);
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_TIMER => {
            APP.with(|state| {
                let mut state = state.borrow_mut();
                if let Some(app) = state.as_mut() {
                    for usage in app.updates.try_iter() {
                        app.usage = usage;
                    }
                    update_position(window, app);
                }
            });
            InvalidateRect(window, null(), 0);
        }
        WM_PAINT => paint(window),
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_LBUTTONUP => details(window),
        settings::OPEN_SETTINGS => settings::open(window),
        WM_CONTEXTMENU => {
            let menu = CreatePopupMenu();
            if !menu.is_null() {
                AppendMenuW(menu, MF_STRING, 1, wide("Reset details").as_ptr());
                AppendMenuW(menu, MF_STRING, 2, wide("Settings").as_ptr());
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                AppendMenuW(menu, MF_STRING, 4, wide("Exit").as_ptr());
                let x = l as i16 as i32;
                let y = (l >> 16) as i16 as i32;
                SetForegroundWindow(window);
                let choice = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, 0, window, null());
                DestroyMenu(menu);
                PostMessageW(window, WM_NULL, 0, 0);
                match choice {
                    1 => details(window),
                    2 => settings::open(window),
                    4 => { DestroyWindow(window); }
                    _ => {}
                }
            }
        }
        WM_DESTROY => {
            KillTimer(window, 1);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

fn main() {
    let (send, updates) = mpsc::channel();
    APP.with(|state| *state.borrow_mut() = Some(App {
        updates, usage: Usage { status: Some("Loading Codex usage…"), ..Usage::default() },
        positioned: None, settings: settings::Settings::load(),
    }));
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let name = wide("CodexTaskbarUsageOverlay");
        let show_settings = std::env::args_os().any(|arg| arg == "--settings");
        let running = FindWindowW(name.as_ptr(), null());
        if !running.is_null() {
            if show_settings {
                PostMessageW(running, settings::OPEN_SETTINGS, 0, 0);
            }
            return;
        }
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc), hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_HAND), lpszClassName: name.as_ptr(),
            ..zeroed()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED, name.as_ptr(), wide("Codex usage").as_ptr(),
            WS_POPUP, 0, 0, 200, 44, null_mut(), null_mut(), instance, null(),
        );
        if window.is_null() {
            MessageBoxW(null_mut(), wide("Could not open the Codex usage window.").as_ptr(),
                wide("Codex usage").as_ptr(), MB_OK | MB_ICONERROR);
            return;
        }
        SetLayeredWindowAttributes(window, 0x00FF00FF, 0, LWA_COLORKEY);
        std::thread::spawn(move || usage::run(send));
        SetTimer(window, 1, 1_000, None);
        SendMessageW(window, WM_TIMER, 1, 0);
        if show_settings {
            settings::open(window);
        }
        let mut message: MSG = zeroed();
        let settings_class = wide("CodexTaskbarSettings");
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            let dialog = FindWindowW(settings_class.as_ptr(), null());
            if !dialog.is_null() && IsDialogMessageW(dialog, &message) != 0 {
                continue;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
