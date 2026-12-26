//! A JPEG XL opened as a picture: its header, its boxes, its metadata,
//! and its pixels, whatever they say. A picture past a few megapixels
//! is left at its header, as one asks for its memory before it is
//! found to be no picture.
#![no_main]

use greycard_core::picture::{decode_picture, jxl_size};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((w, h)) = jxl_size(data) else {
        return;
    };
    if u64::from(w) * u64::from(h) > 4_000_000 {
        return;
    }
    if let Ok(pic) = decode_picture(data) {
        assert_eq!((pic.image.width, pic.image.height), (w as usize, h as usize));
        assert!(pic.image.data.iter().all(|v| v.is_finite()));
    }
});
