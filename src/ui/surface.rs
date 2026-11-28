use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ, SelectObject,
};

const BITS_PER_PIXEL: u16 = 32;

pub struct Surface {
    memory_dc: HDC,
    bitmap: HBITMAP,
    previous_object: HGDIOBJ,
    size: SIZE,
}

impl Surface {
    pub fn new(size: SIZE) -> Result<Self, String> {
        if size.cx <= 0 || size.cy <= 0 {
            return Err(format!(
                "cannot allocate an empty surface {}x{}",
                size.cx, size.cy
            ));
        }
        let memory_dc = unsafe { CreateCompatibleDC(None) };
        if memory_dc.is_invalid() {
            return Err("CreateCompatibleDC failed".to_owned());
        }
        let bitmap_info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.cx,
                biHeight: -size.cy,
                biPlanes: 1,
                biBitCount: BITS_PER_PIXEL,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = match unsafe {
            CreateDIBSection(
                Some(memory_dc),
                &bitmap_info,
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            )
        } {
            Ok(bitmap) => bitmap,
            Err(error) => {
                unsafe {
                    let _ = DeleteDC(memory_dc);
                }
                return Err(format!(
                    "cannot allocate a {}x{} surface: {error}",
                    size.cx, size.cy
                ));
            }
        };
        let previous_object = unsafe { SelectObject(memory_dc, bitmap.into()) };
        Ok(Self {
            memory_dc,
            bitmap,
            previous_object,
            size,
        })
    }

    pub fn size(&self) -> SIZE {
        self.size
    }

    pub fn dc(&self) -> HDC {
        self.memory_dc
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.memory_dc, self.previous_object);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.memory_dc);
        }
    }
}
