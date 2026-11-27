pub mod autostart;
pub mod layout;
mod pixel;
mod surface;
mod tray_icon;

use crate::model::{DeviceKind, DeviceState, DeviceUpdate};
use autostart::Autostart;
use layout::{ScreenRect, WidgetPlacement};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, PhysicalSize, PlatformError};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use surface::Surface;
use tray_icon::TrayIcon;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY,
    MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, FindWindowExW, FindWindowW, GWLP_USERDATA, GetClassNameW,
    GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowLongPtrW, GetWindowRect, HICON,
    HWND_TOPMOST, IMAGE_ICON, IsWindow, IsWindowVisible, KillTimer, LR_DEFAULTCOLOR, LoadImageW,
    MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU, WM_DISPLAYCHANGE, WM_LBUTTONUP,
    WM_NULL, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_OVERLAPPED, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

slint::include_modules!();

const CONTROLLER_CLASS: PCWSTR = w!("logi-tray-taskbar-controller");
const WIDGET_CLASS: PCWSTR = w!("logi-tray-taskbar-widget");
const WINDOW_TITLE: PCWSTR = w!("logi-tray");

const CONTROL_TRAY_ICON_ID: u32 = 1;
const WM_APP_TRAY: u32 = WM_APP + 1;
const WM_APP_UPDATE: u32 = WM_APP + 2;
const WM_APP_CONTEXT_MENU: u32 = WM_APP + 3;

const CMD_REFRESH: usize = 1001;
const CMD_AUTOSTART: usize = 1002;
const CMD_EXIT: usize = 1003;

const TIMER_SYNC_ID: usize = 1;
const TIMER_SYNC_MS: u32 = 250;

/// Thread-safe handle allowing the data layer to push `DeviceUpdate`s to the UI thread.
#[derive(Clone)]
pub struct UiHandle {
    hwnd_raw: isize,
    sender: Sender<DeviceUpdate>,
}

impl UiHandle {
    pub fn send_update(&self, update: DeviceUpdate) {
        if self.sender.send(update).is_ok() {
            let hwnd = HWND(self.hwnd_raw as *mut _);
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_APP_UPDATE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

struct SlintPlatform {
    window: RefCell<Option<Rc<MinimalSoftwareWindow>>>,
    started: Instant,
}

impl Platform for SlintPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        self.window
            .borrow_mut()
            .take()
            .map(|w| w as Rc<dyn WindowAdapter>)
            .ok_or_else(|| PlatformError::Other("Slint window already created".into()))
    }

    fn duration_since_start(&self) -> Duration {
        self.started.elapsed()
    }
}

struct TaskbarWidgetWindow {
    shell_tray: HWND,
    hwnd: HWND,
    surface: Surface,
    placement: WidgetPlacement,
    visible: bool,
}

impl TaskbarWidgetWindow {
    fn create(
        controller: HWND,
        shell_tray: HWND,
        placement: WidgetPlacement,
    ) -> Result<Self, String> {
        let surface = Surface::new(SIZE {
            cx: placement.width,
            cy: placement.height,
        })?;
        let instance = unsafe { GetModuleHandleW(None) }
            .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                WIDGET_CLASS,
                WINDOW_TITLE,
                WS_POPUP,
                placement.x,
                placement.y,
                placement.width,
                placement.height,
                Some(shell_tray),
                None,
                Some(instance.into()),
                None,
            )
        }
        .map_err(|e| format!("cannot create taskbar widget window: {e}"))?;

        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, controller.0 as isize);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                placement.x,
                placement.y,
                placement.width,
                placement.height,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }

        Ok(Self {
            shell_tray,
            hwnd,
            surface,
            placement,
            visible: true,
        })
    }

    fn is_alive(&self) -> bool {
        unsafe { IsWindow(Some(self.hwnd)).as_bool() && IsWindow(Some(self.shell_tray)).as_bool() }
    }

    fn set_visible(&mut self, should_show: bool) {
        if self.visible == should_show {
            return;
        }
        self.visible = should_show;
        unsafe {
            let _ = ShowWindow(
                self.hwnd,
                if should_show {
                    SW_SHOWNOACTIVATE
                } else {
                    SW_HIDE
                },
            );
        }
    }

    fn reposition(&mut self, placement: WidgetPlacement) -> Result<bool, String> {
        let size_changed =
            placement.width != self.placement.width || placement.height != self.placement.height;
        let dpi_changed = placement.dpi != self.placement.dpi;
        if size_changed {
            self.surface = Surface::new(SIZE {
                cx: placement.width,
                cy: placement.height,
            })?;
        }
        if placement != self.placement {
            self.placement = placement;
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    placement.x,
                    placement.y,
                    placement.width,
                    placement.height,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
        Ok(size_changed || dpi_changed)
    }

    fn keep_above_taskbar(&self) {
        if !self.visible {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }

    fn present(&self) {
        let dst = POINT {
            x: self.placement.x,
            y: self.placement.y,
        };
        let size = self.surface.size();
        let src = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            let _ = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&dst),
                Some(&size),
                Some(self.surface.dc()),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }
}

