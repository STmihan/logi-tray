use logi_tray::data::curve::{from_headset_table, percent_for};
use logi_tray::data::g435::BATTERY_TABLE_POINTS;

const G435_TABLE: [u16; BATTERY_TABLE_POINTS] =
    [3300, 3670, 3721, 3753, 3776, 3805, 3859, 3923, 3974, 4061];

#[test]
fn interpolates_and_clamps() {
    let curve = from_headset_table(&G435_TABLE).unwrap();
    assert_eq!(percent_for(&curve, 4200), 100);
    assert_eq!(percent_for(&curve, 3923), 80);
    assert_eq!(percent_for(&curve, 3737), 35);
    assert_eq!(percent_for(&curve, 3100), 0);
}
