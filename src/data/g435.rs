pub const REPORT_LEN: usize = 65;

const REPORT_ID: u8 = 0x00;
const CRC_POSITION: usize = 3;
const BODY_START: usize = 5;

const POWER_SAVING_TAG: [u8; 2] = [0x85, 0x01];
const POWER_SAVING_VALUE_POSITION: usize = 5;
pub const POWER_SAVING_OFF: u8 = 0x01;
pub const POWER_SAVING_ON: u8 = 0x02;

const COMMAND_TAG: u8 = 0x80;
const REQUEST_MAGIC: [u8; 2] = [0x50, 0x41];
const RESPONSE_MAGIC: [u8; 2] = [0x50, 0x49];
const RESPONSE_HEADER_LEN: usize = 10;
const RESPONSE_TYPE_POSITION: usize = 2;
const RESPONSE_LENGTH_POSITION: usize = 8;
const MAX_RESPONSE_PAYLOAD: usize = 1024;
const MAX_UNPARSED_BYTES: usize = 4096;

const CATEGORY_LINK: u8 = 0x0E;
const CATEGORY_OTA: u8 = 0x06;
const LINK_GET_MODE: u8 = 0xE0;
const LINK_SET_MODE: u8 = 0xE1;
const OTA_GET_BATTERY: [u8; 2] = [0x00, 0x31];
const OTA_READ_CUST_INFO: [u8; 2] = [0x00, 0x40];
const CUST_INFO_BATTERY_BLOCK: u8 = 0x05;
const STATUS_DATA_START: usize = 3;
const BATTERY_TABLE_OFFSET: usize = 44;
pub const BATTERY_TABLE_POINTS: usize = 10;

const TYPE_STATUS: u8 = 0x01;
const TYPE_MMI_INDICATION: u8 = 0x07;
const CATEGORY_DEBUG: u8 = 0x03;
const MMI_REGISTER: [u8; 2] = [0xFD, 0x01];
const LINK_CONNECT_STATUS: u8 = 0xE3;
const LINK_CONNECTED: u8 = 0x01;
const INDICATION_ALL_STATES: u8 = 0x70;
const INDICATION_POWER_ADAPTER: u8 = 0x08;
const INDICATION_CHARGER_STATE: u8 = 0x09;
const ALL_STATES_ADAPTER_TAG: usize = 8;
const ALL_STATES_CHARGER_TAG: usize = 10;
const ADAPTER_PLUGGED: u8 = 1;
const CHARGER_TRICKLE: u8 = 1;
const CHARGER_PRECHARGE: u8 = 2;
const CHARGER_CONSTANT_CURRENT: u8 = 3;
const CHARGER_CONSTANT_VOLTAGE: u8 = 4;
const CHARGER_RECHARGE: u8 = 6;
const STATUS_OK: u8 = 0x00;
const SEQUENCE_MASK: u8 = 0x7F;

pub const MODE_LOCAL: u8 = 0x00;
pub const MODE_REMOTE: u8 = 0x01;

const CRC16_XMODEM_POLY: u16 = 0x1021;
const CRC_TOP_BIT: u16 = 0x8000;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Frame {
    pub kind: u8,
    pub payload: Vec<u8>,
}

pub fn crc16_xmodem(data: &[u8]) -> u16 {
    data.iter().fold(0u16, |crc, byte| {
        (0..8).fold(crc ^ (u16::from(*byte) << 8), |crc, _| {
            if crc & CRC_TOP_BIT != 0 {
                (crc << 1) ^ CRC16_XMODEM_POLY
            } else {
                crc << 1
            }
        })
    })
}

fn sealed(mut report: [u8; REPORT_LEN]) -> [u8; REPORT_LEN] {
    report[0] = REPORT_ID;
    let crc = crc16_xmodem(&report);
    report[CRC_POSITION..CRC_POSITION + 2].copy_from_slice(&crc.to_le_bytes());
    report
}

