use crate::model::{Battery, DeviceState};

pub struct Tracker {
    low_percent: u8,
    offline_after_failures: u32,
    last: Option<Battery>,
    failures: u32,
    device_name: Option<String>,
    shown: Option<DeviceState>,
}

impl Tracker {
    pub fn new(low_percent: u8, offline_after_failures: u32) -> Self {
        Self {
            low_percent,
            offline_after_failures,
            last: None,
            failures: 0,
            device_name: None,
            shown: None,
        }
    }

    pub fn set_device_name(&mut self, name: String) {
        self.device_name = Some(name);
    }

    pub fn record(&mut self, result: Result<Battery, String>) {
        match result {
            Ok(battery) => {
                self.last = Some(battery);
                self.failures = 0;
            }
            Err(_) => {
                self.failures = self.failures.saturating_add(1);
            }
        }
    }

    pub fn changed_state(&mut self) -> Option<DeviceState> {
        let state = self.state();
        if self.shown.as_ref() == Some(&state) {
            return None;
        }
        self.shown = Some(state.clone());
        Some(state)
    }

    fn state(&self) -> DeviceState {
        let known = self.last.is_some();
        let online = known && self.failures < self.offline_after_failures;
        let battery = self.last.unwrap_or(Battery {
            percent: 0,
            charging: false,
        });
        DeviceState {
            known,
            online,
            percent: battery.percent,
            low: known && battery.percent <= self.low_percent,
            charging: online && battery.charging,
            device_name: self.device_name.clone(),
        }
    }
}
