use std::io::Cursor;

use image::{ImageDecoder, codecs::bmp::BmpDecoder};
use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};

use super::Pixels;
use crate::{Error, Result};

pub const MAX_PIXELS: u64 = 100_000_000;
/// Resizing needs memory for each row and column, however few pixels they have.
const MAX_SIDE: u32 = 1 << 20;

const BMP: &[u8] = b"BM";
const JPEG: &[u8] = &[0xff, 0xd8];

pub(crate) fn check_size(w: u32, h: u32) -> Result<()> {
    if w == 0 || h == 0 {
        return Err(Error::Broken("the image is empty".into()));
    }
    if w as u64 * h as u64 > MAX_PIXELS || w.max(h) > MAX_SIDE {
        return Err(Error::TooLarge("page"));
    }
    Ok(())
}

/// Width and height from the start of an image file.
pub fn size(head: &[u8]) -> Result<(u32, u32)> {
    let (w, h) = if head.starts_with(BMP) {
        // `imagesize` does not know images stored from top to bottom, nor the oldest header.
        BmpDecoder::new(Cursor::new(head)).map_err(Error::broken)?.dimensions()
    } else {
        match imagesize::blob_size(head) {
            Ok(s) => {
                (s.width.try_into().map_err(Error::broken)?, s.height.try_into().map_err(Error::broken)?)
            }
            Err(e) if head.starts_with(JPEG) => jpeg_size(head).ok_or_else(|| Error::broken(e))?,
            Err(e) => return Err(Error::broken(e)),
        }
    };
    if w == 0 || h == 0 {
        return Err(Error::Broken("the image is empty".into()));
    }
    Ok((w, h))
}

/// `imagesize` gives up when a segment has a wrong length. The decoder looks for the next marker.
fn jpeg_size(head: &[u8]) -> Option<(u32, u32)> {
    let mut d = zune_jpeg::JpegDecoder::new_with_options(Cursor::new(head), jpeg_limits());
    d.decode_headers().ok()?;
    d.dimensions().map(|(w, h)| (w as u32, h as u32))
}

fn jpeg_limits() -> DecoderOptions {
    DecoderOptions::default().set_max_width(65535).set_max_height(65535)
}

/// The type is decided by content. The size is checked before memory is set aside for the pixels.
pub fn decode(bytes: &[u8]) -> Result<Pixels> {
    if let Ok((w, h)) = size(bytes) {
        check_size(w, h)?;
    }
    let px = match bytes {
        [0xff, 0xd8, ..] => jpeg(bytes),
        [0x89, b'P', b'N', b'G', ..] => png(bytes),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => webp(bytes),
        _ if bytes.starts_with(BMP) => bmp(bytes),
        _ => match imagesize::image_type(bytes) {
            Ok(t) => Err(Error::Unsupported(format!("{t:?}"))),
            Err(_) => Err(Error::Broken("this is not an image".into())),
        },
    }?;
    Ok(without_unused_colour(px))
}

fn jpeg(bytes: &[u8]) -> Result<Pixels> {
    let (w, h) = size(bytes)?;
    let limits = jpeg_limits();
    let mut d = zune_jpeg::JpegDecoder::new_with_options(Cursor::new(bytes), limits);
    d.decode_headers().map_err(|e| Error::Broken(format!("{e:?}")))?;
    let (w, h) = d.dimensions().map_or((w, h), |(w, h)| (w as u32, h as u32));
    // A damaged file can name two sizes, and the check above has seen only one of them.
    check_size(w, h)?;
    let grey = d.input_colorspace() == Some(ColorSpace::Luma);
    d.set_options(limits.jpeg_set_out_colorspace(if grey { ColorSpace::Luma } else { ColorSpace::RGB }));
    let data = d.decode().map_err(|e| Error::Broken(format!("{e:?}")))?;
    Ok(Pixels { w, h, channels: if grey { 1 } else { 3 }, data })
}

fn png(bytes: &[u8]) -> Result<Pixels> {
    let mut d = png::Decoder::new(Cursor::new(bytes));
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().map_err(Error::broken)?;
    check_size(r.info().width, r.info().height)?;
    let mut data = vec![0; r.output_buffer_size().ok_or(Error::TooLarge("page"))?];
    let i = r.next_frame(&mut data).map_err(Error::broken)?;
    data.truncate(i.buffer_size());
    Ok(without_alpha(i.width, i.height, i.color_type.samples(), data))
}