pub fn power_saving(value: u8) -> [u8; REPORT_LEN] {
    let mut report = [0u8; REPORT_LEN];
    report[1..3].copy_from_slice(&POWER_SAVING_TAG);
    report[POWER_SAVING_VALUE_POSITION] = value;
    sealed(report)
}

fn command(category: u8, sequence: u8, body: &[u8], declared_len: usize) -> [u8; REPORT_LEN] {
    let mut request = Vec::with_capacity(REQUEST_MAGIC.len() + 3 + body.len());
    request.extend_from_slice(&REQUEST_MAGIC);
    request.extend_from_slice(&[category, sequence, declared_len as u8]);
    request.extend_from_slice(body);
    let mut report = [0u8; REPORT_LEN];
    report[1] = COMMAND_TAG;
    report[2] = request.len() as u8;
    report[BODY_START..BODY_START + request.len()].copy_from_slice(&request);
    sealed(report)
}

pub fn get_mode(sequence: u8) -> [u8; REPORT_LEN] {
    command(CATEGORY_LINK, sequence, &[LINK_GET_MODE], 1)
}

pub fn set_mode(sequence: u8, mode: u8) -> [u8; REPORT_LEN] {
    command(CATEGORY_LINK, sequence, &[LINK_SET_MODE, mode], 2)
}

pub fn get_battery(sequence: u8) -> [u8; REPORT_LEN] {
    command(
        CATEGORY_OTA,
        sequence,
        &OTA_GET_BATTERY,
        OTA_GET_BATTERY.len() - 1,
    )
}

pub fn read_battery_table(sequence: u8) -> [u8; REPORT_LEN] {
    let body = [
        OTA_READ_CUST_INFO[0],
        OTA_READ_CUST_INFO[1],
        CUST_INFO_BATTERY_BLOCK,
    ];
    command(CATEGORY_OTA, sequence, &body, body.len() - 1)
}

