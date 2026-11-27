use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL,
    CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER,
    CM_NOTIFY_FILTER_0, CM_NOTIFY_FILTER_0_0, CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
    CM_Register_Notification, CM_Unregister_Notification, CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Devices::HumanInterfaceDevice::GUID_DEVINTERFACE_HID;

const CALLBACK_DONE: u32 = 0;

struct Shared {
    vendor_tag: String,
    changed: AtomicBool,
}

pub struct DeviceWatch {
    handle: HCMNOTIFICATION,
    shared: Box<Shared>,
}

impl DeviceWatch {
    pub fn start(vendor_id: u16) -> Result<Self, String> {
        let shared = Box::new(Shared {
            vendor_tag: format!("vid_{vendor_id:04x}"),
            changed: AtomicBool::new(false),
        });
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEINTERFACE,
            u: CM_NOTIFY_FILTER_0 {
                DeviceInterface: CM_NOTIFY_FILTER_0_0 {
                    ClassGuid: GUID_DEVINTERFACE_HID,
                },
            },
            ..Default::default()
        };
        let mut handle = HCMNOTIFICATION::default();
        let context: *const Shared = &*shared;
        let result = unsafe {
            CM_Register_Notification(
                &filter,
                Some(context.cast()),
                Some(on_device_change),
                &mut handle,
            )
        };
        if result != CR_SUCCESS {
            return Err(format!(
                "cannot watch HID device changes: CONFIGRET {}",
                result.0
            ));
        }
        Ok(Self { handle, shared })
    }

    pub fn take_change(&self) -> bool {
        self.shared.changed.swap(false, Ordering::AcqRel)
    }
}

impl Drop for DeviceWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = CM_Unregister_Notification(self.handle);
        }
    }
}

unsafe extern "system" fn on_device_change(
    _handle: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    data: *const CM_NOTIFY_EVENT_DATA,
    _size: u32,
) -> u32 {
    if action != CM_NOTIFY_ACTION_DEVICEINTERFACEARRIVAL
        && action != CM_NOTIFY_ACTION_DEVICEINTERFACEREMOVAL
    {
        return CALLBACK_DONE;
    }
    let shared = unsafe { &*context.cast::<Shared>() };
    let link = unsafe { symbolic_link(data) };
    if link.to_ascii_lowercase().contains(&shared.vendor_tag) {
        shared.changed.store(true, Ordering::Release);
    }
    CALLBACK_DONE
}

unsafe fn symbolic_link(data: *const CM_NOTIFY_EVENT_DATA) -> String {
    let start = unsafe { (*data).u.DeviceInterface.SymbolicLink.as_ptr() };
    let length = (0..)
        .take_while(|&offset| unsafe { *start.add(offset) } != 0)
        .count();
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(start, length) })
}
