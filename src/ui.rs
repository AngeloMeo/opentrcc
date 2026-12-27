use crate::controller::{DisplayController, RenderState};
use crate::i18n::Language;
use crate::segment::{CELSIUS_LED, DIGIT_LEDS, FAHRENHEIT_LED, LED_COUNT, PERCENT_LED};
use crate::settings::{
    AppSettings, DisplayMetric, LedMode, LinkedColorStyle, RgbColor, SensorLinkSource,
    PRESET_COLORS,
};
use crate::startup;
use std::cell::RefCell;
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::ptr;
use std::sync::Arc;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect,
    InvalidateRect, LineTo, MoveToEx, Polygon, Rectangle, RedrawWindow, SelectObject, SetBkColor,
    SetBkMode, SetTextColor, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_LEFT,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_BOLD, FW_NORMAL, HBRUSH, HDC, HFONT,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RDW_ALLCHILDREN, RDW_INVALIDATE, RDW_UPDATENOW,
    SRCCOPY, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::Dialogs::{
    ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW,
};
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, DRAWITEMSTRUCT, ICC_BAR_CLASSES, ICC_STANDARD_CLASSES,
    INITCOMMONCONTROLSEX, ODS_SELECTED, TBM_SETPOS, TBM_SETRANGE, TBS_HORZ, TBS_NOTICKS,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetClientRect, GetCursorPos,
    GetDlgItem, GetMessageW, GetWindowRect, GetWindowTextW, LoadCursorW, PostMessageW,
    PostQuitMessage, RegisterClassExW, SendMessageW, SetForegroundWindow, SetWindowTextW,
    ShowWindow, TrackPopupMenu, TranslateMessage, BS_OWNERDRAW, CS_HREDRAW, CS_VREDRAW,
    CW_USEDEFAULT, ES_AUTOHSCROLL, HICON, ICON_BIG, ICON_SMALL, IDC_ARROW, LR_DEFAULTCOLOR,
    MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, PBT_APMRESUMEAUTOMATIC,
    PBT_APMRESUMESUSPEND, SW_RESTORE, SW_SHOW, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
    TPM_TOPALIGN, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT,
    WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM, WM_HSCROLL, WM_LBUTTONDBLCLK,
    WM_PAINT, WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETFONT, WM_SETICON, WM_USER, WNDCLASSEXW,
    WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

const APP_ICO: &[u8] = include_bytes!("../assets/app.ico");

const WM_TRAYICON: u32 = WM_USER + 1;
const WM_WORKER_UPDATE: u32 = WM_APP + 1;
const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const TBM_GETPOS: u32 = WM_USER;
const SS_NOPREFIX: u32 = 0x0080;

// Colors (COLORREF is 0x00BBGGRR)
const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

const COL_BG: COLORREF = rgb(20, 22, 28);
const COL_CARD: COLORREF = rgb(29, 32, 41);
const COL_BTN: COLORREF = rgb(44, 49, 63);
const COL_BTN_HOVER: COLORREF = rgb(58, 65, 84);
const COL_ACCENT: COLORREF = rgb(0, 178, 255);
const COL_GREEN: COLORREF = rgb(34, 197, 94);
const COL_RED: COLORREF = rgb(225, 62, 62);
const COL_ORANGE: COLORREF = rgb(200, 105, 20);
const COL_TEXT: COLORREF = rgb(238, 242, 248);
const COL_MUTED: COLORREF = rgb(148, 160, 180);
const COL_BORDER: COLORREF = rgb(62, 70, 88);
const COL_CHECK_BG: COLORREF = rgb(34, 38, 48);

// Tray menu IDs
const IDM_OPEN: usize = 1001;
const IDM_POWER: usize = 1002;
const IDM_METRIC_BASE: usize = 1010; // 1010..1013
const IDM_AUTOROTATE: usize = 1015;
const IDM_MODE_BASE: usize = 1020; // 1020..1025
const IDM_LINKED_BANDS: usize = 1030;
const IDM_FAHRENHEIT: usize = 1031;
const IDM_LANG_BASE: usize = 1050; // 1050..1061 (12 Language::ALL variants)
const IDM_EXIT: usize = 1099;

// Settings window control IDs
const IDC_PREVIEW: i32 = 2000;
const IDC_LBL_STATUS: i32 = 2001;
const IDC_LBL_SENSORS: i32 = 2002;
const IDC_BTN_POWER: i32 = 2003;
const IDC_BTN_TEST: i32 = 2004;
const IDC_BTN_KILL_CONFLICT: i32 = 2005;

const IDC_BTN_METRIC_BASE: i32 = 2010; // 2010..2013
const IDC_BTN_UNIT: i32 = 2014;
const IDC_CHK_AUTOROTATE: i32 = 2015;
const IDC_EDT_ROTATE_SEC: i32 = 2016;
const IDC_CHK_ROT_BASE: i32 = 2020; // 2020..2023

const IDC_BTN_MODE_BASE: i32 = 2030; // 2030..2035
const IDC_BTN_PRESET_BASE: i32 = 2040; // 2040..2047
const IDC_BTN_CUR_COLOR: i32 = 2048;
const IDC_LBL_HEX: i32 = 2049;
const IDC_BTN_PICK_COLOR: i32 = 2050;
const IDC_TRK_BRIGHT: i32 = 2051;
const IDC_LBL_BRIGHT: i32 = 2052;
const IDC_TRK_SCALE: i32 = 2053;
const IDC_LBL_SCALE: i32 = 2054;

// Segmented dark-mode selectors (replacing white system comboboxes)
const IDC_BTN_TEMP_SRC_BASE: i32 = 2070; // 2070..2072 (CPU / GPU / Auto)
const IDC_BTN_LOAD_SRC_BASE: i32 = 2074; // 2074..2076 (CPU / GPU / Auto)
const IDC_BTN_STYLE_BASE: i32 = 2078; // 2078..2079 (Fasce TRCC / Gradiente)

const IDC_EDT_POLL_MS: i32 = 2060;
const IDC_EDT_TICK_MS: i32 = 2061;
const IDC_BTN_APPLY_PERF: i32 = 2062;
const IDC_CHK_STARTUP: i32 = 2063;
const IDC_CHK_START_MIN: i32 = 2064;
const IDC_CHK_BLANK_EXIT: i32 = 2065;
const IDC_BTN_OPEN_CFG: i32 = 2066;
const IDC_BTN_LANG: i32 = 2067;

// Static label IDs for live multi-language switching
const IDC_LBL_SEC_DISPLAY: i32 = 2100;
const IDC_LBL_SEC_UNIT: i32 = 2101;
const IDC_LBL_SEC_LED: i32 = 2102;
const IDC_LBL_BRIGHT_T: i32 = 2103;
const IDC_LBL_SCALE_T: i32 = 2104;
const IDC_LBL_TEMP_SRC: i32 = 2105;
const IDC_LBL_LOAD_SRC: i32 = 2106;
const IDC_LBL_STYLE: i32 = 2107;
const IDC_LBL_SEC_PERF: i32 = 2108;
const IDC_LBL_POLL_T: i32 = 2109;
const IDC_LBL_TICK_T: i32 = 2110;

struct UiRuntime {
    controller: Arc<DisplayController>,
    tray_hwnd: HWND,
    settings_hwnd: HWND,
    preview_hwnd: HWND,
    app_icon_big: HICON,
    app_icon_small: HICON,
    tray_icon: HICON,
    font_normal: HFONT,
    font_bold: HFONT,
    font_mono: HFONT,
    brush_bg: HBRUSH,
    brush_card: HBRUSH,
    brush_edit: HBRUSH,
    loading_ui: bool,
    startup_cached: bool,
    custom_colors: [COLORREF; 16],
    conflict_name: Option<String>,
}

