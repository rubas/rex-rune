//! A choice's picture, from bytes a host sent: decoded beside the window, within fixed limits,
//! and never larger than a card can show.
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use rune::Pixels;
use std::io::Cursor;

/// The most pixels a picture may be wide or high before it is decoded.
const MAX_SIDE: u32 = 8192;
/// The most memory its decoder may take.
const MAX_MEMORY: u64 = 256 << 20;
/// What a card keeps: twice its widest picture, and room for a tall one.
pub const CARD: [u32; 2] = [1200, 1600];

/// PNG, JPEG and WebP only, by what the bytes are, whatever the file is called. A larger one
/// shrinks to `keep`.
pub fn decode(bytes: &[u8], keep: [u32; 2]) -> Option<Pixels> {
    let (width, height, rgba) = rgba(bytes, keep)?;
    Some(Pixels::from_shared(width, height, rgba.into()))
}

/// How wide the picture is, by its header alone.
pub fn width(bytes: &[u8]) -> Option<u32> {
    let reader = ImageReader::new(Cursor::new(bytes));
    let size = reader.with_guessed_format().ok()?.into_dimensions().ok()?;
    Some(size.0)
}

/// The same as its size and its pixels.
pub fn rgba(bytes: &[u8], keep: [u32; 2]) -> Option<(u32, u32, Vec<u8>)> {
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
    let turned = decoder.orientation().ok()?;
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(turned);
    if image.width() > keep[0] || image.height() > keep[1] {
        image = image.thumbnail(keep[0], keep[1]);
    }
    let image = image.into_rgba8();
    let (width, height) = image.dimensions();
    (width > 0 && height > 0).then(|| (width, height, image.into_raw()))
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
            let pixels = decode(&encoded(40, 30, format), CARD).unwrap();
            assert_eq!(pixels.size(), (40, 30), "{format:?}");
        }
        let pixels = decode(&encoded(4800, 1600, ImageFormat::Png), CARD).unwrap();
        assert_eq!(pixels.size(), (1200, 400));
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
            assert!(decode(bytes, CARD).is_none(), "{} bytes", bytes.len());
        }
        // A small file whose header says 60000 x 60000, as a decompression bomb does.
        let mut huge = png;
        huge[16..20].copy_from_slice(&60000_u32.to_be_bytes());
        huge[20..24].copy_from_slice(&60000_u32.to_be_bytes());
        let sum = crc(&huge[12..29]);
        huge[29..33].copy_from_slice(&sum.to_be_bytes());
        assert!(decode(&huge, CARD).is_none());
        let mut fine = encoded(40, 30, ImageFormat::Png);
        let sum = crc(&fine[12..29]);
        assert_eq!(
            fine[29..33],
            sum.to_be_bytes(),
            "the header above is a valid one"
        );
        fine[29] ^= 1;
        assert!(decode(&fine, CARD).is_none(), "a damaged header");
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
