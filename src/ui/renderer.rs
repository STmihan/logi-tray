use super::icons;
use super::layout::{WIDGET_HEIGHT_DIP, WIDGET_WIDTH_DIP};
use super::surface::Surface;
use crate::model::DeviceState;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    D2D1_FILL_MODE_ALTERNATE, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory,
    ID2D1DCRenderTarget, ID2D1Factory, ID2D1PathGeometry, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory,
    IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::core::w;
use windows_numerics::{Matrix3x2, Vector2};

// Visual constants matching i-overlay's logi-battery/assets/view.slint
const PADDING_LEFT_DIP: f32 = 8.0;
const GAUGE_SPACING_DIP: f32 = 14.0;
const ICON_TEXT_GAP_DIP: f32 = 4.0;
const ICON_SIZE_DIP: f32 = 20.0;
const ICON_VIEWBOX: f32 = 24.0;
const FONT_SIZE_DIP: f32 = 17.0;
const OFFLINE_OPACITY: f32 = 0.45;

const COLOR_TEXT: (f32, f32, f32) = (
    0xE6 as f32 / 255.0,
    0xE6 as f32 / 255.0,
    0xE6 as f32 / 255.0,
);
const COLOR_LOW: (f32, f32, f32) = (1.0, 0x6B as f32 / 255.0, 0x6B as f32 / 255.0);

/// Parses a polygon SVG path (`M x y L x y ... Z`) into closed subpaths.
pub fn parse_polygon_path(commands: &str) -> Vec<Vec<(f32, f32)>> {
    let mut figures = Vec::new();
    let mut current: Vec<(f32, f32)> = Vec::new();
    let mut tokens = commands.split_whitespace();

    while let Some(tok) = tokens.next() {
        let first = tok.as_bytes()[0];
        match first {
            b'M' | b'L' => {
                if first == b'M' && !current.is_empty() {
                    figures.push(std::mem::take(&mut current));
                }
                let x_str = &tok[1..];
                let x = if x_str.is_empty() {
                    tokens.next().and_then(|s| s.parse::<f32>().ok())
                } else {
                    x_str.parse::<f32>().ok()
                };
                let y = tokens.next().and_then(|s| s.parse::<f32>().ok());
                if let (Some(x), Some(y)) = (x, y) {
                    current.push((x, y));
                }
            }
            b'Z' | b'z' => {
                if !current.is_empty() {
                    figures.push(std::mem::take(&mut current));
                }
            }
            _ => {}
        }
    }
    if !current.is_empty() {
        figures.push(current);
    }
    figures
}

fn build_geometry(factory: &ID2D1Factory, commands: &str) -> Result<ID2D1PathGeometry, String> {
    let geometry = unsafe { factory.CreatePathGeometry() }
        .map_err(|e| format!("CreatePathGeometry failed: {e}"))?;
    let sink = unsafe { geometry.Open() }.map_err(|e| format!("PathGeometry::Open failed: {e}"))?;
    unsafe {
        sink.SetFillMode(D2D1_FILL_MODE_ALTERNATE);
        for figure in parse_polygon_path(commands) {
            if let Some((&first, rest)) = figure.split_first() {
                sink.BeginFigure(
                    Vector2 {
                        X: first.0,
                        Y: first.1,
                    },
                    D2D1_FIGURE_BEGIN_FILLED,
                );
                for &(x, y) in rest {
                    sink.AddLine(Vector2 { X: x, Y: y });
                }
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            }
        }
        sink.Close()
            .map_err(|e| format!("GeometrySink::Close failed: {e}"))?;
    }
    Ok(geometry)
}

struct Geometries {
    headset: ID2D1PathGeometry,
    headset_charging: ID2D1PathGeometry,
    mouse: ID2D1PathGeometry,
    mouse_charging: ID2D1PathGeometry,
    bolt: ID2D1PathGeometry,
}

/// Native Direct2D + DirectWrite renderer producing 1-to-1 visuals with i-overlay's `logi-battery`.
pub struct Renderer {
    render_target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    dwrite: IDWriteFactory,
    text_format: IDWriteTextFormat,
    geometries: Geometries,
}

