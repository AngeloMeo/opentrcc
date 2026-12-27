use crate::i18n::Language;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LedMode {
    Static = 0,
    Breathing = 1,
    Colorful = 2,
    Rainbow = 3,
    TempLinked = 4,
    LoadLinked = 5,
}

impl LedMode {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Static,
            1 => Self::Breathing,
            2 => Self::Colorful,
            3 => Self::Rainbow,
            4 => Self::TempLinked,
            5 => Self::LoadLinked,
            _ => Self::Rainbow,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisplayMetric {
    CpuTemp = 0,
    CpuLoad = 1,
    GpuTemp = 2,
    GpuLoad = 3,
}

impl DisplayMetric {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::CpuTemp,
            1 => Self::CpuLoad,
            2 => Self::GpuTemp,
            3 => Self::GpuLoad,
            _ => Self::CpuTemp,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SensorLinkSource {
    Cpu = 0,
    Gpu = 1,
    FollowDisplayed = 2,
}

impl SensorLinkSource {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Cpu,
            1 => Self::Gpu,
            2 => Self::FollowDisplayed,
            _ => Self::Cpu,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkedColorStyle {
    /// Exact TRCC WDLD_Timer / FZLD_Timer 5-band step colors:
    /// <30 Cyan, 30..49 Green, 50..69 Yellow, 70..89 Orange, >=90 Red
    TrccBands = 0,
    /// Smooth linear RGB interpolation across stops
    SmoothGradient = 1,
}

impl LinkedColorStyle {
    pub fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::SmoothGradient,
            _ => Self::TrccBands,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RgbColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl RgbColor {
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0 };
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }
}

/// Exact TRCC 8 preset colors from FormLED.cs
pub const PRESET_COLORS: [RgbColor; 8] = [
    RgbColor::new(255, 0, 42),    // Red / Pink
    RgbColor::new(255, 110, 0),   // Orange
    RgbColor::new(255, 255, 0),   // Yellow
    RgbColor::new(0, 255, 0),     // Green
    RgbColor::new(0, 255, 255),   // Cyan
    RgbColor::new(0, 91, 255),    // Blue
    RgbColor::new(214, 0, 255),   // Purple
    RgbColor::new(255, 255, 255), // White
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColorBand {
    /// Upper threshold (exclusive in TrccBands mode; anchor value in SmoothGradient mode).
    /// For the final band, any value >= previous threshold uses this band's color.
    pub threshold: f64,
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl ColorBand {
    pub fn new(threshold: f64, r: u8, g: u8, b: u8) -> Self {
        Self { threshold, r, g, b }
    }
    pub fn color(&self) -> RgbColor {
        RgbColor::new(self.r, self.g, self.b)
    }
}

/// Exact TRCC FormLED.cs WDLD_Timer & FZLD_Timer color bands:
///   < 30  -> Cyan    (0, 255, 255)
///   < 50  -> Green   (0, 255, 0)
///   < 70  -> Yellow  (255, 255, 0)
///   < 90  -> Orange  (255, 110, 0)
///   >= 90 -> Red     (255, 0, 0)
pub fn default_trcc_bands() -> Vec<ColorBand> {
    vec![
        ColorBand::new(30.0, 0, 255, 255),
        ColorBand::new(50.0, 0, 255, 0),
        ColorBand::new(70.0, 255, 255, 0),
        ColorBand::new(90.0, 255, 110, 0),
        ColorBand::new(100.0, 255, 0, 0),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub global_on: bool,
    pub mode: LedMode,
    pub color_r: u8,
    pub color_g: u8,
    pub color_b: u8,
    pub brightness: u8,
    pub color_scale: f64,

    pub selected_metric: DisplayMetric,
    pub auto_rotate: bool,
    pub rotate_metrics: [bool; 4],
    pub rotate_interval_sec: f64,
    pub use_fahrenheit: bool,

    pub temp_color_source: SensorLinkSource,
    pub load_color_source: SensorLinkSource,
    pub linked_style: LinkedColorStyle,
    pub temp_bands: Vec<ColorBand>,
    pub load_bands: Vec<ColorBand>,

    pub sensor_poll_ms: u32,
    pub animation_tick_ms: u32,
    pub start_minimized: bool,
    pub turn_off_on_exit: bool,
    pub language: Language,

    #[serde(skip)]
    pub test_mode: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            global_on: true,
            mode: LedMode::Rainbow,
            color_r: 0,
            color_g: 255,
            color_b: 255,
            brightness: 65,
            color_scale: 0.40,
            selected_metric: DisplayMetric::CpuTemp,
            auto_rotate: false,
            rotate_metrics: [true, true, true, true],
            rotate_interval_sec: 2.0,
            use_fahrenheit: false,
            temp_color_source: SensorLinkSource::Cpu,
            load_color_source: SensorLinkSource::Cpu,
            linked_style: LinkedColorStyle::TrccBands,
            temp_bands: default_trcc_bands(),
            load_bands: default_trcc_bands(),
            sensor_poll_ms: 1000,
            animation_tick_ms: 150,
            start_minimized: true,
            turn_off_on_exit: true,
            language: Language::Auto,
            test_mode: false,
        }
    }
}

impl AppSettings {
    pub fn color(&self) -> RgbColor {
        RgbColor::new(self.color_r, self.color_g, self.color_b)
    }

    pub fn set_color(&mut self, c: RgbColor) {
        self.color_r = c.r;
        self.color_g = c.g;
        self.color_b = c.b;
    }

    pub fn normalize(&mut self) {
        self.brightness = self.brightness.min(100);
        self.color_scale = self.color_scale.clamp(0.10, 1.0);
        self.rotate_interval_sec = self.rotate_interval_sec.clamp(0.5, 60.0);
        self.sensor_poll_ms = self.sensor_poll_ms.clamp(250, 5000);
        self.animation_tick_ms = self.animation_tick_ms.clamp(50, 500);
        if !self.rotate_metrics.iter().any(|&v| v) {
            self.rotate_metrics[0] = true;
        }
        if self.temp_bands.len() < 2 {
            self.temp_bands = default_trcc_bands();
        }
        if self.load_bands.len() < 2 {
            self.load_bands = default_trcc_bands();
        }
    }

    pub fn settings_dir() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("Ax120Rust")
    }

    pub fn settings_path() -> PathBuf {
        Self::settings_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::settings_path();
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(mut parsed) = serde_json::from_str::<AppSettings>(&content) {
                parsed.normalize();
                return parsed;
            }
        }
        let mut s = Self::default();
        s.normalize();
        s
    }

    pub fn save(&self) {
        let dir = Self::settings_dir();
        let _ = fs::create_dir_all(&dir);
        let path = Self::settings_path();
        let tmp = dir.join("settings.json.tmp");
        if let Ok(json) = serde_json::to_string_pretty(self) {
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }
}