impl Drop for TaskbarWidgetWindow {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

struct ControlTray {
    tray: TrayIcon,
    hicon: HICON,
}

impl ControlTray {
    fn create(controller: HWND) -> Result<Self, String> {
        let dpi = unsafe { GetDpiForSystem() }.max(96);
        let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) }.max(16);
        let instance = unsafe { GetModuleHandleW(None) }
            .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
        let handle = unsafe {
            LoadImageW(
                Some(instance.into()),
                PCWSTR(1usize as *const u16),
                IMAGE_ICON,
                size,
                size,
                LR_DEFAULTCOLOR,
            )
        }
        .map_err(|e| format!("cannot load embedded app icon: {e}"))?;
        let hicon = HICON(handle.0);
        let mut tray = TrayIcon::new(controller, CONTROL_TRAY_ICON_ID, WM_APP_TRAY);
        tray.add(hicon, "logi-tray")?;
        Ok(Self { tray, hicon })
    }

    fn readd(&mut self) {
        let _ = self.tray.readd(self.hicon, "logi-tray");
    }
}

impl Drop for ControlTray {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.hicon);
        }
    }
}

struct AppState {
    controller: HWND,
    taskbar_created_msg: u32,
    slint_window: Rc<MinimalSoftwareWindow>,
    view: View,
    widget: Option<TaskbarWidgetWindow>,
    control_tray: Option<ControlTray>,
    headset: DeviceState,
    mouse: DeviceState,
    receiver: Receiver<DeviceUpdate>,
    autostart: Option<Autostart>,
    on_refresh: Box<dyn Fn()>,
}

impl AppState {
    fn drain_updates(&mut self) {
        let mut changed = false;
        while let Ok(update) = self.receiver.try_recv() {
            match update.kind {
                DeviceKind::Headset if self.headset != update.state => {
                    self.headset = update.state;
                    apply_headset(&self.view, &self.headset);
                    changed = true;
                }
                DeviceKind::Mouse if self.mouse != update.state => {
                    self.mouse = update.state;
                    apply_mouse(&self.view, &self.mouse);
                    changed = true;
                }
                _ => {}
            }
        }
        if changed {
            self.render(false);
        }
    }