thread_local! {
    static UI_STATE: RefCell<Option<UiRuntime>> = const { RefCell::new(None) };
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn run_tray_and_ui(controller: Arc<DisplayController>, start_minimized: bool) {
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
        };
        InitCommonControlsEx(&icc);

        let hinstance = GetModuleHandleW(ptr::null());

        let tray_cls = to_wide("Ax120RustTrayHost");
        let wc_tray = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: Some(tray_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: tray_cls.as_ptr(),
            hIconSm: ptr::null_mut(),
        };
        RegisterClassExW(&wc_tray);

        let app_icon_big = load_embedded_icon(48);
        let app_icon_small = load_embedded_icon(16);
        let tray_icon = load_embedded_icon(32);

        let settings_cls = to_wide("Ax120RustSettingsWnd");
        let brush_bg = CreateSolidBrush(COL_BG);
        let wc_settings = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(settings_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: app_icon_big,
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: brush_bg,
            lpszMenuName: ptr::null(),
            lpszClassName: settings_cls.as_ptr(),
            hIconSm: app_icon_small,
        };
        RegisterClassExW(&wc_settings);

        let preview_cls = to_wide("Ax120RustPreviewCtrl");
        let wc_preview = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(preview_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: preview_cls.as_ptr(),
            hIconSm: ptr::null_mut(),
        };
        RegisterClassExW(&wc_preview);

        let tray_title = to_wide("Ax120Rust");
        let tray_hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            tray_cls.as_ptr(),
            tray_title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        );

        add_tray_icon(tray_hwnd, tray_icon, "Ax120Rust — Assassin X 120 R Digital");

        let font_normal = create_font("Segoe UI", 15, FW_NORMAL as i32);
        let font_bold = create_font("Segoe UI", 14, FW_BOLD as i32);
        let font_mono = create_font("Consolas", 15, FW_NORMAL as i32);
        let brush_card = CreateSolidBrush(COL_CARD);
        let brush_edit = CreateSolidBrush(COL_BTN);

        UI_STATE.with(|cell| {
            *cell.borrow_mut() = Some(UiRuntime {
                controller: Arc::clone(&controller),
                tray_hwnd,
                settings_hwnd: ptr::null_mut(),
                preview_hwnd: ptr::null_mut(),
                app_icon_big,
                app_icon_small,
                tray_icon,
                font_normal,
                font_bold,
                font_mono,
                brush_bg,
                brush_card,
                brush_edit,
                loading_ui: false,
                startup_cached: false,
                custom_colors: [0; 16],
                conflict_name: None,
            });
        });

        let hwnd_raw = tray_hwnd as usize;
        controller.set_ui_notifier(move || {
            let _ = PostMessageW(hwnd_raw as HWND, WM_WORKER_UPDATE, 0, 0);
        });

        if !start_minimized {
            open_or_focus_settings();
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Release RefCell borrow BEFORE calling DestroyWindow!
        let rt_opt = UI_STATE.with(|cell| cell.borrow_mut().take());
        if let Some(rt) = rt_opt {
            if !rt.settings_hwnd.is_null() {
                DestroyWindow(rt.settings_hwnd);
            }
            remove_tray_icon(rt.tray_hwnd);
            if !rt.tray_icon.is_null() {
                DestroyIcon(rt.tray_icon);
            }
            if !rt.app_icon_big.is_null() {
                DestroyIcon(rt.app_icon_big);
            }
            if !rt.app_icon_small.is_null() {
                DestroyIcon(rt.app_icon_small);
            }
            DestroyWindow(rt.tray_hwnd);
            DeleteObject(rt.font_normal);
            DeleteObject(rt.font_bold);
            DeleteObject(rt.font_mono);
            DeleteObject(rt.brush_bg);
            DeleteObject(rt.brush_card);
            DeleteObject(rt.brush_edit);
        }
    }
}

unsafe fn create_font(face: &str, height: i32, weight: i32) -> HFONT {
    let w = to_wide(face);
    CreateFontW(
        -height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        0,
        CLEARTYPE_QUALITY as u32,
        (DEFAULT_PITCH | FF_SWISS) as u32,
        w.as_ptr(),
    )
}

/// Loads the exact requested resolution (`16`, `24`, `32`, `48`, `64`, `256`)
/// from the embedded multi-resolution PNG-compressed `assets/app.ico`.
pub(crate) unsafe fn load_embedded_icon(target_size: i32) -> HICON {
    if APP_ICO.len() < 6 {
        return ptr::null_mut();
    }
    let count = u16::from_le_bytes([APP_ICO[4], APP_ICO[5]]) as usize;
    if APP_ICO.len() < 6 + count * 16 || count == 0 {
        return ptr::null_mut();
    }

    // Pick closest resolution entry to target_size
    let mut best_entry: Option<(usize, usize, i32)> = None;
    for i in 0..count {
        let base = 6 + i * 16;
        let raw_w = APP_ICO[base];
        let w = if raw_w == 0 { 256 } else { raw_w as i32 };
        let bytes_len = u32::from_le_bytes([
            APP_ICO[base + 8],
            APP_ICO[base + 9],
            APP_ICO[base + 10],
            APP_ICO[base + 11],
        ]) as usize;
        let offset = u32::from_le_bytes([
            APP_ICO[base + 12],
            APP_ICO[base + 13],
            APP_ICO[base + 14],
            APP_ICO[base + 15],
        ]) as usize;
        if offset + bytes_len > APP_ICO.len() {
            continue;
        }
        let diff = (w - target_size).abs();
        if best_entry.is_none_or(|(_, _, best_diff)| diff < best_diff) {
            best_entry = Some((offset, bytes_len, diff));
        }
    }

    if let Some((offset, bytes_len, _)) = best_entry {
        CreateIconFromResourceEx(
            APP_ICO[offset..offset + bytes_len].as_ptr(),
            bytes_len as u32,
            1,
            0x0003_0000,
            target_size,
            target_size,
            LR_DEFAULTCOLOR,
        )
    } else {
        ptr::null_mut()
    }
}

unsafe fn add_tray_icon(hwnd: HWND, icon: HICON, tip: &str) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_TRAYICON;
    nid.hIcon = icon;
    write_tip(&mut nid.szTip, tip);
    Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn update_tray_tooltip(hwnd: HWND, tip: &str) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_TIP;
    write_tip(&mut nid.szTip, tip);
    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

fn write_tip(dst: &mut [u16; 128], text: &str) {
    dst.fill(0);
    for (i, ch) in text.encode_utf16().take(127).enumerate() {
        dst[i] = ch;
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAYICON => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_LBUTTONDBLCLK {
                open_or_focus_settings();
            } else if ev == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            }
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            handle_tray_menu_command(id);
            0
        }
        WM_WORKER_UPDATE => {
            let (render, settings_hwnd, preview_hwnd, tray_hwnd) = UI_STATE.with(|cell| {
                let borrow = cell.borrow();
                let Some(rt) = borrow.as_ref() else {
                    return (None, ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
                };
                (
                    Some(rt.controller.render_state()),
                    rt.settings_hwnd,
                    rt.preview_hwnd,
                    rt.tray_hwnd,
                )
            });

            if let Some(r) = render {
                let cpu_s = if r.sensors.has_cpu_temp {
                    format!("{:.0}°C", r.sensors.cpu_temp_c)
                } else {
                    "--".to_string()
                };
                let gpu_s = if r.sensors.has_gpu_temp {
                    format!("{:.0}°C", r.sensors.gpu_temp_c)
                } else {
                    "--".to_string()
                };
                let tip = format!(
                    "Ax120Rust | CPU {} ({:.0}%) GPU {} ({:.0}%)",
                    cpu_s, r.sensors.cpu_load_pct, gpu_s, r.sensors.gpu_load_pct
                );
                update_tray_tooltip(tray_hwnd, &tip);

                if !settings_hwnd.is_null() {
                    update_settings_live_labels(settings_hwnd, &r);
                    if !preview_hwnd.is_null() {
                        InvalidateRect(preview_hwnd, ptr::null(), 0);
                    }
                }
            }
            0
        }
        WM_POWERBROADCAST => {
            if wparam as u32 == PBT_APMRESUMEAUTOMATIC || wparam as u32 == PBT_APMRESUMESUSPEND {
                UI_STATE.with(|cell| {
                    if let Some(rt) = cell.borrow().as_ref() {
                        rt.controller.request_reconnect();
                    }
                });
            }
            1
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let cfg = UI_STATE.with(|cell| cell.borrow().as_ref().map(|rt| rt.controller.settings()));
    let Some(cfg) = cfg else { return };
    let tr = cfg.language.strings();

    let menu = CreatePopupMenu();
    let sub_metric = CreatePopupMenu();
    let sub_mode = CreatePopupMenu();
    let sub_lang = CreatePopupMenu();

    let append = |m, flags, id, text: &str| {
        let w = to_wide(text);
        AppendMenuW(m, flags, id, w.as_ptr());
    };

    append(menu, MF_STRING, IDM_OPEN, tr.tray_open);
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    append(
        menu,
        MF_STRING
            | if cfg.global_on {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            },
        IDM_POWER,
        tr.tray_display_on,
    );

    for (i, label) in tr.tray_metrics.iter().enumerate() {
        let checked = !cfg.auto_rotate && (cfg.selected_metric as usize) == i;
        append(
            sub_metric,
            MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED },
            IDM_METRIC_BASE + i,
            label,
        );
    }
    AppendMenuW(sub_metric, MF_SEPARATOR, 0, ptr::null());
    append(
        sub_metric,
        MF_STRING
            | if cfg.auto_rotate {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            },
        IDM_AUTOROTATE,
        tr.tray_carousel,
    );
    append(menu, MF_POPUP, sub_metric as usize, tr.tray_metric_menu);

    for (i, label) in tr.modes.iter().enumerate() {
        let checked = !cfg.test_mode && (cfg.mode as usize) == i;
        append(
            sub_mode,
            MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED },
            IDM_MODE_BASE + i,
            label,
        );
    }
    append(menu, MF_POPUP, sub_mode as usize, tr.tray_mode_menu);

    append(
        menu,
        MF_STRING
            | if cfg.linked_style == LinkedColorStyle::TrccBands {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            },
        IDM_LINKED_BANDS,
        tr.tray_linked_bands,
    );
    append(
        menu,
        MF_STRING
            | if cfg.use_fahrenheit {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            },
        IDM_FAHRENHEIT,
        tr.tray_fahrenheit,
    );

    for (i, lang) in Language::ALL.iter().enumerate() {
        append(
            sub_lang,
            MF_STRING
                | if cfg.language == *lang {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                },
            IDM_LANG_BASE + i,
            lang.native_name(),
        );
    }
    append(menu, MF_POPUP, sub_lang as usize, tr.tray_language_menu);

    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    append(menu, MF_STRING, IDM_EXIT, tr.tray_exit);

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    TrackPopupMenu(
        menu,
        TPM_LEFTALIGN | TPM_BOTTOMALIGN,
        pt.x,
        pt.y,
        0,
        hwnd,
        ptr::null(),
    );
    DestroyMenu(menu);
}

