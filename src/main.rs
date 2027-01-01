#![windows_subsystem = "windows"]

mod usage;
mod settings;
mod taskbar;
mod render;
mod tooltip;
mod datetime;

use std::{
    cell::RefCell,
    mem::zeroed,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver},
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use usage::{Period, Usage};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SYSTEMTIME, WPARAM},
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
    tooltip: Option<tooltip::Tooltip>,
    last_foreground: HWND,
    shell_flyout: bool,
    missing_bar_since: Option<Instant>,
    traffic_bounds: Option<(HWND, RECT)>,
    traffic_pending: Option<(i32, Instant)>,
    input: HWND,
    mouse_buttons: u16,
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

fn reset_at(period: Period, format: datetime::Format) -> String {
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
        if FileTimeToSystemTime(&filetime, &mut utc) == 0 { return "—".into(); }
        if format.utc() { return format.render(&utc); }
        if SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) == 0 { return "—".into(); }
        format.render(&local)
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
    let mut active_pid = 0;
    GetWindowThreadProcessId(active, &mut active_pid);
    let shell_active = taskbar::is_shell_surface(active, taskbar);
    let monitor_known = GetMonitorInfoW(monitor, &mut info) != 0;
    let bar_known = !taskbar.is_null() && IsWindowVisible(taskbar) != 0
        && GetWindowRect(taskbar, &mut bar) != 0 && bar.bottom - bar.top >= 26
        && (!monitor_known || (bar.top >= info.rcMonitor.top && bar.bottom <= info.rcMonitor.bottom + 2));
    // Shell flyouts can temporarily occupy the entire monitor. A fullscreen
    // application can also remain foreground while the taskbar is exposed.
    let full_screen = !active.is_null() && active != window && !shell_active
        && active_pid != std::process::id() && monitor_known
        && GetWindowRect(active, &mut foreground) != 0
        && (foreground.left - info.rcMonitor.left).abs() <= 1
        && (foreground.top - info.rcMonitor.top).abs() <= 1
        && (foreground.right - info.rcMonitor.right).abs() <= 1
        && (foreground.bottom - info.rcMonitor.bottom).abs() <= 1
        && !(bar_known && taskbar::taskbar_is_exposed(taskbar, bar));
    if !bar_known {
        let since = app.missing_bar_since.get_or_insert_with(Instant::now);
        // Explorer may briefly change the taskbar window while opening a flyout.
        if app.positioned.is_some() && (shell_active || since.elapsed().as_secs() < 3) {
            taskbar::restore_topmost(window);
            return;
        }
    } else {
        app.missing_bar_since = None;
    }
    if !bar_known || full_screen {
        ShowWindow(window, SW_HIDE);
        ShowWindow(app.input, SW_HIDE);
        app.positioned = None;
        return;
    }
    let dpi = GetDpiForWindow(taskbar).max(96) as i32;
    // Attach the popup to Explorer's taskbar so shell flyouts do not cover it.
    // Windows may reject cross-process parenting, in which case retain a popup.
    if GetAncestor(window, GA_PARENT) != taskbar {
        SetParent(window, taskbar);
        app.positioned = None;
    }
    let embedded = GetAncestor(window, GA_PARENT) == taskbar;
    let scale = |n| n * dpi / 96;
    let width = render::preferred_width(window, app, dpi, bar.bottom - bar.top);
    let tray = FindWindowExW(taskbar, null_mut(), wide("TrayNotifyWnd").as_ptr(), null());
    let mut tray_rect: RECT = zeroed();
    let tray_left = if !tray.is_null() && GetWindowRect(tray, &mut tray_rect) != 0
        && tray_rect.left > bar.left && tray_rect.left <= bar.right
    {
        tray_rect.left
    } else {
        bar.right - scale(250)
    };
    let detected = taskbar::available_right(taskbar, bar, bar.left + scale(60), tray_left);
    if let Some((handle, rect)) = detected {
        let moving_right = app.traffic_bounds.is_some_and(|(old_handle, old)| {
            old_handle == handle && rect.left > old.left
        });
        if moving_right {
            let (_, since) = *app.traffic_pending.get_or_insert((rect.left, Instant::now()));
            if app.traffic_pending.is_some_and(|(left, _)| left != rect.left) {
                app.traffic_pending = Some((rect.left, Instant::now()));
            } else if since.elapsed().as_secs() >= 3 {
                app.traffic_bounds = Some((handle, rect));
                app.traffic_pending = None;
            }
        } else {
            app.traffic_bounds = Some((handle, rect));
            app.traffic_pending = None;
        }
    } else {
        app.traffic_pending = None;
        if app.traffic_bounds.is_some_and(|(handle, _)| IsWindow(handle) == 0) {
            app.traffic_bounds = None;
        }
    }
    // Quick Settings can briefly hide TrafficMonitor's window from enumeration.
    // Keep its last position while the shell panel is open.
    let traffic_bounds = app.traffic_bounds.map(|(_, rect)| rect)
        .filter(|rect| rect.left > bar.left && rect.left < tray_left
            && rect.top >= bar.top - 4 && rect.bottom <= bar.bottom + 4);
    let right_limit = traffic_bounds.map_or(tray_left, |rect| rect.left);
    let gap = scale(app.settings.offset());
    let x = (right_limit - width - gap).max(bar.left + scale(60));
    let (y, height) = match traffic_bounds {
        Some(rect) => (rect.top, rect.bottom - rect.top),
        None => (bar.top, bar.bottom - bar.top),
    };
    if x + width > right_limit || height < 22 {
        ShowWindow(window, SW_HIDE);
        ShowWindow(app.input, SW_HIDE);
        app.positioned = None;
    } else if app.positioned != Some((x, y, width, height)) {
        let mut point = POINT { x, y };
        if embedded { ScreenToClient(taskbar, &mut point); }
        SetWindowPos(window, if embedded { HWND_TOP } else { HWND_TOPMOST },
            point.x, point.y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        if !app.input.is_null() {
            SetWindowPos(app.input, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        app.positioned = Some((x, y, width, height));
    } else if !embedded {
        taskbar::raise_if_behind(window, taskbar, x + width / 2, y + height / 2, shell_active);
    }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_TIMER if w == 3 => {
            APP.with(|state| {
                let mut state = state.borrow_mut();
                let Some(app) = state.as_mut() else { return };
                let foreground = GetForegroundWindow();
                let changed = foreground != app.last_foreground;
                app.last_foreground = foreground;
                if app.positioned.is_none() { return; }
                let taskbar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
                if changed { app.shell_flyout = taskbar::is_shell_flyout(foreground, taskbar); }
                if !taskbar.is_null() && GetAncestor(window, GA_PARENT) == taskbar {
                    SetWindowPos(window, HWND_TOP, 0, 0, 0, 0,
                        SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
                    if app.shell_flyout {
                        render::repaint(window);
                    }
                } else if app.shell_flyout || IsWindowVisible(window) == 0 {
                    taskbar::restore_topmost(window);
                    if changed || IsWindowVisible(window) == 0 { render::refresh(window, app); }
                }
                // Keep the full-size input surface above the color-keyed text.
                // Windows passes color-keyed pixels through to the taskbar.
                if !app.input.is_null() && IsWindowVisible(window) != 0 {
                    SetWindowPos(app.input, HWND_TOPMOST, 0, 0, 0, 0,
                        SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
                }
            });
        }
        WM_TIMER if w == 2 => {
            APP.with(|state| {
                let mut state = state.borrow_mut();
                if let Some(app) = state.as_mut() {
                    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
                    let buttons = ((GetAsyncKeyState(VK_LBUTTON as i32) as u16 >> 15) & 1)
                        | (((GetAsyncKeyState(VK_RBUTTON as i32) as u16 >> 15) & 1) << 1);
                    let pressed = buttons & !app.mouse_buttons;
                    app.mouse_buttons = buttons;
                    if let Some((x, y, width, height)) = app.positioned {
                        let mut point: POINT = zeroed();
                        if pressed != 0 && GetCursorPos(&mut point) != 0
                            && point.x >= x && point.x < x + width && point.y >= y && point.y < y + height
                        {
                            let hit = WindowFromPoint(point);
                            let bar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
                            if !bar.is_null() && (hit == bar || IsChild(bar, hit) != 0) {
                                if pressed & 1 != 0 {
                                    PostMessageW(window, WM_LBUTTONDOWN, 0, 0);
                                } else {
                                    let coords = ((point.y as u16 as u32) << 16) | point.x as u16 as u32;
                                    PostMessageW(window, WM_CONTEXTMENU, window as usize, coords as isize);
                                }
                            }
                        }
                    }
                    if let Some(tooltip) = app.tooltip.as_mut() { tooltip.poll(); }
                }
            });
        }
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
            APP.with(|state| {
                let mut state = state.borrow_mut();
                if let Some(app) = state.as_mut() {
                    if let Some(tooltip) = app.tooltip.as_mut() {
                        tooltip.update(&app.usage, app.settings.date_time);
                    }
                }
            });
            APP.with(|state| { if let Some(app) = state.borrow().as_ref() { if app.positioned.is_some() { render::refresh(window, app); } } });
        }
        WM_PAINT => { render::paint(window); }
        WM_ERASEBKGND => return 1,
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_RBUTTONUP => {
            let mut point: POINT = zeroed();
            if GetCursorPos(&mut point) != 0 {
                let coords = ((point.y as u16 as u32) << 16) | point.x as u16 as u32;
                PostMessageW(window, WM_CONTEXTMENU, window as usize, coords as isize);
            }
        }
        WM_LBUTTONDOWN => {
            APP.with(|state| {
                if let Some(tooltip) = state.borrow_mut().as_mut().and_then(|app| app.tooltip.as_mut()) {
                    tooltip.show_now();
                }
            });
        }
        settings::OPEN_SETTINGS => settings::open(window),
        WM_CONTEXTMENU => {
            APP.with(|state| {
                if let Some(tooltip) = state.borrow_mut().as_mut().and_then(|app| app.tooltip.as_mut()) {
                    tooltip.hide();
                }
            });
            let menu = CreatePopupMenu();
            if !menu.is_null() {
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
                    2 => settings::open(window),
                    4 => { DestroyWindow(window); }
                    _ => {}
                }
            }
        }
        WM_DESTROY => {
            let input = APP.with(|state| state.borrow().as_ref().map_or(null_mut(), |app| app.input));
            if !input.is_null() { DestroyWindow(input); }
            KillTimer(window, 1);
            KillTimer(window, 2);
            KillTimer(window, 3);
            let tooltip = APP.with(|state| state.borrow_mut().as_mut().and_then(|app| app.tooltip.take()));
            if let Some(tooltip) = tooltip { tooltip.close(); }
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(window, message, w, l),
    }
    0
}

unsafe extern "system" fn input_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN | WM_RBUTTONUP => {
            let indicator = GetWindowLongPtrW(window, GWLP_USERDATA) as HWND;
            PostMessageW(indicator, message, w, l);
            0
        }
        _ => DefWindowProcW(window, message, w, l),
    }
}

