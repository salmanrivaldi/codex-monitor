use std::{cell::RefCell, mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, RECT, SIZE},
    Graphics::Gdi::*,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

use crate::{percent, time_left, wide, App, usage::Period};

struct Frame {
    width: i32,
    height: i32,
    source: Vec<u32>,
    pixels: Vec<u32>,
}

thread_local! {
    static FRAME: RefCell<Option<Frame>> = const { RefCell::new(None) };
}

unsafe fn present(window: HWND, width: i32, height: i32, pixels: Vec<u32>, light: bool) {
    let unchanged = FRAME.with(|frame| frame.borrow().as_ref()
        .is_some_and(|f| f.width == width && f.height == height && f.source == pixels));
    if unchanged { return; }
    let background = if light { 240 } else { 32 };
    let source = pixels;
    let pixels = source.iter().copied().map(|p| {
        let alpha = p >> 24;
        if alpha == 0 { return 0xff010101; }
        let rest = background * (255 - alpha) / 255;
        let r = (((p >> 16) & 255) + rest).min(255);
        let g = (((p >> 8) & 255) + rest).min(255);
        let b = ((p & 255) + rest).min(255);
        0xff000000 | (r << 16) | (g << 8) | b
    }).collect();
    FRAME.with(|frame| *frame.borrow_mut() = Some(Frame { width, height, source, pixels }));
    repaint(window);
}

pub unsafe fn repaint(window: HWND) {
    InvalidateRect(window, null_mut(), 0);
    UpdateWindow(window);
}

pub unsafe fn paint(window: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(window, &mut ps);
    FRAME.with(|frame| {
        if let Some(frame) = frame.borrow().as_ref() {
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = frame.width;
            info.bmiHeader.biHeight = -frame.height;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            StretchDIBits(dc, 0, 0, frame.width, frame.height, 0, 0, frame.width, frame.height,
                frame.pixels.as_ptr() as _, &info, DIB_RGB_COLORS, SRCCOPY);
        }
    });
    EndPaint(window, &ps);
}

fn segments(label: &str, period: Period, normal: u32) -> [(String, u32); 3] {
    let status = match period.remaining {
        Some(0..=20) => 0xFF4B4B,
        Some(21..=50) => 0xFFBF26,
        Some(_) => 0x6AD664,
        None => normal,
    };
    [(format!("{label}   "), normal), (percent(period), status),
        (format!(" · {}", time_left(period)), normal)]
}

unsafe fn indicator_font(app: &App, dpi: i32, height: i32) -> windows_sys::Win32::Graphics::Gdi::HFONT {
    let size = (app.settings.font_size() * dpi / 72).min((height / 2 - 2).max(1));
    CreateFontW(-size, 0, 0, 0, app.settings.weight(), 0, 0, 0,
        1, 0, 0, 4, 0, wide("Calibri").as_ptr())
}

pub unsafe fn preferred_width(window: HWND, app: &App, dpi: i32, height: i32) -> i32 {
    let dc = GetDC(window);
    if dc.is_null() { return 195 * dpi / 96; }
    let font = indicator_font(app, dpi, height);
    let old = SelectObject(dc, font);
    let mut width = 0;
    for (label, period) in [("5 Hour", app.usage.five_hour), ("Weekly", app.usage.weekly)] {
        let mut row_width = 0;
        for (text, _) in segments(label, period, 0) {
            let text = wide(&text);
            let mut size: SIZE = zeroed();
            GetTextExtentPoint32W(dc, text.as_ptr(), (text.len() - 1) as i32, &mut size);
            row_width += size.cx;
        }
        width = width.max(row_width);
    }
    SelectObject(dc, old);
    DeleteObject(font);
    ReleaseDC(window, dc);
    (width + 8 * dpi / 96).max(32)
}

pub unsafe fn refresh(window: HWND, app: &App) {
    let mut area: RECT = zeroed();
    let mut bounds: RECT = zeroed();
    if GetClientRect(window, &mut area) == 0 || GetWindowRect(window, &mut bounds) == 0 {
        return;
    }
    let width = area.right;
    let height = area.bottom;
    if width <= 0 || height <= 0 { return; }
    let screen = GetDC(null_mut());
    let dc = CreateCompatibleDC(screen);
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = -height;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB;
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if bitmap.is_null() || bits.is_null() {
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        return;
    }
    let old_bitmap = SelectObject(dc, bitmap);
    let dpi = GetDpiForWindow(window).max(96) as i32;
    let row_height = height / 2;
    let font = indicator_font(app, dpi, height);
    let old_font = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, 0x00FFFFFF);
    let count = (width * height) as usize;
    let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, count);
    // The text mask also defines the transparent window shape.
    let mut output = vec![0u32; count];
    let normal = if app.settings.light { 0x29303A } else { 0xF2F5F7 };
    for (index, (label, period)) in [("5 Hour", app.usage.five_hour), ("Weekly", app.usage.weekly)].into_iter().enumerate() {
        let mut x = 4 * dpi / 96;
        for (text, color) in segments(label, period, normal) {
            pixels.fill(0);
            let text = wide(&text);
            let mut row = RECT { left: x, top: index as i32 * row_height,
                right: width, bottom: (index as i32 + 1) * row_height };
            DrawTextW(dc, text.as_ptr(), -1, &mut row, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
            GdiFlush();
            for (destination, mask) in output.iter_mut().zip(pixels.iter()) {
                let alpha = (mask & 255) as u32;
                if alpha != 0 {
                    let red = ((color >> 16) & 255) * alpha / 255;
                    let green = ((color >> 8) & 255) * alpha / 255;
                    let blue = (color & 255) * alpha / 255;
                    *destination = (alpha << 24) | (red << 16) | (green << 8) | blue;
                }
            }
            let mut extent: SIZE = zeroed();
            GetTextExtentPoint32W(dc, text.as_ptr(), (text.len() - 1) as i32, &mut extent);
            x += extent.cx;
        }
    }
    present(window, width, height, output, app.settings.light);
    SelectObject(dc, old_font);
    SelectObject(dc, old_bitmap);
    DeleteObject(font);
    DeleteObject(bitmap);
    DeleteDC(dc);
    ReleaseDC(null_mut(), screen);
}