pub fn register_mmi(sequence: u8) -> [u8; REPORT_LEN] {
    command(CATEGORY_DEBUG, sequence, &MMI_REGISTER, MMI_REGISTER.len())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ChargeState {
    pub adapter: u8,
    pub charger: u8,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Indication {
    AllStates(ChargeState),
    Adapter(u8),
    Charger(u8),
    HeadsetLink(bool),
}

pub fn indication_of(frame: &Frame) -> Option<Indication> {
    let payload = &frame.payload;
    if frame.kind == CATEGORY_LINK && payload.first() == Some(&LINK_CONNECT_STATUS) {
        return Some(Indication::HeadsetLink(*payload.get(1)? == LINK_CONNECTED));
    }
    if frame.kind != TYPE_MMI_INDICATION {
        return None;
    }
    match *payload.first()? {
        INDICATION_ALL_STATES => charge_state_of(frame).map(Indication::AllStates),
        INDICATION_POWER_ADAPTER => Some(Indication::Adapter(*payload.get(1)?)),
        INDICATION_CHARGER_STATE => Some(Indication::Charger(*payload.get(1)?)),
        _ => None,
    }
}

impl ChargeState {
    pub fn updated(self, indication: Indication) -> Self {
        match indication {
            Indication::AllStates(state) => state,
            Indication::Adapter(adapter) => Self { adapter, ..self },
            Indication::Charger(charger) => Self { charger, ..self },
            Indication::HeadsetLink(_) => self,
        }
    }

    pub fn charging(self) -> bool {
        self.adapter == ADAPTER_PLUGGED
            && matches!(
                self.charger,
                CHARGER_TRICKLE
                    | CHARGER_PRECHARGE
                    | CHARGER_CONSTANT_CURRENT
                    | CHARGER_CONSTANT_VOLTAGE
                    | CHARGER_RECHARGE
            )
    }
}

pub fn charge_state_of(frame: &Frame) -> Option<ChargeState> {
    let payload = &frame.payload;
    let tagged = |position: usize, tag: u8| {
        (payload.get(position) == Some(&tag))
            .then(|| payload.get(position + 1).copied())
            .flatten()
    };
    if frame.kind != TYPE_MMI_INDICATION || payload.first() != Some(&INDICATION_ALL_STATES) {
        return None;
    }
    Some(ChargeState {
        adapter: tagged(ALL_STATES_ADAPTER_TAG, INDICATION_POWER_ADAPTER)?,
        charger: tagged(ALL_STATES_CHARGER_TAG, INDICATION_CHARGER_STATE)?,
    })
}

fn is_ok_status(frame: &Frame, category: u8, sequence: u8) -> bool {
    frame.kind == TYPE_STATUS
        && frame.payload.len() >= 3
        && frame.payload[0] == category
        && frame.payload[1] & SEQUENCE_MASK == sequence
        && frame.payload[2] == STATUS_OK
}

pub fn mode_of(frame: &Frame) -> Option<u8> {
    (frame.kind == CATEGORY_LINK && frame.payload.first() == Some(&LINK_GET_MODE))
        .then(|| frame.payload.get(1).copied())
        .flatten()
}

pub fn millivolts_of(frame: &Frame, sequence: u8) -> Option<u16> {
    if !is_ok_status(frame, CATEGORY_OTA, sequence) {
        return None;
    }
    Some(u16::from_le_bytes([
        *frame.payload.get(3)?,
        *frame.payload.get(4)?,
    ]))
}

pub fn battery_table_of(frame: &Frame, sequence: u8) -> Option<[u16; BATTERY_TABLE_POINTS]> {
    if !is_ok_status(frame, CATEGORY_OTA, sequence) {
        return None;
    }
    let start = STATUS_DATA_START + BATTERY_TABLE_OFFSET;
    let bytes = frame.payload.get(start..start + 2 * BATTERY_TABLE_POINTS)?;
    let mut table = [0u16; BATTERY_TABLE_POINTS];
    let (pairs, _) = bytes.as_chunks::<2>();
    for (value, pair) in table.iter_mut().zip(pairs) {
        *value = u16::from_le_bytes(*pair);
    }
    Some(table)
}

fn valid_part(report: &[u8]) -> &[u8] {
    let Some((&length, rest)) = report.split_first() else {
        return &[];
    };
    &rest[..usize::from(length).min(rest.len())]
}

#[derive(Default)]
pub struct ResponseStream {
    pending: Vec<u8>,
}

impl ResponseStream {
    pub fn push(&mut self, report: &[u8]) -> Vec<Frame> {
        self.pending.extend_from_slice(valid_part(report));
        let mut frames = Vec::new();
        loop {
            let Some(start) = self
                .pending
                .windows(RESPONSE_MAGIC.len())
                .position(|window| window == RESPONSE_MAGIC)
            else {
                if self.pending.len() > MAX_UNPARSED_BYTES {
                    self.pending.clear();
                }
                return frames;
            };
            self.pending.drain(..start);
            if self.pending.len() < RESPONSE_HEADER_LEN {
                return frames;
            }
            let length = usize::from(u16::from_le_bytes([
                self.pending[RESPONSE_LENGTH_POSITION],
                self.pending[RESPONSE_LENGTH_POSITION + 1],
            ]));
            if length > MAX_RESPONSE_PAYLOAD {
                self.pending.drain(..RESPONSE_MAGIC.len());
                continue;
            }
            if self.pending.len() < RESPONSE_HEADER_LEN + length {
                return frames;
            }
            let kind = self.pending[RESPONSE_TYPE_POSITION];
            let payload = self.pending[RESPONSE_HEADER_LEN..RESPONSE_HEADER_LEN + length].to_vec();
            self.pending.drain(..RESPONSE_HEADER_LEN + length);
            frames.push(Frame { kind, payload });
        }
    }

    pub fn clear(&mut self) {
        self.pending.clear();
    }
}
