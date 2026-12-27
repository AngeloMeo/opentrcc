use crate::segment::{SensorSnapshot, COLOR_GROUPS, LED_COUNT};
use crate::settings::{
    AppSettings, ColorBand, DisplayMetric, LedMode, LinkedColorStyle, RgbColor, SensorLinkSource,
};

const BREATHING_PERIOD: usize = 66;
const COLORFUL_PERIOD: usize = 168;
const COLORFUL_PHASE_LEN: usize = 28;
const RAINBOW_TABLE_LEN: usize = 768;
const RAINBOW_STEP: usize = 4;
const RAINBOW_GROUP_STEP: usize = RAINBOW_TABLE_LEN / 10 / 6; // 12
const COLORFUL_GROUP_STEP: usize = COLORFUL_PERIOD / 10 / 6; // 2
const TEST_PERIOD: usize = 10;

const TEST_COLORS: [RgbColor; 4] = [
    RgbColor::new(255, 255, 255),
    RgbColor::new(255, 0, 0),
    RgbColor::new(0, 255, 0),
    RgbColor::new(0, 0, 255),
];

pub struct LedEffectsEngine {
    rainbow_table: Vec<RgbColor>,
    breathe_phase: usize,
    colorful_phase: usize,
    rainbow_phase: usize,
    test_timer: usize,
    test_color_idx: usize,
    last_temp_color: RgbColor,
    last_load_color: RgbColor,
}

impl LedEffectsEngine {
    pub fn new() -> Self {
        Self {
            rainbow_table: build_rainbow_table(),
            breathe_phase: 0,
            colorful_phase: 0,
            rainbow_phase: 0,
            test_timer: 0,
            test_color_idx: 0,
            last_temp_color: RgbColor::new(0, 255, 255),
            last_load_color: RgbColor::new(0, 255, 255),
        }
    }

    pub fn is_animated(settings: &AppSettings) -> bool {
        settings.test_mode
            || matches!(
                settings.mode,
                LedMode::Breathing | LedMode::Colorful | LedMode::Rainbow
            )
    }

    pub fn compute_frame_colors(
        &mut self,
        settings: &AppSettings,
        sensors: &SensorSnapshot,
        active_metric: DisplayMetric,
        out_colors: &mut [RgbColor; LED_COUNT],
    ) {
        if settings.test_mode {
            self.test_timer += 1;
            if self.test_timer >= TEST_PERIOD {
                self.test_timer = 0;
                self.test_color_idx = (self.test_color_idx + 1) % TEST_COLORS.len();
            }
            let tc = apply_brightness(TEST_COLORS[self.test_color_idx], settings.brightness);
            out_colors.fill(tc);
            return;
        }

        let mut group_colors = [RgbColor::BLACK; 4];

        match settings.mode {
            LedMode::Static => group_colors.fill(settings.color()),
            LedMode::Breathing => group_colors.fill(self.compute_breathing(settings.color())),
            LedMode::Colorful => self.compute_colorful(&mut group_colors),
            LedMode::Rainbow => self.compute_rainbow(&mut group_colors),
            LedMode::TempLinked => {
                group_colors.fill(self.compute_temp_linked(settings, sensors, active_metric))
            }
            LedMode::LoadLinked => {
                group_colors.fill(self.compute_load_linked(settings, sensors, active_metric))
            }
        }

        for (g, leds) in COLOR_GROUPS.iter().enumerate() {
            let scaled = apply_brightness(group_colors[g], settings.brightness);
            for &led_idx in *leds {
                if led_idx < LED_COUNT {
                    out_colors[led_idx] = scaled;
                }
            }
        }

        self.advance_phases();
    }

    fn advance_phases(&mut self) {
        self.breathe_phase = (self.breathe_phase + 1) % BREATHING_PERIOD;
        self.colorful_phase = (self.colorful_phase + 1) % COLORFUL_PERIOD;
        self.rainbow_phase = (self.rainbow_phase + RAINBOW_STEP) % RAINBOW_TABLE_LEN;
    }

    fn compute_breathing(&self, base: RgbColor) -> RgbColor {
        let half = BREATHING_PERIOD / 2;
        let factor = if self.breathe_phase < half {
            self.breathe_phase as f64 / half as f64
        } else {
            (BREATHING_PERIOD - 1 - self.breathe_phase) as f64 / half as f64
        };
        let mult = factor * 0.8 + 0.2;
        RgbColor::new(
            ((base.r as f64 * mult) as i32).clamp(0, 255) as u8,
            ((base.g as f64 * mult) as i32).clamp(0, 255) as u8,
            ((base.b as f64 * mult) as i32).clamp(0, 255) as u8,
        )
    }

    fn compute_colorful(&self, out: &mut [RgbColor; 4]) {
        for (i, slot) in out.iter_mut().enumerate() {
            let ti = (self.colorful_phase + i * COLORFUL_GROUP_STEP) % COLORFUL_PERIOD;
            let phase = ti / COLORFUL_PHASE_LEN;
            let off = ti % COLORFUL_PHASE_LEN;
            let t = (255 * off / (COLORFUL_PHASE_LEN - 1)) as u8;
            *slot = match phase {
                0 => RgbColor::new(255, t, 0),
                1 => RgbColor::new(255 - t, 255, 0),
                2 => RgbColor::new(0, 255, t),
                3 => RgbColor::new(0, 255 - t, 255),
                4 => RgbColor::new(t, 0, 255),
                _ => RgbColor::new(255, 0, 255 - t),
            };
        }
    }