fn webp(bytes: &[u8]) -> Result<Pixels> {
    let damaged = || Error::Broken("damaged WebP image".into());
    let found = webp::BitstreamFeatures::new(bytes).ok_or_else(damaged)?;
    check_size(found.width(), found.height())?;
    let image = webp::Decoder::new(bytes).decode().ok_or_else(damaged)?;
    let samples = if image.is_alpha() { 4 } else { 3 };
    Ok(without_alpha(image.width(), image.height(), samples, image.to_vec()))
}

fn bmp(bytes: &[u8]) -> Result<Pixels> {
    let d = BmpDecoder::new(Cursor::new(bytes)).map_err(Error::broken)?;
    let (w, h) = d.dimensions();
    check_size(w, h)?;
    let samples = d.color_type().channel_count() as usize;
    let mut data = vec![0; w as usize * h as usize * samples];
    d.read_image(&mut data).map_err(Error::broken)?;
    // Some programs declare transparency and leave it at zero everywhere.
    if samples == 4 && data.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        data.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
    }
    Ok(without_alpha(w, h, samples, data))
}

/// Lossy formats turn grey into colours that differ by a step or two.
pub(crate) fn is_coloured([r, g, b]: [u8; 3]) -> bool {
    r.abs_diff(g) > 3 || b.abs_diff(g) > 3
}

/// Many grey pages are stored as RGB. One channel is faster to resize and encode.
pub(crate) fn without_unused_colour(px: Pixels) -> Pixels {
    if px.channels == 1 || px.data.as_chunks::<3>().0.iter().any(|&p| is_coloured(p)) {
        return px;
    }
    Pixels { channels: 1, data: px.data.as_chunks::<3>().0.iter().map(|p| p[1]).collect(), ..px }
}

