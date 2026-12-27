use crate::segment::SensorSnapshot;
use std::ffi::c_void;
use std::ptr;
use windows_sys::Win32::Foundation::{
    CloseHandle, FreeLibrary, FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE, HMODULE,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Threading::GetSystemTimes;
use windows_sys::Win32::System::IO::DeviceIoControl;

const AMD_FAMILY17_BIN: &[u8] = include_bytes!("../assets/AMDFamily17.bin");
const F17H_M01H_THM_TCON_CUR_TMP: u64 = 0x0005_9800;
const F17H_TEMP_RANGE_SEL_MASK: u32 = 0x0008_0000;
const F17H_TEMP_TJ_SEL_MASK: u32 = 0x0003_0000;

const PAWNIO_DEVICE_TYPE: u32 = 41394u32 << 16;
const IOCTL_PIO_LOAD_BINARY: u32 = PAWNIO_DEVICE_TYPE | (0x821 << 2);
const IOCTL_PIO_EXECUTE_FN: u32 = PAWNIO_DEVICE_TYPE | (0x841 << 2);
const FN_NAME_LENGTH: usize = 32;

struct PawnIoReader {
    handle: HANDLE,
}

impl PawnIoReader {
    fn try_open() -> Option<Self> {
        unsafe {
            let dev_path: Vec<u16> = "\\\\?\\GLOBALROOT\\Device\\PawnIO\0"
                .encode_utf16()
                .collect();
            let handle = CreateFileW(
                dev_path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                ptr::null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE || handle.is_null() {
                return None;
            }

            let mut bytes_ret = 0u32;
            let loaded = DeviceIoControl(
                handle,
                IOCTL_PIO_LOAD_BINARY,
                AMD_FAMILY17_BIN.as_ptr() as *const _,
                AMD_FAMILY17_BIN.len() as u32,
                ptr::null_mut(),
                0,
                &mut bytes_ret,
                ptr::null_mut(),
            );
            if loaded == 0 {
                CloseHandle(handle);
                return None;
            }

            Some(Self { handle })
        }
    }

    fn read_ryzen_tctl_c(&self) -> Option<f64> {
        unsafe {
            let mut in_buf = [0u8; FN_NAME_LENGTH + 8];
            let name = b"ioctl_read_smn";
            in_buf[..name.len()].copy_from_slice(name);
            in_buf[FN_NAME_LENGTH..FN_NAME_LENGTH + 8]
                .copy_from_slice(&F17H_M01H_THM_TCON_CUR_TMP.to_le_bytes());

            let mut out_val = 0u64;
            let mut bytes_ret = 0u32;

            let ok = DeviceIoControl(
                self.handle,
                IOCTL_PIO_EXECUTE_FN,
                in_buf.as_ptr() as *const _,
                in_buf.len() as u32,
                &mut out_val as *mut u64 as *mut _,
                8,
                &mut bytes_ret,
                ptr::null_mut(),
            );
            if ok == 0 || bytes_ret < 4 {
                return None;
            }

            let raw = out_val as u32;
            let offset_flag = (raw & F17H_TEMP_RANGE_SEL_MASK) != 0
                || (raw & F17H_TEMP_TJ_SEL_MASK) == F17H_TEMP_TJ_SEL_MASK;

            let mut temp_c = ((raw >> 21) as f64) * 0.125;
            if offset_flag {
                temp_c -= 49.0;
            }

            if temp_c > 0.0 && temp_c < 150.0 {
                Some(temp_c)
            } else {
                None
            }
        }
    }
}

impl Drop for PawnIoReader {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}

#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

type FnNvmlInit = unsafe extern "C" fn() -> i32;
type FnNvmlShutdown = unsafe extern "C" fn() -> i32;
type FnNvmlGetHandle = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
type FnNvmlGetTemp = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
type FnNvmlGetUtil = unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32;

struct NvmlReader {
    dll: HMODULE,
    device: *mut c_void,
    fn_shutdown: FnNvmlShutdown,
    fn_get_temp: FnNvmlGetTemp,
    fn_get_util: FnNvmlGetUtil,
}

impl NvmlReader {
    fn try_open() -> Option<Self> {
        unsafe {
            let wide: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
            let dll = LoadLibraryW(wide.as_ptr());
            if dll.is_null() {
                return None;
            }

            let fn_init: FnNvmlInit =
                std::mem::transmute(GetProcAddress(dll, c"nvmlInit_v2".as_ptr().cast())?);
            let fn_shutdown: FnNvmlShutdown =
                std::mem::transmute(GetProcAddress(dll, c"nvmlShutdown".as_ptr().cast())?);
            let fn_get_handle: FnNvmlGetHandle = std::mem::transmute(GetProcAddress(
                dll,
                c"nvmlDeviceGetHandleByIndex_v2".as_ptr().cast(),
            )?);
            let fn_get_temp: FnNvmlGetTemp = std::mem::transmute(GetProcAddress(
                dll,
                c"nvmlDeviceGetTemperature".as_ptr().cast(),
            )?);
            let fn_get_util: FnNvmlGetUtil = std::mem::transmute(GetProcAddress(
                dll,
                c"nvmlDeviceGetUtilizationRates".as_ptr().cast(),
            )?);

            if fn_init() != 0 {
                FreeLibrary(dll);
                return None;
            }

            let mut device: *mut c_void = ptr::null_mut();
            if fn_get_handle(0, &mut device) != 0 || device.is_null() {
                fn_shutdown();
                FreeLibrary(dll);
                return None;
            }

            Some(Self {
                dll,
                device,
                fn_shutdown,
                fn_get_temp,
                fn_get_util,
            })
        }
    }

    fn read(&self) -> (Option<f64>, f64) {
        unsafe {
            let mut temp = 0u32;
            let has_temp = (self.fn_get_temp)(self.device, 0, &mut temp) == 0;
            let mut util = NvmlUtilization { gpu: 0, memory: 0 };
            let load = if (self.fn_get_util)(self.device, &mut util) == 0 {
                (util.gpu as f64).clamp(0.0, 100.0)
            } else {
                0.0
            };
            (if has_temp { Some(temp as f64) } else { None }, load)
        }
    }
}

impl Drop for NvmlReader {
    fn drop(&mut self) {
        unsafe {
            (self.fn_shutdown)();
            FreeLibrary(self.dll);
        }
    }
}

pub struct HardwareSensors {
    pawn: Option<PawnIoReader>,
    nvml: Option<NvmlReader>,
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    has_prev_cpu: bool,
}

// Handles are only accessed from the single worker thread
unsafe impl Send for HardwareSensors {}

impl HardwareSensors {
    pub fn new() -> Self {
        let mut s = Self {
            pawn: PawnIoReader::try_open(),
            nvml: NvmlReader::try_open(),
            prev_idle: 0,
            prev_kernel: 0,
            prev_user: 0,
            has_prev_cpu: false,
        };
        let _ = s.read_cpu_load();
        s
    }

    pub fn pawn_available(&self) -> bool {
        self.pawn.is_some()
    }

    pub fn nvml_available(&self) -> bool {
        self.nvml.is_some()
    }

    pub fn read(&mut self, need_cpu_temp: bool, need_gpu: bool) -> SensorSnapshot {
        let cpu_load_pct = self.read_cpu_load();

        let (cpu_temp_c, has_cpu_temp) = if need_cpu_temp {
            if let Some(ref pawn) = self.pawn {
                match pawn.read_ryzen_tctl_c() {
                    Some(t) => (t, true),
                    None => (0.0, false),
                }
            } else {
                (0.0, false)
            }
        } else {
            (0.0, false)
        };

        let (gpu_temp_c, has_gpu_temp, gpu_load_pct) = if need_gpu {
            if let Some(ref nvml) = self.nvml {
                let (t, l) = nvml.read();
                match t {
                    Some(v) => (v, true, l),
                    None => (0.0, false, l),
                }
            } else {
                (0.0, false, 0.0)
            }
        } else {
            (0.0, false, 0.0)
        };

        SensorSnapshot {
            cpu_temp_c,
            cpu_load_pct,
            gpu_temp_c,
            gpu_load_pct,
            has_cpu_temp,
            has_gpu_temp,
        }
    }

    fn read_cpu_load(&mut self) -> f64 {
        let mut idle = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut kernel = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let mut user = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };

        let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        if ok == 0 {
            return 0.0;
        }

        let i = ((idle.dwHighDateTime as u64) << 32) | (idle.dwLowDateTime as u64);
        let k = ((kernel.dwHighDateTime as u64) << 32) | (kernel.dwLowDateTime as u64);
        let u = ((user.dwHighDateTime as u64) << 32) | (user.dwLowDateTime as u64);

        if !self.has_prev_cpu {
            self.prev_idle = i;
            self.prev_kernel = k;
            self.prev_user = u;
            self.has_prev_cpu = true;
            return 0.0;
        }

        let di = i.wrapping_sub(self.prev_idle);
        let dk = k.wrapping_sub(self.prev_kernel);
        let du = u.wrapping_sub(self.prev_user);

        self.prev_idle = i;
        self.prev_kernel = k;
        self.prev_user = u;

        let total = dk.wrapping_add(du);
        if total == 0 {
            return 0.0;
        }

        let busy = total.saturating_sub(di) as f64 / total as f64 * 100.0;
        busy.clamp(0.0, 100.0)
    }
}
