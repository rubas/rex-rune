//! A choice's picture, from bytes a host sent: decoded beside the window, within fixed limits,
//! and never larger than Answer Stack can show.
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, imageops::FilterType};
use rune::Pixels;
use std::io::Cursor;

/// The most pixels a picture may be wide or high before it is decoded.
const MAX_SIDE: u32 = 8192;
/// The most memory its decoder may take, and the most its pixels.
const MAX_MEMORY: u64 = 256 << 20;
/// The widest it keeps of one, which no 1440 pt window at two pixels a point exceeds.
const WIDEST: f32 = 2880.;
/// The most pixels it keeps of one: as many as that screen has, so four take about 110 MB.
const MOST: f32 = 2880. * 2400.;

/// What is kept of a picture.
pub struct Picture {
    pub pixels: Pixels,
    /// Its own size, which is the largest it is drawn at.
    pub size: [f32; 2],
}

impl Picture {
    pub fn bytes(&self) -> usize {
        let (width, height) = self.pixels.size();
        width as usize * height as usize * 4
    }
}

pub fn decode(bytes: &[u8]) -> Option<Picture> {
    let mut image = image(bytes)?;
    let size = [image.width() as f32, image.height() as f32];
    let shrink = (WIDEST / size[0]).min((MOST / (size[0] * size[1])).sqrt());
    if shrink < 1. {
        let [width, height] = size.map(|side| (side * shrink).round().max(1.) as u32);
        image = image.thumbnail_exact(width, height);
    }
    let image = image.into_rgba8();
    let (width, height) = image.dimensions();
    let pixels = Pixels::from_rgba(width, height, image.into_raw());
    Some(Picture { pixels, size })
}

/// A small one, `height` pixels high and cropped where it is narrower or wider than `widths`, and
/// the extension of its format.
pub fn small(bytes: &[u8], height: u32, widths: [u32; 2]) -> Option<(Pixels, &'static str)> {
    let extension = image::guess_format(bytes).ok()?.extensions_str().first()?;
    let image = image(bytes)?;
    let width = height as f32 * image.width() as f32 / image.height() as f32;
    let width = (width.round() as u32).clamp(widths[0], widths[1]);
    let image = image.resize_to_fill(width, height, FilterType::Triangle);
    let pixels = Pixels::from_rgba(width, height, image.into_rgba8().into_raw());
    Some((pixels, extension))
}

/// One of a page, as its size and its pixels.
pub fn rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let image = image(bytes)?.into_rgba8();
    let (width, height) = image.dimensions();
    Some((width, height, image.into_raw()))
}

/// PNG, JPEG and WebP only, by what the bytes are, whatever the file is called.
fn image(bytes: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format()?,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > MAX_MEMORY {
        return None;
    }
    let turned = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(turned);
    (image.width() > 0 && image.height() > 0).then_some(image)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbImage;

    fn encoded(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        let image = RgbImage::from_pixel(width, height, image::Rgb([200, 40, 40]));
        image.write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn pictures_decode_by_what_they_are_and_large_ones_shrink_whole() {
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
            let picture = decode(&encoded(40, 30, format)).unwrap();
            assert_eq!(picture.pixels.size(), (40, 30), "{format:?}");
        }
        let kept = |width, height| {
            let picture = decode(&encoded(width, height, ImageFormat::Png)).unwrap();
            assert_eq!(picture.size, [width as f32, height as f32]);
            assert!(picture.bytes() <= 4 * MOST as usize + 4 * height as usize);
            picture.pixels.size()
        };
        assert_eq!(kept(1440, 900), (1440, 900), "a screenshot stays sharp");
        assert_eq!(kept(5760, 1600), (2880, 800));
        let (width, height) = kept(1440, 8000);
        assert!(
            width > 1100 && height > 6100,
            "a long page: {width} x {height}"
        );
    }

    #[test]
    fn what_is_no_picture_or_claims_to_be_a_huge_one_is_refused() {
        let png = encoded(40, 30, ImageFormat::Png);
        for bytes in [
            &b""[..],
            b"not a picture",
            b"<svg xmlns='http://www.w3.org/2000/svg'/>",
            b"GIF89a\x01\x00\x01\x00\x00\x00\x00;",
            &png[..png.len() / 2],
        ] {
            assert!(decode(bytes).is_none(), "{} bytes", bytes.len());
        }
        // A small file whose header says 60000 x 60000, as a decompression bomb does.
        let mut huge = png;
        huge[16..20].copy_from_slice(&60000_u32.to_be_bytes());
        huge[20..24].copy_from_slice(&60000_u32.to_be_bytes());
        let sum = crc(&huge[12..29]);
        huge[29..33].copy_from_slice(&sum.to_be_bytes());
        assert!(decode(&huge).is_none());
        let mut fine = encoded(40, 30, ImageFormat::Png);
        let sum = crc(&fine[12..29]);
        assert_eq!(
            fine[29..33],
            sum.to_be_bytes(),
            "the header above is a valid one"
        );
        fine[29] ^= 1;
        assert!(decode(&fine).is_none(), "a damaged header");
    }

    /// The checksum of a PNG chunk.
    fn crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0, |sum, byte| {
            (0..8).fold(sum ^ u32::from(*byte), |sum, _| {
                (sum >> 1) ^ (0xedb8_8320 * (sum & 1))
            })
        })
    }
}
