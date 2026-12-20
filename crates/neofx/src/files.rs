//! Picture files (feature `files`): read at full precision, write 16-bit PNG or 8-bit JPEG.

use std::path::Path;

use crate::image::Image;

/// Reads a PNG, JPEG or WebP picture. 16-bit files keep their precision.
pub fn read(path: &Path) -> Result<Image, String> {
    let img = ::image::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let rgba = img.to_rgba32f();
    let (w, h) = rgba.dimensions();
    let data = rgba.pixels().map(|px| px.0).collect();
    Ok(Image::from_pixels(w as usize, h as usize, data))
}

/// Writes a picture: JPEG for `.jpg`/`.jpeg` (quality 92, no alpha), otherwise a 16-bit RGBA
/// PNG (no banding in smooth gradients after strong grades).
pub fn write(img: &Image, path: &Path) -> Result<(), String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let (w, h) = (img.width as u32, img.height as u32);
    let fail = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    if ext == "jpg" || ext == "jpeg" {
        let bytes: Vec<u8> = img.data.iter().flat_map(|px| [0, 1, 2].map(|c| (px[c].clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
        let file = std::fs::File::create(path).map_err(|e| fail(&e))?;
        let mut enc = ::image::codecs::jpeg::JpegEncoder::new_with_quality(std::io::BufWriter::new(file), 92);
        enc.encode(&bytes, w, h, ::image::ExtendedColorType::Rgb8).map_err(|e| fail(&e))
    } else {
        let words: Vec<u16> = img.data.iter().flat_map(|px| px.map(|c| (c.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16)).collect();
        let buf = ::image::ImageBuffer::<::image::Rgba<u16>, Vec<u16>>::from_raw(w, h, words).ok_or_else(|| fail(&"wrong pixel count"))?;
        buf.save_with_format(path, ::image::ImageFormat::Png).map_err(|e| fail(&e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_png_round_trip_keeps_16_bit_precision() {
        let dir = std::env::temp_dir().join(format!("neofx-files-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("ramp.png");
        let data: Vec<[f32; 4]> = (0..256)
            .map(|i| {
                let v = i as f32 / 255.0 * 0.01;
                [v, 0.5 + v, 1.0 - v, 1.0]
            })
            .collect();
        let img = Image::from_pixels(256, 1, data);
        assert!(write(&img, &path).is_ok());
        let back = read(&path);
        let _ = std::fs::remove_dir_all(&dir);
        let back = back.unwrap_or_else(|_| Image::filled(1, 1, [0.0; 4]));
        assert_eq!((back.width, back.height), (256, 1));
        let worst = img.data.iter().zip(&back.data).flat_map(|(a, b)| (0..4).map(move |c| (a[c] - b[c]).abs())).fold(0.0f32, f32::max);
        // Steps of 1/65535, far below what 8 bits could hold (1/255).
        assert!(worst < 2.0 / 65535.0, "{worst}");
    }
}
