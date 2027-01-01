use serde_json::{json, Value};
use std::{
    env, fs, io,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::{
    Controls::*, HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*,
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
const APPLY: usize = 108;
const TABS: usize = 109;
const SIZE_LABEL: usize = 201;
const SIZE_HINT: usize = 202;
const WEIGHT_LABEL: usize = 203;
const THEME_LABEL: usize = 204;
const OFFSET_LABEL: usize = 205;
const DISPLAY_HINT: usize = 206;

unsafe fn show_tab(window: HWND, display: bool) {
    for id in [SIZE, SIZE_LABEL, SIZE_HINT, WEIGHT, WEIGHT_LABEL, THEME, THEME_LABEL] {
        ShowWindow(GetDlgItem(window, id as i32), if display { SW_HIDE } else { SW_SHOW });
    }
    for id in [OFFSET, OFFSET_LABEL, DISPLAY_HINT] {
        ShowWindow(GetDlgItem(window, id as i32), if display { SW_SHOW } else { SW_HIDE });
    }
    InvalidateRect(window, null(), 1);
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub size: usize,
    pub right_spacing: usize,
    pub light: bool,
    pub weight: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self { size: 9, right_spacing: 2, light: false, weight: 2 }
    }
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
            size: data["fontPoints"].as_u64().unwrap_or(9).clamp(7, 15) as usize,
            right_spacing: data["rightSpacingPx"].as_u64()
                .unwrap_or_else(|| 2 + 48 * data["position"].as_u64().unwrap_or(0).min(5))
                .min(240) as usize,
            light: data["light"].as_bool().unwrap_or(false),
            weight: if data["fontPoints"].is_number() {
                data["weight"].as_u64().unwrap_or(2).min(2) as usize
            } else {
                2
            },
        }
    }

    fn save(self) -> io::Result<()> {
        let path = Self::path().ok_or_else(|| io::Error::other("LOCALAPPDATA is unavailable"))?;
        fs::create_dir_all(path.parent().unwrap())?;
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, json!({
            "fontPoints": self.size, "rightSpacingPx": self.right_spacing, "light": self.light, "weight": self.weight
        }).to_string())?;
        fs::rename(temporary, path)
    }

    pub fn font_size(self) -> i32 {
        self.size as i32
    }

    pub fn offset(self) -> i32 {
        self.right_spacing as i32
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
    if message == WM_NOTIFY && l != 0 {
        let notification = &*(l as *const NMHDR);
        if notification.idFrom == TABS && notification.code == TCN_SELCHANGE {
            let tab = GetDlgItem(window, TABS as i32);
            let selected = SendMessageW(tab, TCM_GETCURSEL, 0, 0);
            show_tab(window, selected == 1);
            return 0;
        }
    }
    if message == WM_ERASEBKGND {
        let mut area: RECT = std::mem::zeroed();
        GetClientRect(window, &mut area);
        let brush = CreateSolidBrush(0x00F8F6F3);
        FillRect(w as HDC, &area, brush);
        DeleteObject(brush);
        area.top = area.bottom - 52;
        let brush = CreateSolidBrush(0x00EEEBE7);
        FillRect(w as HDC, &area, brush);
        DeleteObject(brush);
        return 1;
    }
    if message == WM_CTLCOLORSTATIC {
        SetBkMode(w as HDC, TRANSPARENT as i32);
        SetTextColor(w as HDC, 0x003A3029);
        return GetStockObject(NULL_BRUSH) as LRESULT;
    }
    if message == WM_DESTROY {
        let font = RemovePropW(window, wide("CodexMonitorHeadingFont").as_ptr());
        if !font.is_null() { DeleteObject(font); }
    }
    if message == WM_COMMAND {
        match w & 0xffff {
            SAVE | APPLY => {
                let close = w & 0xffff == SAVE;
                let size = GetDlgItemInt(window, SIZE as i32, null_mut(), 0);
                if !(7..=15).contains(&size) {
                    MessageBoxW(window, wide("Enter a text size between 7 and 15 pt.").as_ptr(),
                        wide("Codex Monitor Settings").as_ptr(), MB_OK | MB_ICONWARNING);
                    SetFocus(GetDlgItem(window, SIZE as i32));
                    return 0;
                }
                let mut valid = 0;
                let spacing = GetDlgItemInt(window, OFFSET as i32, &mut valid, 0);
                if valid == 0 || spacing > 240 {
                    let tabs = GetDlgItem(window, TABS as i32);
                    SendMessageW(tabs, TCM_SETCURSEL, 1, 0);
                    show_tab(window, true);
                    MessageBoxW(window, wide("Enter a right spacing between 0 and 240 px.").as_ptr(),
                        wide("Codex Monitor Settings").as_ptr(), MB_OK | MB_ICONWARNING);
                    SetFocus(GetDlgItem(window, OFFSET as i32));
                    return 0;
                }
                let settings = Settings {
                    size: size as usize,
                    right_spacing: spacing as usize,
                    light: choice(window, THEME) == 1,
                    weight: choice(window, WEIGHT),
                };
                if settings.save().is_err() {
                    MessageBoxW(window, wide("Could not save settings.").as_ptr(),
                        wide("Codex Monitor Settings").as_ptr(), MB_OK | MB_ICONERROR);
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
                if close { DestroyWindow(window); }
            }
            CANCEL => { DestroyWindow(window); }
            RESET => {
                SetDlgItemInt(window, SIZE as i32, 9, 0);
                SetDlgItemInt(window, OFFSET as i32, 2, 0);
                set_choice(window, THEME, 0);
                set_choice(window, WEIGHT, 2);
            }
            _ => return DefWindowProcW(window, message, w, l),
        }
        return 0;
    }
    DefWindowProcW(window, message, w, l)
}

pub unsafe fn open(owner: HWND) {
    let class_name = wide("CodexMonitorSettings");
    let current = FindWindowW(class_name.as_ptr(), null());
    if !current.is_null() {
        SetForegroundWindow(current);
        return;
    }
    let instance = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
    let controls = INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_TAB_CLASSES };
    InitCommonControlsEx(&controls);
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
    let window = CreateWindowExW(WS_EX_CONTROLPARENT, class_name.as_ptr(), wide("Codex Monitor Settings").as_ptr(),
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU, CW_USEDEFAULT, CW_USEDEFAULT,
        scale(460), scale(385), owner, null_mut(), instance, null());
    if window.is_null() {
        show_error(owner, GetLastError());
        return;
    }
    let monitor = MonitorFromWindow(owner, MONITOR_DEFAULTTOPRIMARY);
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    let mut bounds: RECT = std::mem::zeroed();
    if GetMonitorInfoW(monitor, &mut info) != 0 && GetWindowRect(window, &mut bounds) != 0 {
        let work = info.rcWork;
        let x = work.left + (work.right - work.left - (bounds.right - bounds.left)) / 2;
        let y = work.top + (work.bottom - work.top - (bounds.bottom - bounds.top)) / 2;
        SetWindowPos(window, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
    let control = |class: &str, title: &str, style, id, x, y, width, height| {
        let control = CreateWindowExW(0, wide(class).as_ptr(), wide(title).as_ptr(),
            WS_CHILD | WS_VISIBLE | style, scale(x), scale(y), scale(width), scale(height),
            window, id as HMENU, instance, null());
        SendMessageW(control, WM_SETFONT, GetStockObject(DEFAULT_GUI_FONT) as WPARAM, 1);
        control
    };
    let settings = APP.with(|state| state.borrow().as_ref().unwrap().settings);
    let heading = control("STATIC", "Monitor appearance", 0, 0, 22, 12, 350, 28);
    let heading_font = CreateFontW(-scale(19), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
    SendMessageW(heading, WM_SETFONT, heading_font as WPARAM, 1);
    SetPropW(window, wide("CodexMonitorHeadingFont").as_ptr(), heading_font);
    control("STATIC", "Configure the taskbar indicator.", 0, 0, 22, 42, 400, 22);
    let tabs = control("SysTabControl32", "", WS_TABSTOP, TABS, 18, 70, 410, 190);
    for (index, name) in ["Appearance", "Display"].into_iter().enumerate() {
        let mut name = wide(name);
        let item = TCITEMW { mask: TCIF_TEXT, pszText: name.as_mut_ptr(), ..std::mem::zeroed() };
        SendMessageW(tabs, TCM_INSERTITEMW, index, &item as *const TCITEMW as LPARAM);
    }
    SetWindowPos(tabs, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    control("STATIC", "Text size (pt)", 0, SIZE_LABEL, 34, 112, 145, 24);
    let size_edit = control("EDIT", "", WS_BORDER | WS_TABSTOP | ES_NUMBER as u32 | ES_AUTOHSCROLL as u32,
        SIZE, 188, 108, 90, 27);
    SendMessageW(size_edit, 0x00C5, 2, 0); // EM_LIMITTEXT
    SetDlgItemInt(window, SIZE as i32, settings.size as u32, 0);
    control("STATIC", "7–15 pt", 0, SIZE_HINT, 288, 112, 80, 24);
    for (label, label_id, id, options, selected, y) in [
        ("Text weight", WEIGHT_LABEL, WEIGHT, &["Regular", "Medium", "Bold"][..], settings.weight, 148),
        ("Text tone", THEME_LABEL, THEME, &["Dark taskbar", "Light taskbar"][..], usize::from(settings.light), 184),
    ] {
        control("STATIC", label, 0, label_id, 34, y + 4, 145, 24);
        let combo = control("COMBOBOX", "", CBS_DROPDOWNLIST as u32 | WS_TABSTOP,
            id, 188, y, 230, 160);
        for option in options {
            SendMessageW(combo, CB_ADDSTRING, 0, wide(option).as_ptr() as LPARAM);
        }
        set_choice(window, id, selected);
    }
    control("STATIC", "Right spacing (px)", 0, OFFSET_LABEL, 34, 116, 150, 24);
    let spacing_edit = control("EDIT", "", WS_BORDER | WS_TABSTOP | ES_NUMBER as u32 | ES_AUTOHSCROLL as u32,
        OFFSET, 188, 112, 90, 27);
    SendMessageW(spacing_edit, 0x00C5, 3, 0);
    SetDlgItemInt(window, OFFSET as i32, settings.right_spacing as u32, 0);
    control("STATIC", "0–240 px", 0, 0, 288, 116, 90, 24);
    control("STATIC", "Distance from the system tray at 100% scaling.", 0, DISPLAY_HINT, 34, 152, 380, 24);
    show_tab(window, false);
    control("BUTTON", "Defaults", WS_TABSTOP, RESET, 22, 274, 94, 32);
    control("BUTTON", "OK", BS_DEFPUSHBUTTON as u32 | WS_TABSTOP, SAVE, 150, 274, 80, 32);
    control("BUTTON", "Cancel", WS_TABSTOP, CANCEL, 240, 274, 80, 32);
    control("BUTTON", "Apply", WS_TABSTOP, APPLY, 330, 274, 88, 32);
    ShowWindow(window, SW_SHOWNORMAL);
    SetForegroundWindow(window);
    SetFocus(GetDlgItem(window, SIZE as i32));
}

unsafe fn show_error(owner: HWND, code: u32) {
    MessageBoxW(owner, wide(&format!("Could not open Settings (Windows error {code}).")).as_ptr(),
        wide("Codex Monitor").as_ptr(), MB_OK | MB_ICONERROR);
}
