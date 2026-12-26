use std::sync::atomic::AtomicU64;

use greycard_edit::geometry::{Crop, Geometry};

use super::*;

fn picture(w: usize, h: usize) -> WorkingImage {
    let mut image = WorkingImage::new(w, h);
    for (i, px) in image.data.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let (x, y) = ((i % w) as f32, (i / w) as f32);
        *px = [
            0.1 + 0.4 * x / w as f32,
            0.1 + 0.4 * y / h as f32,
            0.2 + 0.05 * (x * 0.7).sin() * (y * 0.5).cos(),
        ];
    }
    image
}

fn turned(angle: f32) -> Geometry {
    Geometry {
        angle,
        crop: Some(Crop::of([0.0, 0.0, 1.0, 1.0])),
        past_edge: true,
        fill_edge: true,
        ..Geometry::default()
    }
}

fn reach_of(angle: f32, image: &WorkingImage) -> Reach {
    Reach::of(&turned(angle), image.width, image.height, None)
        .unwrap()
        .unwrap()
}

fn always() -> Arc<dyn Fn() -> bool + Send + Sync> {
    Arc::new(|| true)
}

/// Models on the disk under `dir`, LaMa's answer `v` everywhere.
fn ai_at(dir: &Path, v: f32) -> Ai {
    let mut ai = Ai::for_test_on_disk(Store::at(dir.join("models")));
    ai.set_providers_by_test(vec![Provider::Cpu]);
    ai.forget(Some(PathBuf::from("open.CR3")));
    ai.fill_by_test = Some(v);
    ai
}

/// Every pixel of the strips.
fn values(edges: &Edges) -> Vec<f32> {
    edges
        .strips()
        .iter()
        .flatten()
        .flat_map(|s| s.data.iter().map(|v| v.to_f32()))
        .collect()
}

/// A strip's region lies in the canvas, is covered but for the line
/// beside the picture, and is as deep as the strip: known from the
/// picture's side alone.
#[test]
fn a_strip_is_known_from_the_pictures_side() {
    let reach = Reach {
        left: 64,
        top: 128,
        right: 192,
        bottom: 256,
    };
    let size = (900, 700);
    let canvas = reach.canvas(size.0, size.1);
    for (side, (rect, deep)) in reach
        .strips(size.0, size.1)
        .into_iter()
        .zip([64.0, 192.0, 128.0, 256.0])
        .enumerate()
    {
        let rect = rect.unwrap();
        let r = region_of(side, rect, reach);
        assert!(r.x + r.width <= canvas.0 && r.y + r.height <= canvas.1);
        for y in 0..r.height {
            for x in 0..r.width {
                let on = (
                    (r.x + x) as i64 - reach.left as i64,
                    (r.y + y) as i64 - reach.top as i64,
                );
                assert_eq!(
                    r.cover[y * r.width + x] > 0.0,
                    rect.holds(on.0, on.1),
                    "side {side} at {on:?}"
                );
            }
        }
        let (window, depth) = window_for(&r, canvas.0, canvas.1);
        assert!((depth - deep).abs() <= deep * 0.1 + 1.0, "{side}: {depth}");
        assert!(window.width > rect.width || window.height > rect.height);
    }
}

/// A strip made while others are not has them as unknown, and what a
/// crop shows is put back after.
#[test]
fn the_strips_to_come_are_unknown() {
    let mut ai = Ai::for_test(Store::at("no-store"), vec![Provider::Cpu]);
    let size = (100, 80);
    let whole = Window {
        x: 0,
        y: 0,
        width: 100,
        height: 80,
    };
    assert_eq!(ai.hidden_key(whole, size), None);
    ai.set_unmade(vec![Window {
        x: 90,
        y: 0,
        width: 10,
        height: 80,
    }]);
    let hidden = ai.hidden(whole, size).expect("some");
    for (i, h) in hidden.iter().enumerate() {
        assert_eq!(*h, i % 100 >= 90);
    }
    assert!(ai.hidden_key(whole, size).is_some());
    let left = Window { width: 50, ..whole };
    assert_eq!(ai.hidden(left, size), None);
    ai.set_unmade(Vec::new());
    assert_eq!(ai.hidden_key(whole, size), None);

    let image = picture(400, 300);
    let shown = crate::shown::Shown::of(&turned(9.0), 400.0, 300.0, None);
    assert!(shown.is_some());
    ai.set_shown(shown);
    ai.fill_by_test = Some(0.5);
    ai.edges(&image, reach_of(5.0, &image), always()).unwrap();
    assert_eq!(ai.shown, shown);
    assert!(ai.unmade.is_empty() && ai.fill_wanted.is_none());
}

