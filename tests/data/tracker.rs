use logi_tray::data::tracker::Tracker;
use logi_tray::model::Battery;

fn ok(percent: u8, charging: bool) -> Result<Battery, String> {
    Ok(Battery { percent, charging })
}

#[test]
fn emits_only_when_state_changes() {
    let mut tracker = Tracker::new(15, 2);
    tracker.record(ok(60, false));
    let first = tracker.changed_state().expect("first reading emits");
    assert!(first.known && first.online && !first.low && !first.charging);
    assert_eq!(first.percent, 60);

    tracker.record(ok(60, false));
    assert!(tracker.changed_state().is_none());
}

#[test]
fn single_failure_keeps_device_online() {
    let mut tracker = Tracker::new(15, 2);
    tracker.record(ok(60, false));
    tracker.changed_state();

    tracker.record(Err("timeout".to_owned()));
    assert!(tracker.changed_state().is_none());

    tracker.record(Err("timeout".to_owned()));
    let offline = tracker
        .changed_state()
        .expect("second failure goes offline");
    assert!(offline.known);
    assert!(!offline.online);
    assert_eq!(offline.percent, 60);

    tracker.record(ok(59, true));
    let recovered = tracker.changed_state().expect("recovers online");
    assert!(recovered.online && recovered.charging);
    assert_eq!(recovered.percent, 59);
}

#[test]
fn low_and_unknown_flags() {
    let mut tracker = Tracker::new(15, 2);
    tracker.record(Err("no device".to_owned()));
    let unknown = tracker.changed_state().expect("initial unknown");
    assert!(!unknown.known && !unknown.online && !unknown.low);

    tracker.record(ok(15, false));
    let low = tracker.changed_state().expect("low battery");
    assert!(low.known && low.online && low.low);
}
