use crate::data::WaitOutcome;
use crate::data::device_watch::DeviceWatch;
use crate::data::hidpp::{
    self, BATTERY_STATUS_GET_LEVEL, BatteryFeature, DEVICE_NAME_GET_COUNT, DEVICE_NAME_GET_NAME,
    DEVICE_NAME_GET_TYPE, DEVICE_TYPE_MOUSE, DIRECT_DEVICE_INDEX, FEATURE_BATTERY_STATUS,
    FEATURE_DEVICE_NAME, FEATURE_UNIFIED_BATTERY, PING_MARKER, RECEIVER_SLOTS, ROOT_FEATURE_INDEX,
    ROOT_GET_FEATURE, ROOT_GET_PROTOCOL_VERSION, Reply, Request, UNIFIED_BATTERY_GET_STATUS,
};
use crate::model::Battery;
use hidapi::{HidApi, HidDevice};
use std::ffi::CString;
use std::time::{Duration, Instant};

const LOGITECH_VENDOR_ID: u16 = 0x046D;
const RECEIVER_LONG_COLLECTION: (u16, u16) = (0xFF00, 0x0002);
const WIRED_LONG_COLLECTION: (u16, u16) = (0xFF43, 0x0602);
const READ_BUFFER_LEN: usize = 64;
const NO_WAIT_MS: i32 = 0;
const MIN_WAIT_MS: u128 = 1;
const NAME_PADDING: char = '\0';
const STOPPED_WHILE_SCANNING: &str = "stopped while scanning";

pub enum Heard {
    Battery(Battery),
    DevicesChanged,
    Nothing,
    Stopped,
}

pub enum MouseError {
    Silent,
    Failed(String),
}

impl From<String> for MouseError {
    fn from(error: String) -> Self {
        MouseError::Failed(error)
    }
}

enum CallError {
    Timeout,
    Device(u8),
    Io(String),
}

enum Probe {
    Silent,
    Other,
    Mouse(BatteryFeature),
}

struct Located {
    device: HidDevice,
    index: u8,
    feature: BatteryFeature,
}

pub struct MouseReader {
    api: HidApi,
    devices: DeviceWatch,
    timeout: Duration,
    listen_slice: Duration,
    located: Option<Located>,
    discovered: Option<String>,
}

impl MouseReader {
    pub fn new(timeout: Duration, listen_slice: Duration) -> Result<Self, String> {
        let api = HidApi::new().map_err(|error| format!("cannot initialize HID: {error}"))?;
        let devices = DeviceWatch::start(LOGITECH_VENDOR_ID)?;
        Ok(Self {
            api,
            devices,
            timeout,
            listen_slice,
            located: None,
            discovered: None,
        })
    }

    pub fn listen(&mut self, period: Duration, wait: &dyn Fn(Duration) -> WaitOutcome) -> Heard {
        let deadline = Instant::now() + period;
        loop {
            if self.devices.take_change() {
                return Heard::DevicesChanged;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Heard::Nothing;
            }
            let slice = left.min(self.listen_slice);
            let Some(located) = &self.located else {
                match wait(slice) {
                    WaitOutcome::Continue => continue,
                    WaitOutcome::Refresh => return Heard::Nothing,
                    WaitOutcome::Stop => return Heard::Stopped,
                }
            };
            match wait(Duration::ZERO) {
                WaitOutcome::Continue => {}
                WaitOutcome::Refresh => return Heard::Nothing,
                WaitOutcome::Stop => return Heard::Stopped,
            }
            let mut buffer = [0u8; READ_BUFFER_LEN];
            match located.device.read_timeout(&mut buffer, wait_millis(slice)) {
                Ok(read) => {
                    let event =
                        hidpp::battery_event(located.index, located.feature, &buffer[..read]);
                    if let Some(Ok(battery)) =
                        event.map(|params| hidpp::parse_battery(located.feature, params))
                    {
                        return Heard::Battery(battery);
                    }
                }
                Err(_) => {
                    self.located = None;
                    return Heard::DevicesChanged;
                }
            }
        }
    }

    pub fn forget(&mut self) {
        self.located = None;
        self.devices.take_change();
    }

    pub fn read(&mut self, keep_going: &dyn Fn() -> bool) -> Result<Battery, MouseError> {
        if let Some(located) = &self.located {
            match read_battery(located, self.timeout) {
                Ok(battery) => return Ok(battery),
                Err(_) => self.located = None,
            }
        }
        let located = self.scan(keep_going)?;
        self.discovered = device_name(&located, self.timeout);
        let battery = read_battery(&located, self.timeout);
        self.located = Some(located);
        battery
    }

    pub fn take_discovered(&mut self) -> Option<String> {
        self.discovered.take()
    }

    fn scan(&mut self, keep_going: &dyn Fn() -> bool) -> Result<Located, MouseError> {
        self.api
            .reset_devices()
            .and_then(|()| self.api.add_devices(LOGITECH_VENDOR_ID, 0))
            .map_err(|error| format!("cannot list HID devices: {error}"))?;
        let paths: Vec<CString> = self
            .api
            .device_list()
            .filter(|info| {
                let collection = (info.usage_page(), info.usage());
                collection == RECEIVER_LONG_COLLECTION || collection == WIRED_LONG_COLLECTION
            })
            .map(|info| info.path().to_owned())
            .collect();
        if paths.is_empty() {
            return Err(MouseError::Failed(
                "no Logitech HID++ receiver or device is connected".to_owned(),
            ));
        }
        let mut receivers = Vec::new();
        for path in paths {
            if !keep_going() {
                return Err(MouseError::Failed(STOPPED_WHILE_SCANNING.to_owned()));
            }
            let Ok(device) = self.api.open_path(&path) else {
                continue;
            };
            match probe(&device, DIRECT_DEVICE_INDEX, self.timeout) {
                Probe::Mouse(feature) => {
                    return Ok(Located {
                        device,
                        index: DIRECT_DEVICE_INDEX,
                        feature,
                    });
                }
                Probe::Silent => receivers.push(device),
                Probe::Other => {}
            }
        }
        for device in receivers {
            if let Some((index, feature)) = find_paired_mouse(&device, self.timeout, keep_going) {
                return Ok(Located {
                    device,
                    index,
                    feature,
                });
            }
        }
        if !keep_going() {
            return Err(MouseError::Failed(STOPPED_WHILE_SCANNING.to_owned()));
        }
        Err(MouseError::Silent)
    }
}