/// The strips are kept on the disk as a Fill is: read again for the same
/// picture and reach, and made again for another reach, another
/// picture, or another file.
#[test]
fn the_corners_are_kept_by_picture_and_reach() {
    let dir = crate::testing::scratch_dir("edges-kept");
    let image = picture(400, 300);
    let near = |edges: &Edges, v: f32| {
        let values = values(edges);
        !values.is_empty() && values.iter().all(|x| (x - v).abs() < 1e-3)
    };
    let mut ai = ai_at(&dir, 0.7);
    let five = reach_of(5.0, &image);
    let made = ai.edges(&image, five, always()).unwrap();
    assert!(near(&made, 0.7));
    assert_eq!((made.size(), made.reach()), ((400, 300), five));
    assert!(ai.fills.is_empty(), "not held a second time");
    // Another process, whose model would answer otherwise.
    let mut ai = ai_at(&dir, 0.2);
    assert!(near(&ai.edges(&image, five, always()).unwrap(), 0.7));
    // The angle turned further: the old strips are none of it.
    let more = reach_of(35.0, &image);
    assert_ne!(more, five);
    assert!(near(&ai.edges(&image, more, always()).unwrap(), 0.2));
    // And the first again, still there.
    assert!(near(&ai.edges(&image, five, always()).unwrap(), 0.7));
    // The picture developed otherwise.
    let mut warm = image.clone();
    for px in warm.data.as_chunks_mut::<3>().0 {
        px[0] *= 1.4;
    }
    assert!(near(&ai.edges(&warm, five, always()).unwrap(), 0.2));
    ai.forget(Some(PathBuf::from("another.CR3")));
    assert!(near(&ai.edges(&image, five, always()).unwrap(), 0.2));
    crate::testing::remove_dir_retry(&dir);
}

/// Short of the system's memory the corners are refused before anything
/// is made, and made once it can give it; a model that fails is asked
/// again only when they are; and one nobody wants any more is given up.
#[test]
fn the_corners_are_refused_as_a_fill_is() {
    let image = picture(400, 300);
    let reach = reach_of(5.0, &image);
    let mut ai = Ai::for_test(Store::at("no-store"), vec![Provider::Cpu]);
    ai.fill_by_test = Some(0.5);
    let free = Arc::new(AtomicU64::new(1000));
    ai.ram_by_test = Some(free.clone());
    let refused = ai.edges(&image, reach, always());
    assert!(matches!(refused, Err(NoFill::Memory)));
    // Room for the canvas and none for LaMa: refused by the Fill's own.
    free.store(100_000_000, std::sync::atomic::Ordering::SeqCst);
    let refused = ai.edges(&image, reach, always());
    assert!(matches!(refused, Err(NoFill::Memory)));
    free.store(u64::MAX, std::sync::atomic::Ordering::SeqCst);
    // That one is kept, as a Fill's is, until it is asked for again.
    let kept = ai.edges(&image, reach, always());
    assert!(matches!(kept, Err(NoFill::Memory)));
    ai.try_edges_again();
    assert!(ai.edges(&image, reach, always()).is_ok());

    ai.fill_by_test = Some(-1.0);
    let failed = ai.edges(&image, reach, always());
    assert!(matches!(failed, Err(NoFill::Failed(_))));
    ai.fill_by_test = Some(0.5);
    let gone = ai.edges(&image, reach, Arc::new(|| false));
    assert!(matches!(gone, Err(NoFill::GivenUp)));

    let mut none = Ai::for_test(Store::at("no-store"), vec![Provider::Cpu]);
    let missing = none.edges(&image, reach, always());
    assert!(missing.is_err());
}

