use std::mem::zeroed;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT},
    System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::WindowsAndMessaging::*,
};

pub unsafe fn is_shell_surface(window: HWND, taskbar: HWND) -> bool {
    if window.is_null() { return false; }
    if window == taskbar || (!taskbar.is_null() && IsChild(taskbar, window) != 0)
        || window == GetShellWindow()
    {
        return true;
    }
    let mut class_name = [0u16; 128];
    let length = GetClassNameW(window, class_name.as_mut_ptr(), class_name.len() as i32);
    let class_name = String::from_utf16_lossy(&class_name[..length.max(0) as usize]);
    if matches!(class_name.as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman"
        | "WorkerW" | "XamlExplorerHostIslandWindow" | "ControlCenterWindow"
        | "NotifyIconOverflowWindow" | "TopLevelWindowForOverflowXamlIsland")
    {
        return true;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(window, &mut pid);
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() { return false; }
    let mut image = [0u16; 1024];
    let mut length = image.len() as u32;
    let found = QueryFullProcessImageNameW(process, 0, image.as_mut_ptr(), &mut length);
    CloseHandle(process);
    if found == 0 { return false; }
    let path = String::from_utf16_lossy(&image[..length as usize]);
    let name = path.rsplit('\\').next().unwrap_or("");
    ["explorer.exe", "ShellExperienceHost.exe", "StartMenuExperienceHost.exe",
        "SearchHost.exe", "ShellHost.exe", "sihost.exe"]
        .iter().any(|shell| name.eq_ignore_ascii_case(shell))
}

pub unsafe fn is_shell_flyout(window: HWND, taskbar: HWND) -> bool {
    if window.is_null() || window == taskbar || window == GetShellWindow() { return false; }
    let mut name = [0u16; 128];
    let length = GetClassNameW(window, name.as_mut_ptr(), name.len() as i32);
    let name = String::from_utf16_lossy(&name[..length.max(0) as usize]);
    matches!(name.as_str(), "ControlCenterWindow" | "Windows.UI.Core.CoreWindow"
        | "XamlExplorerHostIslandWindow" | "TopLevelWindowForOverflowXamlIsland")
        && is_shell_surface(window, taskbar)
}

pub unsafe fn taskbar_is_exposed(taskbar: HWND, bar: RECT) -> bool {
    if taskbar.is_null() || bar.right <= bar.left || bar.bottom <= bar.top { return false; }
    let y = bar.top + (bar.bottom - bar.top) / 2;
    [bar.left + 12, bar.left + (bar.right - bar.left) / 2, bar.right - 12]
        .into_iter().any(|x| is_shell_surface(WindowFromPoint(POINT { x, y }), taskbar))
}

struct TaskbarSpace {
    bar: RECT,
    left: i32,
    right: i32,
    traffic_bounds: Option<(HWND, RECT)>,
}

unsafe extern "system" fn reserve_traffic_monitor(window: HWND, data: LPARAM) -> i32 {
    let space = &mut *(data as *mut TaskbarSpace);
    // TrafficMonitor also creates tooltip and menu windows on hover. Only its
    // taskbar dialog reserves space.
    let mut class_name = [0u16; 64];
    let length = GetClassNameW(window, class_name.as_mut_ptr(), class_name.len() as i32);
    if String::from_utf16_lossy(&class_name[..length.max(0) as usize]) != "#32770" {
        return 1;
    }
    let mut rect: RECT = zeroed();
    if IsWindowVisible(window) == 0 || GetWindowRect(window, &mut rect) == 0
        || rect.left <= space.left || rect.left >= space.right
        || rect.right <= rect.left || rect.right - rect.left > (space.bar.right - space.bar.left) / 2
        || rect.bottom <= rect.top
        || rect.top < space.bar.top - 4 || rect.bottom > space.bar.bottom + 4
        || rect.bottom.min(space.bar.bottom) - rect.top.max(space.bar.top) < (space.bar.bottom - space.bar.top) / 2
        || space.traffic_bounds.is_some_and(|(_, previous)| previous.left >= rect.left)
    {
        return 1;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(window, &mut pid);
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if !process.is_null() {
        let mut image = [0u16; 1024];
        let mut length = image.len() as u32;
        let found = QueryFullProcessImageNameW(process, 0, image.as_mut_ptr(), &mut length);
        CloseHandle(process);
        if found != 0 {
            let path = String::from_utf16_lossy(&image[..length as usize]);
            if path.rsplit('\\').next().is_some_and(|name| name.eq_ignore_ascii_case("TrafficMonitor.exe")) {
                space.traffic_bounds = Some((window, rect));
            }
        }
    }
    1
}

pub unsafe fn available_right(taskbar: HWND, bar: RECT, left: i32, right: i32) -> Option<(HWND, RECT)> {
    let mut space = TaskbarSpace { bar, left, right, traffic_bounds: None };
    let data = &mut space as *mut TaskbarSpace as LPARAM;
    EnumChildWindows(taskbar, Some(reserve_traffic_monitor), data);
    EnumWindows(Some(reserve_traffic_monitor), data);
    space.traffic_bounds
}

pub unsafe fn raise_if_behind(window: HWND, taskbar: HWND, x: i32, y: i32, shell_active: bool) {
    let hit = WindowFromPoint(POINT { x, y });
    if IsWindowVisible(window) == 0 || (hit != window && (hit == taskbar || IsChild(taskbar, hit) != 0 || shell_active)) {
        SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
    }
}

pub unsafe fn restore_topmost(window: HWND) {
    SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0,
        SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
}
