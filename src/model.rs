/// Which Logitech peripheral an update or tray icon belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DeviceKind {
    Headset,
    Mouse,
}

/// Raw battery reading produced by a hardware reader.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// View-ready battery state for one device, independent of any UI toolkit.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct DeviceState {
    pub known: bool,
    pub online: bool,
    pub percent: u8,
    pub low: bool,
    pub charging: bool,
    pub device_name: Option<String>,
}

/// Event emitted from the data layer to the visual layer.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DeviceUpdate {
    pub kind: DeviceKind,
    pub state: DeviceState,
}