/// What the strips take is worked out before anything is made: a byte
/// short of it they are refused with nothing remembered, and a copy of
/// the picture made for them counts beside.
#[test]
fn the_corners_memory_is_asked_for_first() {
    let image = picture(400, 300);
    let size = (400, 300);
    let reach = Reach {
        left: 64,
        top: 64,
        right: 64,
        bottom: 64,
    };
    let (canvas, strips) = (528 * 428, 528 * 428 - 400 * 300);
    // As measured (`the_corners_peak_memory_measured`).
    let needs = canvas * 12 + strips * 28;
    assert_eq!(corners_ram(size, reach), needs);
    let mut ai = Ai::for_test(Store::at("no-store"), vec![Provider::Cpu]);
    ai.fill_by_test = Some(0.5);
    let free = Arc::new(AtomicU64::new(needs));
    ai.ram_by_test = Some(free.clone());
    let give = |bytes| free.store(bytes, std::sync::atomic::Ordering::SeqCst);
    assert!(ai.corners_held(size, reach, false).is_ok());
    assert!(matches!(
        ai.corners_held(size, reach, true),
        Err(NoFill::Memory)
    ));
    give(needs + 400 * 300 * 12);
    assert!(ai.corners_held(size, reach, true).is_ok());
    give(needs - 1);
    let refused = ai.edges(&image, reach, always());
    assert!(matches!(refused, Err(NoFill::Memory)));
    // Refused before a strip was tried, whose own refusal is kept.
    give(u64::MAX);
    assert!(ai.edges(&image, reach, always()).is_ok());
}

/// Each strip is made of the picture with the strips before it in place,
/// the ones after it unknown, and nothing held back for the crop: read
/// back from the disk, where a fill is kept by all three.
#[test]
fn a_strip_is_made_beside_those_before_it() {
    let dir = crate::testing::scratch_dir("edges-order");
    let image = picture(400, 300);
    let reach = reach_of(5.0, &image);
    let mut ai = ai_at(&dir, 0.7);
    ai.set_shown(crate::shown::Shown::of(&turned(9.0), 400.0, 300.0, None));
    let made = ai.edges(&image, reach, always()).unwrap();

    let mut ai = ai_at(&dir, 0.2);
    let mut canvas = canvas_of(&image, reach);
    let rects = reach.strips(400, 300);
    let at = |r: Rect| Window {
        x: (r.x + reach.left as i64) as usize,
        y: (r.y + reach.top as i64) as usize,
        width: r.width,
        height: r.height,
    };
    for side in 0..4 {
        let rect = rects[side].expect("four sides");
        ai.set_unmade(rects[side + 1..].iter().flatten().map(|r| at(*r)).collect());
        let (patch, region) = (
            patch_of(side, rect, (400, 300)),
            region_of(side, rect, reach),
        );
        let kept = ai.fill_or_run(&patch, &region, &canvas, |_| false, &mut |_, _| {});
        assert!(kept.is_ok(), "the {} strip", SIDES[side]);
        let strip = made.strips()[side].as_ref().unwrap();
        let to = at(rect);
        for y in 0..to.height {
            for x in 0..to.width * 3 {
                canvas.data[((to.y + y) * canvas.width + to.x) * 3 + x] =
                    strip.data[y * to.width * 3 + x].to_f32();
            }
        }
    }
    crate::testing::remove_dir_retry(&dir);
}

/// The strips of two pictures at the same place are two fills where the
/// pictures' sizes differ.
#[test]
fn a_strip_is_kept_by_the_pictures_size() {
    let rect = Rect {
        x: -64,
        y: 0,
        width: 64,
        height: 300,
    };
    let of = |size| patch_of(0, rect, size).points;
    assert_eq!(of((400, 300)), of((400, 300)));
    assert_ne!(of((400, 300)), of((401, 300)));
}

/// A panic as a strip is made goes on to who asked, and leaves nothing of
/// the making behind for the next Fill.
#[test]
fn a_panic_leaves_nothing_of_the_making() {
    let image = picture(400, 300);
    let reach = reach_of(5.0, &image);
    let mut ai = Ai::for_test(Store::at("no-store"), vec![Provider::Cpu]);
    let shown = crate::shown::Shown::of(&turned(9.0), 400.0, 300.0, None);
    ai.set_shown(shown);
    ai.fill_by_test = Some(f32::NAN);
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ai.edges(&image, reach, always())
    }));
    assert!(panicked.is_err());
    assert!(ai.unmade.is_empty() && ai.fill_wanted.is_none());
    assert!(shown.is_some() && ai.shown == shown);
    ai.fill_by_test = Some(0.5);
    assert!(ai.edges(&image, reach, always()).is_ok());
}

