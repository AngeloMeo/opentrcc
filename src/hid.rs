use crate::segment::LED_COUNT;
use crate::settings::RgbColor;
use std::mem::size_of;
use std::ptr;
use std::time::{Duration, Instant};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid, HidD_GetPreparsedData,
    HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, WriteFile, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};

pub const VENDOR_ID: u16 = 0x0416;
pub const PRODUCT_ID: u16 = 0x8001;

const HID_PAYLOAD_SIZE: usize = 64;
const HEADER_SIZE: usize = 20;
pub const FRAME_SIZE: usize = HEADER_SIZE + LED_COUNT * 3; // 20 + 90 = 110 bytes
const CMD_INIT: u8 = 0x01;
const CMD_DATA: u8 = 0x02;
const MIN_FRAME_GAP: Duration = Duration::from_millis(30);
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(5);
const RECONNECT_COOLDOWN: Duration = Duration::from_millis(1500);

pub fn encode_frame(
    colors: &[RgbColor; LED_COUNT],
    mask: &[bool; LED_COUNT],
    global_on: bool,
    color_scale: f64,
    out: &mut [u8; FRAME_SIZE],
) {
    out[..HEADER_SIZE].fill(0);
    out[0] = 0xDA;
    out[1] = 0xDB;
    out[2] = 0xDC;
    out[3] = 0xDD;
    out[12] = CMD_DATA;
    let payload_len = (LED_COUNT * 3) as u16;
    out[16] = (payload_len & 0xFF) as u8;
    out[17] = (payload_len >> 8) as u8;

    let scale = color_scale.clamp(0.05, 1.0);
    let mut idx = HEADER_SIZE;
    for i in 0..LED_COUNT {
        if global_on && mask[i] {
            let c = colors[i];
            out[idx] = ((c.r as f64 * scale) as i32).clamp(0, 255) as u8;
            out[idx + 1] = ((c.g as f64 * scale) as i32).clamp(0, 255) as u8;
            out[idx + 2] = ((c.b as f64 * scale) as i32).clamp(0, 255) as u8;
        } else {
            out[idx] = 0;
            out[idx + 1] = 0;
            out[idx + 2] = 0;
        }
        idx += 3;
    }
}

pub struct HidLedDevice {
    handle: Option<HANDLE>,
    output_report_len: usize,
    report_buf: Vec<u8>,
    frame_buf: [u8; FRAME_SIZE],
    last_sent: [u8; FRAME_SIZE],
    has_last_frame: bool,
    last_write: Instant,
    last_keepalive: Instant,
    last_reconnect_try: Instant,
    status_text: String,
}

unsafe impl Send for HidLedDevice {}