unsafe fn create_input_window(instance: HWND, indicator: HWND) -> HWND {
    let name = wide("CodexMonitorInput");
    RegisterClassW(&WNDCLASSW {
        hInstance: instance,
        lpszClassName: name.as_ptr(),
        lpfnWndProc: Some(input_proc),
        hbrBackground: GetStockObject(BLACK_BRUSH) as _,
        hCursor: LoadCursorW(null_mut(), IDC_HAND),
        ..zeroed()
    });
    let input = CreateWindowExW(WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        name.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), instance, null());
    if !input.is_null() {
        SetLayeredWindowAttributes(input, 0, 1, LWA_ALPHA);
        SetWindowLongPtrW(input, GWLP_USERDATA, indicator as isize);
    }
    input
}

fn main() {
    let (send, updates) = mpsc::channel();
    APP.with(|state| *state.borrow_mut() = Some(App {
        updates, usage: Usage { status: Some("Loading Codex usage…"), ..Usage::default() },
        positioned: None, settings: settings::Settings::load(), tooltip: None,
        last_foreground: null_mut(), shell_flyout: false, missing_bar_since: None, traffic_bounds: None,
        traffic_pending: None, input: null_mut(), mouse_buttons: 0,
    }));
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let name = wide("CodexTaskbarUsageOverlay");
        let show_settings = std::env::args_os().any(|arg| arg == "--settings");
        let bar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
        let mut running = FindWindowW(name.as_ptr(), null());
        if running.is_null() && !bar.is_null() {
            running = FindWindowExW(bar, null_mut(), name.as_ptr(), null());
        }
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
            WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE, name.as_ptr(), wide("Codex usage").as_ptr(),
            WS_POPUP, 0, 0, 200, 44, null_mut(), null_mut(), instance, null(),
        );
        if window.is_null() {
            MessageBoxW(null_mut(), wide("Could not open the Codex usage window.").as_ptr(),
                wide("Codex usage").as_ptr(), MB_OK | MB_ICONERROR);
            return;
        }
        SetLayeredWindowAttributes(window, 0x00010101, 255, LWA_COLORKEY);
        let input = create_input_window(instance, window);
        let no_border = windows_sys::Win32::Graphics::Dwm::DWMWA_COLOR_NONE;
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(window,
            windows_sys::Win32::Graphics::Dwm::DWMWA_BORDER_COLOR as u32,
            &no_border as *const u32 as _, size_of::<u32>() as u32);
        let tooltip = tooltip::Tooltip::new(window, input);
        APP.with(|state| {
            let mut state = state.borrow_mut();
            let app = state.as_mut().unwrap();
            app.input = input;
            app.tooltip = tooltip;
        });

        std::thread::spawn(move || usage::run(send));
        SetTimer(window, 1, 1_000, None);
        SetTimer(window, 2, 16, None);
        SetTimer(window, 3, 250, None);
        SendMessageW(window, WM_TIMER, 1, 0);
        if show_settings {
            settings::open(window);
        }
        let mut message: MSG = zeroed();
        let settings_class = wide("CodexMonitorSettings");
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