/// The export's finish with the corners filled: nothing black where the
/// picture does not reach, the picture where it does to the bit, and
/// without them, or with the fill off, the file as it was.
#[test]
fn a_file_shows_the_corners_filled_or_black() {
    use greycard_render::export::{Pixels, Settings};
    let image = picture(400, 300);
    let mut ai = Ai::for_test(Store::at("no-store"), vec![Provider::Cpu]);
    ai.fill_by_test = Some(0.5);
    let mut edit = Edit {
        geometry: turned(5.0),
        ..Edit::default()
    };
    let mut input = crate::worker::FrameDevelop::of_image(image.clone()).finish_input();
    let settings = Settings {
        dither: false,
        ..Settings::default()
    };
    let file = |edit: &Edit, input: &crate::finish::FinishInput| {
        let r = crate::finish::render(&image, edit, input, &settings).unwrap();
        let Pixels::Eight(px) = r.pixels else {
            panic!("eight bits")
        };
        (px, r.picture)
    };
    let (black, rows) = file(&edit, &input);
    assert!(rows.is_some() && black[..3] == [0, 0, 0]);
    let edges = ai
        .edges(&image, reach_of(5.0, &image), always())
        .map(Arc::new)
        .unwrap();
    input.edges = Some(edges);
    let (filled, rows) = file(&edit, &input);
    assert!(rows.is_none(), "the frame is picture to its edges");
    assert!(filled.as_chunks::<3>().0.iter().all(|p| *p != [0, 0, 0]));
    let same = black
        .as_chunks::<3>()
        .0
        .iter()
        .zip(filled.as_chunks::<3>().0)
        .filter(|(a, b)| a == b)
        .count();
    assert!(same > 400 * 300 * 85 / 100, "{same}");
    // Off, strips left over from before are not read.
    edit.geometry.fill_edge = false;
    assert!(file(&edit, &input).0 == black);
}

/// LaMa itself on a picture turned 5 degrees: every strip is made, goes
/// on from the picture at its level where the two meet, and is not the
/// mirror it began as. Run with GREYCARD_MODELS at a store that holds
/// LaMa, and GREYCARD_CORNERS_OUT for the frame as a PPM.
#[test]
#[ignore = "runs LaMa: GREYCARD_MODELS names a store with it"]
fn lama_fills_the_corners() {
    let models = std::env::var_os("GREYCARD_MODELS").expect("GREYCARD_MODELS: a model store");
    let store = Store::at(PathBuf::from(models));
    assert!(store.have(&greycard_ai::FILL), "LaMa is in the store");
    let mut ai = Ai::for_test(store, Provider::available());
    let (w, h) = (1800, 1200);
    let mut image = picture(w, h);
    // A sky over a ground, with grain.
    for (i, px) in image.data.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        let grain = ((i as u32).wrapping_mul(2_654_435_761) >> 24) as f32 / 255.0 - 0.5;
        let sky = 0.35 + 0.25 * y as f32 / h as f32;
        let blade = 0.1 + 0.05 * (x as f32 * 0.21).sin() * (y as f32 * 0.13).cos();
        let base = if y < h * 3 / 5 {
            [sky * 0.7, sky * 0.9, sky * 1.2]
        } else {
            [blade, blade * 1.6, blade * 0.5]
        };
        *px = base.map(|v| v * (1.0 + 0.06 * grain));
    }
    let reach = reach_of(5.0, &image);
    let started = std::time::Instant::now();
    let edges = ai.edges(&image, reach, always()).unwrap();
    println!("{reach:?}: {:.2}s", started.elapsed().as_secs_f64());
    assert!(values(&edges).iter().all(|v| v.is_finite()));
    // The mean over a stretch of 60 by 8 just past each side against the
    // picture's just inside it.
    let mean = |x0: i64, y0: i64, w: i64, h: i64| {
        let mut sum = 0.0;
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                sum += Past::Made(&edges).load(&image, x, y)[1];
            }
        }
        sum / (w * h) as f32
    };
    let (iw, ih) = (w as i64, h as i64);
    for (name, past, on) in [
        ("left", mean(-8, 300, 8, 60), mean(0, 300, 8, 60)),
        ("right", mean(iw, 300, 8, 60), mean(iw - 8, 300, 8, 60)),
        ("top", mean(900, -8, 60, 8), mean(900, 0, 60, 8)),
        ("bottom", mean(900, ih, 60, 8), mean(900, ih - 8, 60, 8)),
    ] {
        println!("{name}: {past:.4} past the edge, {on:.4} on it");
        assert!((past - on).abs() < 0.12 * on, "{name}: {past} {on}");
    }
    let past = |p| greycard_render::geometry::apply_past(&image, &turned(5.0), p).unwrap();
    let (filled, mirrored) = (past(Past::Made(&edges)), past(Past::Mirrored));
    assert_ne!(filled.data, mirrored.data);
    if let Some(out) = std::env::var_os("GREYCARD_CORNERS_OUT") {
        let mut bytes = format!("P6 {} {} 255\n", filled.width, filled.height).into_bytes();
        let shown = |v: &f32| (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
        bytes.extend(filled.data.iter().map(shown));
        std::fs::write(out, bytes).unwrap();
    }
}

