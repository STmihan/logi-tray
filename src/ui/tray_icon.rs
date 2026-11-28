use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::HICON;

/// Thin RAII wrapper around a single `Shell_NotifyIconW` icon.
pub struct TrayIcon {
    hwnd: HWND,
    id: u32,
    callback_message: u32,
    added: bool,
}

impl TrayIcon {
    pub fn new(hwnd: HWND, id: u32, callback_message: u32) -> Self {
        Self {
            hwnd,
            id,
            callback_message,
            added: false,
        }
    }

    pub fn add(&mut self, icon: HICON, tooltip: &str) -> Result<(), String> {
        let data = self.build_data(icon, tooltip);
        let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &data).as_bool() };
        if !ok {
            return Err(format!(
                "Shell_NotifyIconW(NIM_ADD) failed for icon {}",
                self.id
            ));
        }
        self.added = true;
        Ok(())
    }

    pub fn readd(&mut self, icon: HICON, tooltip: &str) -> Result<(), String> {
        self.added = false;
        self.add(icon, tooltip)
    }

    fn build_data(&self, icon: HICON, tooltip: &str) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: self.id,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: self.callback_message,
            hIcon: icon,
            ..Default::default()
        };
        let max_chars = data.szTip.len() - 1;
        for (dst, unit) in data.szTip[..max_chars]
            .iter_mut()
            .zip(tooltip.encode_utf16())
        {
            *dst = unit;
        }
        data
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if !self.added {
            return;
        }
        let data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: self.id,
            ..Default::default()
        };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        }
    }
}