    fn sync_taskbar(&mut self, force_recreate: bool) {
        let Some((shell_tray, placement)) = probe_taskbar() else {
            self.widget = None;
            return;
        };

        let should_show = is_taskbar_exposed(shell_tray, self.widget.as_ref().map(|w| w.hwnd));

        let need_create = force_recreate
            || self
                .widget
                .as_ref()
                .is_none_or(|w| !w.is_alive() || w.shell_tray != shell_tray);

        if need_create {
            self.widget = None;
            if let Ok(mut widget) =
                TaskbarWidgetWindow::create(self.controller, shell_tray, placement)
            {
                widget.set_visible(should_show);
                self.widget = Some(widget);
                self.configure_slint_size(placement);
                self.render(true);
            }
            return;
        }

        if let Some(widget) = &mut self.widget {
            widget.set_visible(should_show);
            if !should_show {
                return;
            }
            if let Ok(resized) = widget.reposition(placement) {
                if resized {
                    self.configure_slint_size(placement);
                    self.render(true);
                } else {
                    widget.keep_above_taskbar();
                }
            }
        }
    }

    fn configure_slint_size(&self, placement: WidgetPlacement) {
        self.slint_window
            .dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: placement.scale_factor(),
            });
        self.slint_window.set_size(PhysicalSize::new(
            placement.width as u32,
            placement.height as u32,
        ));
        self.slint_window.request_redraw();
    }

    fn render(&mut self, full_repaint: bool) {
        let Some(widget) = &mut self.widget else {
            return;
        };
        if full_repaint {
            self.slint_window.request_redraw();
        }
        let stride = widget.surface.stride();
        let pixels = widget.surface.pixels_mut();
        let rendered = self.slint_window.draw_if_needed(|renderer| {
            let mode = if full_repaint {
                RepaintBufferType::NewBuffer
            } else {
                RepaintBufferType::ReusedBuffer
            };
            renderer.set_repaint_buffer_type(mode);
            renderer.render(pixels, stride);
        });
        if rendered || full_repaint {
            widget.present();
        }
    }
}

/// Visual layer displaying a 1-to-1 Slint widget anchored on the Windows taskbar,
/// plus a tray icon for reliable menu/Exit access.
pub struct TaskbarApp {
    controller: HWND,
    state: Box<RefCell<AppState>>,
    handle: UiHandle,
}

impl TaskbarApp {
    pub fn create() -> Result<Self, String> {
        register_window_classes()?;
        let controller = create_controller_window()?;
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };

        let slint_window = MinimalSoftwareWindow::new(RepaintBufferType::ReusedBuffer);
        slint::platform::set_platform(Box::new(SlintPlatform {
            window: RefCell::new(Some(Rc::clone(&slint_window))),
            started: Instant::now(),
        }))
        .map_err(|e| format!("cannot install Slint platform: {e}"))?;

        let view = View::new().map_err(|e| format!("cannot create Slint view: {e}"))?;
        view.show()
            .map_err(|e| format!("cannot show Slint view: {e}"))?;

        let control_tray = ControlTray::create(controller).ok();
        let autostart = std::env::current_exe()
            .ok()
            .map(|exe| Autostart::for_executable(&exe));
        let (sender, receiver) = mpsc::channel();
        let handle = UiHandle {
            hwnd_raw: controller.0 as isize,
            sender,
        };

        let mut app_state = AppState {
            controller,
            taskbar_created_msg,
            slint_window,
            view,
            widget: None,
            control_tray,
            headset: DeviceState::default(),
            mouse: DeviceState::default(),
            receiver,
            autostart,
            on_refresh: Box::new(|| {}),
        };
        app_state.sync_taskbar(true);

        Ok(Self {
            controller,
            state: Box::new(RefCell::new(app_state)),
            handle,
        })
    }

    pub fn handle(&self) -> UiHandle {
        self.handle.clone()
    }

    pub fn run(self, on_refresh: impl Fn() + 'static) {
        self.state.borrow_mut().on_refresh = Box::new(on_refresh);
        let ptr = &*self.state as *const RefCell<AppState> as isize;
        unsafe {
            SetWindowLongPtrW(self.controller, GWLP_USERDATA, ptr);
            let _ = SetTimer(Some(self.controller), TIMER_SYNC_ID, TIMER_SYNC_MS, None);
        }

        self.state.borrow_mut().drain_updates();

        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = KillTimer(Some(self.controller), TIMER_SYNC_ID);
            SetWindowLongPtrW(self.controller, GWLP_USERDATA, 0);
            let _ = self.state.borrow().view.hide();
            self.state.borrow_mut().widget = None;
            self.state.borrow_mut().control_tray = None;
            let _ = DestroyWindow(self.controller);
        }
    }
}

