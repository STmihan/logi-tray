pub mod curve;
mod device_watch;
pub mod g435;
mod headset;
pub mod hidpp;
mod mouse;
pub mod tracker;

use crate::model::{Battery, DeviceKind, DeviceUpdate};
use headset::{HeadsetReader, Heard as HeadsetHeard, Reading, Timing};
use mouse::{Heard as MouseHeard, MouseError, MouseReader};
use std::cell::Cell;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tracker::Tracker;

/// Outcome of waiting for a timeout in a background data worker.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WaitOutcome {
    Continue,
    Refresh,
    Stop,
}

#[derive(Clone)]
pub struct MouseConfig {
    pub poll_interval: Duration,
    pub response_timeout: Duration,
    pub listen_slice: Duration,
    pub rescan_delays: Vec<Duration>,
    pub offline_after_failures: u32,
    pub low_percent: u8,
}

#[derive(Clone)]
pub struct HeadsetConfig {
    pub poll_interval: Duration,
    pub response_timeout: Duration,
    pub ack_delay: Duration,
    pub mode_settle: Duration,
    pub listen_slice: Duration,
    pub connect_settle: Duration,
    pub offline_after_failures: u32,
    pub low_percent: u8,
    pub min_millivolts: u16,
    pub max_millivolts: u16,
}

#[derive(Clone)]
pub struct DataConfig {
    pub mouse: MouseConfig,
    pub headset: HeadsetConfig,
}

impl Default for DataConfig {
    fn default() -> Self {
        Self {
            mouse: MouseConfig {
                poll_interval: Duration::from_millis(30_000),
                response_timeout: Duration::from_millis(250),
                listen_slice: Duration::from_millis(100),
                rescan_delays: vec![
                    Duration::from_millis(300),
                    Duration::from_millis(1_000),
                    Duration::from_millis(3_000),
                ],
                offline_after_failures: 2,
                low_percent: 15,
            },
            headset: HeadsetConfig {
                poll_interval: Duration::from_millis(60_000),
                response_timeout: Duration::from_millis(1_000),
                ack_delay: Duration::from_millis(20),
                mode_settle: Duration::from_millis(120),
                listen_slice: Duration::from_millis(100),
                connect_settle: Duration::from_millis(2_000),
                offline_after_failures: 2,
                low_percent: 15,
                min_millivolts: 2_500,
                max_millivolts: 4_600,
            },
        }
    }
}

struct ControlState {
    stopped: bool,
    refresh_generation: u64,
}

struct Control {
    state: Mutex<ControlState>,
    changed: Condvar,
}

impl Control {
    fn new() -> Self {
        Self {
            state: Mutex::new(ControlState {
                stopped: false,
                refresh_generation: 0,
            }),
            changed: Condvar::new(),
        }
    }

    fn stop(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.stopped = true;
        self.changed.notify_all();
    }

    fn request_refresh(&self) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.refresh_generation = guard.refresh_generation.wrapping_add(1);
        self.changed.notify_all();
    }

    fn is_stopped(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).stopped
    }

    fn wait(&self, duration: Duration, seen_generation: &Cell<u64>) -> WaitOutcome {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.stopped {
            return WaitOutcome::Stop;
        }
        if guard.refresh_generation != seen_generation.get() {
            seen_generation.set(guard.refresh_generation);
            return WaitOutcome::Refresh;
        }
        if duration.is_zero() {
            return WaitOutcome::Continue;
        }
        let (next, _) = self
            .changed
            .wait_timeout(guard, duration)
            .unwrap_or_else(|e| e.into_inner());
        guard = next;
        if guard.stopped {
            WaitOutcome::Stop
        } else if guard.refresh_generation != seen_generation.get() {
            seen_generation.set(guard.refresh_generation);
            WaitOutcome::Refresh
        } else {
            WaitOutcome::Continue
        }
    }
}

/// Callback invoked from worker threads whenever a device's view-ready state changes.
pub type UpdateCallback = Arc<dyn Fn(DeviceUpdate) + Send + Sync>;

/// Owns the background HID polling threads for both Logitech devices.
/// Completely decoupled from rendering and Windows tray UI.
pub struct BatteryService {
    control: Arc<Control>,
    workers: Vec<JoinHandle<()>>,
}

impl BatteryService {
    pub fn start(config: DataConfig, on_update: UpdateCallback) -> Self {
        let control = Arc::new(Control::new());

        let mouse_control = Arc::clone(&control);
        let mouse_callback = Arc::clone(&on_update);
        let mouse_cfg = config.mouse;
        let mouse_thread = thread::Builder::new()
            .name("logi-mouse".to_owned())
            .spawn(move || run_mouse(mouse_cfg, mouse_control, mouse_callback))
            .expect("spawn mouse worker");

        let headset_control = Arc::clone(&control);
        let headset_callback = on_update;
        let headset_cfg = config.headset;
        let headset_thread = thread::Builder::new()
            .name("logi-headset".to_owned())
            .spawn(move || run_headset(headset_cfg, headset_control, headset_callback))
            .expect("spawn headset worker");

        Self {
            control,
            workers: vec![mouse_thread, headset_thread],
        }
    }

