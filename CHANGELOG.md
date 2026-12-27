# Changelog

All notable changes to **Ax120Rust** will be documented in this file.

## [1.1.1] - 2026-12-27

### Added
* Custom multi-resolution stylized application icon (`assets/app.ico`: 16×16, 24×24, 32×32, 48×48, 64×64, 256×256) embedded in the binary and applied to the foreground window titlebar (`ICON_SMALL`), taskbar & Alt+Tab switcher (`ICON_BIG`), and system tray.
* Updated `docs/screenshot.png` showcasing the new icon and live language selector.

## [1.1.0] - 2026-12-27

### Added
* Full multi-language UI & tray support (`Auto` via Windows `GetUserDefaultUILanguage()` + instant live switching across 11 TRCC languages: English, Italiano, Deutsch, Français, Español, Português, Русский, 简体中文, 繁體中文, 日本語, 한국어).
* Verified reference hardware build section & clear AX120 Digital scope notice in `README.md`.
* `AGENTS.md` architecture, protocol, and contributor/agent roadmap guide.

## [1.0.0] - 2026-12-27

### Added
* Pure-Rust, zero-dependency (~480 KB standalone `.exe`) Windows controller for the **Thermalright Assassin X 120 R Digital** (`VID_0416&PID_8001`, 30 LEDs / Style 1).
* Direct hardware telemetry with **0.00% idle CPU** and **2 threads**:
  * AMD Ryzen (Zen 1–5 / Family 17h–1Ah) `Tctl/Tdie` via direct `DeviceIoControl` to `\\?\GLOBALROOT\Device\PawnIO` (`AMDFamily17.bin` embedded).
  * CPU load via Win32 `GetSystemTimes()`.
  * NVIDIA GPU temperature and utilization via `nvml.dll`.
* Direct Win32 USB HID (`setupapi` + `hid.dll` + `WriteFile`) with dirty-frame skipping, 30 ms inter-frame guard, and automatic reconnect after sleep/resume.
* Full TRCC feature parity:
  * All 6 lighting modes (`Static`, `Breathing`, `Color Cycle`, `Rainbow`, `Temp Linked`, `Load Linked`) + `Test LED`.
  * Exact TRCC 5-band step colors (`<30` Cyan, `30–49` Green, `50–69` Yellow, `70–89` Orange, `≥90` Red) plus optional smooth gradient and customizable bands in `settings.json`.
  * All 4 display metrics (`CPU Temp`, `CPU %`, `GPU Temp`, `GPU %`), `°C`/`°F` toggle, and customizable auto-rotation carousel.
  * 8 TRCC preset color swatches, native RGB color picker, brightness (`0–100%`), and hardware perceptual scale (`10–100%`, default `40%`).
  * Dark-mode native Win32 settings UI with live 30-LED vector preview, system tray quick menu, UAC-free Task Scheduler autostart, and `TRCC.exe` conflict detector.
