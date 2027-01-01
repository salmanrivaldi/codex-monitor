use std::mem::zeroed;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT},
    System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION},
    UI::WindowsAndMessaging::*,
};

struct TaskbarSpace {
    bar: RECT,
    left: i32,
    right: i32,
    required_space: i32,
}

unsafe extern "system" fn reserve_traffic_monitor(window: HWND, data: LPARAM) -> i32 {
    let space = &mut *(data as *mut TaskbarSpace);
    let mut rect: RECT = zeroed();
    if IsWindowVisible(window) == 0 || GetWindowRect(window, &mut rect) == 0
        || rect.left <= space.left || rect.left >= space.right
        || rect.right <= rect.left || rect.right < space.right - space.required_space
        || rect.bottom <= rect.top
        || rect.top < space.bar.top - 2 || rect.bottom > space.bar.bottom + 2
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
                space.right = rect.left;
            }
        }
    }
    1
}

pub unsafe fn available_right(taskbar: HWND, bar: RECT, left: i32, right: i32, required_space: i32) -> i32 {
    let mut space = TaskbarSpace { bar, left, right, required_space };
    let data = &mut space as *mut TaskbarSpace as LPARAM;
    EnumChildWindows(taskbar, Some(reserve_traffic_monitor), data);
    EnumWindows(Some(reserve_traffic_monitor), data);
    space.right
}

pub unsafe fn raise_if_behind(window: HWND, taskbar: HWND, x: i32, y: i32) {
    let hit = WindowFromPoint(POINT { x, y });
    if hit == taskbar || IsChild(taskbar, hit) != 0 {
        SetWindowPos(window, HWND_TOPMOST, 0, 0, 0, 0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
    }
}
