use std::{mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, RECT, SIZE},
    Graphics::Gdi::*,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

use crate::{percent, time_left, wide, App, usage::Period};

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
    // A near-transparent background also makes the empty space clickable.
    let mut output = vec![0x01000000u32; count];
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
    pixels.copy_from_slice(&output);
    let destination = POINT { x: bounds.left, y: bounds.top };
    let size = SIZE { cx: width, cy: height };
    let source = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0,
        SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    UpdateLayeredWindow(window, screen, &destination, &size, dc, &source, 0, &blend, ULW_ALPHA);
    SelectObject(dc, old_font);
    SelectObject(dc, old_bitmap);
    DeleteObject(font);
    DeleteObject(bitmap);
    DeleteDC(dc);
    ReleaseDC(null_mut(), screen);
}
