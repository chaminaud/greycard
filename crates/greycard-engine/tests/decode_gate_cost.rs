//! What the memory gate counts a 64 MP three-channel scan's background
//! develop at (`decode_gate::raw_cost`) against what the develop holds,
//! counted by the allocator: a linear DNG of 8100 by 7937, uncompressed
//! as a film scan's is, built in memory, decoded, and developed as a
//! thumbnail of a raw with no picture in it is
//! (`worker::thumbnail_of_raw`); an ordinary camera's 24 MP Bayer
//! frame, by the thumbnail's develop and the edit's pictures'; a float
//! linear frame, an HDR merge's; and picture files of each depth,
//! decoded whole (`decode_gate::picture_cost`). A binary of its own,
//! since the count is the whole process's, and its tests one at a time
//! ([`alone`]) for the same reason.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use std::sync::Arc;

use greycard_core::decode::Decoder;
use greycard_core::decode::rawler_backend::RawlerDecoder;
use greycard_core::raw::{
    Calibration, CfaPattern, LevelPattern, Levels, Orientation, RawFrame, Samples, SensorLayout,
};
use greycard_engine::stages::{Purpose, stages};
use greycard_engine::walk::{Input, Kept, NoHold, NoModels, plan, walk};
use greycard_engine::worker::THUMB_WIDTH;

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grew(by: usize) {
    let now = LIVE.fetch_add(by, Ordering::SeqCst) + by;
    PEAK.fetch_max(now, Ordering::SeqCst);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract, passed on.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract, passed on.
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract, passed on.
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller's contract, passed on.
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            if new_size >= layout.size() {
                grew(new_size - layout.size());
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::SeqCst);
            }
        }
        p
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// The tests' turn: the count is the whole process's, so one test's
/// allocations would be counted in another's peak.
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The most `f` had live at once over what was live before it.
fn peak_of<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    let out = f();
    (out, PEAK.load(Ordering::SeqCst) - before)
}

/// What the count may fall short by: the measure is the whole
/// process's, so the harness's own small allocations made while the
/// frame is held land in it.
const SLACK: u64 = 1 << 20;

/// Whether `counted` is at or over `measured`, give or take [`SLACK`],
/// and by no more than a quarter of it.
fn close_over(counted: u64, measured: u64) {
    let mb = |b: u64| b >> 20;
    assert!(
        counted + SLACK >= measured,
        "counted {} MiB, under the {} MiB held",
        mb(counted),
        mb(measured)
    );
    assert!(
        counted <= measured + measured / 4,
        "counted {} MiB, more than a quarter over the {} MiB held",
        mb(counted),
        mb(measured)
    );
}

#[test]
fn a_64_megapixel_scan_is_counted_at_what_its_develop_holds() {
    let _alone = alone();
    let (w, h) = (8100usize, 7937usize);
    let bytes = greycard_core::testing::own_render::linear_dng_sized(w, h);
    let file = bytes.len() as u64;
    // The file's bytes are live through the decode (read whole), and
    // may stay pooled through the develop (`decode::buffers`): counted
    // beside both.
    let (frame, decode) = peak_of(|| RawlerDecoder.decode_bytes(&bytes).expect("decodes"));
    drop(bytes);
    assert_eq!((frame.width, frame.height, frame.channels), (w, h, 3));
    let Samples::U16(samples) = &frame.samples else {
        panic!("a 16-bit scan decodes to 16-bit samples")
    };
    let samples = (samples.len() * 2) as u64;
    let (thumb, develop) = peak_of(|| {
        greycard_engine::worker::thumbnail_of_raw(&frame, THUMB_WIDTH).expect("develops")
    });
    assert!(thumb.0 > 0 && thumb.1 > 0);
    let measured = file + (decode as u64).max(samples + develop as u64);
    close_over(
        greycard_engine::decode_gate::raw_cost(w as u64, h as u64, 3, file),
        measured,
    );
}

/// A Bayer frame of `w` by `h`: a ramp.
fn bayer(w: usize, h: usize) -> RawFrame {
    let samples: Vec<u16> = (0..w * h)
        .map(|i| (200 + (i % w) * 3000 / w) as u16)
        .collect();
    RawFrame {
        make: "Test".into(),
        model: "Cam".into(),
        other_names: Vec::new(),
        width: w,
        height: h,
        channels: 1,
        layout: SensorLayout::Cfa(CfaPattern::rggb()),
        samples: Samples::U16(samples),
        levels: Levels {
            black: LevelPattern::uniform(64.0, 1),
            white: LevelPattern::uniform(4000.0, 1),
            black_deltas: None,
            saturation: None,
        },
        as_shot_coefficients: Some([2.0, 1.0, 1.6]),
        calibrations: vec![Calibration {
            illuminant: 21,
            color_matrix: vec![
                0.9766, -0.2953, -0.1254, -0.4276, 1.2116, 0.2433, -0.0437, 0.1336, 0.5131,
            ],
            forward_matrix: None,
        }],
        crop: None,
        orientation: Orientation::Normal,
        shot: Default::default(),
        dng: Default::default(),
    }
}