unsafe fn handle_tray_menu_command(id: usize) {
    match id {
        IDM_OPEN => open_or_focus_settings(),
        IDM_EXIT => PostQuitMessage(0),
        _ => {
            mutate_settings(true, |cfg| match id {
                IDM_POWER => cfg.global_on = !cfg.global_on,
                IDM_AUTOROTATE => cfg.auto_rotate = !cfg.auto_rotate,
                IDM_LINKED_BANDS => {
                    cfg.linked_style = if cfg.linked_style == LinkedColorStyle::TrccBands {
                        LinkedColorStyle::SmoothGradient
                    } else {
                        LinkedColorStyle::TrccBands
                    };
                }
                IDM_FAHRENHEIT => cfg.use_fahrenheit = !cfg.use_fahrenheit,
                x if (IDM_METRIC_BASE..IDM_METRIC_BASE + 4).contains(&x) => {
                    cfg.selected_metric = DisplayMetric::from_index(x - IDM_METRIC_BASE);
                    cfg.auto_rotate = false;
                }
                x if (IDM_MODE_BASE..IDM_MODE_BASE + 6).contains(&x) => {
                    cfg.mode = LedMode::from_index(x - IDM_MODE_BASE);
                    cfg.test_mode = false;
                }
                x if (IDM_LANG_BASE..IDM_LANG_BASE + Language::ALL.len()).contains(&x) => {
                    cfg.language = Language::from_index(x - IDM_LANG_BASE);
                }
                _ => {}
            });
            refresh_settings_window_if_open();
        }
    }
}

fn mutate_settings<F: FnOnce(&mut AppSettings)>(save: bool, f: F) {
    UI_STATE.with(|cell| {
        if let Some(rt) = cell.borrow().as_ref() {
            let mut cfg = rt.controller.settings();
            f(&mut cfg);
            rt.controller.update_settings(cfg, save);
        }
    });
}

unsafe fn open_or_focus_settings() {
    let existing = UI_STATE.with(|cell| cell.borrow().as_ref().map(|rt| rt.settings_hwnd));
    if let Some(hwnd) = existing {
        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
            return;
        }
    }

    let hinstance = GetModuleHandleW(ptr::null());
    let cls = to_wide("Ax120RustSettingsWnd");
    let tr = UI_STATE
        .with(|c| {
            c.borrow()
                .as_ref()
                .map(|r| r.controller.settings().language)
        })
        .unwrap_or_default()
        .strings();
    let title = to_wide(tr.window_title);

    let hwnd = CreateWindowExW(
        0,
        cls.as_ptr(),
        title.as_ptr(),
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        594,
        805,
        ptr::null_mut(),
        ptr::null_mut(),
        hinstance,
        ptr::null(),
    );

    if hwnd.is_null() {
        return;
    }

    let (icon_big, icon_small) = UI_STATE.with(|cell| {
        let b = cell.borrow();
        let Some(rt) = b.as_ref() else {
            return (ptr::null_mut(), ptr::null_mut());
        };
        (rt.app_icon_big, rt.app_icon_small)
    });
    if !icon_big.is_null() {
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icon_big as isize);
    }
    if !icon_small.is_null() {
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon_small as isize);
    }

    let dark: i32 = 1;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &dark as *const _ as *const _,
        size_of::<i32>() as u32,
    );

    let conflict = startup::find_conflicting_process();
    let startup_on = startup::is_startup_enabled();
    UI_STATE.with(|cell| {
        if let Some(rt) = cell.borrow_mut().as_mut() {
            rt.settings_hwnd = hwnd;
            rt.conflict_name = conflict;
            rt.startup_cached = startup_on;
            rt.controller.set_preview_active(true);
        }
    });

    build_settings_controls(hwnd);
    sync_controls_from_settings(hwnd);
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
}

unsafe fn refresh_settings_window_if_open() {
    let hwnd = UI_STATE.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|rt| rt.settings_hwnd)
            .unwrap_or(ptr::null_mut())
    });
    if !hwnd.is_null() {
        sync_controls_from_settings(hwnd);
    }
}

