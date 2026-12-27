#![windows_subsystem = "windows"]

mod controller;
mod effects;
mod hid;
mod i18n;
mod segment;
mod sensors;
mod settings;
mod startup;
mod ui;

use crate::controller::DisplayController;
use crate::effects::{evaluate_linked_color, LedEffectsEngine};
use crate::hid::HidLedDevice;
use crate::segment::{compute_mask, SensorSnapshot, LED_COUNT};
use crate::sensors::HardwareSensors;
use crate::settings::{AppSettings, DisplayMetric, LedMode, LinkedColorStyle, RgbColor};
use std::fs;
use std::ptr;
use std::sync::Arc;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let dir = AppSettings::settings_dir();
        let _ = fs::create_dir_all(&dir);
        let _ = fs::write(dir.join("crash.log"), format!("{info}\n"));
    }));

    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a.eq_ignore_ascii_case("--self-test")) {
        run_self_test();
        return;
    }

    if args.iter().any(|a| a.eq_ignore_ascii_case("--diag")) {
        run_diagnostics();
        return;
    }

    let settings = AppSettings::load();
    let tr = settings.language.strings();

    // Single-instance guard
    let mutex_name: Vec<u16> = "Local\\Ax120Rust_SingleInstance_Mutex\0"
        .encode_utf16()
        .collect();
    let mutex = unsafe { CreateMutexW(ptr::null(), 1, mutex_name.as_ptr()) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let msg: Vec<u16> = format!("{}\0", tr.already_running).encode_utf16().collect();
        let title: Vec<u16> = "Ax120Rust\0".encode_utf16().collect();
        unsafe {
            MessageBoxW(
                ptr::null_mut(),
                msg.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
        }
        return;
    }

    let start_minimized = args.iter().any(|a| a.eq_ignore_ascii_case("--minimized"))
        || (args.len() <= 1 && AppSettings::settings_path().exists() && settings.start_minimized);

    let controller = Arc::new(DisplayController::new(settings));
    ui::run_tray_and_ui(Arc::clone(&controller), start_minimized);

    // Explicitly shut down worker cleanly before dropping mutex
    if let Ok(mut ctrl) = Arc::try_unwrap(controller) {
        ctrl.shutdown();
    }

    unsafe {
        if !mutex.is_null() {
            CloseHandle(mutex);
        }
    }
}

fn run_diagnostics() {
    let mut sensors = HardwareSensors::new();
    std::thread::sleep(std::time::Duration::from_millis(250));
    let snap = sensors.read(true, true);

    let mut hid = HidLedDevice::new();
    let hid_ok = hid.ensure_connected();

    let report = format!(
        "PawnIO available: {}\nNVML available: {}\nCPU Temp: {}\nCPU Load: {:.1}%\nGPU Temp: {}\nGPU Load: {:.1}%\nHID 0416:8001: {} ({})\n",
        sensors.pawn_available(),
        sensors.nvml_available(),
        if snap.has_cpu_temp { format!("{:.1}°C", snap.cpu_temp_c) } else { "N/A".to_string() },
        snap.cpu_load_pct,
        if snap.has_gpu_temp { format!("{:.1}°C", snap.gpu_temp_c) } else { "N/A".to_string() },
        snap.gpu_load_pct,
        if hid_ok { "OK" } else { "FAIL" },
        hid.status_text(),
    );

    let dir = AppSettings::settings_dir();
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(dir.join("diag.txt"), report);
}

