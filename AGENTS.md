# AGENTS.md — Engineering Guide for Future Contributors & AI Agents

This document captures the architecture, hardware protocol invariants, design constraints, and contribution roadmap for **opentrcc (`Ax120Rust`)** — an ultra-lightweight pure-Rust open-source replacement for Thermalright Control Center (`TRCC.exe`).

---

## 1. Core Design Invariants (Do Not Break)

1. **0.00% idle CPU in tray:**
   * Never busy-poll sensors or USB HID.
   * When in static/sensor-linked modes (`Static`, `TempLinked`, `LoadLinked`) and the settings window is closed, the worker thread must sleep for the full `sensor_poll_ms` (default `1000 ms`) or rotation interval — **1 wakeup/sec**.
   * Only tick at `animation_tick_ms` (`150 ms`) when an animated mode (`Breathing`, `Colorful`, `Rainbow`, `TestMode`) is active.
   * Keep **dirty-frame skipping** in `src/hid.rs`: do not write USB HID reports when the encoded 110-byte wire frame is identical to the previous frame (except a 5-second keepalive).
2. **Zero heavy runtime / single standalone binary (~500 KB):**
   * Do **not** pull in Electron, WebView2, Qt, GTK, egui/wgpu, .NET, or LibreHardwareMonitor.
   * Keep dependencies minimal: `windows-sys` (thin FFI bindings), `serde`/`serde_json`, and `embed-manifest`.
   * Keep the settings window lazily created on open and **destroyed (`DestroyWindow`) on close** so zero GDI/window objects remain in memory while minimized to the system tray.
3. **Win32 `RefCell` Re-entrancy Safety (`src/ui.rs`):**
   * Win32 APIs (`SetWindowTextW`, `SendMessageW`, `ShowWindow`, `DestroyWindow`, `RedrawWindow`) dispatch synchronous window messages (`WM_CTLCOLOR*`, `WM_DRAWITEM`, `WM_DESTROY`) directly back into `settings_wnd_proc`.
   * **NEVER** hold a `UI_STATE.with(|c| c.borrow_mut())` borrow across any Win32 API call. Always extract/clone the needed values, drop the borrow, then invoke Win32 APIs.
4. **Win32 Dark-Mode & Child Repainting (`src/ui.rs`):**
   * `WS_CLIPCHILDREN` prevents `InvalidateRect(hwnd, ...)` from repainting child `BS_OWNERDRAW` controls. Always use `RedrawWindow(hwnd, null, null, RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW)` after state changes.
   * Themed `BS_AUTOCHECKBOX` ignores `SetTextColor` and renders unreadable black text on dark backgrounds; keep checkboxes as `BS_OWNERDRAW` (`draw_owner_checkbox`).
   * Always include `SS_NOPREFIX` on `STATIC` labels and `DT_NOPREFIX` in `DrawTextW` so `&` renders literally.

---

## 2. Repository Map

```text
├── assets/
│   ├── AMDFamily17.bin      # Signed PawnIO module v0.2.11 (LGPL-2.1) for AMD Zen SMN reads
│   └── COPYING              # Verbatim GNU LGPL-2.1 text for AMDFamily17.bin
├── docs/
│   └── screenshot.png       # Verified settings UI screenshot
├── .github/workflows/
│   ├── ci.yml               # Runs fmt, clippy (-D warnings), unit tests, release build
│   └── release.yml          # Builds Ax120Rust.exe + SHA256SUMS.txt on tag v*
├── build.rs                 # Embeds UAC (requireAdministrator) + PerMonitorV2 manifest in release only
├── src/
│   ├── main.rs              # Entry point, single-instance mutex, panic crash.log, --diag/--self-test, unit tests
│   ├── settings.rs          # AppSettings JSON persistence (%AppData%\Ax120Rust\settings.json)
│   ├── i18n.rs              # Multi-language tables (Auto + 11 TRCC languages via GetUserDefaultUILanguage)
│   ├── segment.rs           # AX120_DIGITAL (Style 1, 30 LEDs) 7-segment encoder & color groups
│   ├── effects.rs           # 6 TRCC FormLED modes + Test LED + exact TRCC 5-band step colors
│   ├── sensors.rs           # PawnIO direct IOCTL (Ryzen SMN), GetSystemTimes(), dynamic nvml.dll
│   ├── hid.rs               # Pure Win32 USB HID (setupapi + hid.dll + WriteFile) for 0416:8001
│   ├── controller.rs        # Single worker thread + Condvar adaptive sleep + carousel rotation
│   ├── startup.rs           # Elevated Task Scheduler autostart + ToolHelp32 conflict detection
│   └── ui.rs                # Win32 tray icon/menu + dark-mode settings window + 30-LED GDI preview
```

---

## 3. Hardware Protocol Reference (`VID_0416 & PID_8001`)

### Wire Framing (`src/hid.rs`)
* **HID Report Length:** 64 payload bytes (65 bytes on Windows `WriteFile` with leading Report ID `0x00`).
* **Cold-Boot Handshake (`CMD_INIT = 0x01`):**
  * Magic `DA DB DC DD` at bytes `0..4`, command `0x01` at byte `12`, zero-padded to 64 bytes.
  * **Firmware quirk:** The controller only answers the handshake **once per power cycle**. Subsequent handshakes time out or return garbage — treat handshake reply failures as non-fatal.
  * For future multi-model auto-detection: `resp[5]` = Product Mode (`PM` byte; `PM = 3` → AX120 Digital), `resp[4]` = `SUB` byte. Persist `(VID, PID, PM, SUB)` in a local probe cache so restarts on the same power cycle know the hardware model.