fn find_paired_mouse(
    device: &HidDevice,
    timeout: Duration,
    keep_going: &dyn Fn() -> bool,
) -> Option<(u8, BatteryFeature)> {
    for index in RECEIVER_SLOTS {
        if !keep_going() {
            return None;
        }
        if let Probe::Mouse(feature) = probe(device, index, timeout) {
            return Some((index, feature));
        }
    }
    None
}

fn probe(device: &HidDevice, index: u8, timeout: Duration) -> Probe {
    let version = Request {
        device_index: index,
        feature_index: ROOT_FEATURE_INDEX,
        function: ROOT_GET_PROTOCOL_VERSION,
    };
    match call(device, version, &[0, 0, PING_MARKER], timeout) {
        Err(CallError::Timeout) => return Probe::Silent,
        Ok(params) if hidpp::is_hidpp2(&params) => {}
        _ => return Probe::Other,
    }
    let is_mouse = feature_index(device, index, FEATURE_DEVICE_NAME, timeout)
        .and_then(|name| {
            let request = Request {
                device_index: index,
                feature_index: name,
                function: DEVICE_NAME_GET_TYPE,
            };
            call(device, request, &[], timeout).ok()
        })
        .is_some_and(|params| params.first() == Some(&DEVICE_TYPE_MOUSE));
    if !is_mouse {
        return Probe::Other;
    }
    let battery = feature_index(device, index, FEATURE_UNIFIED_BATTERY, timeout)
        .map(BatteryFeature::Unified)
        .or_else(|| {
            feature_index(device, index, FEATURE_BATTERY_STATUS, timeout)
                .map(BatteryFeature::Status)
        });
    battery.map_or(Probe::Other, Probe::Mouse)
}

fn feature_index(device: &HidDevice, index: u8, feature: u16, timeout: Duration) -> Option<u8> {
    let request = Request {
        device_index: index,
        feature_index: ROOT_FEATURE_INDEX,
        function: ROOT_GET_FEATURE,
    };
    call(device, request, &hidpp::feature_id_params(feature), timeout)
        .ok()
        .and_then(|params| hidpp::feature_index_from(&params))
}

fn device_name(located: &Located, timeout: Duration) -> Option<String> {
    let name_feature = feature_index(&located.device, located.index, FEATURE_DEVICE_NAME, timeout)?;
    let request = |function| Request {
        device_index: located.index,
        feature_index: name_feature,
        function,
    };
    let count = call(
        &located.device,
        request(DEVICE_NAME_GET_COUNT),
        &[],
        timeout,
    )
    .ok()?;
    let length = usize::from(count.first().copied().unwrap_or_default());
    let mut name = Vec::with_capacity(length);
    while name.len() < length {
        let chunk = call(
            &located.device,
            request(DEVICE_NAME_GET_NAME),
            &[name.len() as u8],
            timeout,
        )
        .ok()?;
        let take = chunk.len().min(length - name.len());
        name.extend_from_slice(&chunk[..take]);
    }
    let text = String::from_utf8_lossy(&name)
        .trim_end_matches(NAME_PADDING)
        .trim()
        .to_owned();
    (!text.is_empty()).then_some(text)
}

fn read_battery(located: &Located, timeout: Duration) -> Result<Battery, MouseError> {
    let function = match located.feature {
        BatteryFeature::Unified(_) => UNIFIED_BATTERY_GET_STATUS,
        BatteryFeature::Status(_) => BATTERY_STATUS_GET_LEVEL,
    };
    let request = Request {
        device_index: located.index,
        feature_index: located.feature.index(),
        function,
    };
    match call(&located.device, request, &[], timeout) {
        Ok(params) => Ok(hidpp::parse_battery(located.feature, &params)?),
        Err(CallError::Timeout) => Err(MouseError::Silent),
        Err(CallError::Device(code)) => Err(MouseError::Failed(format!(
            "mouse answered with HID++ error {code:#04x}"
        ))),
        Err(CallError::Io(error)) => Err(MouseError::Failed(error)),
    }
}

fn wait_millis(duration: Duration) -> i32 {
    duration.as_millis().clamp(MIN_WAIT_MS, i32::MAX as u128) as i32
}

fn call(
    device: &HidDevice,
    request: Request,
    params: &[u8],
    timeout: Duration,
) -> Result<Vec<u8>, CallError> {
    let io = |error: hidapi::HidError| CallError::Io(format!("HID I/O failed: {error}"));
    let mut buffer = [0u8; READ_BUFFER_LEN];
    while device.read_timeout(&mut buffer, NO_WAIT_MS).map_err(io)? > 0 {}
    device.write(&request.encode(params)).map_err(io)?;
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(CallError::Timeout);
        }
        let read = device
            .read_timeout(&mut buffer, wait_millis(left))
            .map_err(io)?;
        match request.match_reply(&buffer[..read]) {
            Reply::Data(reply) => return Ok(reply.to_vec()),
            Reply::Error(code) => return Err(CallError::Device(code)),
            Reply::Unrelated => {}
        }
    }
}
