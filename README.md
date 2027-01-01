# Codex Monitor

A lightweight Windows 11 utility that displays Codex usage in the taskbar area.

## Install

Download `Codex-Monitor-Setup.exe` from the [latest release](https://github.com/salmanrivaldi/codex-monitor/releases/latest). Run the installer on Windows 11 x64. It installs for the current Windows user and adds Start menu shortcuts. Select the startup option to launch it when you sign in.

## Use

The transparent indicator shows remaining usage and time until reset for **5 Hour** and **Weekly**. Hover over it or left-click anywhere in the indicator for the local reset date and time. Right-click the indicator and choose **Settings** to open the settings window. The default font is Calibri Bold, 9 pt. Settings opens in the center of the monitor and lets you enter a text size from 7–15 pt and adjust weight, right offset, and text tone. Only the percentage changes color. Green indicates above 50%, warning indicates 21–50%, and danger indicates 20% or below.

The indicator is positioned near the right edge of the primary taskbar. Its width follows the displayed text. Windows does not reserve space for it, so adjust **Right spacing (px)** in the **Display** tab if it overlaps other items. Enter 0–240 pixels at 100% scaling and select **Apply** to preview the spacing. The hover card uses English labels and names with a 24-hour clock by default, such as Friday, 1 January 2027 · 20:17. It fades in and out. Select **Exit** from the context menu to close it.

The indicator attaches to the primary Explorer taskbar when Windows permits it. If attachment fails, it falls back to a topmost window. Windows shell updates can affect this behavior.

Use **Settings → Date and time** to customize the date order, month and weekday names, numeric separators, year display, 12/24-hour clock, precision, time zone, and leading zeros. The live preview shows midnight using the selected format. Select **Apply** to save changes.

Settings are grouped into **Appearance** and **Display** tabs. **Apply** saves and previews changes while keeping Settings open. **OK** saves and closes the window. **Cancel** discards edits made since the last save or apply.

## Data source

The app reads rate limits from the installed Codex CLI through `codex app-server`. Sign in to Codex with a ChatGPT account that provides usage limits. If the CLI cannot be found, set `CODEX_EXE` to the full path of `codex.exe` and restart the app.

Usage refreshes every minute. A dash indicates an unavailable period. The details popup reports connection errors.

## Build from source

Install the Rust Windows toolchain, then run from the repository root.

```powershell
cargo test --locked
cargo build --release --locked
```

GNU Windows builds also require `windres` on PATH. MSVC builds use the Windows linker to embed the application manifest.

To build the installer with Inno Setup, run

```powershell
ISCC.exe "/DAppBinary=$PWD\target\release\codex-monitor.exe" installer.iss
```

The installer is written to the parent directory.