/// The process's peak memory over the corners of a picture, made and then
/// read from the disk, and what was asked for: `EDGES_W`, `EDGES_H`, and
/// `EDGES_ANGLE`, a grey answering for LaMa.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "a measurement, run with --ignored --nocapture"]
fn the_corners_peak_memory_measured() {
    let of = |name: &str, or: f32| {
        let set = std::env::var(name).ok();
        set.and_then(|v| v.parse().ok()).unwrap_or(or)
    };
    let (w, h) = (
        of("EDGES_W", 22000.0) as usize,
        of("EDGES_H", 3600.0) as usize,
    );
    let status = |key: &str| -> f64 {
        std::fs::read_to_string("/proc/self/status")
            .unwrap()
            .lines()
            .find(|l| l.starts_with(key))
            .and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())
            .unwrap()
            / 1024.0
    };
    let mut image = WorkingImage::new(w, h);
    for (i, px) in image.data.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let g = ((i as u32).wrapping_mul(2_654_435_761) >> 24) as f32 / 255.0 - 0.5;
        let v = 0.2 + 0.3 * (i / w) as f32 / h as f32 + 0.004 * g;
        *px = [v * 0.7, v * 0.9, v];
    }
    let reach = reach_of(of("EDGES_ANGLE", 8.0), &image);
    let dir = crate::testing::scratch_dir("edges-peak");
    let store = Store::at(dir.join("models"));
    for f in greycard_ai::FILL.files {
        let path = store.path(&greycard_ai::FILL, f);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::File::create(&path)
            .unwrap()
            .set_len(f.bytes)
            .unwrap();
    }
    greycard_ai::fill::load_by_test();
    for (side, rect) in reach.strips(w, h).into_iter().enumerate() {
        let Some(rect) = rect else { continue };
        let canvas = reach.canvas(w, h);
        let (window, _) = window_for(&region_of(side, rect, reach), canvas.0, canvas.1);
        eprintln!(
            "EDGESPEAK {}: {}x{}, a window of {}x{}, its fill asks {:.0} MB",
            SIDES[side],
            rect.width,
            rect.height,
            window.width,
            window.height,
            super::super::fill::fill_ram(window, Engine::Lama, false) as f64 / 1048576.0
        );
    }
    for what in ["made", "read"] {
        let mut ai = Ai::for_test_on_disk(store.clone());
        ai.set_providers_by_test(vec![Provider::Cpu]);
        ai.forget(Some(PathBuf::from("open.CR3")));
        let before = status("VmRSS:");
        std::fs::write("/proc/self/clear_refs", "5").unwrap();
        let t = std::time::Instant::now();
        ai.edges(&image, reach, always()).unwrap();
        eprintln!(
            "EDGESPEAK {w}x{h} {what}: {:.0} MB over the picture, asked {:.0} MB beside the fills, {:.0} s",
            status("VmHWM:") - before,
            corners_ram((w, h), reach) as f64 / 1048576.0,
            t.elapsed().as_secs_f64()
        );
    }
    crate::testing::remove_dir_retry(&dir);
}