/// Transparent parts become white, like paper.
fn without_alpha(w: u32, h: u32, samples: usize, data: Vec<u8>) -> Pixels {
    let channels = if samples < 3 { 1 } else { 3 };
    if samples == channels {
        return Pixels { w, h, channels, data };
    }
    let blend = |v: u8, a: u8| ((v as u32 * a as u32 + 255 * (255 - a as u32) + 127) / 255) as u8;
    let data = data
        .chunks_exact(samples)
        .flat_map(|p| p[..channels].iter().map(move |&v| blend(v, p[channels])))
        .collect();
    Pixels { w, h, channels, data }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jpeg_with_a_huge_size_and_a_small_one_is_refused() {
        let frame = |side: u16| {
            let [a, b] = side.to_be_bytes();
            vec![0xff, 0xc0, 0, 11, 8, a, b, a, b, 1, 1, 0x11, 0]
        };
        let mut file = vec![0xff, 0xd8];
        file.extend(frame(65_000));
        file.extend(frame(16));
        file.extend([0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 0, 0xff, 0xd9]);
        let e = decode(&file).err().unwrap();
        assert!(matches!(e, Error::TooLarge(_)), "{e}");
    }

    /// Some old programs leave the two bytes of the length itself out of the length of a comment.
    #[test]
    fn a_jpeg_with_a_comment_longer_than_it_says_is_shown() {
        let page = testbooks::encode(&[90; 16 * 8], 16, 8, 1, testbooks::Format::Jpeg);
        let with_comment =
            |length: u8| [&page[..2], &[0xff, 0xfe, 0, length], b"made by\0", &page[2..]].concat();
        let (right, short) = (with_comment(10), with_comment(8));
        assert_eq!(size(&short).unwrap(), (16, 8));
        assert_eq!(decode(&short).unwrap().data, decode(&right).unwrap().data);
        assert!(size(&short[..20]).is_err());
    }

    /// Without the header of its chunk, the parser that reads only the size does not know the image.
    #[test]
    fn a_huge_webp_without_a_chunk_header_is_refused() {
        // The sides are 16383 pixels each, stored as 14 bits less one.
        let file = [&b"RIFF\x20\0\0\0WEBP\x2f"[..], &0x0fff_bffeu32.to_le_bytes(), &[0; 16]].concat();
        assert!(size(&file).is_err());
        let e = decode(&file).err().unwrap();
        assert!(matches!(e, Error::TooLarge(_)), "{e}");
    }

    fn bmp_file(w: i32, h: i32, bits: u16, compression: u32, extra: &[u8], pixels: &[u8]) -> Vec<u8> {
        let start = 54 + extra.len() as u32;
        let header = 40 + if compression == 3 { extra.len() as u32 } else { 0 };
        [
            &b"BM"[..],
            &[0; 8],
            &start.to_le_bytes(),
            &header.to_le_bytes(),
            &w.to_le_bytes(),
            &h.to_le_bytes(),
            &1u16.to_le_bytes(),
            &bits.to_le_bytes(),
            &compression.to_le_bytes(),
            &[0; 20],
            extra,
            pixels,
        ]
        .concat()
    }

    #[test]
    fn every_kind_of_bmp_is_shown_the_right_way_up() {
        let black_and_white = [0, 0, 0, 0, 255, 255, 255, 0];
        let masks = |alpha: u32| -> Vec<u8> {
            [0xff_0000, 0xff00, 0xff, alpha].iter().flat_map(|m: &u32| m.to_le_bytes()).collect()
        };
        let oldest = [
            &b"BM"[..],
            &[0; 8],
            &26u32.to_le_bytes(),
            &12u32.to_le_bytes(),
            &[1, 0, 2, 0, 1, 0, 24, 0],
            &[255, 255, 255, 0, 0, 0, 0, 0],
        ]
        .concat();
        for (name, file) in [
            ("bottom to top", bmp_file(1, 2, 24, 0, &[], &[255, 255, 255, 0, 0, 0, 0, 0])),
            ("top to bottom", bmp_file(1, -2, 24, 0, &[], &black_and_white)),
            ("32 bits", bmp_file(1, -2, 32, 0, &[], &black_and_white)),
            ("empty transparency", bmp_file(1, -2, 32, 3, &masks(0xff00_0000), &black_and_white)),
            ("oldest header", oldest),
        ] {
            assert_eq!(size(&file).unwrap(), (1, 2), "{name}");
            let px = decode(&file).unwrap();
            assert_eq!((px.w, px.h, px.channels, px.data), (1, 2, 1, vec![0, 255]), "{name}");
            assert!(decode(&file[..file.len() - 5]).is_err(), "{name}");
        }
        let transparent = [9, 9, 9, 0, 0, 0, 0, 255];
        let file = bmp_file(1, -2, 32, 3, &masks(0xff00_0000), &transparent);
        assert_eq!(decode(&file).unwrap().data, [255, 0]);
        // Run lengths: one black, end of line, one white, end of image.
        let palette = [&[0, 0, 0, 0, 255, 255, 255, 0][..], &[0; 254 * 4]].concat();
        let file = bmp_file(1, 2, 8, 1, &palette, &[1, 1, 0, 0, 1, 0, 0, 1]);
        assert_eq!(decode(&file).unwrap().data, [0, 255]);
    }

    #[test]
    fn a_huge_bmp_is_refused_before_memory_is_set_aside() {
        for h in [60_000, -60_000] {
            let file = bmp_file(60_000, h, 24, 0, &[], &[]);
            assert!(matches!(decode(&file), Err(Error::TooLarge(_))));
            assert!(matches!(bmp(&file), Err(Error::TooLarge(_))));
        }
    }

    /// The marker inside the second start of image hides the first frame from the parser that reads only the size.
    #[test]
    fn a_jpeg_without_a_height_is_refused_before_memory_is_set_aside() {
        let frame = |w: u16, h: u16| {
            let ([a, b], [c, d]) = (h.to_be_bytes(), w.to_be_bytes());
            [0xff, 0xc0, 0, 17, 8, a, b, c, d, 3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]
        };
        let scan = [0xff, 0xda, 0, 12, 3, 1, 0, 2, 0, 3, 0, 0, 63, 0];
        // Narrow enough to be harmless when it is not refused.
        let hidden = [&[0xff, 0xd8, 0xff, 0xd8, 0, 2], &frame(16, 0)[..], &scan].concat();
        let file = [&hidden[..], &[0xff, 0xd9, 0, 2], &frame(16, 16), &[0xff, 0xd9]].concat();
        assert_eq!(size(&file).unwrap(), (16, 16));
        let e = decode(&file).err().unwrap();
        assert_eq!(e.to_string(), "cannot read this: the image is empty");
    }
}