/// An ordinary camera's frame, and the edit's pictures' develop of it
/// as well as the thumbnail's: both under what is counted.
#[test]
fn a_24_megapixel_bayer_frame_is_counted_at_what_its_develop_holds() {
    let _alone = alone();
    let (w, h) = (6000usize, 4000usize);
    let frame = bayer(w, h);
    let held = (w * h * 2) as u64;
    let counted = greycard_engine::decode_gate::raw_cost(w as u64, h as u64, 1, 0);
    let (_, thumbnail) =
        peak_of(|| greycard_engine::worker::thumbnail_of_raw(&frame, THUMB_WIDTH).unwrap());
    close_over(counted, held + thumbnail as u64);
    let input = Input::Raw(Arc::new(frame));
    let edit = greycard_edit::Edit::default();
    let steps = stages(&edit, &Purpose::Reduced, &input.facts(0), None);
    let plan = plan(&steps, &Purpose::Reduced, false);
    let (_, reduced) = peak_of(|| {
        walk(
            &steps,
            &plan,
            &input,
            &mut Kept::new(),
            &mut NoModels,
            &mut None,
            &NoHold,
        )
        .expect("walks")
    });
    assert!(
        held + reduced as u64 <= counted,
        "the edit's pictures hold {} MiB, over the {} MiB counted",
        (held + reduced as u64) >> 20,
        counted >> 20
    );
}

/// A merge's float linear frame, three f32 samples a pixel, is counted
/// at what its develop holds: the figure every frame is counted at.
#[test]
fn a_float_linear_frame_is_counted_at_what_its_develop_holds() {
    let _alone = alone();
    let (w, h) = (4000usize, 3000usize);
    let mut samples = Vec::with_capacity(w * h * 3);
    for _ in 0..h {
        for x in 0..w {
            let v = 0.02 + 0.9 * x as f32 / w as f32;
            samples.extend([v, v * 0.9, v * 0.8]);
        }
    }
    let frame = RawFrame {
        channels: 3,
        layout: SensorLayout::Linear,
        samples: Samples::F32(samples),
        levels: Levels {
            black: LevelPattern::uniform(0.0, 3),
            white: LevelPattern::uniform(1.0, 3),
            black_deltas: None,
            saturation: None,
        },
        ..bayer(w, h)
    };
    let held = (w * h * 3 * 4) as u64;
    let (_, develop) =
        peak_of(|| greycard_engine::worker::thumbnail_of_raw(&frame, THUMB_WIDTH).unwrap());
    close_over(
        greycard_engine::decode_gate::raw_cost(w as u64, h as u64, 3, 0),
        held + develop as u64,
    );
}

/// A picture file decoded whole, at each depth a picture comes in, is
/// counted at no less than what a preview's decode (`camera`, the larger)
/// or a thumbnail's holds, and the preview's at no more than a quarter
/// over.
#[test]
fn a_picture_decoded_whole_is_counted_at_what_it_holds() {
    let _alone = alone();
    let (w, h) = (2000u32, 1500u32);
    let dir = greycard_core::testing::Scratch::new("decode-gate-pictures");
    let ramp = |x: u32| x as f32 / w as f32;
    // Each untagged, so sRGB, but the float one, which is profiled.
    let pictures: [(&str, image::DynamicImage, u64, u64, bool); 4] = [
        (
            "grey8.png",
            image::GrayImage::from_fn(w, h, |x, _| image::Luma([(ramp(x) * 255.0) as u8])).into(),
            1,
            1,
            false,
        ),
        (
            "grey16.png",
            image::ImageBuffer::<image::Luma<u16>, _>::from_fn(w, h, |x, _| {
                image::Luma([(ramp(x) * 65535.0) as u16])
            })
            .into(),
            2,
            2,
            false,
        ),
        (
            "rgb16.png",
            image::ImageBuffer::<image::Rgb<u16>, _>::from_fn(w, h, |x, _| {
                let v = (ramp(x) * 65535.0) as u16;
                image::Rgb([v, v / 2, v / 3])
            })
            .into(),
            6,
            2,
            false,
        ),
        (
            "float.tif",
            image::Rgb32FImage::from_fn(w, h, |x, _| {
                let v = ramp(x);
                image::Rgb([v, v * 0.5, v * 0.25])
            })
            .into(),
            12,
            4,
            true,
        ),
    ];
    for (name, picture, bpp, bpc, profiled) in pictures {
        let path = dir.path().join(name);
        picture.save(&path).expect("saved");
        drop(picture);
        let counted = greycard_engine::decode_gate::picture_cost(
            u64::from(w),
            u64::from(h),
            bpp,
            bpc,
            profiled,
        );
        let (preview, previewed) = peak_of(|| {
            greycard_engine::camera::camera_picture_at_least(&path, w).expect("decodes")
        });
        drop(preview);
        let (thumb, thumbnailed) =
            peak_of(|| greycard_engine::worker::thumbnail(&path, THUMB_WIDTH).expect("decodes"));
        drop(thumb);
        assert!(
            thumbnailed as u64 <= counted,
            "{name}: a thumbnail holds {} KiB, over the {} KiB counted",
            thumbnailed >> 10,
            counted >> 10
        );
        close_over(counted, previewed as u64);
    }
}

