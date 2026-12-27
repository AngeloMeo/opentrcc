use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::process::Command;
use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

const TASK_NAME: &str = "Ax120Rust";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn is_startup_enabled() -> bool {
    Command::new("schtasks.exe")
        .args(["/Query", "/TN", TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn set_startup_enabled(enable: bool) -> bool {
    if enable {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let exe_escaped = exe
            .to_string_lossy()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");

        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
            <Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n\
              <RegistrationInfo>\r\n\
                <Description>Ax120Rust - Ultra-lightweight Thermalright Assassin X 120 R Digital controller</Description>\r\n\
              </RegistrationInfo>\r\n\
              <Triggers><LogonTrigger><Enabled>true</Enabled></LogonTrigger></Triggers>\r\n\
              <Principals>\r\n\
                <Principal id=\"Author\">\r\n\
                  <LogonType>InteractiveToken</LogonType>\r\n\
                  <RunLevel>HighestAvailable</RunLevel>\r\n\
                </Principal>\r\n\
              </Principals>\r\n\
              <Settings>\r\n\
                <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\r\n\
                <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\r\n\
                <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\r\n\
                <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>\r\n\
                <Priority>7</Priority>\r\n\
              </Settings>\r\n\
              <Actions Context=\"Author\">\r\n\
                <Exec>\r\n\
                  <Command>{exe_escaped}</Command>\r\n\
                  <Arguments>--minimized</Arguments>\r\n\
                </Exec>\r\n\
              </Actions>\r\n\
            </Task>"
        );

        let mut utf16 = vec![0xFFu8, 0xFEu8]; // UTF-16LE BOM
        for unit in xml.encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }

        let tmp = std::env::temp_dir().join("Ax120Rust_task.xml");
        if std::fs::write(&tmp, utf16).is_err() {
            return false;
        }
        let ok = Command::new("schtasks.exe")
            .args([
                "/Create",
                "/TN",
                TASK_NAME,
                "/XML",
                &tmp.to_string_lossy(),
                "/F",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        let _ = std::fs::remove_file(&tmp);
        ok
    } else {
        Command::new("schtasks.exe")
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

/// Checks if TRCC.exe or Ax120Lite.exe is running (using native Win32 ToolHelp32, zero subprocesses).
pub fn find_conflicting_process() -> Option<String> {
    for target in ["TRCC.exe", "Ax120Lite.exe"] {
        if !find_pids_by_name(target).is_empty() {
            return Some(target.to_string());
        }
    }
    None
}

pub fn kill_conflicting_processes() {
    for target in ["TRCC.exe", "Ax120Lite.exe"] {
        for pid in find_pids_by_name(target) {
            unsafe {
                let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
                if !h.is_null() {
                    TerminateProcess(h, 0);
                    CloseHandle(h);
                }
            }
        }
    }
}

fn find_pids_by_name(target_exe: &str) -> Vec<u32> {
    let mut pids = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE || snap.is_null() {
            return pids;
        }

        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;

        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if name.eq_ignore_ascii_case(target_exe) {
                    pids.push(entry.th32ProcessID);
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    pids
}