unsafe fn build_settings_controls(hwnd: HWND) {
    let (hinst, font_normal, font_bold, font_mono) = UI_STATE.with(|cell| {
        let b = cell.borrow();
        let rt = b.as_ref().unwrap();
        (
            GetModuleHandleW(ptr::null()),
            rt.font_normal,
            rt.font_bold,
            rt.font_mono,
        )
    });

    let mk_label = |id: i32, text: &str, x, y, w, h, font: HFONT| {
        let cls = to_wide("STATIC");
        let t = to_wide(text);
        let c = CreateWindowExW(
            0,
            cls.as_ptr(),
            t.as_ptr(),
            WS_CHILD | WS_VISIBLE | SS_NOPREFIX,
            x,
            y,
            w,
            h,
            hwnd,
            id as isize as _,
            hinst,
            ptr::null(),
        );
        SendMessageW(c, WM_SETFONT, font as usize, 1);
        c
    };

    let mk_btn = |id: i32, text: &str, x, y, w, h| {
        let cls = to_wide("BUTTON");
        let t = to_wide(text);
        let c = CreateWindowExW(
            0,
            cls.as_ptr(),
            t.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            x,
            y,
            w,
            h,
            hwnd,
            id as isize as _,
            hinst,
            ptr::null(),
        );
        SendMessageW(c, WM_SETFONT, font_normal as usize, 1);
        c
    };

    // Owner-drawn dark checkboxes (always crisp white text, never black-on-dark!)
    let mk_chk = |id: i32, text: &str, x, y, w, h| {
        let cls = to_wide("BUTTON");
        let t = to_wide(text);
        let c = CreateWindowExW(
            0,
            cls.as_ptr(),
            t.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            x,
            y,
            w,
            h,
            hwnd,
            id as isize as _,
            hinst,
            ptr::null(),
        );
        SendMessageW(c, WM_SETFONT, font_normal as usize, 1);
        c
    };

    let mk_edit = |id: i32, text: &str, x, y, w, h| {
        let cls = to_wide("EDIT");
        let t = to_wide(text);
        let c = CreateWindowExW(
            0,
            cls.as_ptr(),
            t.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
            x,
            y,
            w,
            h,
            hwnd,
            id as isize as _,
            hinst,
            ptr::null(),
        );
        SendMessageW(c, WM_SETFONT, font_mono as usize, 1);
        c
    };

    let mk_track = |id: i32, x, y, w, h, min: u16, max: u16| {
        let cls = to_wide("msctls_trackbar32");
        let c = CreateWindowExW(
            0,
            cls.as_ptr(),
            ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | TBS_HORZ | TBS_NOTICKS,
            x,
            y,
            w,
            h,
            hwnd,
            id as isize as _,
            hinst,
            ptr::null(),
        );
        let range = ((max as usize) << 16) | (min as usize);
        SendMessageW(c, TBM_SETRANGE, 1, range as isize);
        c
    };

    // ── 1. Preview & status ──────────────────────────────────────────
    let prev_cls = to_wide("Ax120RustPreviewCtrl");
    let preview_hwnd = CreateWindowExW(
        0,
        prev_cls.as_ptr(),
        ptr::null(),
        WS_CHILD | WS_VISIBLE,
        18,
        14,
        542,
        118,
        hwnd,
        IDC_PREVIEW as isize as _,
        hinst,
        ptr::null(),
    );
    UI_STATE.with(|cell| {
        if let Some(rt) = cell.borrow_mut().as_mut() {
            rt.preview_hwnd = preview_hwnd;
        }
    });

    mk_label(IDC_LBL_STATUS, "...", 18, 140, 270, 20, font_normal);
    mk_label(
        IDC_LBL_SENSORS,
        "CPU: --°C (--%)   GPU: --°C (--%)",
        18,
        162,
        280,
        20,
        font_mono,
    );

    mk_btn(IDC_BTN_KILL_CONFLICT, "Close TRCC", 296, 142, 92, 34);
    mk_btn(IDC_BTN_POWER, "ON", 394, 142, 76, 34);
    mk_btn(IDC_BTN_TEST, "Test LED", 476, 142, 84, 34);

    // ── 2. Display & Carousel ────────────────────────────────────────
    let mut y = 194;
    mk_label(IDC_LBL_SEC_DISPLAY, "", 18, y, 420, 20, font_bold);
    y += 24;

    for i in 0..4 {
        mk_btn(IDC_BTN_METRIC_BASE + i, "", 18 + i * 114, y, 108, 32);
    }
    mk_btn(IDC_BTN_UNIT, "°C", 478, y, 82, 32);
    y += 40;

    mk_chk(IDC_CHK_AUTOROTATE, "", 18, y, 212, 24);
    mk_edit(IDC_EDT_ROTATE_SEC, "2.0", 234, y, 56, 24);
    mk_label(IDC_LBL_SEC_UNIT, "sec", 296, y + 3, 44, 20, font_normal);
    y += 30;

    let rot_labels = ["CPU °C", "CPU %", "GPU °C", "GPU %"];
    for (i, label) in rot_labels.iter().enumerate() {
        mk_chk(
            IDC_CHK_ROT_BASE + i as i32,
            label,
            18 + i as i32 * 134,
            y,
            120,
            22,
        );
    }

    // ── 3. Lighting & Colors ─────────────────────────────────────────
    y += 36;
    mk_label(IDC_LBL_SEC_LED, "", 18, y, 440, 20, font_bold);
    y += 24;

    for i in 0..6 {
        let col = i % 3;
        let row = i / 3;
        mk_btn(
            IDC_BTN_MODE_BASE + i,
            "",
            18 + col * 182,
            y + row * 36,
            176,
            30,
        );
    }
    y += 80;

    // 8 TRCC Preset color swatches + current color + ChooseColor button
    for i in 0..8 {
        mk_btn(IDC_BTN_PRESET_BASE + i, "", 18 + i * 34, y, 28, 28);
    }
    mk_btn(IDC_BTN_CUR_COLOR, "", 302, y, 28, 28);
    mk_label(IDC_LBL_HEX, "#00FFFF", 336, y + 5, 78, 20, font_mono);
    mk_btn(IDC_BTN_PICK_COLOR, "", 432, y, 128, 28);
    y += 40;

    mk_label(IDC_LBL_BRIGHT_T, "", 18, y + 4, 84, 20, font_normal);
    mk_track(IDC_TRK_BRIGHT, 102, y, 144, 28, 0, 100);
    mk_label(IDC_LBL_BRIGHT, "65%", 250, y + 4, 44, 20, font_mono);

    mk_label(IDC_LBL_SCALE_T, "", 302, y + 4, 76, 20, font_normal);
    mk_track(IDC_TRK_SCALE, 380, y, 124, 28, 10, 100);
    mk_label(IDC_LBL_SCALE, "40%", 508, y + 4, 48, 20, font_mono);
    y += 38;

    // Dark segmented selectors for Temp Linked & Load Linked sources
    let src_labels = ["CPU", "GPU", "Auto"];
    mk_label(IDC_LBL_TEMP_SRC, "", 18, y + 4, 92, 20, font_normal);
    for (i, label) in src_labels.iter().enumerate() {
        mk_btn(
            IDC_BTN_TEMP_SRC_BASE + i as i32,
            label,
            112 + i as i32 * 52,
            y,
            48,
            26,
        );
    }

    mk_label(IDC_LBL_LOAD_SRC, "", 282, y + 4, 94, 20, font_normal);
    for (i, label) in src_labels.iter().enumerate() {
        mk_btn(
            IDC_BTN_LOAD_SRC_BASE + i as i32,
            label,
            378 + i as i32 * 62,
            y,
            58,
            26,
        );
    }
    y += 34;

    // Dark segmented selector for Linked color style
    mk_label(IDC_LBL_STYLE, "", 18, y + 4, 92, 20, font_normal);
    mk_btn(IDC_BTN_STYLE_BASE, "", 112, y, 232, 26);
    mk_btn(IDC_BTN_STYLE_BASE + 1, "", 352, y, 208, 26);

    // ── 4. Performance & System ──────────────────────────────────────
    y += 40;
    mk_label(IDC_LBL_SEC_PERF, "", 18, y, 400, 20, font_bold);
    y += 26;

    mk_label(IDC_LBL_POLL_T, "", 18, y + 3, 92, 20, font_normal);
    mk_edit(IDC_EDT_POLL_MS, "1000", 112, y, 64, 24);

    mk_label(IDC_LBL_TICK_T, "", 192, y + 3, 112, 20, font_normal);
    mk_edit(IDC_EDT_TICK_MS, "150", 306, y, 60, 24);

    mk_btn(IDC_BTN_APPLY_PERF, "", 418, y - 2, 142, 28);
    y += 34;

    mk_chk(IDC_CHK_STARTUP, "", 18, y, 260, 24);
    mk_chk(IDC_CHK_START_MIN, "", 284, y, 276, 24);
    y += 28;

    mk_chk(IDC_CHK_BLANK_EXIT, "", 18, y, 204, 24);
    mk_btn(IDC_BTN_LANG, "", 232, y - 2, 166, 28);
    mk_btn(IDC_BTN_OPEN_CFG, "", 408, y - 2, 152, 28);
}