    fn compute_rainbow(&self, out: &mut [RgbColor; 4]) {
        for (i, slot) in out.iter_mut().enumerate() {
            let idx = (self.rainbow_phase + i * RAINBOW_GROUP_STEP) % RAINBOW_TABLE_LEN;
            *slot = self.rainbow_table[idx];
        }
    }

    fn compute_temp_linked(
        &mut self,
        settings: &AppSettings,
        sensors: &SensorSnapshot,
        active_metric: DisplayMetric,
    ) -> RgbColor {
        let use_cpu = match settings.temp_color_source {
            SensorLinkSource::Cpu => true,
            SensorLinkSource::Gpu => false,
            SensorLinkSource::FollowDisplayed => {
                matches!(
                    active_metric,
                    DisplayMetric::CpuTemp | DisplayMetric::CpuLoad
                )
            }
        };

        if use_cpu && sensors.has_cpu_temp {
            self.last_temp_color = evaluate_linked_color(
                sensors.cpu_temp_c,
                &settings.temp_bands,
                settings.linked_style,
            );
        } else if !use_cpu && sensors.has_gpu_temp {
            self.last_temp_color = evaluate_linked_color(
                sensors.gpu_temp_c,
                &settings.temp_bands,
                settings.linked_style,
            );
        }
        self.last_temp_color
    }

    fn compute_load_linked(
        &mut self,
        settings: &AppSettings,
        sensors: &SensorSnapshot,
        active_metric: DisplayMetric,
    ) -> RgbColor {
        let use_cpu = match settings.load_color_source {
            SensorLinkSource::Cpu => true,
            SensorLinkSource::Gpu => false,
            SensorLinkSource::FollowDisplayed => {
                matches!(
                    active_metric,
                    DisplayMetric::CpuTemp | DisplayMetric::CpuLoad
                )
            }
        };

        let load = if use_cpu {
            sensors.cpu_load_pct
        } else {
            sensors.gpu_load_pct
        };
        self.last_load_color =
            evaluate_linked_color(load, &settings.load_bands, settings.linked_style);
        self.last_load_color
    }
}

/// Evaluates TRCC-style linked color:
/// - `TrccBands`: Exact TRCC FormLED.cs WDLD_Timer / FZLD_Timer discrete 5-band thresholds:
///   `< 30` Cyan -> `< 50` Green -> `< 70` Yellow -> `< 90` Orange -> `>= 90` Red
/// - `SmoothGradient`: Linear RGB interpolation between band thresholds
pub fn evaluate_linked_color(value: f64, bands: &[ColorBand], style: LinkedColorStyle) -> RgbColor {
    if bands.is_empty() {
        return RgbColor::new(0, 255, 255);
    }

    match style {
        LinkedColorStyle::TrccBands => {
            // Last band is the "else (>= previous threshold)" high-end color (Red)
            for band in &bands[..bands.len().saturating_sub(1)] {
                if value < band.threshold {
                    return band.color();
                }
            }
            bands.last().unwrap().color()
        }
        LinkedColorStyle::SmoothGradient => {
            if value <= bands[0].threshold {
                return bands[0].color();
            }
            let last = bands.last().unwrap();
            if value >= last.threshold {
                return last.color();
            }
            for pair in bands.windows(2) {
                let lo = &pair[0];
                let hi = &pair[1];
                if value >= lo.threshold && value <= hi.threshold {
                    let span = hi.threshold - lo.threshold;
                    let t = if span > 0.0 {
                        (value - lo.threshold) / span
                    } else {
                        0.0
                    };
                    return RgbColor::new(
                        (lo.r as f64 + (hi.r as f64 - lo.r as f64) * t) as u8,
                        (lo.g as f64 + (hi.g as f64 - lo.g as f64) * t) as u8,
                        (lo.b as f64 + (hi.b as f64 - lo.b as f64) * t) as u8,
                    );
                }
            }
            last.color()
        }
    }
}

fn apply_brightness(c: RgbColor, brightness_pct: u8) -> RgbColor {
    let b = brightness_pct.min(100);
    if b == 100 {
        return c;
    }
    if b == 0 {
        return RgbColor::BLACK;
    }
    let s = b as f64 / 100.0;
    RgbColor::new(
        (c.r as f64 * s) as u8,
        (c.g as f64 * s) as u8,
        (c.b as f64 * s) as u8,
    )
}

fn build_rainbow_table() -> Vec<RgbColor> {
    let mut table = Vec::with_capacity(RAINBOW_TABLE_LEN);
    const PHASE_LEN: usize = 128;
    for i in 0..RAINBOW_TABLE_LEN {
        let phase = i / PHASE_LEN;
        let off = i % PHASE_LEN;
        let t = (255 * off / (PHASE_LEN - 1)) as u8;
        table.push(match phase {
            0 => RgbColor::new(255, t, 0),
            1 => RgbColor::new(255 - t, 255, 0),
            2 => RgbColor::new(0, 255, t),
            3 => RgbColor::new(0, 255 - t, 255),
            4 => RgbColor::new(t, 0, 255),
            _ => RgbColor::new(255, 0, 255 - t),
        });
    }
    table
}
