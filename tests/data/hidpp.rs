use logi_tray::data::hidpp::{
    BatteryFeature, FEATURE_UNIFIED_BATTERY, ROOT_FEATURE_INDEX, ROOT_GET_FEATURE, Reply, Request,
    UNIFIED_BATTERY_GET_STATUS, feature_id_params, parse_battery,
};
use logi_tray::model::Battery;

const GET_STATUS: Request = Request {
    device_index: 1,
    feature_index: 6,
    function: UNIFIED_BATTERY_GET_STATUS,
};

#[test]
fn encodes_long_report() {
    let report = Request {
        device_index: 1,
        feature_index: ROOT_FEATURE_INDEX,
        function: ROOT_GET_FEATURE,
    }
    .encode(&feature_id_params(FEATURE_UNIFIED_BATTERY));
    assert_eq!(report[..6], [0x11, 0x01, 0x00, 0x0A, 0x10, 0x04]);
    assert_eq!(report.len(), 20);
}

#[test]
fn matches_battery_reply() {
    let mut reply = [0u8; 20];
    reply[..7].copy_from_slice(&[0x11, 0x01, 0x06, 0x1A, 0x3C, 0x04, 0x00]);
    let Reply::Data(params) = GET_STATUS.match_reply(&reply) else {
        panic!("reply should match")
    };
    assert_eq!(
        parse_battery(BatteryFeature::Unified(6), params),
        Ok(Battery {
            percent: 60,
            charging: false
        })
    );
}
