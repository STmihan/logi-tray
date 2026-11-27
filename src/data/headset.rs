use crate::data::WaitOutcome;
use crate::data::curve::{self, CurvePoint};
use crate::data::g435::{
    self, BATTERY_TABLE_POINTS, ChargeState, Frame, Indication, MODE_LOCAL, MODE_REMOTE,
    POWER_SAVING_OFF, POWER_SAVING_ON, REPORT_LEN, ResponseStream,
};
use hidapi::{HidApi, HidDevice};
use std::thread;
use std::time::{Duration, Instant};

const LOGITECH_VENDOR_ID: u16 = 0x046D;
const G435_DONGLE_PRODUCT_ID: u16 = 0x0ADF;
const VENDOR_USAGE_PAGE: u16 = 0xFF00;
const MAX_SEQUENCE: u8 = 0x3F;
const NO_WAIT_MS: i32 = 0;
const MIN_WAIT_MS: u128 = 1;
const IO_FAILURE: &str = "G435 dongle I/O failed";

pub struct Timing {
    pub response_timeout: Duration,
    pub ack_delay: Duration,
    pub mode_settle: Duration,
    pub listen_slice: Duration,
}

pub struct Reading {
    pub millivolts: u16,
    pub charging: bool,
    pub curve: Vec<CurvePoint>,
}

pub enum Heard {
    ChargingChanged(bool),
    HeadsetConnected,
    Nothing,
    Stopped,
}

pub struct HeadsetReader {
    api: HidApi,
    timing: Timing,
    device: Option<HidDevice>,
    stream: ResponseStream,
    sequence: u8,
    curve: Option<Vec<CurvePoint>>,
    charge: Option<ChargeState>,
}

impl HeadsetReader {
    pub fn new(timing: Timing) -> Result<Self, String> {
        let api = HidApi::new().map_err(|error| format!("cannot initialize HID: {error}"))?;
        Ok(Self {
            api,
            timing,
            device: None,
            stream: ResponseStream::default(),
            sequence: 0,
            curve: None,
            charge: None,
        })
    }

    pub fn read(&mut self) -> Result<Reading, String> {
        if self.device.is_none() {
            self.device = Some(self.open()?);
        }
        let device = self.device.as_ref().expect("the dongle was opened above");
        let mut session = Session {
            device,
            timing: &self.timing,
            stream: ResponseStream::default(),
            sequence: self.sequence,
            want_table: self.curve.is_none(),
            table: None,
            io_failed: false,
        };
        let measured = session.run();
        self.sequence = session.sequence;
        let (table, io_failed) = (session.table, session.io_failed);
        self.stream.clear();
        if io_failed {
            self.device = None;
        }
        let Measured { millivolts, charge } = measured?;
        if let Some(table) = table {
            self.curve = Some(curve::from_headset_table(&table)?);
        }
        self.charge = Some(charge);
        let curve = self
            .curve
            .clone()
            .ok_or_else(|| "headset battery table has not been read".to_owned())?;
        Ok(Reading {
            millivolts,
            charging: charge.charging(),
            curve,
        })
    }

    pub fn listen(&mut self, period: Duration, wait: &dyn Fn(Duration) -> WaitOutcome) -> Heard {
        let deadline = Instant::now() + period;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Heard::Nothing;
            }
            let slice = left.min(self.timing.listen_slice);
            let Some(device) = &self.device else {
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
            let mut report = [0u8; REPORT_LEN];
            let read = match device.read_timeout(&mut report, wait_millis(slice)) {
                Ok(read) => read,
                Err(_) => {
                    self.device = None;
                    continue;
                }
            };
            for frame in self.stream.push(&report[..read]) {
                if let Some(heard) = self.apply(&frame) {
                    return heard;
                }
            }
        }
    }

    fn apply(&mut self, frame: &Frame) -> Option<Heard> {
        let indication = g435::indication_of(frame)?;
        if indication == Indication::HeadsetLink(true) {
            return Some(Heard::HeadsetConnected);
        }
        let before = self.charge?;
        let after = before.updated(indication);
        self.charge = Some(after);
        (after.charging() != before.charging()).then_some(Heard::ChargingChanged(after.charging()))
    }

    fn open(&mut self) -> Result<HidDevice, String> {
        self.api
            .reset_devices()
            .and_then(|()| {
                self.api
                    .add_devices(LOGITECH_VENDOR_ID, G435_DONGLE_PRODUCT_ID)
            })
            .map_err(|error| format!("cannot list HID devices: {error}"))?;
        let info = self
            .api
            .device_list()
            .find(|info| info.usage_page() == VENDOR_USAGE_PAGE)
            .ok_or_else(|| "G435 LIGHTSPEED dongle is not connected".to_owned())?;
        info.open_device(&self.api)
            .map_err(|error| format!("cannot open the G435 dongle: {error}"))
    }
}

fn wait_millis(duration: Duration) -> i32 {
    duration.as_millis().clamp(MIN_WAIT_MS, i32::MAX as u128) as i32
}