* **LED Data Frame (`CMD_DATA = 0x02`):**
  * 20-byte header: `DA DB DC DD` (`0..4`), `0x02` (`12`), little-endian `uint16` payload length `N * 3` (`16..18`).
  * Payload: `N * 3` RGB bytes (`N = 30` → 90 bytes → 110 bytes total → split into two 64-byte HID reports).
  * Perceptual hardware scale: multiply brightness-baked RGB channels by `0.4` (matching TRCC `FormLED.cs SendHidVal`).
  * **Inter-frame quiet window:** enforce `>= 30 ms` gap between frames or the MCU garbles LEDs.

### AX120_DIGITAL LED Map (Style 1, 30 LEDs, No Wire Remap)
* `0, 1`: Always-on top accent bars
* `2, 3`: `CPU` label
* `4, 5`: `GPU` label
* `6`: `°C`, `7`: `°F`, `8`: `%`
* `9..15`: Hundreds digit (`a, b, c, d, e, f, g`)
* `16..22`: Tens digit (`a, b, c, d, e, f, g`)
* `23..29`: Ones digit (`a, b, c, d, e, f, g`)
* **Cohesive color groups:** `[9..15]`, `[16..22]`, `[23..29]`, `[0..8]` so Rainbow/Colorful never smear across one digit's segments.

### Exact TRCC `WDLD_Timer` / `FZLD_Timer` Bands (`src/effects.rs`)
Verified directly against `TRCC.exe`:
* `< 30` → Cyan `(0, 255, 255)`
* `30..49` → Green `(0, 255, 0)`
* `50..69` → Yellow `(255, 255, 0)`
* `70..89` → Orange `(255, 110, 0)`
* `>= 90` → Red `(255, 0, 0)`

### AMD Ryzen CPU Temperature via PawnIO (`src/sensors.rs`)
* Device path: `\\?\GLOBALROOT\Device\PawnIO` (requires Administrator privileges).
* `IOCTL_PIO_LOAD_BINARY = (41394 << 16) | (0x821 << 2)` → loads `AMDFamily17.bin`.
* `IOCTL_PIO_EXECUTE_FN = (41394 << 16) | (0x841 << 2)` → 32-byte NUL-padded ASCII function name `"ioctl_read_smn"` + `u64` SMN offset `0x0005_9800` (`F17H_M01H_THM_TCON_CUR_TMP`).
* Formula (Zen 1–5 / Family 17h–1Ah):
  * `offset_flag = (raw & 0x80000) != 0 || (raw & 0x30000) == 0x30000`
  * `temp_c = ((raw >> 21) as f64) * 0.125 - if offset_flag { 49.0 } else { 0.0 }`

---

## 4. Roadmap for Future Work

When expanding **opentrcc** beyond AX120 Digital:

1. **Additional Thermalright Digital Coolers (`0416:8001`):**
   * Introduce a `SegmentModel` trait in `src/segment.rs` parameterized by `PM` / `SUB` from the cached HID handshake (and manual override in `settings.json`).
   * Add Style 2 (`PA120_DIGITAL`, 84 LEDs, 4 simultaneous zones + remap table), Style 3 (`AK120_DIGITAL`, 64 LEDs), Style 5/6 (`LF8`/`LF12`, 93/124 LEDs), Style 7 (`LF10`, 116 LEDs, 13-seg), Style 8 (`CZ1`, 18 LEDs).
   * Reference wire remap tables in `Lexonight1/thermalright-trcc-linux` (`src/trcc/core/led_protocol.py` & `src/trcc/services/led_segment.py`).
2. **Additional CPU & GPU Telemetry (`src/sensors.rs`):**
   * **Intel CPUs:** Embed PawnIO's signed `IntelMSR.bin` (LGPL-2.1) and read `IA32_THERM_STATUS` (`0x19C`) / `MSR_TEMPERATURE_TARGET` (`0x1A2`).
   * **AMD GPUs:** Dynamically load `atiadlxx.dll` (ADLX / ADL) as fallback when `nvml.dll` is unavailable.
   * **Intel GPUs:** Dynamic `ze_loader.dll` / IGCL fallback.
   * **Optional HWiNFO64 Shared Memory (`Global\HWiNFO_SENS_SM2`):** Zero-driver opt-in sensor source for users who already run HWiNFO64.
3. **Thermalright Full-LCD Models (Vision / Warframe / Trofeo):**
   * Keep LCD support behind a clean Cargo feature flag or separate transport module (`src/lcd.rs` for HID/Bulk/SCSI JPEG/RGB565 streams) so digital-only builds never regress in binary size or idle CPU.
4. **Adding Languages (`src/i18n.rs`):**
   * Add a new variant to `Language`, append to `Language::ALL`, add `native_name()`, `short_code()`, `lang_from_win32_langid()`, and a `static STR_XX: Strings`. The UI and unit tests automatically cover all variants in `Language::ALL`.

---

## 5. Verification Checklist Before Every Commit / Release

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test -- --nocapture
cargo build --release
```

* Hardware-dependent tests must carry `#[ignore = "..."]` so GitHub Actions (`windows-latest`) stays green; run them locally with `cargo test -- --ignored --nocapture`.
* Note: `build.rs` embeds `requireAdministrator` **only** when `PROFILE == "release"`, allowing `cargo test` and `target\debug\Ax120Rust.exe` automated UI tests to run without UAC prompts.
* Always keep `THIRD_PARTY_LICENSES.md` and `assets/COPYING` updated whenever embedding any new PawnIO `.bin` module.