/// A JPEG XL is counted at what its decoder may hold beside the picture,
/// by its samples, and by what the file is and not its name.
#[test]
fn a_jpeg_xl_is_counted_with_its_decoder_whatever_its_name() {
    use greycard_render::export::{Format, Origin, Pixels, Rendered, Settings, encode};
    let _alone = alone();
    let (w, h) = (1500u32, 1000u32);
    let rendered = Rendered {
        width: w,
        height: h,
        pixels: Pixels::Sixteen((0..w * h * 3).map(|i| (i * 7 % 60_000) as u16).collect()),
        picture: None,
    };
    let dir = greycard_core::testing::Scratch::new("decode-gate-jxl");
    for (quality, name) in [(100, "whole.jxl"), (92, "lossy.jxl"), (92, "named.jpg")] {
        let settings = Settings {
            format: Format::JpegXl,
            quality,
            ..Settings::default()
        };
        let path = dir.join(name);
        let file = encode(&rendered, &settings, None, &Origin::default()).expect("encodes");
        std::fs::write(&path, file).expect("written");
        let decoder = greycard_core::picture::picture_decoder(
            image::ImageReader::open(&path)
                .expect("opens")
                .with_guessed_format()
                .expect("read"),
        )
        .expect("a head");
        let to_srgb = greycard_core::picture::ToSrgb::of_profile(None).expect("sRGB");
        let counted = greycard_engine::decode_gate::picture_cost_of(&decoder, &to_srgb);
        // 24 bytes a pixel beside the picture, for a file of one frame,
        // and its threads' own.
        let picture = greycard_engine::decode_gate::picture_cost(
            u64::from(w),
            u64::from(h),
            u64::from(image::ImageDecoder::color_type(&decoder).bytes_per_pixel()),
            2,
            false,
        );
        assert_eq!(counted, picture + decoder.working(), "{name}");
        assert!(decoder.working() > 24 * u64::from(w * h), "{name}");
        drop(decoder);
        let (thumb, held) =
            peak_of(|| greycard_engine::worker::thumbnail(&path, THUMB_WIDTH).expect("decodes"));
        drop(thumb);
        assert!(
            held as u64 <= counted,
            "{name}: {} KiB held, {} KiB counted",
            held >> 10,
            counted >> 10
        );
    }
}

/// A DNG's cost is read from its tags, before the decode and in place
/// of one: the reading holds a sliver of what the frame would, and
/// never a buffer the file's length.
#[test]
fn a_dngs_cost_is_read_without_decoding_it() {
    let _alone = alone();
    let (w, h) = (4000usize, 3000usize);
    let dir = greycard_core::testing::Scratch::new("decode-gate-dng");
    let bytes = greycard_core::testing::own_render::linear_dng_sized(w, h);
    let file = bytes.len() as u64;
    // A DNG under another raw's name is known by its tags.
    for name in ["scan.dng", "scan.nef"] {
        let path = dir.path().join(name);
        std::fs::write(&path, &bytes).expect("written");
        let (counted, held) = peak_of(|| greycard_engine::decode_gate::raw_cost_of(&path));
        assert_eq!(
            counted,
            greycard_engine::decode_gate::raw_cost(w as u64, h as u64, 3, file),
            "{name}: its size and samples a pixel read from its tags"
        );
        assert!(
            (held as u64) < file / 64,
            "{name}: costing it held {} KiB, of a {} KiB file",
            held >> 10,
            file >> 10
        );
    }
}
