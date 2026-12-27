use crate::settings::DisplayMetric;

pub const LED_COUNT: usize = 30;

pub const CELSIUS_LED: usize = 6;
pub const FAHRENHEIT_LED: usize = 7;
pub const PERCENT_LED: usize = 8;

/// 3 digits x 7 segments (wire order: a, b, c, d, e, f, g)
pub const DIGIT_LEDS: [[usize; 7]; 3] = [
    [9, 10, 11, 12, 13, 14, 15],  // Hundreds
    [16, 17, 18, 19, 20, 21, 22], // Tens
    [23, 24, 25, 26, 27, 28, 29], // Ones
];

/// Cohesive color groups matching TRCC FormLED (one solid color per digit, subtle cross-digit gradient)
pub const COLOR_GROUPS: [&[usize]; 4] = [
    &[9, 10, 11, 12, 13, 14, 15],
    &[16, 17, 18, 19, 20, 21, 22],
    &[23, 24, 25, 26, 27, 28, 29],
    &[0, 1, 2, 3, 4, 5, 6, 7, 8],
];

/// Bitmasks for segments a(0), b(1), c(2), d(3), e(4), f(5), g(6)
const DIGIT_MASKS: [u8; 10] = [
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

#[derive(Debug, Clone, Copy, Default)]
pub struct SensorSnapshot {
    pub cpu_temp_c: f64,
    pub cpu_load_pct: f64,
    pub gpu_temp_c: f64,
    pub gpu_load_pct: f64,
    pub has_cpu_temp: bool,
    pub has_gpu_temp: bool,
}

pub fn compute_mask(
    sensors: &SensorSnapshot,
    metric: DisplayMetric,
    use_fahrenheit: bool,
    mask: &mut [bool; LED_COUNT],
) {
    mask.fill(false);

    // Always-on decorative bars
    mask[0] = true;
    mask[1] = true;

    let is_cpu = matches!(metric, DisplayMetric::CpuTemp | DisplayMetric::CpuLoad);
    let is_temp = matches!(metric, DisplayMetric::CpuTemp | DisplayMetric::GpuTemp);

    if is_cpu {
        mask[2] = true;
        mask[3] = true;
    } else {
        mask[4] = true;
        mask[5] = true;
    }

    if is_temp {
        mask[if use_fahrenheit {
            FAHRENHEIT_LED
        } else {
            CELSIUS_LED
        }] = true;
    } else {
        mask[PERCENT_LED] = true;
    }

    let mut raw = match metric {
        DisplayMetric::CpuTemp => sensors.cpu_temp_c,
        DisplayMetric::CpuLoad => sensors.cpu_load_pct,
        DisplayMetric::GpuTemp => sensors.gpu_temp_c,
        DisplayMetric::GpuLoad => sensors.gpu_load_pct,
    };

    if is_temp && use_fahrenheit {
        raw = raw * 9.0 / 5.0 + 32.0;
    }

    let value = (raw.round() as i32).clamp(0, 999) as usize;
    encode_3digits(value, mask);
}

fn encode_3digits(value: usize, mask: &mut [bool; LED_COUNT]) {
    let hundreds = (value / 100) % 10;
    let tens = (value / 10) % 10;
    let ones = value % 10;

    if hundreds > 0 {
        encode_digit(hundreds, &DIGIT_LEDS[0], mask);
    }
    if hundreds > 0 || tens > 0 {
        encode_digit(tens, &DIGIT_LEDS[1], mask);
    }
    encode_digit(ones, &DIGIT_LEDS[2], mask);
}

fn encode_digit(digit: usize, leds: &[usize; 7], mask: &mut [bool; LED_COUNT]) {
    let segs = DIGIT_MASKS[digit];
    for (bit, &led_idx) in leds.iter().enumerate() {
        if (segs & (1 << bit)) != 0 {
            mask[led_idx] = true;
        }
    }
}
