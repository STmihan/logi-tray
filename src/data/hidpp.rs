use crate::model::Battery;

pub const LONG_REPORT_ID: u8 = 0x11;
pub const LONG_REPORT_LEN: usize = 20;
pub const DIRECT_DEVICE_INDEX: u8 = 0xFF;
pub const RECEIVER_SLOTS: std::ops::RangeInclusive<u8> = 1..=6;

pub const ROOT_FEATURE_INDEX: u8 = 0x00;
pub const ROOT_GET_FEATURE: u8 = 0;
pub const ROOT_GET_PROTOCOL_VERSION: u8 = 1;
pub const PING_MARKER: u8 = 0x5A;
pub const FIRST_HIDPP2_MAJOR: u8 = 2;

pub const FEATURE_DEVICE_NAME: u16 = 0x0005;
pub const DEVICE_NAME_GET_COUNT: u8 = 0;
pub const DEVICE_NAME_GET_NAME: u8 = 1;
pub const DEVICE_NAME_GET_TYPE: u8 = 2;
pub const DEVICE_TYPE_MOUSE: u8 = 3;

pub const FEATURE_BATTERY_STATUS: u16 = 0x1000;
pub const BATTERY_STATUS_GET_LEVEL: u8 = 0;
pub const FEATURE_UNIFIED_BATTERY: u16 = 0x1004;
pub const UNIFIED_BATTERY_GET_STATUS: u8 = 1;

const SOFTWARE_ID: u8 = 0x0A;
const BATTERY_EVENT_FUNCTION_BYTE: u8 = 0x00;
const ERROR_FEATURE_INDEX: u8 = 0xFF;
const HEADER_LEN: usize = 4;
const FEATURE_ABSENT: u8 = 0;

const UNIFIED_CHARGING: u8 = 1;
const UNIFIED_CHARGING_SLOW: u8 = 2;
const STATUS_RECHARGING: u8 = 1;
const STATUS_ALMOST_FULL: u8 = 2;
const STATUS_SLOW_RECHARGE: u8 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Request {
    pub device_index: u8,
    pub feature_index: u8,
    pub function: u8,
}

#[derive(PartialEq, Eq, Debug)]
pub enum Reply<'a> {
    Data(&'a [u8]),
    Error(u8),
    Unrelated,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BatteryFeature {
    Unified(u8),
    Status(u8),
}

impl BatteryFeature {
    pub fn index(self) -> u8 {
        match self {
            BatteryFeature::Unified(index) | BatteryFeature::Status(index) => index,
        }
    }
}

pub fn battery_event(device_index: u8, feature: BatteryFeature, report: &[u8]) -> Option<&[u8]> {
    let is_event = report.len() > HEADER_LEN
        && report[0] == LONG_REPORT_ID
        && report[1] == device_index
        && report[2] == feature.index()
        && report[3] == BATTERY_EVENT_FUNCTION_BYTE;
    is_event.then(|| &report[HEADER_LEN..])
}

impl Request {
    fn function_byte(&self) -> u8 {
        (self.function << 4) | SOFTWARE_ID
    }

    pub fn encode(&self, params: &[u8]) -> [u8; LONG_REPORT_LEN] {
        let mut report = [0u8; LONG_REPORT_LEN];
        report[0] = LONG_REPORT_ID;
        report[1] = self.device_index;
        report[2] = self.feature_index;
        report[3] = self.function_byte();
        report[HEADER_LEN..HEADER_LEN + params.len()].copy_from_slice(params);
        report
    }

    pub fn match_reply<'a>(&self, report: &'a [u8]) -> Reply<'a> {
        if report.len() < HEADER_LEN + 1
            || report[0] != LONG_REPORT_ID
            || report[1] != self.device_index
        {
            return Reply::Unrelated;
        }
        if report[2] == ERROR_FEATURE_INDEX
            && report[3] == self.feature_index
            && report[4] == self.function_byte()
        {
            return Reply::Error(report.get(5).copied().unwrap_or_default());
        }
        if report[2] == self.feature_index && report[3] == self.function_byte() {
            return Reply::Data(&report[HEADER_LEN..]);
        }
        Reply::Unrelated
    }
}

pub fn feature_id_params(feature: u16) -> [u8; 2] {
    feature.to_be_bytes()
}

pub fn feature_index_from(params: &[u8]) -> Option<u8> {
    params
        .first()
        .copied()
        .filter(|index| *index != FEATURE_ABSENT)
}

pub fn is_hidpp2(params: &[u8]) -> bool {
    params
        .first()
        .is_some_and(|major| *major >= FIRST_HIDPP2_MAJOR)
}

pub fn parse_battery(feature: BatteryFeature, params: &[u8]) -> Result<Battery, String> {
    let [percent, _, status, ..] = params else {
        return Err(format!("battery reply is too short: {params:02x?}"));
    };
    let charging = match feature {
        BatteryFeature::Unified(_) => matches!(*status, UNIFIED_CHARGING | UNIFIED_CHARGING_SLOW),
        BatteryFeature::Status(_) => matches!(
            *status,
            STATUS_RECHARGING | STATUS_ALMOST_FULL | STATUS_SLOW_RECHARGE
        ),
    };
    Ok(Battery {
        percent: *percent,
        charging,
    })
}