unsafe fn sync_controls_from_settings(hwnd: HWND) {
    let (cfg, conflict) = UI_STATE.with(|cell| {
        let mut b = cell.borrow_mut();
        let rt = b.as_mut().unwrap();
        rt.loading_ui = true;
        (rt.controller.settings(), rt.conflict_name.clone())
    });

    let tr = cfg.language.strings();
    let title_w = to_wide(tr.window_title);
    SetWindowTextW(hwnd, title_w.as_ptr());

    set_text(
        hwnd,
        IDC_BTN_POWER,
        if cfg.global_on { "ON" } else { "OFF" },
    );
    set_text(hwnd, IDC_BTN_TEST, tr.test_led);
    set_text(
        hwnd,
        IDC_BTN_UNIT,
        if cfg.use_fahrenheit { "°F" } else { "°C" },
    );

    set_text(hwnd, IDC_LBL_SEC_DISPLAY, tr.sec_display);
    for (i, label) in tr.metrics.iter().enumerate() {
        set_text(hwnd, IDC_BTN_METRIC_BASE + i as i32, label);
    }
    set_text(hwnd, IDC_CHK_AUTOROTATE, tr.auto_rotate_every);
    set_text(hwnd, IDC_LBL_SEC_UNIT, tr.sec_unit);

    set_text(hwnd, IDC_LBL_SEC_LED, tr.sec_lighting);
    for (i, label) in tr.modes.iter().enumerate() {
        set_text(hwnd, IDC_BTN_MODE_BASE + i as i32, label);
    }
    set_text(hwnd, IDC_BTN_PICK_COLOR, tr.pick_color);
    set_text(hwnd, IDC_LBL_BRIGHT_T, tr.brightness);
    set_text(hwnd, IDC_LBL_SCALE_T, tr.hw_scale);
    set_text(hwnd, IDC_LBL_TEMP_SRC, tr.temp_linked_lbl);
    set_text(hwnd, IDC_LBL_LOAD_SRC, tr.load_linked_lbl);
    set_text(hwnd, IDC_BTN_TEMP_SRC_BASE + 2, tr.src_auto);
    set_text(hwnd, IDC_BTN_LOAD_SRC_BASE + 2, tr.src_auto);
    set_text(hwnd, IDC_LBL_STYLE, tr.linked_style_lbl);
    set_text(hwnd, IDC_BTN_STYLE_BASE, tr.style_trcc_bands);
    set_text(hwnd, IDC_BTN_STYLE_BASE + 1, tr.style_smooth);

    set_text(hwnd, IDC_LBL_SEC_PERF, tr.sec_perf);
    set_text(hwnd, IDC_LBL_POLL_T, tr.poll_ms);
    set_text(hwnd, IDC_LBL_TICK_T, tr.anim_tick_ms);
    set_text(hwnd, IDC_BTN_APPLY_PERF, tr.apply_timing);
    set_text(hwnd, IDC_CHK_STARTUP, tr.startup_windows);
    set_text(hwnd, IDC_CHK_START_MIN, tr.start_minimized);
    set_text(hwnd, IDC_CHK_BLANK_EXIT, tr.blank_on_exit);
    set_text(hwnd, IDC_BTN_OPEN_CFG, tr.open_settings_json);

    let lang_btn_text = if cfg.language == Language::Auto {
        format!("{} Auto ({}) ▾", tr.language_btn, cfg.language.short_code())
    } else {
        format!("{} {} ▾", tr.language_btn, cfg.language.native_name())
    };
    set_text(hwnd, IDC_BTN_LANG, &lang_btn_text);

    let kill_btn = GetDlgItem(hwnd, IDC_BTN_KILL_CONFLICT);
    if let Some(ref proc_name) = conflict {
        set_text(
            hwnd,
            IDC_BTN_KILL_CONFLICT,
            &format!("{} {}", tr.close_prefix, proc_name.trim_end_matches(".exe")),
        );
        ShowWindow(kill_btn, SW_SHOW);
    } else {
        ShowWindow(kill_btn, 0);
    }

    set_text(
        hwnd,
        IDC_EDT_ROTATE_SEC,
        &format!("{:.1}", cfg.rotate_interval_sec),
    );
    set_text(
        hwnd,
        IDC_LBL_HEX,
        &format!("#{:02X}{:02X}{:02X}", cfg.color_r, cfg.color_g, cfg.color_b),
    );

    SendMessageW(
        GetDlgItem(hwnd, IDC_TRK_BRIGHT),
        TBM_SETPOS,
        1,
        cfg.brightness as isize,
    );
    set_text(hwnd, IDC_LBL_BRIGHT, &format!("{}%", cfg.brightness));

    let scale_pct = (cfg.color_scale * 100.0).round() as isize;
    SendMessageW(GetDlgItem(hwnd, IDC_TRK_SCALE), TBM_SETPOS, 1, scale_pct);
    set_text(hwnd, IDC_LBL_SCALE, &format!("{}%", scale_pct));

    set_text(hwnd, IDC_EDT_POLL_MS, &cfg.sensor_poll_ms.to_string());
    set_text(hwnd, IDC_EDT_TICK_MS, &cfg.animation_tick_ms.to_string());

    let render_opt = UI_STATE.with(|cell| {
        if let Some(rt) = cell.borrow_mut().as_mut() {
            rt.loading_ui = false;
            Some(rt.controller.render_state())
        } else {
            None
        }
    });
    if let Some(render) = render_opt {
        update_settings_live_labels(hwnd, &render);
    }

    // CRITICAL: RDW_ALLCHILDREN forces every child BS_OWNERDRAW button & checkbox to repaint
    // even when the parent window has WS_CLIPCHILDREN!
    RedrawWindow(
        hwnd,
        ptr::null(),
        ptr::null_mut(),
        RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
    );
}

unsafe fn update_settings_live_labels(hwnd: HWND, r: &RenderState) {
    let (use_f, lang, conflict) = UI_STATE.with(|cell| {
        let b = cell.borrow();
        let Some(rt) = b.as_ref() else {
            return (false, Language::Auto, None);
        };
        let s = rt.controller.settings();
        (s.use_fahrenheit, s.language, rt.conflict_name.clone())
    });
    let tr = lang.strings();

    let status = if let Some(proc_name) = conflict {
        format!("{} {}", tr.conflict_prefix, proc_name)
    } else if r.device_status.is_empty() {
        tr.connecting.to_string()
    } else {
        r.device_status.clone()
    };
    set_text(hwnd, IDC_LBL_STATUS, &status);

    let unit = if use_f { "°F" } else { "°C" };
    let cpu_t = if use_f {
        r.sensors.cpu_temp_c * 9.0 / 5.0 + 32.0
    } else {
        r.sensors.cpu_temp_c
    };
    let gpu_t = if use_f {
        r.sensors.gpu_temp_c * 9.0 / 5.0 + 32.0
    } else {
        r.sensors.gpu_temp_c
    };

    let cpu_str = if r.sensors.has_cpu_temp {
        format!("{:.0}{}", cpu_t, unit)
    } else {
        "--(Admin)".to_string()
    };
    let gpu_str = if r.sensors.has_gpu_temp {
        format!("{:.0}{}", gpu_t, unit)
    } else {
        "--".to_string()
    };
    set_text(
        hwnd,
        IDC_LBL_SENSORS,
        &format!(
            "CPU: {} ({:.0}%)   GPU: {} ({:.0}%)",
            cpu_str, r.sensors.cpu_load_pct, gpu_str, r.sensors.gpu_load_pct
        ),
    );
}

unsafe fn set_text(hwnd: HWND, id: i32, text: &str) {
    let ctrl = GetDlgItem(hwnd, id);
    if !ctrl.is_null() {
        let w = to_wide(text);
        SetWindowTextW(ctrl, w.as_ptr());
    }
}

