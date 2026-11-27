use logi_tray::data::g435::crc16_xmodem;

#[test]
fn crc_matches_xmodem_check_value() {
    assert_eq!(crc16_xmodem(b"123456789"), 0x31C3);
}