impl HidLedDevice {
    pub fn new() -> Self {
        let mut frame_buf = [0u8; FRAME_SIZE];
        frame_buf[0] = 0xDA;
        frame_buf[1] = 0xDB;
        frame_buf[2] = 0xDC;
        frame_buf[3] = 0xDD;
        frame_buf[12] = CMD_DATA;
        let payload_len = (LED_COUNT * 3) as u16;
        frame_buf[16] = (payload_len & 0xFF) as u8;
        frame_buf[17] = (payload_len >> 8) as u8;

        let past = Instant::now() - Duration::from_secs(30);
        Self {
            handle: None,
            output_report_len: HID_PAYLOAD_SIZE + 1,
            report_buf: vec![0u8; HID_PAYLOAD_SIZE + 1],
            frame_buf,
            last_sent: [0u8; FRAME_SIZE],
            has_last_frame: false,
            last_write: past,
            last_keepalive: past,
            last_reconnect_try: past,
            status_text: "Ricerca dispositivo 0416:8001...".to_string(),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.handle.is_some()
    }

    pub fn status_text(&self) -> &str {
        &self.status_text
    }

    pub fn force_reconnect(&mut self) {
        self.disconnect();
        self.last_reconnect_try = Instant::now() - Duration::from_secs(30);
    }

    pub fn ensure_connected(&mut self) -> bool {
        if self.handle.is_some() {
            return true;
        }
        if self.last_reconnect_try.elapsed() < RECONNECT_COOLDOWN {
            return false;
        }
        self.last_reconnect_try = Instant::now();

        match find_and_open_hid(VENDOR_ID, PRODUCT_ID) {
            Some((handle, out_len)) => {
                self.handle = Some(handle);
                self.output_report_len = out_len.max(HID_PAYLOAD_SIZE);
                self.report_buf.resize(self.output_report_len, 0);
                self.has_last_frame = false;

                // Non-fatal cold-boot init packet (firmware answers only once per power cycle)
                self.try_send_cold_init();

                self.status_text =
                    format!("Connesso (0416:8001, report {}B)", self.output_report_len);
                true
            }
            None => {
                self.status_text = "Dispositivo 0416:8001 non trovato".to_string();
                false
            }
        }
    }

    fn try_send_cold_init(&mut self) {
        let Some(handle) = self.handle else { return };
        self.report_buf.fill(0);
        let off = if self.output_report_len > HID_PAYLOAD_SIZE {
            1
        } else {
            0
        };
        self.report_buf[off] = 0xDA;
        self.report_buf[off + 1] = 0xDB;
        self.report_buf[off + 2] = 0xDC;
        self.report_buf[off + 3] = 0xDD;
        self.report_buf[off + 12] = CMD_INIT;

        let mut written = 0u32;
        unsafe {
            let _ = WriteFile(
                handle,
                self.report_buf.as_ptr(),
                self.output_report_len as u32,
                &mut written,
                ptr::null_mut(),
            );
        }
        self.last_write = Instant::now();
    }

    pub fn send_frame(
        &mut self,
        colors: &[RgbColor; LED_COUNT],
        mask: &[bool; LED_COUNT],
        global_on: bool,
        color_scale: f64,
        force: bool,
    ) -> bool {
        if self.handle.is_none() && !self.ensure_connected() {
            return false;
        }

        encode_frame(colors, mask, global_on, color_scale, &mut self.frame_buf);

        let identical = self.has_last_frame && self.frame_buf == self.last_sent;
        if !force && identical && self.last_keepalive.elapsed() < KEEPALIVE_INTERVAL {
            return true; // Zero USB I/O when nothing changed!
        }

        let elapsed = self.last_write.elapsed();
        if elapsed < MIN_FRAME_GAP {
            std::thread::sleep(MIN_FRAME_GAP - elapsed);
        }

        if self.write_packet() {
            self.last_sent = self.frame_buf;
            self.has_last_frame = true;
            let now = Instant::now();
            self.last_write = now;
            self.last_keepalive = now;
            true
        } else {
            self.status_text = "Disconnesso (tentativo riconnessione...)".to_string();
            self.disconnect();
            false
        }
    }

    pub fn send_blank(&mut self) {
        let black = [RgbColor::BLACK; LED_COUNT];
        let off = [false; LED_COUNT];
        let _ = self.send_frame(&black, &off, false, 0.4, true);
    }

    fn write_packet(&mut self) -> bool {
        let Some(handle) = self.handle else {
            return false;
        };
        let header_off = if self.output_report_len > HID_PAYLOAD_SIZE {
            1
        } else {
            0
        };
        let mut offset = 0usize;

        while offset < FRAME_SIZE {
            self.report_buf.fill(0);
            let chunk = (FRAME_SIZE - offset).min(HID_PAYLOAD_SIZE);
            self.report_buf[header_off..header_off + chunk]
                .copy_from_slice(&self.frame_buf[offset..offset + chunk]);

            let mut written = 0u32;
            let ok = unsafe {
                WriteFile(
                    handle,
                    self.report_buf.as_ptr(),
                    self.output_report_len as u32,
                    &mut written,
                    ptr::null_mut(),
                )
            };
            if ok == 0 {
                return false;
            }
            offset += chunk;
        }
        true
    }

    fn disconnect(&mut self) {
        if let Some(h) = self.handle.take() {
            unsafe { CloseHandle(h) };
        }
        self.has_last_frame = false;
    }
}

impl Drop for HidLedDevice {
    fn drop(&mut self) {
        self.disconnect();
    }
}

fn find_and_open_hid(vid: u16, pid: u16) -> Option<(HANDLE, usize)> {
    unsafe {
        let mut hid_guid = GUID {
            data1: 0,
            data2: 0,
            data3: 0,
            data4: [0; 8],
        };
        HidD_GetHidGuid(&mut hid_guid);

        let dev_info = SetupDiGetClassDevsW(
            &hid_guid,
            ptr::null(),
            ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if dev_info == -1 || dev_info == 0 {
            return None;
        }

        let mut index = 0u32;
        let mut found: Option<(HANDLE, usize)> = None;

        loop {
            let mut iface_data = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                InterfaceClassGuid: hid_guid,
                Flags: 0,
                Reserved: 0,
            };

            if SetupDiEnumDeviceInterfaces(dev_info, ptr::null(), &hid_guid, index, &mut iface_data)
                == 0
            {
                break;
            }
            index += 1;

            let mut required_size = 0u32;
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                ptr::null_mut(),
                0,
                &mut required_size,
                ptr::null_mut(),
            );
            if required_size == 0 {
                continue;
            }

            let mut detail_buf = vec![0u8; required_size as usize];
            let detail_ptr = detail_buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            // On x64 Windows, cbSize of SP_DEVICE_INTERFACE_DETAIL_DATA_W is 8 bytes
            (*detail_ptr).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;

            if SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                detail_ptr,
                required_size,
                ptr::null_mut(),
                ptr::null_mut(),
            ) == 0
            {
                continue;
            }

            let path_ptr = &(*detail_ptr).DevicePath as *const u16;
            let handle = CreateFileW(
                path_ptr,
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                continue;
            }

            let mut attrs = HIDD_ATTRIBUTES {
                Size: size_of::<HIDD_ATTRIBUTES>() as u32,
                VendorID: 0,
                ProductID: 0,
                VersionNumber: 0,
            };
            if HidD_GetAttributes(handle, &mut attrs) != 0
                && attrs.VendorID == vid
                && attrs.ProductID == pid
            {
                let mut preparsed = 0isize;
                if HidD_GetPreparsedData(handle, &mut preparsed) != 0 {
                    let mut caps: HIDP_CAPS = std::mem::zeroed();
                    let status = HidP_GetCaps(preparsed, &mut caps);
                    HidD_FreePreparsedData(preparsed);

                    if status == HIDP_STATUS_SUCCESS
                        && (caps.OutputReportByteLength as usize) >= HID_PAYLOAD_SIZE
                    {
                        found = Some((handle, caps.OutputReportByteLength as usize));
                        break;
                    }
                }
            }

            CloseHandle(handle);
        }

        SetupDiDestroyDeviceInfoList(dev_info);
        found
    }
}
