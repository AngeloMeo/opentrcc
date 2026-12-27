use crate::effects::LedEffectsEngine;
use crate::hid::HidLedDevice;
use crate::segment::{compute_mask, SensorSnapshot, LED_COUNT};
use crate::sensors::HardwareSensors;
use crate::settings::{AppSettings, DisplayMetric, LedMode, RgbColor, SensorLinkSource};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct RenderState {
    pub sensors: SensorSnapshot,
    #[allow(dead_code)]
    pub active_metric: DisplayMetric,
    pub global_on: bool,
    pub is_connected: bool,
    pub device_status: String,
    pub colors: [RgbColor; LED_COUNT],
    pub mask: [bool; LED_COUNT],
}

impl Default for RenderState {
    fn default() -> Self {
        Self {
            sensors: SensorSnapshot::default(),
            active_metric: DisplayMetric::CpuTemp,
            global_on: true,
            is_connected: false,
            device_status: "Inizializzazione...".to_string(),
            colors: [RgbColor::BLACK; LED_COUNT],
            mask: [false; LED_COUNT],
        }
    }
}

struct SharedState {
    settings: AppSettings,
    render: RenderState,
    stop: bool,
    force_send: bool,
    reconnect_req: bool,
    ui_notify: Option<Box<dyn Fn() + Send + Sync>>,
}

pub struct DisplayController {
    shared: Arc<(Mutex<SharedState>, Condvar)>,
    preview_active: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl DisplayController {
    pub fn new(initial: AppSettings) -> Self {
        let shared = Arc::new((
            Mutex::new(SharedState {
                settings: initial,
                render: RenderState::default(),
                stop: false,
                force_send: true,
                reconnect_req: false,
                ui_notify: None,
            }),
            Condvar::new(),
        ));
        let preview_active = Arc::new(AtomicBool::new(false));

        let shared_bg = Arc::clone(&shared);
        let preview_bg = Arc::clone(&preview_active);

        let worker = thread::Builder::new()
            .name("Ax120Rust.Worker".to_string())
            .spawn(move || worker_loop(shared_bg, preview_bg))
            .expect("failed to spawn worker thread");

        Self {
            shared,
            preview_active,
            worker: Some(worker),
        }
    }

    pub fn set_ui_notifier<F: Fn() + Send + Sync + 'static>(&self, f: F) {
        let (lock, _) = &*self.shared;
        lock.lock().unwrap().ui_notify = Some(Box::new(f));
    }

    pub fn settings(&self) -> AppSettings {
        let (lock, _) = &*self.shared;
        lock.lock().unwrap().settings.clone()
    }

    pub fn render_state(&self) -> RenderState {
        let (lock, _) = &*self.shared;
        lock.lock().unwrap().render.clone()
    }

    pub fn update_settings(&self, mut updated: AppSettings, save: bool) {
        updated.normalize();
        if save {
            updated.save();
        }
        let (lock, cv) = &*self.shared;
        {
            let mut st = lock.lock().unwrap();
            st.settings = updated;
            st.force_send = true;
        }
        cv.notify_all();
    }

    pub fn set_preview_active(&self, active: bool) {
        self.preview_active.store(active, Ordering::Relaxed);
        if active {
            let (lock, cv) = &*self.shared;
            lock.lock().unwrap().force_send = true;
            cv.notify_all();
        }
    }

    pub fn request_reconnect(&self) {
        let (lock, cv) = &*self.shared;
        {
            let mut st = lock.lock().unwrap();
            st.reconnect_req = true;
            st.force_send = true;
        }
        cv.notify_all();
    }

