//! App icons as PNG data URLs.
use base64::{Engine, prelude::BASE64_STANDARD};
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
            ReleaseDC,
        },
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY},
    },
    core::HSTRING,
};

const SIDE: usize = 48;

/// `source` is a program path or a `shell:AppsFolder\...` name.
pub fn data_url(source: &str) -> Option<String> {
    crate::pins::init_com();
    let mut pixels = vec![0u8; SIDE * SIDE * 4];
    unsafe {
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(source), None).ok()?;
        let side = SIDE as i32;
        let bitmap = item.GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY).ok()?;
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side, // top row first
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let screen = GetDC(None);
        let rows = GetDIBits(
            screen, bitmap, 0, SIDE as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        let _ = DeleteObject(bitmap.into());
        if rows != side {
            return None;
        }
    }
    straighten(&mut pixels);
    if pixels.iter().skip(3).step_by(4).all(|&alpha| alpha == 0) {
        return None;
    }

    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, SIDE as u32, SIDE as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&pixels).ok()?;
    writer.finish().ok()?;
    Some(format!("data:image/png;base64,{}", BASE64_STANDARD.encode(file)))
}

/// Windows gives blue first, with color multiplied by alpha; PNG wants neither.
fn straighten(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let [blue, green, red, alpha] = *pixel;
        let full = |c: u8| (c as u32 * 255).checked_div(alpha as u32).unwrap_or(0).min(255) as u8;
        *pixel = [full(red), full(green), full(blue), alpha];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_pixels_become_plain_rgba() {
        // Blue, green, red, alpha with color already multiplied by alpha.
        let mut pixels = [0, 64, 128, 128, 9, 9, 9, 0];
        straighten(&mut pixels);
        assert_eq!(pixels, [255, 127, 0, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn explorer_has_an_icon_and_a_missing_file_does_not() {
        let explorer = format!(r"{}\explorer.exe", std::env::var("WINDIR").unwrap());
        assert!(data_url(&explorer).unwrap().starts_with("data:image/png;base64,"));
        assert_eq!(data_url(r"C:\no\such\program.exe"), None);
    }
}
