use std::ffi::c_void;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, w};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE_NAME: PCWSTR = w!("logi-tray");
const STARTUP_APPROVED_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const STARTUP_APPROVED_SIZE: usize = 12;
const STARTUP_DISABLED_FLAG: u8 = 1;
const WIDE_CHAR_BYTES: u32 = 2;

pub struct Autostart {
    command: String,
}

fn registry_error(action: &str, status: WIN32_ERROR) -> String {
    format!(
        "cannot {action} the autostart entry: {}",
        windows::core::Error::from(status.to_hresult())
    )
}

impl Autostart {
    pub fn for_executable(executable: &Path) -> Self {
        Self {
            command: format!("\"{}\"", executable.display()),
        }
    }

    fn read_command(&self) -> Result<Option<String>, String> {
        let mut size = 0u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                VALUE_NAME,
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&mut size),
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status != ERROR_SUCCESS {
            return Err(registry_error("read", status));
        }
        let mut buffer = vec![0u16; (size / WIDE_CHAR_BYTES) as usize];
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                VALUE_NAME,
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast::<c_void>()),
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(registry_error("read", status));
        }
        let length = buffer
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(buffer.len());
        Ok(Some(String::from_utf16_lossy(&buffer[..length])))
    }

    fn disabled_in_startup_apps(&self) -> Result<bool, String> {
        let mut data = [0u8; STARTUP_APPROVED_SIZE];
        let mut size = STARTUP_APPROVED_SIZE as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                STARTUP_APPROVED_KEY,
                VALUE_NAME,
                RRF_RT_REG_BINARY,
                None,
                Some(data.as_mut_ptr().cast::<c_void>()),
                Some(&mut size),
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(false);
        }
        if status != ERROR_SUCCESS {
            return Err(registry_error("read the startup approval of", status));
        }
        Ok(size > 0 && data[0] & STARTUP_DISABLED_FLAG != 0)
    }

    pub fn is_enabled(&self) -> Result<bool, String> {
        let registered = self
            .read_command()?
            .is_some_and(|command| command.eq_ignore_ascii_case(&self.command));
        Ok(registered && !self.disabled_in_startup_apps()?)
    }

    fn clear_startup_approval(&self) -> Result<(), String> {
        let status =
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, STARTUP_APPROVED_KEY, VALUE_NAME) };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            return Err(registry_error("reset the startup approval of", status));
        }
        Ok(())
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<(), String> {
        if enabled {
            self.register()
        } else {
            self.unregister()
        }
    }

    fn register(&self) -> Result<(), String> {
        let value = HSTRING::from(self.command.as_str());
        let bytes = (value.len() as u32 + 1) * WIDE_CHAR_BYTES;
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                VALUE_NAME,
                REG_SZ.0,
                Some(value.as_ptr().cast::<c_void>()),
                bytes,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(registry_error("write", status));
        }
        self.clear_startup_approval()
    }

    fn unregister(&self) -> Result<(), String> {
        let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE_NAME) };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            return Err(registry_error("remove", status));
        }
        self.clear_startup_approval()
    }
}
