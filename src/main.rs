#![windows_subsystem = "windows"]

use logi_tray::data::{BatteryService, DataConfig};
use logi_tray::ui::TaskbarApp;
use std::sync::Arc;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::{HSTRING, PCWSTR, w};

const SINGLE_INSTANCE_MUTEX: PCWSTR = w!("Local\\logi-tray.single-instance");

struct SingleInstance(HANDLE);

impl SingleInstance {
    fn acquire() -> Option<Self> {
        let handle = unsafe { CreateMutexW(None, false, SINGLE_INSTANCE_MUTEX) }.ok()?;
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already_exists {
            unsafe {
                let _ = CloseHandle(handle);
            }
            return None;
        }
        Some(Self(handle))
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn show_error(message: &str) {
    let text = HSTRING::from(message);
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            w!("logi-tray"),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let Some(_instance) = SingleInstance::acquire() else {
        return;
    };

    let app = match TaskbarApp::create() {
        Ok(app) => app,
        Err(error) => {
            show_error(&error);
            return;
        }
    };

    let ui_handle = app.handle();
    let service = BatteryService::start(
        DataConfig::default(),
        Arc::new(move |update| ui_handle.send_update(update)),
    );
    let refresh = service.refresh_trigger();
    app.run(move || refresh());
    service.shutdown();
}