fn run_self_test() {
    let mut mask = [false; LED_COUNT];
    let snap = SensorSnapshot {
        cpu_temp_c: 65.0,
        cpu_load_pct: 42.0,
        gpu_temp_c: 52.0,
        gpu_load_pct: 88.0,
        has_cpu_temp: true,
        has_gpu_temp: true,
    };

    // 1. Segment tests
    compute_mask(&snap, DisplayMetric::CpuTemp, false, &mut mask);
    assert!(mask[0] && mask[1] && mask[2] && mask[3] && !mask[4] && !mask[5] && mask[6]);
    assert!(!mask[9] && !mask[10] && !mask[11]); // leading zero suppressed
    assert!(mask[16] && !mask[17] && mask[18] && mask[19] && mask[20] && mask[21] && mask[22]); // '6'
    assert!(mask[23] && !mask[24] && mask[25] && mask[26] && !mask[27] && mask[28] && mask[29]); // '5'

    // 2. Exact TRCC step-band colors (WDLD_Timer / FZLD_Timer)
    let cfg = AppSettings::default();
    assert_eq!(
        evaluate_linked_color(10.0, &cfg.load_bands, LinkedColorStyle::TrccBands),
        RgbColor::new(0, 255, 255) // <30 Cyan
    );
    assert_eq!(
        evaluate_linked_color(35.0, &cfg.load_bands, LinkedColorStyle::TrccBands),
        RgbColor::new(0, 255, 0) // 30..49 Green
    );
    assert_eq!(
        evaluate_linked_color(55.0, &cfg.load_bands, LinkedColorStyle::TrccBands),
        RgbColor::new(255, 255, 0) // 50..69 Yellow
    );
    assert_eq!(
        evaluate_linked_color(75.0, &cfg.load_bands, LinkedColorStyle::TrccBands),
        RgbColor::new(255, 110, 0) // 70..89 Orange
    );
    assert_eq!(
        evaluate_linked_color(92.0, &cfg.load_bands, LinkedColorStyle::TrccBands),
        RgbColor::new(255, 0, 0) // >=90 Red
    );

    // 3. All 6 LED modes produce non-black colors
    let mut engine = LedEffectsEngine::new();
    let mut colors = [RgbColor::BLACK; LED_COUNT];
    for i in 0..6 {
        let s = AppSettings {
            brightness: 100,
            mode: LedMode::from_index(i),
            ..Default::default()
        };
        engine.compute_frame_colors(&s, &snap, DisplayMetric::CpuTemp, &mut colors);
        assert!(colors.iter().any(|c| c.r > 0 || c.g > 0 || c.b > 0));
    }

    let dir = AppSettings::settings_dir();
    let _ = fs::create_dir_all(&dir);
    let _ = fs::write(dir.join("selftest.txt"), "ALL RUST SELF-TESTS PASSED");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hid::{encode_frame, FRAME_SIZE};
    use crate::segment::DIGIT_LEDS;
    use crate::settings::SensorLinkSource;

    fn digit_bits(mask: &[bool; LED_COUNT], digit_idx: usize) -> u8 {
        let mut bits = 0u8;
        for (bit, &led_idx) in DIGIT_LEDS[digit_idx].iter().enumerate() {
            if mask[led_idx] {
                bits |= 1 << bit;
            }
        }
        bits
    }

    #[test]
    fn test_segments_and_trcc_load_bands() {
        run_self_test();
    }

    #[test]
    fn test_all_digits_suppression_and_clamping() {
        let expected: [u8; 10] = [
            0b0111111, // 0
            0b0000110, // 1
            0b1011011, // 2
            0b1001111, // 3
            0b1100110, // 4
            0b1101101, // 5
            0b1111101, // 6
            0b0000111, // 7
            0b1111111, // 8
            0b1101111, // 9
        ];

        let mut mask = [false; LED_COUNT];

        // Single digits 0..=9 suppress hundreds and tens
        for (d, &exp) in expected.iter().enumerate() {
            let snap = SensorSnapshot {
                cpu_temp_c: d as f64,
                ..SensorSnapshot::default()
            };
            compute_mask(&snap, DisplayMetric::CpuTemp, false, &mut mask);
            assert_eq!(digit_bits(&mask, 0), 0, "hundreds should be blank for {d}");
            assert_eq!(digit_bits(&mask, 1), 0, "tens should be blank for {d}");
            assert_eq!(digit_bits(&mask, 2), exp, "ones mismatch for {d}");
        }

        // 42 -> blank, 4, 2
        let snap42 = SensorSnapshot {
            cpu_load_pct: 42.0,
            ..SensorSnapshot::default()
        };
        compute_mask(&snap42, DisplayMetric::CpuLoad, false, &mut mask);
        assert_eq!(digit_bits(&mask, 0), 0);
        assert_eq!(digit_bits(&mask, 1), expected[4]);
        assert_eq!(digit_bits(&mask, 2), expected[2]);

        // 100 -> 1, 0, 0
        let snap100 = SensorSnapshot {
            gpu_load_pct: 100.0,
            ..SensorSnapshot::default()
        };
        compute_mask(&snap100, DisplayMetric::GpuLoad, false, &mut mask);
        assert_eq!(digit_bits(&mask, 0), expected[1]);
        assert_eq!(digit_bits(&mask, 1), expected[0]);
        assert_eq!(digit_bits(&mask, 2), expected[0]);

        // 999 -> 9, 9, 9
        let snap999 = SensorSnapshot {
            gpu_temp_c: 999.0,
            ..SensorSnapshot::default()
        };
        compute_mask(&snap999, DisplayMetric::GpuTemp, false, &mut mask);
        assert_eq!(digit_bits(&mask, 0), expected[9]);
        assert_eq!(digit_bits(&mask, 1), expected[9]);
        assert_eq!(digit_bits(&mask, 2), expected[9]);

        // Clamping: <0 -> 0, >999 -> 999
        let snap_neg = SensorSnapshot {
            cpu_temp_c: -25.0,
            ..SensorSnapshot::default()
        };
        compute_mask(&snap_neg, DisplayMetric::CpuTemp, false, &mut mask);
        assert_eq!(digit_bits(&mask, 0), 0);
        assert_eq!(digit_bits(&mask, 1), 0);
        assert_eq!(digit_bits(&mask, 2), expected[0]);

        let snap_high = SensorSnapshot {
            cpu_temp_c: 1500.0,
            ..SensorSnapshot::default()
        };
        compute_mask(&snap_high, DisplayMetric::CpuTemp, false, &mut mask);
        assert_eq!(digit_bits(&mask, 0), expected[9]);
        assert_eq!(digit_bits(&mask, 1), expected[9]);
        assert_eq!(digit_bits(&mask, 2), expected[9]);
    }

    #[test]
    fn test_celsius_fahrenheit_and_metric_indicators() {
        let mut mask = [false; LED_COUNT];

        // 0°C -> 32°F
        let s0 = SensorSnapshot {
            cpu_temp_c: 0.0,
            ..SensorSnapshot::default()
        };
        compute_mask(&s0, DisplayMetric::CpuTemp, true, &mut mask);
        assert!(mask[0] && mask[1] && mask[2] && mask[3] && !mask[4] && !mask[5]);
        assert!(!mask[6] && mask[7] && !mask[8]); // °F
        assert_eq!(digit_bits(&mask, 0), 0);
        assert_eq!(digit_bits(&mask, 1), 0b1001111); // '3'
        assert_eq!(digit_bits(&mask, 2), 0b1011011); // '2'

        // 50°C -> 122°F
        let s50 = SensorSnapshot {
            gpu_temp_c: 50.0,
            ..SensorSnapshot::default()
        };
        compute_mask(&s50, DisplayMetric::GpuTemp, true, &mut mask);
        assert!(mask[0] && mask[1] && !mask[2] && !mask[3] && mask[4] && mask[5]);
        assert!(!mask[6] && mask[7] && !mask[8]); // °F
        assert_eq!(digit_bits(&mask, 0), 0b0000110); // '1'
        assert_eq!(digit_bits(&mask, 1), 0b1011011); // '2'
        assert_eq!(digit_bits(&mask, 2), 0b1011011); // '2'

        // 65°C -> 149°F
        let s65 = SensorSnapshot {
            cpu_temp_c: 65.0,
            ..SensorSnapshot::default()
        };
        compute_mask(&s65, DisplayMetric::CpuTemp, true, &mut mask);
        assert_eq!(digit_bits(&mask, 0), 0b0000110); // '1'
        assert_eq!(digit_bits(&mask, 1), 0b1100110); // '4'
        assert_eq!(digit_bits(&mask, 2), 0b1101111); // '9'

        // CPU Temp indicators (°C)
        compute_mask(&s65, DisplayMetric::CpuTemp, false, &mut mask);
        assert_eq!(
            &mask[..9],
            &[true, true, true, true, false, false, true, false, false]
        );

        // CPU Load indicators (%)
        compute_mask(&s65, DisplayMetric::CpuLoad, false, &mut mask);
        assert_eq!(
            &mask[..9],
            &[true, true, true, true, false, false, false, false, true]
        );

        // GPU Temp indicators (°C)
        compute_mask(&s65, DisplayMetric::GpuTemp, false, &mut mask);
        assert_eq!(
            &mask[..9],
            &[true, true, false, false, true, true, true, false, false]
        );

        // GPU Load indicators (%)
        compute_mask(&s65, DisplayMetric::GpuLoad, false, &mut mask);
        assert_eq!(
            &mask[..9],
            &[true, true, false, false, true, true, false, false, true]
        );
    }

    #[test]
    fn test_trcc_bands_boundaries_smooth_gradient_and_sources() {
        let cfg = AppSettings::default();
        let cyan = RgbColor::new(0, 255, 255);
        let green = RgbColor::new(0, 255, 0);
        let yellow = RgbColor::new(255, 255, 0);
        let orange = RgbColor::new(255, 110, 0);
        let red = RgbColor::new(255, 0, 0);

        let cases = [
            (0.0, cyan),
            (29.9, cyan),
            (30.0, green),
            (49.9, green),
            (50.0, yellow),
            (69.9, yellow),
            (70.0, orange),
            (89.9, orange),
            (90.0, red),
            (100.0, red),
        ];
        for (val, expected) in cases {
            assert_eq!(
                evaluate_linked_color(val, &cfg.temp_bands, LinkedColorStyle::TrccBands),
                expected,
                "TrccBands mismatch at {val}"
            );
            assert_eq!(
                evaluate_linked_color(val, &cfg.load_bands, LinkedColorStyle::TrccBands),
                expected,
                "Load TrccBands mismatch at {val}"
            );
        }

        // SmoothGradient interpolation & clamping
        assert_eq!(
            evaluate_linked_color(10.0, &cfg.temp_bands, LinkedColorStyle::SmoothGradient),
            cyan
        );
        assert_eq!(
            evaluate_linked_color(40.0, &cfg.temp_bands, LinkedColorStyle::SmoothGradient),
            RgbColor::new(0, 255, 127)
        );
        assert_eq!(
            evaluate_linked_color(60.0, &cfg.temp_bands, LinkedColorStyle::SmoothGradient),
            RgbColor::new(127, 255, 0)
        );
        assert_eq!(
            evaluate_linked_color(120.0, &cfg.temp_bands, LinkedColorStyle::SmoothGradient),
            red
        );

        // SensorLinkSource routing (Cpu / Gpu / FollowDisplayed)
        let snap = SensorSnapshot {
            cpu_temp_c: 25.0,   // Cyan
            cpu_load_pct: 20.0, // Cyan
            gpu_temp_c: 95.0,   // Red
            gpu_load_pct: 80.0, // Orange
            has_cpu_temp: true,
            has_gpu_temp: true,
        };
        let mut engine = LedEffectsEngine::new();
        let mut out = [RgbColor::BLACK; LED_COUNT];

        let mut s = AppSettings {
            brightness: 100,
            mode: LedMode::TempLinked,
            linked_style: LinkedColorStyle::TrccBands,
            temp_color_source: SensorLinkSource::Cpu,
            ..Default::default()
        };
        engine.compute_frame_colors(&s, &snap, DisplayMetric::GpuTemp, &mut out);
        assert_eq!(out[0], cyan);

        s.temp_color_source = SensorLinkSource::Gpu;
        engine.compute_frame_colors(&s, &snap, DisplayMetric::CpuTemp, &mut out);
        assert_eq!(out[0], red);

        s.temp_color_source = SensorLinkSource::FollowDisplayed;
        engine.compute_frame_colors(&s, &snap, DisplayMetric::GpuLoad, &mut out);
        assert_eq!(out[0], red);
        engine.compute_frame_colors(&s, &snap, DisplayMetric::CpuLoad, &mut out);
        assert_eq!(out[0], cyan);

        s.mode = LedMode::LoadLinked;
        s.load_color_source = SensorLinkSource::Cpu;
        engine.compute_frame_colors(&s, &snap, DisplayMetric::GpuLoad, &mut out);
        assert_eq!(out[0], cyan);

        s.load_color_source = SensorLinkSource::Gpu;
        engine.compute_frame_colors(&s, &snap, DisplayMetric::CpuLoad, &mut out);
        assert_eq!(out[0], orange);

        s.load_color_source = SensorLinkSource::FollowDisplayed;
        engine.compute_frame_colors(&s, &snap, DisplayMetric::GpuTemp, &mut out);
        assert_eq!(out[0], orange);
        engine.compute_frame_colors(&s, &snap, DisplayMetric::CpuTemp, &mut out);
        assert_eq!(out[0], cyan);
    }

    #[test]
    fn test_all_modes_and_test_mode_cycle() {
        let snap = SensorSnapshot {
            cpu_temp_c: 55.0,
            cpu_load_pct: 75.0,
            gpu_temp_c: 45.0,
            gpu_load_pct: 15.0,
            has_cpu_temp: true,
            has_gpu_temp: true,
        };
        let mut engine = LedEffectsEngine::new();
        let mut colors = [RgbColor::BLACK; LED_COUNT];

        for i in 0..6 {
            let s = AppSettings {
                brightness: 100,
                mode: LedMode::from_index(i),
                ..Default::default()
            };
            engine.compute_frame_colors(&s, &snap, DisplayMetric::CpuTemp, &mut colors);
            assert!(colors.iter().any(|c| c.r > 0 || c.g > 0 || c.b > 0));
        }

        // TestMode cycles White -> Red -> Green -> Blue every 10 ticks
        let mut t_engine = LedEffectsEngine::new();
        let ts = AppSettings {
            brightness: 100,
            test_mode: true,
            ..Default::default()
        };

        let mut seen = Vec::new();
        for _ in 0..40 {
            t_engine.compute_frame_colors(&ts, &snap, DisplayMetric::CpuTemp, &mut colors);
            if seen.last().copied() != Some(colors[0]) {
                seen.push(colors[0]);
            }
        }
        assert_eq!(
            seen,
            vec![
                RgbColor::new(255, 255, 255),
                RgbColor::new(255, 0, 0),
                RgbColor::new(0, 255, 0),
                RgbColor::new(0, 0, 255),
                RgbColor::new(255, 255, 255),
            ]
        );
    }

    #[test]
    fn test_hid_packet_encoding() {
        let mut colors = [RgbColor::BLACK; LED_COUNT];
        let mut mask = [false; LED_COUNT];
        let mut frame = [0u8; FRAME_SIZE];

        colors[0] = RgbColor::new(255, 100, 50);
        colors[1] = RgbColor::new(200, 200, 200);
        colors[29] = RgbColor::new(0, 255, 125);
        mask[0] = true;
        mask[29] = true; // LED 1 is masked off

        encode_frame(&colors, &mask, true, 0.4, &mut frame);
        assert_eq!(FRAME_SIZE, 110);
        assert_eq!(&frame[0..4], &[0xDA, 0xDB, 0xDC, 0xDD]);
        assert_eq!(frame[12], 0x02);
        assert_eq!(&frame[16..18], &[0x5A, 0x00]); // 90 LE

        // LED 0 scaled by 0.4: (102, 40, 20)
        assert_eq!(&frame[20..23], &[102, 40, 20]);
        // LED 1 masked off: (0, 0, 0)
        assert_eq!(&frame[23..26], &[0, 0, 0]);
        // LED 29 scaled by 0.4: (0, 102, 50)
        assert_eq!(&frame[107..110], &[0, 102, 50]);

        // global_on = false zeroes all 90 payload bytes
        encode_frame(&colors, &mask, false, 0.4, &mut frame);
        assert!(frame[20..110].iter().all(|&b| b == 0));
    }

    #[test]
    fn test_settings_json_roundtrip_and_normalize() {
        let orig = AppSettings {
            mode: LedMode::LoadLinked,
            selected_metric: DisplayMetric::GpuTemp,
            linked_style: LinkedColorStyle::SmoothGradient,
            load_color_source: SensorLinkSource::FollowDisplayed,
            brightness: 80,
            color_scale: 0.55,
            use_fahrenheit: true,
            auto_rotate: true,
            rotate_metrics: [false, true, false, true],
            rotate_interval_sec: 3.5,
            ..Default::default()
        };

        let json = serde_json::to_string_pretty(&orig).expect("serialize");
        let parsed: AppSettings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.mode, LedMode::LoadLinked);
        assert_eq!(parsed.selected_metric, DisplayMetric::GpuTemp);
        assert_eq!(parsed.linked_style, LinkedColorStyle::SmoothGradient);
        assert_eq!(parsed.load_color_source, SensorLinkSource::FollowDisplayed);
        assert_eq!(parsed.brightness, 80);
        assert!((parsed.color_scale - 0.55).abs() < 1e-6);
        assert!(parsed.use_fahrenheit);
        assert!(parsed.auto_rotate);
        assert_eq!(parsed.rotate_metrics, [false, true, false, true]);
        assert!((parsed.rotate_interval_sec - 3.5).abs() < 1e-6);

        let mut bad = AppSettings {
            brightness: 250,
            color_scale: 0.01,
            rotate_interval_sec: 999.0,
            sensor_poll_ms: 10,
            animation_tick_ms: 9999,
            rotate_metrics: [false, false, false, false],
            temp_bands: Vec::new(),
            load_bands: Vec::new(),
            ..Default::default()
        };
        bad.normalize();

        assert_eq!(bad.brightness, 100);
        assert!((bad.color_scale - 0.10).abs() < 1e-6);
        assert!((bad.rotate_interval_sec - 60.0).abs() < 1e-6);
        assert_eq!(bad.sensor_poll_ms, 250);
        assert_eq!(bad.animation_tick_ms, 500);
        assert!(bad.rotate_metrics[0]);
        assert!(bad.temp_bands.len() >= 2);
        assert!(bad.load_bands.len() >= 2);
    }

    #[test]
    fn test_i18n_languages_and_langid_mapping() {
        use crate::i18n::{lang_from_win32_langid, Language};

        // Every language produces non-empty strings
        for lang in Language::ALL {
            let s = lang.strings();
            assert!(!s.window_title.is_empty());
            assert!(!s.sec_display.is_empty());
            assert!(!s.sec_lighting.is_empty());
            assert!(!s.sec_perf.is_empty());
            assert!(s.metrics.iter().all(|m| !m.is_empty()));
            assert!(s.modes.iter().all(|m| !m.is_empty()));
            assert!(!lang.native_name().is_empty());
            assert!(!lang.short_code().is_empty());
        }

        // Win32 LANGID mapping checks
        assert_eq!(lang_from_win32_langid(0x0410), Language::It); // it-IT
        assert_eq!(lang_from_win32_langid(0x0409), Language::En); // en-US
        assert_eq!(lang_from_win32_langid(0x0407), Language::De); // de-DE
        assert_eq!(lang_from_win32_langid(0x040C), Language::Fr); // fr-FR
        assert_eq!(lang_from_win32_langid(0x0C0A), Language::Es); // es-ES
        assert_eq!(lang_from_win32_langid(0x0416), Language::Pt); // pt-BR
        assert_eq!(lang_from_win32_langid(0x0419), Language::Ru); // ru-RU
        assert_eq!(lang_from_win32_langid(0x0804), Language::ZhCn); // zh-CN
        assert_eq!(lang_from_win32_langid(0x0404), Language::ZhTw); // zh-TW
        assert_eq!(lang_from_win32_langid(0x0411), Language::Ja); // ja-JP
        assert_eq!(lang_from_win32_langid(0x0412), Language::Ko); // ko-KR

        // Settings JSON roundtrip with language
        let orig = AppSettings {
            language: Language::Ja,
            ..Default::default()
        };
        let json = serde_json::to_string(&orig).unwrap();
        let parsed: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.language, Language::Ja);
    }

    #[test]
    fn test_embedded_app_icon_loads_all_sizes() {
        use windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon;
        for sz in [16, 32, 48] {
            let h = unsafe { crate::ui::load_embedded_icon(sz) };
            assert!(!h.is_null(), "failed to load embedded icon at {sz}x{sz}");
            unsafe {
                DestroyIcon(h);
            }
        }
    }

    #[test]
    #[ignore = "requires local NVIDIA GPU and Thermalright AX120 USB hardware"]
    fn test_live_nvml_and_hid_probe() {
        let mut sensors = HardwareSensors::new();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let snap = sensors.read(true, true);
        println!(
            "PawnIO={} NVML={} CPU_T={} ({:.1}C) CPU_L={:.1}% GPU_T={} ({:.1}C) GPU_L={:.1}%",
            sensors.pawn_available(),
            sensors.nvml_available(),
            snap.has_cpu_temp,
            snap.cpu_temp_c,
            snap.cpu_load_pct,
            snap.has_gpu_temp,
            snap.gpu_temp_c,
            snap.gpu_load_pct
        );
        assert!(
            sensors.nvml_available(),
            "NVML should be available on GTX 1660 SUPER"
        );
        assert!(
            snap.has_gpu_temp && snap.gpu_temp_c > 10.0,
            "GPU temp should be valid"
        );

        let mut hid = HidLedDevice::new();
        let ok = hid.ensure_connected();
        println!(
            "HID 0416:8001 connected={} status={}",
            ok,
            hid.status_text()
        );
        assert!(ok, "HID 0416:8001 should connect cleanly");
    }
}
