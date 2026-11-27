use slint::platform::software_renderer::{PremultipliedRgbaColor, TargetPixel};

const FULL: u16 = u8::MAX as u16;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BgraPremultiplied {
    pub blue: u8,
    pub green: u8,
    pub red: u8,
    pub alpha: u8,
}

fn scale(channel: u8, factor: u16) -> u8 {
    (channel as u16 * factor / FULL) as u8
}

impl TargetPixel for BgraPremultiplied {
    fn blend(&mut self, color: PremultipliedRgbaColor) {
        let remaining = FULL - color.alpha as u16;
        self.blue = scale(self.blue, remaining) + color.blue;
        self.green = scale(self.green, remaining) + color.green;
        self.red = scale(self.red, remaining) + color.red;
        self.alpha = scale(self.alpha, remaining) + color.alpha;
    }

    fn from_rgb(red: u8, green: u8, blue: u8) -> Self {
        Self {
            blue,
            green,
            red,
            alpha: u8::MAX,
        }
    }

    fn background() -> Self {
        Self::default()
    }
}
