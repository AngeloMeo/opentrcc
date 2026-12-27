# opentrcc (Ax120Rust)

![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D4?style=flat-square)
![Language](https://img.shields.io/badge/language-Rust%20%2B%20Win32-DEA584?style=flat-square)
![Binary Size](https://img.shields.io/badge/binary-~490%20KB%20standalone-00B2FF?style=flat-square)
![Languages](https://img.shields.io/badge/i18n-11%20languages%20%2B%20Auto-8B5CF6?style=flat-square)
![License](https://img.shields.io/badge/license-MIT-22C55E?style=flat-square)

An ultra-lightweight, open-source, pure-Rust Windows replacement for **Thermalright Control Center (`TRCC.exe`)**.

> **Current Hardware Support Notice:**  
> This project is proposed as a lightweight, zero-bloat replacement for `TRCC.exe`, **currently tested and verified exclusively on the Thermalright Assassin X 120 R Digital (`USB VID 0416 / PID 8001`, Style 1 / 30 LEDs)**. Support for additional Thermalright Digital coolers (Peerless Assassin Digital, Phantom Spirit Digital, LF/AK series, Intel CPUs, AMD GPUs) is planned — see [AGENTS.md](AGENTS.md) if you'd like to contribute!

<p align="center">
  <img src="docs/screenshot.png" alt="Ax120Rust Dark-Mode Settings UI" width="460" />
</p>

Zero `.NET`, zero `LibreHardwareMonitor`, zero `ffmpeg`, zero Electron/WebView2 — just a **single ~480 KB standalone `.exe`** using native Win32 APIs, direct USB HID, direct `nvml.dll`, and direct `PawnIO` kernel IOCTLs.

---

## Why Ax120Rust?

Thermalright's official `TRCC.exe` bundles an entire LCD/video/audio suite (`ffmpeg`, `HWiNFO64.dll`, `.NET`, WinForms) and continuously polls every hardware sensor on the system even when you only own a 30-LED 7-segment digital cooler.

**Ax120Rust** replaces all of it with a tiny native tray application:
* **0.00% idle CPU** (literally `0 ms` CPU time over a 10-second measurement window in tray).
* **Only 2 threads** (1 Win32 UI/tray message loop + 1 adaptive background worker).
* **Dirty-frame skipping**: sends zero USB HID packets when neither the displayed value nor the color changed.
* **Zero background GDI overhead**: closing the settings window destroys the window (`DestroyWindow`) instead of hiding heavyweight controls.
* **Exact TRCC feature parity**: all 6 lighting modes, all 4 metrics, carousel rotation, exact TRCC 5-band `Load Linked` / `Temp Linked` colors, brightness, hardware color scale, °C/°F, and UAC-free autostart via Windows Task Scheduler.

---

## Benchmark: `Ax120Rust` vs Official `TRCC.exe`

Measured back-to-back on **Windows 11 — AMD Ryzen 5 9600X (6C/12T) + NVIDIA GeForce GTX 1660 SUPER**, minimized in the system tray (`Load Linked` mode, `CPU Temp` metric, `1000 ms` polling, 10-second sampling window):

| Metric | `Ax120Rust.exe` (Rust + Win32) | `TRCC` Suite (Official) | Difference |
| :--- | :---: | :---: | :---: |
| **Background Processes** | **`1`** | `4` *(TRCC + HWINFO + USBLCD + USBLCDNEW)* | **4× fewer** |
| **CPU Time (10s window)** | **`0 ms`** | `843.8 ms` | **~∞ / negligible** |
| **CPU Usage (System / 1 Core)** | **`0.00%` / `0.00%`** | `0.70%` / `8.44%` | **eliminated** |
| **RAM (Private Memory)** | **`23.1 MB`** *(~18 MB is `nvml.dll`)* | `151.8 MB` | **6.6× less** |
| **RAM (Working Set)** | **`41.7 MB`** | `243.2 MB` | **5.8× less** |
| **Threads** | **`2`** | `56` | **28× fewer** |
| **Handles** | **`226`** | `~1,500` | **6.6× fewer** |
| **Disk Footprint** | **`0.48 MB`** *(1 standalone `.exe`)* | `605.8 MB` *(TRCC.exe: 14.5 MB)* | **1,260× smaller** |

<details>
<summary>Per-process breakdown of official TRCC (10s idle in tray)</summary>

| Process | CPU (10s) | 1-Core % | Private RAM | Working Set | Threads | Handles |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `HWINFO.exe` | 609.4 ms | 6.09% | 70.1 MB | 97.6 MB | 24 | 508 |
| `TRCC.exe` | 187.5 ms | 1.88% | 59.2 MB | 86.6 MB | 20 | 579 |
| `USBLCDNEW.exe` | 46.9 ms | 0.47% | 20.3 MB | 44.6 MB | 7 | 210 |
| `USBLCD.exe` | 0.0 ms | 0.00% | 2.6 MB | 14.7 MB | 5 | 202 |
| **Total** | **843.8 ms** | **8.44%** | **151.8 MB** | **243.2 MB** | **56** | **1,499** |

</details>

---

## Features (Full TRCC Parity)

* **Display & Carousel Rotation**
  * 4 live metrics: **CPU Temp**, **CPU Load %**, **GPU Temp**, **GPU Load %**
  * **°C / °F** toggle
  * **Auto-Rotation (Carousel)** with individual checkboxes for each metric and configurable interval (seconds)
* **Lighting Modes (exact TRCC FormLED ports)**
  * **Static** (8 official TRCC preset swatches + native Windows RGB color picker)
  * **Breathing** (66-tick smooth pulse with 20% minimum floor)
  * **Color Cycle (Colorful)** (168-tick 6-phase cohesive digit gradient)
  * **Rainbow** (768-entry HSV lookup table with cohesive per-digit grouping)
  * **Temp Linked** & **Load Linked**:
    * **TRCC Bands (exact)** — `< 30` Cyan, `30–49` Green, `50–69` Yellow, `70–89` Orange, `≥ 90` Red
    * **Smooth Gradient** — optional linear RGB interpolation
    * Per-mode sensor source (**CPU**, **GPU**, or **Auto / Follow Displayed**)
    * Customizable color thresholds & RGB bands in `%AppData%\Ax120Rust\settings.json`
  * **Brightness (`0–100%`)** and **Hardware Color Scale (`10–100%`, default `40%` matching TRCC)**
  * **Master ON/OFF** switch & **Test LED** cycle (White → Red → Green → Blue)
* **System & Reliability**
  * **Multi-language UI (TRCC parity):** automatic Windows language detection (`Auto`) + instant live switching across **11 languages** (`English`, `Italiano`, `Deutsch`, `Français`, `Español`, `Português`, `Русский`, `简体中文`, `繁體中文`, `日本語`, `한국어`)
  * Dark-mode native Win32 UI with live 30-LED vector preview
  * System tray quick menu (Power, Metric, Carousel, Mode, Linked Style, °C/°F)
  * Configurable sensor poll interval (`250–5000 ms`) & animation tick (`50–500 ms`)
  * **Start with Windows (no UAC prompt)** via Windows Task Scheduler (`HighestAvailable`)
  * Automatic HID reconnection after sleep / hibernate (`WM_POWERBROADCAST`)
  * Automatic conflict detection if `TRCC.exe` is still running (with one-click stop button)

---

## Verified Test Build & Requirements

All functionality and benchmarks in this README were verified on the following reference build:

| Component | Verified Hardware / Software |
| :--- | :--- |
| **Cooler** | **Thermalright Assassin X 120 R Digital** (`VID_0416&PID_8001`, 30 LEDs / Style 1) |
| **CPU** | AMD Ryzen 5 9600X (6-Core / 12-Thread, Zen 5 / AM5) |
| **Motherboard** | ASUS TUF GAMING B650-PLUS WIFI |
| **RAM** | 32 GB DDR5 |
| **GPU** | NVIDIA GeForce GTX 1660 SUPER (+ AMD Radeon iGPU) |
| **OS** | Windows 11 Pro (x64, Build 26200) |
| **Kernel Driver** | [PawnIO](https://pawnio.eu/) `2.0.1.0` (`AMDFamily17.bin` v0.2.11 embedded) |

### Requirements
* **OS:** Windows 10 / 11 (x64)
* **Cooler:** Currently tested **only** on Thermalright **Assassin X 120 R Digital** (`0416:8001`). Other `0416:8001` models use different LED counts/remap tables and are not yet enabled.
* **CPU Temperature (AMD Ryzen Zen 1–5 / Family 17h–1Ah):** requires [PawnIO](https://pawnio.eu/) installed (signed kernel driver used by LibreHardwareMonitor/FanControl; `AMDFamily17.bin` is embedded directly in `Ax120Rust.exe`). Runs elevated (`requireAdministrator`) to read the SMN thermal register `0x00059800` (`Tctl/Tdie`).
* **GPU Telemetry:** NVIDIA GPUs via system `nvml.dll` (included with NVIDIA GeForce drivers).
* **CPU Load:** Built-in Win32 `GetSystemTimes()` (no driver required).

---

## Quick Start

1. Download `Ax120Rust.exe` from **Releases** (or build from source below).
2. Make sure [PawnIO](https://pawnio.eu/) is installed if you want AMD Ryzen CPU temperature readings.
3. Close `TRCC.exe` from the system tray (and disable its autostart) so only one app writes to `0416:8001`.
4. Run `Ax120Rust.exe` (accept the UAC prompt).
5. Configure your display/lighting preferences, enable **Avvia con Windows (senza UAC)**, and close the window to minimize to the tray.

Configuration is stored as human-readable JSON at:
```text
%AppData%\Ax120Rust\settings.json
```

---

## Building from Source

Requires Rust (`stable-x86_64-pc-windows-gnu` or `stable-x86_64-pc-windows-msvc`):

```powershell
# Run unit & protocol tests (CI-safe, no hardware required)
cargo test

# Run live local hardware probe (requires NVIDIA GPU + AX120 0416:8001)
cargo test -- --ignored --nocapture

# Build single standalone release executable
cargo build --release
```

The single standalone executable is output to:
```text
target\release\Ax120Rust.exe
```

---

## License & Credits

* **Ax120Rust** source code is licensed under the [MIT License](LICENSE).
* **Embedded PawnIO module** (`assets/AMDFamily17.bin`) is from [namazso/PawnIO.Modules v0.2.11](https://github.com/namazso/PawnIO.Modules/releases/tag/0.2.11) under **LGPL-2.1** (see [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) and [assets/COPYING](assets/COPYING)).
* HID packet structure (`DA DB DC DD`, 64-byte reports, `cmd=0x01`/`0x02`) and AX120 30-LED segment map cross-referenced with [thermalright-trcc-linux](https://github.com/Lexonight1/thermalright-trcc-linux).
* Ryzen SMN thermal register (`0x00059800`) powered by [PawnIO](https://github.com/namazso/PawnIO) / [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor).
