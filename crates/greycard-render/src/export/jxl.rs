//! The JPEG XL export: 16-bit samples through jixel, which writes the
//! codestream and the boxes around it (§1053).

use super::{Output, Space};
use anyhow::{Result, anyhow};
use jixel::{
    CodingTransform, ColorEncoding, EncodeConfig, Primaries, Speed, encode_image_16bit,
    encode_image_gray_16bit,
};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// The Quality at which nothing is lost.
pub const LOSSLESS_QUALITY: u8 = 100;

/// The distance a Quality asks for: how far from the picture the file
/// may be, in the encoder's own unit, where 1 is a difference just seen
/// and smaller is closer. None is lossless, at [`LOSSLESS_QUALITY`].
///
/// Up to 95 a Quality scores as our JPEG at the same one does, in about
/// half the bytes. Twelve developed frames were scored (SSIMULACRA2) as JPEGs
/// at 75, 85, 92, 95, and 98 and by this encoder at distances 0.5, 1, 2,
/// and 3; the distances that score as the JPEGs do, read between those,
/// are 1.4, 1.0, 0.63, 0.43, and 0.25, the last two past the closest
/// scored. The curve is within 0.04 of the first four; under 75 it is
/// drawn on. Over 95 it falls faster than the scores ask, to the closest
/// the encoder has: the score hardly sees color noise, which the encoder
/// drops at any distance but that one.
pub fn distance(quality: u8) -> Option<f32> {
    let off = f32::from(LOSSLESS_QUALITY.checked_sub(quality)?);
    let curve = |off: f32| 0.145 * off.powf(0.7);
    match off {
        0.0 => None,
        1.0..=2.0 => Some(0.05 * off),
        2.0..5.0 => Some(0.1 + (off - 2.0) / 3.0 * (curve(5.0) - 0.1)),
        _ => Some(curve(off)),
    }
}

/// The name the format has for a space, for those it can say without a
/// profile and the encoder can name; none for the rest, which go in
/// under their profile. Every named one here has the sRGB curve, as the
/// file's values do.
fn named(space: &Output) -> Option<ColorEncoding> {
    if *space == Space::Srgb {
        Some(ColorEncoding::srgb())
    } else if *space == Space::DisplayP3 {
        Some(ColorEncoding::display_p3())
    } else if *space == Space::Rec2020 {
        Some(ColorEncoding {
            primaries: Primaries::Bt2020,
            ..ColorEncoding::srgb()
        })
    } else {
        None
    }
}

/// What goes into the file beside the pixels.
pub(super) struct Said {
    pub(super) exif: Option<Vec<u8>>,
    pub(super) xmp: Option<Vec<u8>>,
}

/// A JPEG XL of `pixels`, one channel each where `grey` and three where
/// not, whose values are in `space`.
///
/// A lossy file in a named space is coded in XYB, the format's own and
/// its smallest. In any other the samples are coded as they are, in
/// YCbCr: an XYB file under a profile asks every reader for a color
/// engine, and the encoder would take the values for the named space's.
pub(super) fn encode(
    pixels: &[u16],
    (width, height): (u32, u32),
    grey: bool,
    space: &Output,
    quality: u8,
    said: Said,
) -> Result<Vec<u8>> {
    // Fast: Medium is four times the wait for a few percent.
    let mut config = EncodeConfig::default()
        .with_speed(Speed::Fast)
        .with_num_threads(rayon::current_num_threads());
    config = match named(space) {
        Some(color) => config.with_color_encoding(color),
        None => config
            .with_icc_profile(space.icc()?)
            .with_coding_transform(CodingTransform::YCbCr),
    };
    config = match distance(quality) {
        Some(d) => config.with_distance(d),
        None => config.with_lossless(true),
    };
    if let Some(exif) = said.exif {
        config = config.with_exif(exif);
    }
    if let Some(xmp) = said.xmp {
        config = config.with_xmp(xmp);
    }
    let (w, h) = (width as usize, height as usize);
    // A young encoder: a panic in it is an export that failed, said so,
    // and not a worker gone.
    catch_unwind(AssertUnwindSafe(|| {
        if grey {
            encode_image_gray_16bit(pixels, w, h, &config)
        } else {
            encode_image_16bit(pixels, w, h, &config)
        }
    }))
    .map_err(|_| anyhow!("the JPEG XL encoder panicked"))?
    .map_err(|e| anyhow!("the JPEG XL encoder: {e:?}"))
}
