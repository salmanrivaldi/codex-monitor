use serde_json::{json, Value};
use std::{
    env, fs, io,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::{
    HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*,
}};

use crate::{wide, APP};

pub const OPEN_SETTINGS: u32 = WM_APP + 1;
const SIZE: usize = 101;
const OFFSET: usize = 102;
const THEME: usize = 103;
const SAVE: usize = 104;
const RESET: usize = 105;
const CANCEL: usize = 106;
const WEIGHT: usize = 107;

#[derive(Clone, Copy, Default)]
pub struct Settings {
    pub size: usize,
    pub position: usize,
    pub light: bool,
    pub weight: usize,
}

impl Settings {
    fn path() -> Option<PathBuf> {
        Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Codex Taskbar").join("settings.json"))
    }

    pub fn load() -> Self {
        let data = Self::path().and_then(|path| fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        let Some(data) = data else { return Self::default() };
        Self {
            size: data["size"].as_u64().unwrap_or(0).min(2) as usize,
            position: data["position"].as_u64().unwrap_or(0).min(5) as usize,
            light: data["light"].as_bool().unwrap_or(false),
            weight: data["weight"].as_u64().unwrap_or(1).min(2) as usize,
        }
    }

    fn save(self) -> io::Result<()> {
        let path = Self::path().ok_or_else(|| io::Error::other("LOCALAPPDATA is unavailable"))?;
        fs::create_dir_all(path.parent().unwrap())?;
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, json!({
            "size": self.size, "position": self.position, "light": self.light, "weight": self.weight
        }).to_string())?;
        fs::rename(temporary, path)
    }

    pub fn overlay_width(self) -> i32 {
        [195, 215, 240][self.size]
    }

    pub fn font_size(self) -> i32 {
        [13, 15, 17][self.size]
    }

    pub fn offset(self) -> i32 {
        [0, 48, 96, 144, 192, 240][self.position]
    }

    pub fn weight(self) -> i32 {
        [400, 500, 700][self.weight]
    }
}

unsafe fn set_choice(window: HWND, id: usize, value: usize) {
    SendMessageW(GetDlgItem(window, id as i32), CB_SETCURSEL, value, 0);
}

unsafe fn choice(window: HWND, id: usize) -> usize {
    SendMessageW(GetDlgItem(window, id as i32), CB_GETCURSEL, 0, 0).max(0) as usize
}

unsafe extern "system" fn settings_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_COMMAND {
        match w & 0xffff {
            SAVE => {
                let settings = Settings {
                    size: choice(window, SIZE),
                    position: choice(window, OFFSET),
                    light: choice(window, THEME) == 1,
                    weight: choice(window, WEIGHT),
                };
                if settings.save().is_err() {
                    MessageBoxW(window, wide("Could not save settings.").as_ptr(),
                        wide("Codex Taskbar Settings").as_ptr(), MB_OK | MB_ICONERROR);
                    return 0;
                }
                APP.with(|state| {
                    let mut state = state.borrow_mut();
                    let app = state.as_mut().unwrap();
                    app.settings = settings;
                    app.positioned = None;
                });
                let owner = GetWindow(window, GW_OWNER);
                PostMessageW(owner, WM_TIMER, 1, 0);
                DestroyWindow(window);
            }
            CANCEL => { DestroyWindow(window); }
            RESET => {
                set_choice(window, SIZE, 0);
                set_choice(window, OFFSET, 0);
                set_choice(window, THEME, 0);
                set_choice(window, WEIGHT, 1);
            }
            _ => return DefWindowProcW(window, message, w, l),
        }
        return 0;
    }
    DefWindowProcW(window, message, w, l)
}

pub unsafe fn open(owner: HWND) {
    let class_name = wide("CodexTaskbarSettings");
    let current = FindWindowW(class_name.as_ptr(), null());
    if !current.is_null() {
        SetForegroundWindow(current);
        return;
    }
    let instance = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
    let class = WNDCLASSW {
        lpfnWndProc: Some(settings_proc),
        hInstance: instance,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: GetSysColorBrush(COLOR_WINDOW),
        lpszClassName: class_name.as_ptr(),
        ..std::mem::zeroed()
    };
    if RegisterClassW(&class) == 0 && GetLastError() != 1410 {
        show_error(owner, GetLastError());
        return;
    }
    let scale = |n| n * GetDpiForWindow(owner).max(96) as i32 / 96;
    let window = CreateWindowExW(WS_EX_CONTROLPARENT, class_name.as_ptr(), wide("Codex Taskbar Settings").as_ptr(),
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU, CW_USEDEFAULT, CW_USEDEFAULT,
        scale(420), scale(300), owner, null_mut(), instance, null());
    if window.is_null() {
        show_error(owner, GetLastError());
        return;
    }
    let control = |class: &str, title: &str, style, id, x, y, width, height| {
        let control = CreateWindowExW(0, wide(class).as_ptr(), wide(title).as_ptr(),
            WS_CHILD | WS_VISIBLE | style, scale(x), scale(y), scale(width), scale(height),
            window, id as HMENU, instance, null());
        SendMessageW(control, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as WPARAM, 1);
        control
    };
    let settings = APP.with(|state| state.borrow().as_ref().unwrap().settings);
    for (index, (label, id, options, selected)) in [
        ("Indicator size", SIZE, &["Normal", "Large", "Extra large"][..], settings.size),
        ("Left offset", OFFSET,
            &["Default", "48 px", "96 px", "144 px", "192 px", "240 px"][..], settings.position),
        ("Text background tone", THEME, &["Dark taskbar", "Light taskbar"][..], usize::from(settings.light)),
        ("Text weight", WEIGHT, &["Regular", "Medium", "Bold"][..], settings.weight),
    ].into_iter().enumerate() {
        let y = 25 + index as i32 * 43;
        control("STATIC", label, 0, 0, 18, y + 4, 145, 24);
        let combo = control("COMBOBOX", "", CBS_DROPDOWNLIST as u32 | WS_TABSTOP,
            id, 166, y, 216, 160);
        for option in options {
            SendMessageW(combo, CB_ADDSTRING, 0, wide(option).as_ptr() as LPARAM);
        }
        set_choice(window, id, selected);
    }
    control("BUTTON", "Default", WS_TABSTOP, RESET, 18, 209, 90, 30);
    control("BUTTON", "Cancel", WS_TABSTOP, CANCEL, 190, 209, 90, 30);
    control("BUTTON", "Save", BS_DEFPUSHBUTTON as u32 | WS_TABSTOP, SAVE, 292, 209, 90, 30);
    ShowWindow(window, SW_SHOWNORMAL);
    SetForegroundWindow(window);
    SetFocus(GetDlgItem(window, SIZE as i32));
}

unsafe fn show_error(owner: HWND, code: u32) {
    MessageBoxW(owner, wide(&format!("Could not open Settings (Windows error {code}).")).as_ptr(),
        wide("Codex Taskbar").as_ptr(), MB_OK | MB_ICONERROR);
}
