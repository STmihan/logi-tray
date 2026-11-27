/// Exact widget size in DIP matching i-overlay's `logi-battery`.
pub const WIDGET_WIDTH_DIP: f32 = 190.0;
pub const WIDGET_HEIGHT_DIP: f32 = 32.0;
const NOTIFY_OFFSET_DIP: f32 = 36.0;
const BASE_DPI: f32 = 96.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ScreenRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl ScreenRect {
    pub fn covers(self, other: ScreenRect) -> bool {
        self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WidgetPlacement {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub dpi: u32,
}

impl WidgetPlacement {
    pub fn scale_factor(self) -> f32 {
        self.dpi.max(96) as f32 / BASE_DPI
    }
}

/// Computes the widget's position in screen coordinates,
/// vertically centered in `Shell_TrayWnd` and anchored near `TrayNotifyWnd`.
pub fn compute_placement(
    tray: ScreenRect,
    notify: Option<ScreenRect>,
    dpi: u32,
) -> WidgetPlacement {
    let dpi = dpi.max(96);
    let scale = dpi as f32 / BASE_DPI;
    let width = (WIDGET_WIDTH_DIP * scale).round() as i32;
    let height = (WIDGET_HEIGHT_DIP * scale).round() as i32;
    let offset = (NOTIFY_OFFSET_DIP * scale).round() as i32;

    let tray_height = (tray.bottom - tray.top).max(0);
    let right_edge = match notify {
        Some(n) if n.left > tray.left => n.left,
        _ => tray.right,
    };

    let x = (right_edge - width + offset).max(tray.left);
    let y = tray.top + ((tray_height - height) / 2).max(0);

    WidgetPlacement {
        x,
        y,
        width,
        height,
        dpi,
    }
}
