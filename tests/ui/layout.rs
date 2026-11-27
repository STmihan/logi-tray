use logi_tray::ui::layout::{ScreenRect, compute_placement};

#[test]
fn places_widget_near_tray_notify_and_vertically_centered() {
    let tray = ScreenRect {
        left: 0,
        top: 1032,
        right: 1920,
        bottom: 1080,
    };
    let notify = ScreenRect {
        left: 1700,
        top: 1032,
        right: 1920,
        bottom: 1080,
    };
    let p = compute_placement(tray, Some(notify), 96);

    assert_eq!(p.width, 190);
    assert_eq!(p.height, 32);
    assert_eq!(p.x, 1700 - 190 + 36);
    assert_eq!(p.y, 1032 + (48 - 32) / 2);
}

#[test]
fn scales_with_dpi() {
    let tray = ScreenRect {
        left: 0,
        top: 1368,
        right: 2560,
        bottom: 1440,
    };
    let notify = ScreenRect {
        left: 2200,
        top: 1368,
        right: 2560,
        bottom: 1440,
    };
    let p = compute_placement(tray, Some(notify), 144); // 150%

    assert_eq!(p.width, 285);
    assert_eq!(p.height, 48);
    assert_eq!(p.x, 2200 - 285 + 54);
    assert_eq!(p.y, 1368 + (72 - 48) / 2);
}

#[test]
fn detects_fullscreen_coverage() {
    let monitor = ScreenRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    let maximized = ScreenRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1032,
    };
    let fullscreen = ScreenRect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    assert!(!maximized.covers(monitor));
    assert!(fullscreen.covers(monitor));
}