    pub fn refresh_trigger(&self) -> impl Fn() + Send + Sync + 'static {
        let control = Arc::clone(&self.control);
        move || control.request_refresh()
    }

    pub fn shutdown(mut self) {
        self.stop_and_join();
    }

    fn stop_and_join(&mut self) {
        self.control.stop();
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
    }
}

impl Drop for BatteryService {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

fn publish(
    kind: DeviceKind,
    tracker: &mut Tracker,
    result: Result<Battery, String>,
    on_update: &UpdateCallback,
) {
    tracker.record(result);
    if let Some(state) = tracker.changed_state() {
        on_update(DeviceUpdate { kind, state });
    }
}

fn run_mouse(config: MouseConfig, control: Arc<Control>, on_update: UpdateCallback) {
    let mut tracker = Tracker::new(config.low_percent, config.offline_after_failures);
    let mut reader = match MouseReader::new(config.response_timeout, config.listen_slice) {
        Ok(reader) => reader,
        Err(_) => return,
    };
    let seen_gen = Cell::new(0u64);
    let wait = |period| control.wait(period, &seen_gen);
    let keep_going = || !control.is_stopped();
    let mut result = reader.read(&keep_going);

    loop {
        if !keep_going() {
            break;
        }
        if let Some(name) = reader.take_discovered() {
            tracker.set_device_name(name);
        }
        match result {
            Ok(battery) => publish(DeviceKind::Mouse, &mut tracker, Ok(battery), &on_update),
            Err(MouseError::Failed(error)) => {
                publish(DeviceKind::Mouse, &mut tracker, Err(error), &on_update)
            }
            Err(MouseError::Silent) => {}
        }
        result = match reader.listen(config.poll_interval, &wait) {
            MouseHeard::Battery(battery) => Ok(battery),
            MouseHeard::DevicesChanged => {
                match rescan_mouse(&mut reader, &config.rescan_delays, &wait, &keep_going) {
                    Some(res) => res,
                    None => break,
                }
            }
            MouseHeard::Nothing => reader.read(&keep_going),
            MouseHeard::Stopped => break,
        };
    }
}

fn rescan_mouse(
    reader: &mut MouseReader,
    delays: &[Duration],
    wait: &dyn Fn(Duration) -> WaitOutcome,
    keep_going: &dyn Fn() -> bool,
) -> Option<Result<Battery, MouseError>> {
    let mut result = None;
    for &delay in delays {
        if wait(delay) == WaitOutcome::Stop {
            return None;
        }
        reader.forget();
        let attempt = reader.read(keep_going);
        let found = attempt.is_ok();
        result = Some(attempt);
        if found {
            break;
        }
    }
    result
}

fn read_headset_battery(
    reader: &mut HeadsetReader,
    config: &HeadsetConfig,
) -> Result<Battery, String> {
    let Reading {
        millivolts,
        charging,
        curve,
    } = reader.read()?;
    if !(config.min_millivolts..=config.max_millivolts).contains(&millivolts) {
        return Err(format!("implausible headset voltage {millivolts} mV"));
    }
    Ok(Battery {
        percent: curve::percent_for(&curve, millivolts),
        charging,
    })
}

fn run_headset(config: HeadsetConfig, control: Arc<Control>, on_update: UpdateCallback) {
    let mut tracker = Tracker::new(config.low_percent, config.offline_after_failures);
    tracker.set_device_name("Logitech G435".to_owned());
    let timing = Timing {
        response_timeout: config.response_timeout,
        ack_delay: config.ack_delay,
        mode_settle: config.mode_settle,
        listen_slice: config.listen_slice,
    };
    let mut reader = match HeadsetReader::new(timing) {
        Ok(reader) => reader,
        Err(_) => return,
    };
    let seen_gen = Cell::new(0u64);
    let wait = |period| control.wait(period, &seen_gen);
    let mut last = None;
    let mut result = read_headset_battery(&mut reader, &config);

    loop {
        if control.is_stopped() {
            break;
        }
        if let Ok(battery) = &result {
            last = Some(*battery);
        }
        publish(DeviceKind::Headset, &mut tracker, result, &on_update);
        result = match (reader.listen(config.poll_interval, &wait), last) {
            (HeadsetHeard::ChargingChanged(charging), Some(battery)) => Ok(Battery {
                charging,
                ..battery
            }),
            (HeadsetHeard::ChargingChanged(_) | HeadsetHeard::Nothing, _) => {
                read_headset_battery(&mut reader, &config)
            }
            (HeadsetHeard::HeadsetConnected, _) => {
                if control.wait(config.connect_settle, &seen_gen) == WaitOutcome::Stop {
                    break;
                }
                read_headset_battery(&mut reader, &config)
            }
            (HeadsetHeard::Stopped, _) => break,
        };
    }
}
