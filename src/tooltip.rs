use std::{mem::zeroed, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, WindowsAndMessaging::*},
};

use crate::wide;

pub struct Tooltip {
    window: HWND,
    owner: HWND,
    text: String,
    buffer: Vec<u16>,
}

impl Tooltip {
    pub unsafe fn new(owner: HWND) -> Option<Self> {
        let controls = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        };
        InitCommonControlsEx(&controls);
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW, wide("tooltips_class32").as_ptr(), null(),
            WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX, CW_USEDEFAULT, CW_USEDEFAULT,
            CW_USEDEFAULT, CW_USEDEFAULT, owner, null_mut(), GetModuleHandleW(null()), null(),
        );
        if window.is_null() { return None; }
        let mut tooltip = Self { window, owner, text: String::new(), buffer: wide("Loading Codex usage…") };
        let tool = tooltip.info();
        if SendMessageW(window, TTM_ADDTOOLW, 0, &tool as *const TTTOOLINFOW as isize) == 0 {
            DestroyWindow(window);
            return None;
        }
        SendMessageW(window, TTM_SETMAXTIPWIDTH, 0, 420);
        SendMessageW(window, TTM_SETDELAYTIME, TTDT_INITIAL as usize, 600);
        Some(tooltip)
    }

    fn info(&mut self) -> TTTOOLINFOW {
        let mut tool: TTTOOLINFOW = unsafe { zeroed() };
        tool.cbSize = size_of::<TTTOOLINFOW>() as u32;
        tool.uFlags = TTF_IDISHWND | TTF_SUBCLASS;
        tool.hwnd = self.owner;
        tool.uId = self.owner as usize;
        tool.lpszText = self.buffer.as_mut_ptr();
        tool
    }

    pub unsafe fn update(&mut self, text: String) {
        if text == self.text { return; }
        self.buffer = wide(&text);
        self.text = text;
        let tool = self.info();
        SendMessageW(self.window, TTM_UPDATETIPTEXTW, 0, &tool as *const TTTOOLINFOW as isize);
    }

    pub unsafe fn close(self) {
        DestroyWindow(self.window);
    }
}