unsafe fn get_text(hwnd: HWND, id: i32) -> String {
    let ctrl = GetDlgItem(hwnd, id);
    if ctrl.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 64];
    let n = GetWindowTextW(ctrl, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn is_owner_checkbox(id: i32) -> bool {
    matches!(
        id,
        IDC_CHK_AUTOROTATE | IDC_CHK_STARTUP | IDC_CHK_START_MIN | IDC_CHK_BLANK_EXIT
    ) || (IDC_CHK_ROT_BASE..IDC_CHK_ROT_BASE + 4).contains(&id)
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = wparam as HDC;
            let ctrl_hwnd = lparam as HWND;
            let (brush, text_col) = UI_STATE.with(|cell| {
                let b = cell.borrow();
                let Some(rt) = b.as_ref() else {
                    return (ptr::null_mut(), COL_TEXT);
                };
                let mut col = COL_TEXT;
                if !rt.settings_hwnd.is_null()
                    && ctrl_hwnd == GetDlgItem(rt.settings_hwnd, IDC_LBL_STATUS)
                {
                    let r = rt.controller.render_state();
                    col = if rt.conflict_name.is_some() {
                        COL_ORANGE
                    } else if r.is_connected {
                        COL_GREEN
                    } else {
                        COL_MUTED
                    };
                }
                (rt.brush_bg, col)
            });
            SetTextColor(hdc, text_col);
            SetBkColor(hdc, COL_BG);
            brush as LRESULT
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let hdc = wparam as HDC;
            let brush = UI_STATE.with(|cell| {
                cell.borrow()
                    .as_ref()
                    .map(|rt| rt.brush_edit)
                    .unwrap_or(ptr::null_mut())
            });
            SetTextColor(hdc, COL_TEXT);
            SetBkColor(hdc, COL_BTN);
            brush as LRESULT
        }
        WM_DRAWITEM => {
            let dis = &*(lparam as *const DRAWITEMSTRUCT);
            if is_owner_checkbox(dis.CtlID as i32) {
                draw_owner_checkbox(dis);
            } else {
                draw_owner_button(dis);
            }
            1
        }
        WM_HSCROLL => {
            let loading =
                UI_STATE.with(|c| c.borrow().as_ref().map(|r| r.loading_ui).unwrap_or(true));
            if !loading {
                let b = SendMessageW(GetDlgItem(hwnd, IDC_TRK_BRIGHT), TBM_GETPOS, 0, 0)
                    .clamp(0, 100) as u8;
                let sc = SendMessageW(GetDlgItem(hwnd, IDC_TRK_SCALE), TBM_GETPOS, 0, 0)
                    .clamp(10, 100) as f64
                    / 100.0;
                set_text(hwnd, IDC_LBL_BRIGHT, &format!("{}%", b));
                set_text(hwnd, IDC_LBL_SCALE, &format!("{:.0}%", sc * 100.0));
                mutate_settings(true, |cfg| {
                    cfg.brightness = b;
                    cfg.color_scale = sc;
                });
            }
            0
        }
        WM_COMMAND => {
            let loading =
                UI_STATE.with(|c| c.borrow().as_ref().map(|r| r.loading_ui).unwrap_or(true));
            if loading {
                return 0;
            }
            let id = (wparam & 0xFFFF) as i32;
            handle_settings_command(hwnd, id);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            UI_STATE.with(|cell| {
                if let Some(rt) = cell.borrow_mut().as_mut() {
                    rt.settings_hwnd = ptr::null_mut();
                    rt.preview_hwnd = ptr::null_mut();
                    rt.controller.set_preview_active(false);
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn handle_settings_command(hwnd: HWND, id: i32) {
    match id {
        IDC_BTN_POWER => {
            mutate_settings(true, |cfg| cfg.global_on = !cfg.global_on);
            sync_controls_from_settings(hwnd);
        }
        IDC_BTN_TEST => {
            mutate_settings(false, |cfg| cfg.test_mode = !cfg.test_mode);
            sync_controls_from_settings(hwnd);
        }
        IDC_BTN_KILL_CONFLICT => {
            startup::kill_conflicting_processes();
            let conflict = startup::find_conflicting_process();
            UI_STATE.with(|cell| {
                if let Some(rt) = cell.borrow_mut().as_mut() {
                    rt.conflict_name = conflict;
                    rt.controller.request_reconnect();
                }
            });
            sync_controls_from_settings(hwnd);
        }
        x if (IDC_BTN_METRIC_BASE..IDC_BTN_METRIC_BASE + 4).contains(&x) => {
            let idx = (x - IDC_BTN_METRIC_BASE) as usize;
            mutate_settings(true, |cfg| {
                cfg.selected_metric = DisplayMetric::from_index(idx);
                cfg.auto_rotate = false;
            });
            sync_controls_from_settings(hwnd);
        }
        IDC_BTN_UNIT => {
            mutate_settings(true, |cfg| cfg.use_fahrenheit = !cfg.use_fahrenheit);
            sync_controls_from_settings(hwnd);
        }
        IDC_CHK_AUTOROTATE => {
            let sec = get_text(hwnd, IDC_EDT_ROTATE_SEC)
                .replace(',', ".")
                .parse::<f64>()
                .unwrap_or(2.0);
            mutate_settings(true, |cfg| {
                cfg.auto_rotate = !cfg.auto_rotate;
                cfg.rotate_interval_sec = sec;
            });
            sync_controls_from_settings(hwnd);
        }
        x if (IDC_CHK_ROT_BASE..IDC_CHK_ROT_BASE + 4).contains(&x) => {
            let idx = (x - IDC_CHK_ROT_BASE) as usize;
            mutate_settings(true, |cfg| {
                cfg.rotate_metrics[idx] = !cfg.rotate_metrics[idx];
                if !cfg.rotate_metrics.iter().any(|&v| v) {
                    cfg.rotate_metrics[idx] = true;
                }
            });
            sync_controls_from_settings(hwnd);
        }
        x if (IDC_BTN_MODE_BASE..IDC_BTN_MODE_BASE + 6).contains(&x) => {
            let idx = (x - IDC_BTN_MODE_BASE) as usize;
            mutate_settings(true, |cfg| {
                cfg.mode = LedMode::from_index(idx);
                cfg.test_mode = false;
            });
            sync_controls_from_settings(hwnd);
        }
        x if (IDC_BTN_PRESET_BASE..IDC_BTN_PRESET_BASE + 8).contains(&x) => {
            let c = PRESET_COLORS[(x - IDC_BTN_PRESET_BASE) as usize];
            mutate_settings(true, |cfg| {
                cfg.set_color(c);
                if !matches!(cfg.mode, LedMode::Static | LedMode::Breathing) {
                    cfg.mode = LedMode::Static;
                }
                cfg.test_mode = false;
            });
            sync_controls_from_settings(hwnd);
        }
        IDC_BTN_PICK_COLOR | IDC_BTN_CUR_COLOR => {
            let cur = UI_STATE.with(|c| {
                let b = c.borrow();
                let rt = b.as_ref().unwrap();
                let s = rt.controller.settings();
                rgb(s.color_r, s.color_g, s.color_b)
            });
            let mut cust = UI_STATE.with(|c| c.borrow().as_ref().unwrap().custom_colors);
            let mut cc: CHOOSECOLORW = std::mem::zeroed();
            cc.lStructSize = size_of::<CHOOSECOLORW>() as u32;
            cc.hwndOwner = hwnd;
            cc.rgbResult = cur;
            cc.lpCustColors = cust.as_mut_ptr();
            cc.Flags = CC_FULLOPEN | CC_RGBINIT;
            if ChooseColorW(&mut cc) != 0 {
                UI_STATE.with(|c| {
                    if let Some(rt) = c.borrow_mut().as_mut() {
                        rt.custom_colors = cust;
                    }
                });
                let picked = RgbColor::new(
                    (cc.rgbResult & 0xFF) as u8,
                    ((cc.rgbResult >> 8) & 0xFF) as u8,
                    ((cc.rgbResult >> 16) & 0xFF) as u8,
                );
                mutate_settings(true, |cfg| {
                    cfg.set_color(picked);
                    if !matches!(cfg.mode, LedMode::Static | LedMode::Breathing) {
                        cfg.mode = LedMode::Static;
                    }
                    cfg.test_mode = false;
                });
                sync_controls_from_settings(hwnd);
            }
        }
        x if (IDC_BTN_TEMP_SRC_BASE..IDC_BTN_TEMP_SRC_BASE + 3).contains(&x) => {
            let idx = (x - IDC_BTN_TEMP_SRC_BASE) as usize;
            mutate_settings(true, |cfg| {
                cfg.temp_color_source = SensorLinkSource::from_index(idx);
            });
            sync_controls_from_settings(hwnd);
        }
        x if (IDC_BTN_LOAD_SRC_BASE..IDC_BTN_LOAD_SRC_BASE + 3).contains(&x) => {
            let idx = (x - IDC_BTN_LOAD_SRC_BASE) as usize;
            mutate_settings(true, |cfg| {
                cfg.load_color_source = SensorLinkSource::from_index(idx);
            });
            sync_controls_from_settings(hwnd);
        }
        x if (IDC_BTN_STYLE_BASE..IDC_BTN_STYLE_BASE + 2).contains(&x) => {
            let idx = (x - IDC_BTN_STYLE_BASE) as usize;
            mutate_settings(true, |cfg| {
                cfg.linked_style = LinkedColorStyle::from_index(idx);
            });
            sync_controls_from_settings(hwnd);
        }
        IDC_BTN_APPLY_PERF => {
            let sec = get_text(hwnd, IDC_EDT_ROTATE_SEC)
                .replace(',', ".")
                .parse::<f64>()
                .unwrap_or(2.0);
            let poll = get_text(hwnd, IDC_EDT_POLL_MS)
                .parse::<u32>()
                .unwrap_or(1000);
            let tick = get_text(hwnd, IDC_EDT_TICK_MS)
                .parse::<u32>()
                .unwrap_or(150);
            mutate_settings(true, |cfg| {
                cfg.rotate_interval_sec = sec;
                cfg.sensor_poll_ms = poll;
                cfg.animation_tick_ms = tick;
            });
            sync_controls_from_settings(hwnd);
        }
        IDC_CHK_STARTUP => {
            let cur = UI_STATE.with(|c| {
                c.borrow()
                    .as_ref()
                    .map(|r| r.startup_cached)
                    .unwrap_or(false)
            });
            let _ = startup::set_startup_enabled(!cur);
            let now_on = startup::is_startup_enabled();
            UI_STATE.with(|c| {
                if let Some(rt) = c.borrow_mut().as_mut() {
                    rt.startup_cached = now_on;
                }
            });
            sync_controls_from_settings(hwnd);
        }
        IDC_CHK_START_MIN => {
            mutate_settings(true, |cfg| cfg.start_minimized = !cfg.start_minimized);
            sync_controls_from_settings(hwnd);
        }
        IDC_CHK_BLANK_EXIT => {
            mutate_settings(true, |cfg| cfg.turn_off_on_exit = !cfg.turn_off_on_exit);
            sync_controls_from_settings(hwnd);
        }
        IDC_BTN_LANG => {
            let cur_lang = UI_STATE
                .with(|c| {
                    c.borrow()
                        .as_ref()
                        .map(|r| r.controller.settings().language)
                })
                .unwrap_or_default();
            let menu = CreatePopupMenu();
            for (i, lang) in Language::ALL.iter().enumerate() {
                let w = to_wide(lang.native_name());
                let flags = MF_STRING
                    | if cur_lang == *lang {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    };
                AppendMenuW(menu, flags, i + 1, w.as_ptr());
            }
            let btn = GetDlgItem(hwnd, IDC_BTN_LANG);
            let mut rc: RECT = std::mem::zeroed();
            GetWindowRect(btn, &mut rc);
            let picked = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD,
                rc.left,
                rc.bottom,
                0,
                hwnd,
                ptr::null(),
            );
            DestroyMenu(menu);
            if picked > 0 {
                let new_lang = Language::from_index((picked - 1) as usize);
                mutate_settings(true, |cfg| cfg.language = new_lang);
                sync_controls_from_settings(hwnd);
            }
        }
        IDC_BTN_OPEN_CFG => {
            UI_STATE.with(|c| {
                if let Some(rt) = c.borrow().as_ref() {
                    rt.controller.settings().save();
                }
            });
            let path = AppSettings::settings_path();
            let _ = Command::new("explorer.exe")
                .arg(format!("/select,\"{}\"", path.display()))
                .creation_flags(0x0800_0000)
                .spawn();
        }
        _ => {}
    }
}

unsafe fn draw_owner_checkbox(dis: &DRAWITEMSTRUCT) {
    let id = dis.CtlID as i32;
    let (cfg, startup_on) = UI_STATE.with(|c| {
        let b = c.borrow();
        let Some(rt) = b.as_ref() else {
            return (None, false);
        };
        (Some(rt.controller.settings()), rt.startup_cached)
    });
    let Some(cfg) = cfg else { return };

    let (checked, dimmed) = match id {
        IDC_CHK_AUTOROTATE => (cfg.auto_rotate, false),
        IDC_CHK_STARTUP => (startup_on, false),
        IDC_CHK_START_MIN => (cfg.start_minimized, false),
        IDC_CHK_BLANK_EXIT => (cfg.turn_off_on_exit, false),
        x if (IDC_CHK_ROT_BASE..IDC_CHK_ROT_BASE + 4).contains(&x) => (
            cfg.rotate_metrics[(x - IDC_CHK_ROT_BASE) as usize],
            !cfg.auto_rotate,
        ),
        _ => (false, false),
    };

    // Paint clean dark background
    let bg_br = CreateSolidBrush(COL_BG);
    FillRect(dis.hDC, &dis.rcItem, bg_br);
    DeleteObject(bg_br);

    // Checkbox square (16x16 vertically centered)
    let box_sz = 16;
    let top = dis.rcItem.top + ((dis.rcItem.bottom - dis.rcItem.top) - box_sz) / 2;
    let box_rc = RECT {
        left: dis.rcItem.left + 1,
        top,
        right: dis.rcItem.left + 1 + box_sz,
        bottom: top + box_sz,
    };

    let fill_col = if checked {
        if dimmed {
            rgb(35, 95, 130)
        } else {
            COL_ACCENT
        }
    } else {
        COL_CHECK_BG
    };
    let fill_br = CreateSolidBrush(fill_col);
    FillRect(dis.hDC, &box_rc, fill_br);
    DeleteObject(fill_br);

    let border_br = CreateSolidBrush(if checked { fill_col } else { COL_BORDER });
    FrameRect(dis.hDC, &box_rc, border_br);
    DeleteObject(border_br);

    if checked {
        let pen = CreatePen(PS_SOLID, 2, rgb(12, 14, 18));
        let old_p = SelectObject(dis.hDC, pen);
        MoveToEx(dis.hDC, box_rc.left + 3, box_rc.top + 8, ptr::null_mut());
        LineTo(dis.hDC, box_rc.left + 6, box_rc.top + 12);
        LineTo(dis.hDC, box_rc.left + 13, box_rc.top + 4);
        SelectObject(dis.hDC, old_p);
        DeleteObject(pen);
    }

    // Label text (crisp light text on dark background!)
    let mut buf = [0u16; 96];
    let len = GetWindowTextW(dis.hwndItem, buf.as_mut_ptr(), buf.len() as i32);
    if len > 0 {
        let mut text_rc = RECT {
            left: box_rc.right + 7,
            top: dis.rcItem.top,
            right: dis.rcItem.right,
            bottom: dis.rcItem.bottom,
        };
        SetBkMode(dis.hDC, TRANSPARENT as i32);
        SetTextColor(dis.hDC, if dimmed { COL_MUTED } else { COL_TEXT });
        DrawTextW(
            dis.hDC,
            buf.as_ptr(),
            len,
            &mut text_rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }
}

unsafe fn draw_owner_button(dis: &DRAWITEMSTRUCT) {
    let id = dis.CtlID as i32;
    let cfg = UI_STATE.with(|c| c.borrow().as_ref().map(|r| r.controller.settings()));
    let Some(cfg) = cfg else { return };

    let mut bg = COL_BTN;
    let mut fg = COL_TEXT;
    let mut is_swatch = false;

    if (IDC_BTN_PRESET_BASE..IDC_BTN_PRESET_BASE + 8).contains(&id) {
        let p = PRESET_COLORS[(id - IDC_BTN_PRESET_BASE) as usize];
        bg = rgb(p.r, p.g, p.b);
        is_swatch = true;
    } else if id == IDC_BTN_CUR_COLOR {
        bg = rgb(cfg.color_r, cfg.color_g, cfg.color_b);
        is_swatch = true;
    } else if id == IDC_BTN_POWER {
        bg = if cfg.global_on { COL_GREEN } else { COL_RED };
        fg = rgb(255, 255, 255);
    } else if id == IDC_BTN_TEST {
        if cfg.test_mode {
            bg = COL_ACCENT;
            fg = rgb(10, 12, 16);
        }
    } else if id == IDC_BTN_KILL_CONFLICT {
        bg = COL_ORANGE;
        fg = rgb(255, 255, 255);
    } else if (IDC_BTN_METRIC_BASE..IDC_BTN_METRIC_BASE + 4).contains(&id) {
        let idx = (id - IDC_BTN_METRIC_BASE) as usize;
        if !cfg.auto_rotate && (cfg.selected_metric as usize) == idx {
            bg = COL_ACCENT;
            fg = rgb(10, 12, 16);
        }
    } else if (IDC_BTN_MODE_BASE..IDC_BTN_MODE_BASE + 6).contains(&id) {
        let idx = (id - IDC_BTN_MODE_BASE) as usize;
        if !cfg.test_mode && (cfg.mode as usize) == idx {
            bg = COL_ACCENT;
            fg = rgb(10, 12, 16);
        }
    } else if (IDC_BTN_TEMP_SRC_BASE..IDC_BTN_TEMP_SRC_BASE + 3).contains(&id) {
        let idx = (id - IDC_BTN_TEMP_SRC_BASE) as usize;
        if (cfg.temp_color_source as usize) == idx {
            bg = COL_ACCENT;
            fg = rgb(10, 12, 16);
        }
    } else if (IDC_BTN_LOAD_SRC_BASE..IDC_BTN_LOAD_SRC_BASE + 3).contains(&id) {
        let idx = (id - IDC_BTN_LOAD_SRC_BASE) as usize;
        if (cfg.load_color_source as usize) == idx {
            bg = COL_ACCENT;
            fg = rgb(10, 12, 16);
        }
    } else if (IDC_BTN_STYLE_BASE..IDC_BTN_STYLE_BASE + 2).contains(&id) {
        let idx = (id - IDC_BTN_STYLE_BASE) as usize;
        if (cfg.linked_style as usize) == idx {
            bg = COL_ACCENT;
            fg = rgb(10, 12, 16);
        }
    }

    if (dis.itemState & ODS_SELECTED) != 0 && !is_swatch {
        bg = COL_BTN_HOVER;
    }

    let br = CreateSolidBrush(bg);
    FillRect(dis.hDC, &dis.rcItem, br);
    DeleteObject(br);

    let border = CreateSolidBrush(COL_BORDER);
    FrameRect(dis.hDC, &dis.rcItem, border);
    DeleteObject(border);

    if !is_swatch {
        let mut buf = [0u16; 64];
        let len = GetWindowTextW(dis.hwndItem, buf.as_mut_ptr(), buf.len() as i32);
        if len > 0 {
            let mut rc = dis.rcItem;
            SetBkMode(dis.hDC, TRANSPARENT as i32);
            SetTextColor(dis.hDC, fg);
            DrawTextW(
                dis.hDC,
                buf.as_ptr(),
                len,
                &mut rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
    }
}

unsafe extern "system" fn preview_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_PAINT {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut rc);
        let w = (rc.right - rc.left).max(1);
        let h = (rc.bottom - rc.top).max(1);

        let mem_dc = CreateCompatibleDC(hdc);
        let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
        let old_bmp = SelectObject(mem_dc, mem_bmp);

        let render = UI_STATE
            .with(|c| c.borrow().as_ref().map(|r| r.controller.render_state()))
            .unwrap_or_default();

        draw_ax120_preview(mem_dc, w, h, &render);

        BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
        SelectObject(mem_dc, old_bmp);
        DeleteObject(mem_bmp);
        DeleteDC(mem_dc);
        EndPaint(hwnd, &ps);
        return 0;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn draw_ax120_preview(hdc: HDC, w: i32, h: i32, r: &RenderState) {
    let bg = CreateSolidBrush(rgb(12, 13, 18));
    let full = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };
    FillRect(hdc, &full, bg);
    DeleteObject(bg);

    let border = CreateSolidBrush(COL_BORDER);
    FrameRect(hdc, &full, border);
    DeleteObject(border);

    let led_color = |idx: usize| -> (COLORREF, bool) {
        let lit = r.global_on && idx < LED_COUNT && r.mask[idx];
        if !lit {
            return (rgb(34, 38, 46), false);
        }
        let c = r.colors[idx];
        if c.r < 20 && c.g < 20 && c.b < 20 {
            (rgb(44, 48, 58), true)
        } else {
            (rgb(c.r, c.g, c.b), true)
        }
    };

    let bar_w = (w - 60) / 2;
    for (i, bx) in [(0, 22), (1, w / 2 + 8)] {
        let (col, _) = led_color(i);
        let br = CreateSolidBrush(col);
        let brc = RECT {
            left: bx,
            top: 12,
            right: bx + bar_w,
            bottom: 16,
        };
        FillRect(hdc, &brc, br);
        DeleteObject(br);
    }

    let badge_font = create_font("Segoe UI", 17, FW_BOLD as i32);
    let old_font = SelectObject(hdc, badge_font);
    SetBkMode(hdc, TRANSPARENT as i32);
    for (label, idx, by) in [("CPU", 2, 30), ("GPU", 4, 68)] {
        let (col, lit) = led_color(idx);
        let brc = RECT {
            left: 24,
            top: by,
            right: 84,
            bottom: by + 28,
        };
        let pen = CreatePen(PS_SOLID, 1, if lit { col } else { rgb(46, 52, 64) });
        let fill = CreateSolidBrush(rgb(16, 18, 24));
        let old_p = SelectObject(hdc, pen);
        let old_b = SelectObject(hdc, fill);
        Rectangle(hdc, brc.left, brc.top, brc.right, brc.bottom);
        SelectObject(hdc, old_p);
        SelectObject(hdc, old_b);
        DeleteObject(pen);
        DeleteObject(fill);

        let mut trc = brc;
        SetTextColor(hdc, col);
        let wt = to_wide(label);
        DrawTextW(
            hdc,
            wt.as_ptr(),
            -1,
            &mut trc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    let digit_h = 74;
    let digit_w = 42;
    let gap = 14;
    let total_w = digit_w * 3 + gap * 2;
    let start_x = (w - total_w) / 2 + 8;
    let start_y = (h - digit_h) / 2 + 6;

    for (d, leds) in DIGIT_LEDS.iter().enumerate() {
        let dx = start_x + d as i32 * (digit_w + gap);
        draw_digit(hdc, leds, dx, start_y, digit_w, digit_h, &led_color);
    }

    let ux = start_x + total_w + 22;
    for (label, idx, uy) in [
        ("°C", CELSIUS_LED, 24),
        ("°F", FAHRENHEIT_LED, 52),
        ("%", PERCENT_LED, 80),
    ] {
        let (col, _) = led_color(idx);
        SetTextColor(hdc, col);
        let mut urc = RECT {
            left: ux,
            top: uy,
            right: ux + 44,
            bottom: uy + 24,
        };
        let wt = to_wide(label);
        DrawTextW(
            hdc,
            wt.as_ptr(),
            -1,
            &mut urc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
    }

    SelectObject(hdc, old_font);
    DeleteObject(badge_font);
}

unsafe fn draw_digit<F: Fn(usize) -> (COLORREF, bool)>(
    hdc: HDC,
    leds: &[usize; 7],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    led_color: &F,
) {
    let t = 7;
    let half = h / 2;
    let pad = 2;

    draw_h_seg(hdc, led_color(leds[0]).0, x + 4, y, w - 8, t);
    draw_v_seg(
        hdc,
        led_color(leds[1]).0,
        x + w - t,
        y + 4 + pad,
        t,
        half - 6 - pad,
    );
    draw_v_seg(
        hdc,
        led_color(leds[2]).0,
        x + w - t,
        y + half + pad,
        t,
        half - 6 - pad,
    );
    draw_h_seg(hdc, led_color(leds[3]).0, x + 4, y + h - t, w - 8, t);
    draw_v_seg(
        hdc,
        led_color(leds[4]).0,
        x,
        y + half + pad,
        t,
        half - 6 - pad,
    );
    draw_v_seg(hdc, led_color(leds[5]).0, x, y + 4 + pad, t, half - 6 - pad);
    draw_h_seg(hdc, led_color(leds[6]).0, x + 4, y + half - t / 2, w - 8, t);
}

unsafe fn draw_h_seg(hdc: HDC, color: COLORREF, x: i32, y: i32, w: i32, t: i32) {
    let b = t / 2;
    let pts = [
        POINT { x, y: y + b },
        POINT { x: x + b, y },
        POINT { x: x + w - b, y },
        POINT { x: x + w, y: y + b },
        POINT {
            x: x + w - b,
            y: y + t,
        },
        POINT { x: x + b, y: y + t },
    ];
    fill_poly(hdc, &pts, color);
}

unsafe fn draw_v_seg(hdc: HDC, color: COLORREF, x: i32, y: i32, t: i32, h: i32) {
    let b = t / 2;
    let pts = [
        POINT { x: x + b, y },
        POINT { x: x + t, y: y + b },
        POINT {
            x: x + t,
            y: y + h - b,
        },
        POINT { x: x + b, y: y + h },
        POINT { x, y: y + h - b },
        POINT { x, y: y + b },
    ];
    fill_poly(hdc, &pts, color);
}

unsafe fn fill_poly(hdc: HDC, pts: &[POINT; 6], color: COLORREF) {
    let pen = CreatePen(PS_SOLID, 1, color);
    let br = CreateSolidBrush(color);
    let old_p = SelectObject(hdc, pen);
    let old_b = SelectObject(hdc, br);
    Polygon(hdc, pts.as_ptr(), 6);
    SelectObject(hdc, old_p);
    SelectObject(hdc, old_b);
    DeleteObject(pen);
    DeleteObject(br);
}