fn format_status(kind: DeviceKind, state: &DeviceState) -> String {
    let default_name = match kind {
        DeviceKind::Headset => "Headset",
        DeviceKind::Mouse => "Mouse",
    };
    let name = state.device_name.as_deref().unwrap_or(default_name);
    if !state.known {
        return format!("{name}: –");
    }
    let suffix = if !state.online {
        " (Offline)"
    } else if state.charging {
        " (Charging)"
    } else {
        ""
    };
    format!("{name}: {}%{suffix}", state.percent)
}

fn show_context_menu(
    owner: HWND,
    headset: &DeviceState,
    mouse: &DeviceState,
    autostart: Option<&Autostart>,
    on_refresh: &dyn Fn(),
) {
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };

    let headset_label = HSTRING::from(format_status(DeviceKind::Headset, headset));
    let mouse_label = HSTRING::from(format_status(DeviceKind::Mouse, mouse));
    let autostart_checked = autostart.and_then(|a| a.is_enabled().ok()).unwrap_or(false);

    unsafe {
        let _ = AppendMenuW(
            menu,
            MF_STRING | MF_GRAYED,
            0,
            PCWSTR(headset_label.as_ptr()),
        );
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, PCWSTR(mouse_label.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_REFRESH, w!("Refresh now"));
        if autostart.is_some() {
            let flag = if autostart_checked {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
            let _ = AppendMenuW(
                menu,
                MF_STRING | flag,
                CMD_AUTOSTART,
                w!("Start with Windows"),
            );
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, w!("Exit"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(owner);
        let cmd = TrackPopupMenuEx(
            menu,
            (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_BOTTOMALIGN).0,
            pt.x,
            pt.y,
            owner,
            None,
        );
        let _ = PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);

        match cmd.0 as usize {
            CMD_REFRESH => on_refresh(),
            CMD_AUTOSTART => {
                if let Some(autostart) = autostart {
                    let _ = autostart.set_enabled(!autostart_checked);
                }
            }
            CMD_EXIT => PostQuitMessage(0),
            _ => {}
        }
    }
}

fn apply_headset(view: &View, state: &DeviceState) {
    view.set_headset_known(state.known);
    view.set_headset_online(state.online);
    view.set_headset_percent(i32::from(state.percent));
    view.set_headset_low(state.low);
    view.set_headset_charging(state.charging);
}

fn apply_mouse(view: &View, state: &DeviceState) {
    view.set_mouse_known(state.known);
    view.set_mouse_online(state.online);
    view.set_mouse_percent(i32::from(state.percent));
    view.set_mouse_low(state.low);
    view.set_mouse_charging(state.charging);
}

fn window_rect(hwnd: HWND) -> Option<ScreenRect> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    Some(ScreenRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    })
}

fn monitor_rect(hwnd: HWND) -> Option<ScreenRect> {
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY) };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(monitor, &mut info).as_bool() } {
        Some(ScreenRect {
            left: info.rcMonitor.left,
            top: info.rcMonitor.top,
            right: info.rcMonitor.right,
            bottom: info.rcMonitor.bottom,
        })
    } else {
        None
    }
}

fn is_desktop_shell_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    if len == 0 {
        return false;
    }
    let class = String::from_utf16_lossy(&buf[..len]);
    matches!(
        class.as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
    )
}

/// Returns false when the taskbar is hidden or covered by a fullscreen app on its monitor.
fn is_taskbar_exposed(shell_tray: HWND, own_widget: Option<HWND>) -> bool {
    if !unsafe { IsWindowVisible(shell_tray).as_bool() } {
        return false;
    }
    let fg = unsafe { GetForegroundWindow() };
    if fg.is_invalid() || fg == shell_tray || own_widget == Some(fg) || is_desktop_shell_window(fg)
    {
        return true;
    }
    if let (Some(mon), Some(fg_rect)) = (monitor_rect(shell_tray), window_rect(fg)) {
        if fg_rect.covers(mon) {
            return false;
        }
    }
    true
}