struct Measured {
    millivolts: u16,
    charge: ChargeState,
}

struct Session<'a> {
    device: &'a HidDevice,
    timing: &'a Timing,
    stream: ResponseStream,
    sequence: u8,
    want_table: bool,
    table: Option<[u16; BATTERY_TABLE_POINTS]>,
    io_failed: bool,
}

fn both<T>(result: Result<T, String>, cleanup: Result<(), String>) -> Result<T, String> {
    result.and_then(|value| cleanup.map(|()| value))
}

impl Session<'_> {
    fn run(&mut self) -> Result<Measured, String> {
        self.send(&g435::power_saving(POWER_SAVING_OFF))?;
        let reading = self.read_in_remote_mode();
        let restored = self.send(&g435::power_saving(POWER_SAVING_ON));
        both(reading, restored)
    }

    fn read_in_remote_mode(&mut self) -> Result<Measured, String> {
        match self.query_mode()? {
            MODE_REMOTE => self.read_remote(),
            MODE_LOCAL => {
                let reading = self.enter_remote_mode().and_then(|()| self.read_remote());
                let restored = self.set_mode(MODE_LOCAL);
                both(reading, restored)
            }
            other => Err(format!("G435 dongle is in unknown link mode {other}")),
        }
    }

    fn enter_remote_mode(&mut self) -> Result<(), String> {
        self.set_mode(MODE_REMOTE)?;
        thread::sleep(self.timing.mode_settle);
        match self.query_mode()? {
            MODE_REMOTE => Ok(()),
            other => Err(format!(
                "G435 dongle stayed in link mode {other} after switching to remote"
            )),
        }
    }

    fn query_mode(&mut self) -> Result<u8, String> {
        let sequence = self.next_sequence();
        self.send(&g435::get_mode(sequence))?;
        self.wait_for(g435::mode_of)?
            .ok_or_else(|| "headset did not report its link mode (switched off?)".to_owned())
    }

    fn set_mode(&mut self, mode: u8) -> Result<(), String> {
        let sequence = self.next_sequence();
        self.send(&g435::set_mode(sequence, mode))
    }

    fn read_remote(&mut self) -> Result<Measured, String> {
        if self.want_table {
            self.table = Some(self.read_table()?);
        }
        let charge = self.subscribe()?;
        Ok(Measured {
            millivolts: self.read_battery()?,
            charge,
        })
    }

    fn subscribe(&mut self) -> Result<ChargeState, String> {
        let sequence = self.next_sequence();
        self.send(&g435::register_mmi(sequence))?;
        self.wait_for(g435::charge_state_of)?
            .ok_or_else(|| "headset did not report its charge state (switched off?)".to_owned())
    }

    fn read_table(&mut self) -> Result<[u16; BATTERY_TABLE_POINTS], String> {
        let sequence = self.next_sequence();
        self.send(&g435::read_battery_table(sequence))?;
        self.wait_for(|frame| g435::battery_table_of(frame, sequence))?
            .ok_or_else(|| "headset did not report its battery table (switched off?)".to_owned())
    }

    fn read_battery(&mut self) -> Result<u16, String> {
        let sequence = self.next_sequence();
        self.send(&g435::get_battery(sequence))?;
        self.wait_for(|frame| g435::millivolts_of(frame, sequence))?
            .ok_or_else(|| "headset did not report its battery (switched off?)".to_owned())
    }

    fn next_sequence(&mut self) -> u8 {
        self.sequence = self.sequence % MAX_SEQUENCE + 1;
        self.sequence
    }

    fn io_error(&mut self, error: hidapi::HidError) -> String {
        self.io_failed = true;
        format!("{IO_FAILURE}: {error}")
    }

    fn send(&mut self, report: &[u8; REPORT_LEN]) -> Result<(), String> {
        let mut discarded = [0u8; REPORT_LEN];
        loop {
            match self.device.read_timeout(&mut discarded, NO_WAIT_MS) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error) => return Err(self.io_error(error)),
            }
        }
        self.stream.clear();
        if let Err(error) = self.device.write(report) {
            return Err(self.io_error(error));
        }
        thread::sleep(self.timing.ack_delay);
        let mut ack = [0u8; REPORT_LEN];
        if let Err(error) = self.device.get_input_report(&mut ack) {
            return Err(self.io_error(error));
        }
        Ok(())
    }

    fn wait_for<T>(&mut self, pick: impl Fn(&Frame) -> Option<T>) -> Result<Option<T>, String> {
        let deadline = Instant::now() + self.timing.response_timeout;
        let mut report = [0u8; REPORT_LEN];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            let read = match self.device.read_timeout(&mut report, wait_millis(left)) {
                Ok(read) => read,
                Err(error) => return Err(self.io_error(error)),
            };
            if let Some(value) = self.stream.push(&report[..read]).iter().find_map(&pick) {
                return Ok(Some(value));
            }
        }
    }
}