impl Renderer {
    pub fn new() -> Result<Self, String> {
        let d2d: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
                .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;

        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let render_target = unsafe { d2d.CreateDCRenderTarget(&props) }
            .map_err(|e| format!("CreateDCRenderTarget failed: {e}"))?;
        unsafe {
            render_target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }

        let brush = unsafe {
            render_target.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: COLOR_TEXT.0,
                    g: COLOR_TEXT.1,
                    b: COLOR_TEXT.2,
                    a: 1.0,
                },
                None,
            )
        }
        .map_err(|e| format!("CreateSolidColorBrush failed: {e}"))?;

        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }
            .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;

        let text_format = unsafe {
            dwrite.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                FONT_SIZE_DIP,
                w!("en-US"),
            )
        }
        .map_err(|e| format!("CreateTextFormat failed: {e}"))?;

        unsafe {
            let _ = text_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = text_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = text_format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        }

        let geometries = Geometries {
            headset: build_geometry(&d2d, icons::HEADSET)?,
            headset_charging: build_geometry(&d2d, icons::HEADSET_CHARGING)?,
            mouse: build_geometry(&d2d, icons::MOUSE)?,
            mouse_charging: build_geometry(&d2d, icons::MOUSE_CHARGING)?,
            bolt: build_geometry(&d2d, icons::BOLT)?,
        };

        Ok(Self {
            render_target,
            brush,
            dwrite,
            text_format,
            geometries,
        })
    }

    pub fn render(
        &self,
        surface: &Surface,
        dpi: u32,
        headset: &DeviceState,
        mouse: &DeviceState,
    ) -> Result<(), String> {
        let size = surface.size();
        let rect = RECT {
            left: 0,
            top: 0,
            right: size.cx,
            bottom: size.cy,
        };
        let dpi_f = dpi.max(96) as f32;

        unsafe {
            self.render_target
                .BindDC(surface.dc(), &rect)
                .map_err(|e| format!("BindDC failed: {e}"))?;
            self.render_target.SetDpi(dpi_f, dpi_f);
            self.render_target.BeginDraw();
            self.render_target.SetTransform(&Matrix3x2::identity());
            self.render_target.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }

        let draw_result = (|| -> Result<(), String> {
            let mut x = PADDING_LEFT_DIP;
            x += self.draw_gauge(
                x,
                &self.geometries.headset,
                &self.geometries.headset_charging,
                headset,
            )?;
            x += GAUGE_SPACING_DIP;
            let _ = self.draw_gauge(
                x,
                &self.geometries.mouse,
                &self.geometries.mouse_charging,
                mouse,
            )?;
            Ok(())
        })();

        // Always pair BeginDraw with EndDraw so the render target never stays stuck.
        let end_result = unsafe {
            self.render_target
                .EndDraw(None, None)
                .map_err(|e| format!("EndDraw failed: {e}"))
        };

        draw_result?;
        end_result
    }

    fn draw_gauge(
        &self,
        x: f32,
        icon: &ID2D1PathGeometry,
        charging_icon: &ID2D1PathGeometry,
        state: &DeviceState,
    ) -> Result<f32, String> {
        let (r, g, b) = if state.low { COLOR_LOW } else { COLOR_TEXT };
        let a = if state.online { 1.0 } else { OFFLINE_OPACITY };
        unsafe {
            self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a });
        }

        let icon_y = (WIDGET_HEIGHT_DIP - ICON_SIZE_DIP) / 2.0;
        let scale = ICON_SIZE_DIP / ICON_VIEWBOX;
        let transform = Matrix3x2 {
            M11: scale,
            M12: 0.0,
            M21: 0.0,
            M22: scale,
            M31: x,
            M32: icon_y,
        };

        unsafe {
            self.render_target.SetTransform(&transform);
            let main_geom = if state.charging { charging_icon } else { icon };
            self.render_target
                .FillGeometry(main_geom, &self.brush, None);
            if state.charging {
                self.render_target
                    .FillGeometry(&self.geometries.bolt, &self.brush, None);
            }
            self.render_target.SetTransform(&Matrix3x2::identity());
        }

        let mut wide_buf = [0u16; 4];
        let wide = format_percent_utf16(state, &mut wide_buf);
        let text_x = x + ICON_SIZE_DIP + ICON_TEXT_GAP_DIP;
        let max_width = (WIDGET_WIDTH_DIP - text_x).max(1.0);

        let text_layout = unsafe {
            self.dwrite
                .CreateTextLayout(wide, &self.text_format, max_width, WIDGET_HEIGHT_DIP)
        }
        .map_err(|e| format!("CreateTextLayout failed: {e}"))?;

        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = text_layout.GetMetrics(&mut metrics);
            self.render_target.DrawTextLayout(
                Vector2 { X: text_x, Y: 0.0 },
                &text_layout,
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
            );
        }

        Ok(ICON_SIZE_DIP + ICON_TEXT_GAP_DIP + metrics.widthIncludingTrailingWhitespace)
    }
}

fn format_percent_utf16<'a>(state: &DeviceState, buf: &'a mut [u16; 4]) -> &'a [u16] {
    if !state.known {
        buf[0] = '–' as u16;
        return &buf[..1];
    }
    let p = state.percent.min(100);
    let mut len = 0;
    if p >= 100 {
        buf[len] = b'1' as u16;
        len += 1;
        buf[len] = b'0' as u16;
        len += 1;
        buf[len] = b'0' as u16;
        len += 1;
    } else if p >= 10 {
        buf[len] = (b'0' + p / 10) as u16;
        len += 1;
        buf[len] = (b'0' + p % 10) as u16;
        len += 1;
    } else {
        buf[len] = (b'0' + p) as u16;
        len += 1;
    }
    buf[len] = b'%' as u16;
    len += 1;
    &buf[..len]
}
