//! Per-user Windows "Start at logon" registration via `HKCU\...\Run` and `StartupApproved\Run`.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_BINARY, REG_SZ, REG_VALUE_TYPE,
};

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_APPROVED_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const VALUE_NAME: &str = "CipherClipboard";

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was returned by `RegOpenKeyExW` or `RegCreateKeyExW` and is closed once.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

fn encode_wide_nul(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn open_hkcu_subkey(subkey: &str, access: u32) -> Result<Option<RegKeyGuard>, u32> {
    let subkey_wide = encode_wide_nul(subkey);
    let mut handle: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey_wide` is NUL-terminated UTF-16 and `handle` is a valid out-pointer.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey_wide.as_ptr(),
            0,
            access,
            &raw mut handle,
        )
    };
    if status == ERROR_SUCCESS {
        Ok(Some(RegKeyGuard(handle)))
    } else if status == ERROR_FILE_NOT_FOUND {
        Ok(None)
    } else {
        Err(status)
    }
}

fn create_hkcu_subkey(subkey: &str, access: u32) -> Result<RegKeyGuard, u32> {
    let subkey_wide = encode_wide_nul(subkey);
    let mut handle: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey_wide` is NUL-terminated UTF-16; optional pointers are null.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey_wide.as_ptr(),
            0,
            std::ptr::null(),
            0,
            access,
            std::ptr::null(),
            &raw mut handle,
            std::ptr::null_mut(),
        )
    };
    if status == ERROR_SUCCESS {
        Ok(RegKeyGuard(handle))
    } else {
        Err(status)
    }
}

fn is_disabled_in_startup_approved() -> bool {
    let Ok(Some(key)) = open_hkcu_subkey(STARTUP_APPROVED_SUBKEY, KEY_QUERY_VALUE) else {
        return false;
    };
    let value_wide = encode_wide_nul(VALUE_NAME);
    let mut value_type: REG_VALUE_TYPE = 0;
    let mut buf = [0u8; 64];
    let mut buf_len = u32::try_from(buf.len()).unwrap_or(64);
    // SAFETY: `key.0` is an open registry key, `value_wide` is NUL-terminated UTF-16,
    // and `buf` has capacity `buf_len`.
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            value_wide.as_ptr(),
            std::ptr::null(),
            &raw mut value_type,
            buf.as_mut_ptr(),
            &raw mut buf_len,
        )
    };
    if status != ERROR_SUCCESS || value_type != REG_BINARY {
        return false;
    }
    let len = usize::try_from(buf_len).unwrap_or(0).min(buf.len());
    super::super::is_windows_startup_approved_disabled(&buf[..len])
}

pub(in crate::platform) fn autostart_status() -> super::super::AutostartStatus {
    let Ok(Some(key)) = open_hkcu_subkey(RUN_SUBKEY, KEY_QUERY_VALUE) else {
        return super::super::AutostartStatus::Disabled;
    };
    let value_wide = encode_wide_nul(VALUE_NAME);
    let mut value_type: REG_VALUE_TYPE = 0;
    let mut data_len: u32 = 0;
    // SAFETY: `key.0` is an open registry key, `value_wide` is NUL-terminated UTF-16,
    // and `lpdata` is null to query existence and size without reading payload bytes.
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            value_wide.as_ptr(),
            std::ptr::null(),
            &raw mut value_type,
            std::ptr::null_mut(),
            &raw mut data_len,
        )
    };
    if status != ERROR_SUCCESS {
        return super::super::AutostartStatus::Disabled;
    }
    if is_disabled_in_startup_approved() {
        super::super::AutostartStatus::DisabledByOs
    } else {
        super::super::AutostartStatus::Enabled
    }
}

pub(in crate::platform) fn set_autostart(enabled: bool) -> Result<(), String> {
    let value_wide = encode_wide_nul(VALUE_NAME);
    if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Failed to locate CipherClipboard executable: {e}"))?;
        let exe_str = exe
            .to_str()
            .ok_or_else(|| "Executable path is not valid UTF-8".to_string())?;
        let command = super::super::format_windows_run_command(exe_str)?;
        let command_wide = encode_wide_nul(&command);
        let command_bytes: Vec<u8> = command_wide
            .iter()
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        let byte_len = u32::try_from(command_bytes.len())
            .map_err(|_| "Autostart command is too long".to_string())?;

        let run_key = create_hkcu_subkey(RUN_SUBKEY, KEY_SET_VALUE).map_err(|code| {
            format!("Failed to open Windows Startup registry key (error {code})")
        })?;
        // SAFETY: `run_key.0` is an open registry key, `value_wide` is NUL-terminated UTF-16,
        // and `command_bytes` holds a NUL-terminated UTF-16LE `REG_SZ` buffer of length `byte_len`.
        let status = unsafe {
            RegSetValueExW(
                run_key.0,
                value_wide.as_ptr(),
                0,
                REG_SZ,
                command_bytes.as_ptr(),
                byte_len,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!(
                "Failed to write Windows Startup registry value (error {status})"
            ));
        }

        // Clear any Task Manager / Startup Apps disable override so the entry actually runs.
        if let Ok(Some(approved_key)) = open_hkcu_subkey(STARTUP_APPROVED_SUBKEY, KEY_SET_VALUE) {
            // SAFETY: `approved_key.0` is an open registry key and `value_wide` is NUL-terminated UTF-16.
            unsafe {
                let _ = RegDeleteValueW(approved_key.0, value_wide.as_ptr());
            }
        }
        Ok(())
    } else {
        let run_key = match open_hkcu_subkey(RUN_SUBKEY, KEY_SET_VALUE) {
            Ok(Some(key)) => key,
            Ok(None) => return Ok(()),
            Err(code) => {
                return Err(format!(
                    "Failed to open Windows Startup registry key (error {code})"
                ));
            }
        };
        // SAFETY: `run_key.0` is an open registry key and `value_wide` is NUL-terminated UTF-16.
        let status = unsafe { RegDeleteValueW(run_key.0, value_wide.as_ptr()) };
        if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(format!(
                "Failed to remove Windows Startup registry value (error {status})"
            ))
        }
    }
}
