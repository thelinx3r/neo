//! The pictures a model is shown: small JPEGs, and sheets of many numbered ones.

use std::sync::Arc;

use neofx::Image;

/// Longest side of the photo a model sees.
pub const PHOTO_SIDE: usize = 1024;
/// Longest side of a draft it sees.
pub const DRAFT_SIDE: usize = 640;
/// Longest side of the picture that shows what the subject was taken to be.
pub const OUTLINE_SIDE: usize = 384;
/// Longest side of one picture on a sheet.
pub const TILE_SIDE: usize = 300;

/// A picture on its way to a model.
#[derive(Clone, PartialEq, Eq)]
pub struct Jpeg {
    pub bytes: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
}

impl std::fmt::Debug for Jpeg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Jpeg({}x{}, {} bytes)", self.width, self.height, self.bytes.len())
    }
}

/// Encodes `img`, made smaller if its longest side is over `side`.
pub fn jpeg(img: &Image, side: usize) -> Result<Jpeg, String> {
    let small = img.downscale(side);
    let (w, h) = (small.width as u32, small.height as u32);
    let mut rgb = Vec::with_capacity(small.data.len() * 3);
    for p in &small.data {
        // Transparent parts over mid grey, so cut-outs read as cut out.
        let a = p[3].clamp(0.0, 1.0);
        for c in &p[..3] {
            rgb.push(((c.clamp(0.0, 1.0) * a + 0.5 * (1.0 - a)) * 255.0).round() as u8);
        }
    }
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 84)
        .encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(Jpeg { bytes: bytes.into(), width: w, height: h })
}

/// The photo with everything but its subject painted over in pink, for a look at the outline.
pub fn outline(photo: &Image) -> Option<Image> {
    let matte = photo.subject.as_ref().filter(|m| !m.is_flat())?;
    let small = photo.downscale(OUTLINE_SIDE);
    let (sx, sy) = (matte.width as f32 / small.width.max(1) as f32, matte.height as f32 / small.height.max(1) as f32);
    let data = small.data.iter().enumerate().map(|(i, p)| {
        let (x, y) = ((i % small.width) as f32 + 0.5, (i / small.width) as f32 + 0.5);
        let k = matte.sample(x * sx - 0.5, y * sy - 0.5).clamp(0.0, 1.0);
        let pink = [1.0, 0.0, 0.75];
        [p[0] * k + pink[0] * (1.0 - k), p[1] * k + pink[1] * (1.0 - k), p[2] * k + pink[2] * (1.0 - k), 1.0]
    });
    Some(Image::from_pixels(small.width, small.height, data.collect()))
}

/// The digits 0 to 9, three pixels wide and five high, a row in every three bits.
const DIGITS: [u16; 10] = [
    0b111_101_101_101_111,
    0b010_110_010_010_111,
    0b111_001_111_100_111,
    0b111_001_111_001_111,
    0b101_101_111_001_001,
    0b111_100_111_001_111,
    0b111_100_111_101_111,
    0b111_001_010_010_010,
    0b111_101_111_101_111,
    0b111_101_111_001_111,
];

/// Lays pictures of one size out on a sheet, numbered from 1 in their corners.
pub fn sheet(pictures: &[Arc<Image>]) -> Option<Image> {
    let first = pictures.first()?.downscale(TILE_SIDE);
    let (tw, th) = (first.width.max(1), first.height.max(1));
    let n = pictures.len();
    // Rows and columns that make the sheet about as wide as high.
    let columns = (1..=n)
        .min_by_key(|c| {
            let (w, h) = (c * tw, n.div_ceil(*c) * th);
            (w.max(h) * 1000 / w.min(h).max(1), w * h)
        })
        .unwrap_or(1);
    let gap = 6;
    let (w, h) = (columns * (tw + gap) + gap, n.div_ceil(columns) * (th + gap) + gap);
    let mut data = vec![[0.5, 0.5, 0.5, 1.0]; w * h];
    for (i, picture) in pictures.iter().enumerate() {
        let tile = picture.downscale(TILE_SIDE);
        let (x0, y0) = (gap + i % columns * (tw + gap), gap + i / columns * (th + gap));
        for y in 0..tile.height.min(th) {
            for x in 0..tile.width.min(tw) {
                data[(y0 + y) * w + x0 + x] = tile.data[y * tile.width + x];
            }
        }
        number(&mut data, w, x0, y0, i + 1);
    }
    Some(Image::from_pixels(w, h, data))
}

fn number(data: &mut [[f32; 4]], width: usize, x0: usize, y0: usize, n: usize) {
    let dot = 4;
    let digits: Vec<usize> = n.to_string().bytes().map(|b| usize::from(b - b'0')).collect();
    let (bw, bh) = ((digits.len() * 4 + 1) * dot, 7 * dot);
    let mut put = |x: usize, y: usize, c: [f32; 4]| {
        if let Some(p) = data.get_mut((y0 + y) * width + x0 + x) {
            *p = c;
        }
    };
    for y in 0..bh {
        for x in 0..bw {
            put(x, y, [0.0, 0.0, 0.0, 1.0]);
        }
    }
    for (i, d) in digits.iter().enumerate() {
        for bit in 0..15 {
            if DIGITS[*d] >> (14 - bit) & 1 == 1 {
                let (cx, cy) = (dot * (1 + i * 4 + bit % 3), dot * (1 + bit / 3));
                for y in 0..dot {
                    for x in 0..dot {
                        put(cx + x, cy + y, [1.0, 1.0, 1.0, 1.0]);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_holds_every_picture_and_stays_small() {
        let photo = Arc::new(neofx::sample::scene(900, 600));
        for n in [1, 5, 12] {
            let s = sheet(&vec![Arc::clone(&photo); n]).expect("sheet");
            let ratio = s.width as f32 / s.height as f32;
            assert!((0.4..2.5).contains(&ratio) || n == 1, "{n} pictures: {}x{}", s.width, s.height);
            assert!(s.width.max(s.height) <= 1568, "{n} pictures: {}x{}", s.width, s.height);
        }
        let j = jpeg(&photo, DRAFT_SIDE).expect("jpeg");
        assert_eq!((j.width, j.height), (640, 427));
        assert_eq!(&j.bytes[..2], &[0xff, 0xd8]);
        assert!(j.bytes.len() < 200_000);
    }
}