    pub fn shutdown(&mut self) {
        let (lock, cv) = &*self.shared;
        {
            let mut st = lock.lock().unwrap();
            st.stop = true;
        }
        cv.notify_all();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for DisplayController {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn worker_loop(shared: Arc<(Mutex<SharedState>, Condvar)>, preview_active: Arc<AtomicBool>) {
    let mut sensors = HardwareSensors::new();
    let mut hid = HidLedDevice::new();
    let mut effects = LedEffectsEngine::new();

    let mut colors = [RgbColor::BLACK; LED_COUNT];
    let mut mask = [false; LED_COUNT];
    let mut latest_sensors = SensorSnapshot::default();

    let mut last_poll = Instant::now() - Duration::from_secs(60);
    let mut last_rotate = Instant::now();
    let mut current_carousel = DisplayMetric::CpuTemp;

    loop {
        let (cfg, force, reconnect, stop) = {
            let (lock, _) = &*shared;
            let mut st = lock.lock().unwrap();
            let f = st.force_send;
            let r = st.reconnect_req;
            st.force_send = false;
            st.reconnect_req = false;
            (st.settings.clone(), f, r, st.stop)
        };

        if stop {
            if cfg.turn_off_on_exit {
                hid.send_blank();
            }
            break;
        }

        if reconnect {
            hid.force_reconnect();
        }

        let now = Instant::now();

        // 1. Metric / carousel selection
        let active_metric = if cfg.auto_rotate {
            let rot_dur = Duration::from_secs_f64(cfg.rotate_interval_sec.max(0.5));
            if now.duration_since(last_rotate) >= rot_dur || !is_enabled(&cfg, current_carousel) {
                current_carousel = next_enabled(&cfg, current_carousel);
                last_rotate = now;
            }
            current_carousel
        } else {
            current_carousel = cfg.selected_metric;
            last_rotate = now;
            cfg.selected_metric
        };

        // 2. Poll only needed hardware sensors
        let poll_dur = Duration::from_millis(cfg.sensor_poll_ms as u64);
        let is_preview = preview_active.load(Ordering::Relaxed);
        let mut polled_now = false;
        if now.duration_since(last_poll) >= poll_dur || force {
            let need_cpu_temp = is_preview
                || cfg.auto_rotate
                || active_metric == DisplayMetric::CpuTemp
                || (cfg.mode == LedMode::TempLinked
                    && cfg.temp_color_source != SensorLinkSource::Gpu);

            let need_gpu = is_preview
                || cfg.auto_rotate
                || matches!(
                    active_metric,
                    DisplayMetric::GpuTemp | DisplayMetric::GpuLoad
                )
                || (cfg.mode == LedMode::TempLinked
                    && cfg.temp_color_source != SensorLinkSource::Cpu)
                || (cfg.mode == LedMode::LoadLinked
                    && cfg.load_color_source != SensorLinkSource::Cpu);

            latest_sensors = sensors.read(need_cpu_temp, need_gpu);
            last_poll = now;
            polled_now = true;
        }

        // 3. Mask & colors
        if cfg.test_mode {
            mask.fill(true);
        } else {
            compute_mask(
                &latest_sensors,
                active_metric,
                cfg.use_fahrenheit,
                &mut mask,
            );
        }

        effects.compute_frame_colors(&cfg, &latest_sensors, active_metric, &mut colors);

        // 4. Send HID frame (auto-skipped if identical to last sent!)
        hid.send_frame(&colors, &mask, cfg.global_on, cfg.color_scale, force);

        // 5. Publish render snapshot & notify UI if open or freshly polled
        if is_preview || force || polled_now {
            let (lock, _) = &*shared;
            let mut st = lock.lock().unwrap();
            st.render = RenderState {
                sensors: latest_sensors,
                active_metric,
                global_on: cfg.global_on,
                is_connected: hid.is_connected(),
                device_status: hid.status_text().to_string(),
                colors,
                mask,
            };
            if let Some(ref notify) = st.ui_notify {
                notify();
            }
        }

        // 6. Adaptive sleep (fast tick ONLY for animated modes; otherwise sleep until next poll/rotate!)
        let sleep_dur = if !cfg.global_on && !is_preview {
            Duration::from_millis(2000)
        } else if LedEffectsEngine::is_animated(&cfg) {
            Duration::from_millis(cfg.animation_tick_ms as u64)
        } else {
            let next_poll = poll_dur.saturating_sub(last_poll.elapsed());
            let next_wake = if cfg.auto_rotate {
                let rot_dur = Duration::from_secs_f64(cfg.rotate_interval_sec.max(0.5));
                next_poll.min(rot_dur.saturating_sub(last_rotate.elapsed()))
            } else {
                next_poll
            };
            next_wake.clamp(Duration::from_millis(40), Duration::from_millis(2000))
        };

        let (lock, cv) = &*shared;
        let guard = lock.lock().unwrap();
        if !guard.stop && !guard.force_send {
            let _ = cv.wait_timeout(guard, sleep_dur);
        }
    }
}

fn is_enabled(cfg: &AppSettings, m: DisplayMetric) -> bool {
    cfg.rotate_metrics[m as usize]
}

fn next_enabled(cfg: &AppSettings, current: DisplayMetric) -> DisplayMetric {
    let start = current as usize;
    for offset in 1..=4 {
        let cand = (start + offset) % 4;
        if cfg.rotate_metrics[cand] {
            return DisplayMetric::from_index(cand);
        }
    }
    cfg.selected_metric
}