fn probe_taskbar() -> Option<(HWND, WidgetPlacement)> {
    let shell_tray = unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.ok()?;
    let tray_rect = window_rect(shell_tray)?;
    let notify_rect =
        unsafe { FindWindowExW(Some(shell_tray), None, w!("TrayNotifyWnd"), PCWSTR::null()) }
            .ok()
            .and_then(window_rect);
    let dpi = unsafe {
        let d = GetDpiForWindow(shell_tray);
        if d > 0 { d } else { GetDpiForSystem() }
    };
    let placement = layout::compute_placement(tray_rect, notify_rect, dpi);
    Some((shell_tray, placement))
}

fn register_window_classes() -> Result<(), String> {
    let instance =
        unsafe { GetModuleHandleW(None) }.map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
    let controller_wc = WNDCLASSW {
        lpfnWndProc: Some(controller_wnd_proc),
        hInstance: instance.into(),
        lpszClassName: CONTROLLER_CLASS,
        ..Default::default()
    };
    let widget_wc = WNDCLASSW {
        lpfnWndProc: Some(widget_wnd_proc),
        hInstance: instance.into(),
        lpszClassName: WIDGET_CLASS,
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&controller_wc);
        RegisterClassW(&widget_wc);
    }
    Ok(())
}

fn create_controller_window() -> Result<HWND, String> {
    let instance =
        unsafe { GetModuleHandleW(None) }.map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CONTROLLER_CLASS,
            WINDOW_TITLE,
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }
    .map_err(|e| format!("CreateWindowExW failed: {e}"))
}

unsafe extern "system" fn widget_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if matches!(msg, WM_RBUTTONUP | WM_CONTEXTMENU) {
        let controller_raw = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
        if controller_raw != 0 {
            let controller = HWND(controller_raw as *mut _);
            unsafe {
                let _ = PostMessageW(Some(controller), WM_APP_CONTEXT_MENU, WPARAM(0), LPARAM(0));
            }
            return LRESULT(0);
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe extern "system" fn controller_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const RefCell<AppState>;
    if let Some(cell) = unsafe { ptr.as_ref() } {
        if let Ok(mut state) = cell.try_borrow_mut() {
            if msg == WM_APP_UPDATE {
                state.drain_updates();
                return LRESULT(0);
            }
            if msg == WM_APP_TRAY {
                let mouse_msg = (lparam.0 & 0xFFFF) as u32;
                if matches!(mouse_msg, WM_RBUTTONUP | WM_CONTEXTMENU | WM_LBUTTONUP) {
                    show_context_menu(
                        state.controller,
                        &state.headset,
                        &state.mouse,
                        state.autostart.as_ref(),
                        &*state.on_refresh,
                    );
                }
                return LRESULT(0);
            }
            if msg == WM_APP_CONTEXT_MENU {
                show_context_menu(
                    state.controller,
                    &state.headset,
                    &state.mouse,
                    state.autostart.as_ref(),
                    &*state.on_refresh,
                );
                return LRESULT(0);
            }
            if msg == WM_TIMER && wparam.0 == TIMER_SYNC_ID {
                state.sync_taskbar(false);
                return LRESULT(0);
            }
            if matches!(msg, WM_DISPLAYCHANGE | WM_SETTINGCHANGE) {
                state.sync_taskbar(false);
                return LRESULT(0);
            }
            if state.taskbar_created_msg != 0 && msg == state.taskbar_created_msg {
                if let Some(tray) = &mut state.control_tray {
                    tray.readd();
                }
                state.sync_taskbar(true);
                return LRESULT(0);
            }
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
