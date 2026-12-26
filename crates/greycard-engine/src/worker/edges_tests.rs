//! The open frame's corners past the picture's edge (`Job::Edges`): made
//! of the picture on the device and on the CPU, asked again after a newer
//! develop, and shown by a save's pictures.

use greycard_edit::geometry::{Crop, Geometry};
use greycard_render::edges::{Edges, Reach};

use super::tests::skipped;
use super::*;
use crate::ai::NoFill;

const W: usize = 600;
const H: usize = 400;

/// Turned with the whole frame kept, its corners filled.
fn turned(angle: f32) -> Edit {
    Edit {
        geometry: Geometry {
            angle,
            crop: Some(Crop::of([0.0, 0.0, 1.0, 1.0])),
            past_edge: true,
            fill_edge: true,
            ..Geometry::default()
        },
        ..Edit::default()
    }
}

fn reach_of(edit: &Edit) -> Reach {
    Reach::of(&edit.geometry, W, H, None).unwrap().unwrap()
}

#[derive(Debug)]
enum Said {
    Developed(u64),
    Edges(u64, Reach, Result<Arc<Edges>, NoFill>),
    Kept,
}

struct Open {
    worker: Worker,
    heard: std::sync::mpsc::Receiver<Said>,
    path: std::path::PathBuf,
    dir: crate::testing::Scratch,
    /// Lets the worker go on from the first develop with fills to come.
    go: Option<std::sync::mpsc::Sender<()>>,
}

/// A frame open under `edit`, its first develop landed, LaMa answering
/// `lama` where there is one.
fn open(name: &str, edit: &Edit, gpu: Option<greycard_gpu::Context>, lama: Option<f32>) -> Open {
    let dir = crate::testing::scratch_dir(name);
    let path = dir.join("frame.dng");
    crate::testing::linear_dng(&path, W, H, "Test", "Cam");
    let (tx, heard) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let wait = Mutex::new(Some(wait));
    let worker = Worker::new(move |o| {
        let said = match o {
            Outcome::Developed {
                generation, fills, ..
            } => {
                // Held in the first with fills to come.
                let held = !fills.pending.is_empty();
                let _ = tx.lock().unwrap().send(Said::Developed(generation));
                if held && let Some(wait) = wait.lock().unwrap().take() {
                    let _ = wait.recv();
                }
                return;
            }
            Outcome::Edges {
                generation,
                reach,
                edges,
            } => Said::Edges(generation, reach, edges),
            Outcome::EditedKept { .. } => Said::Kept,
            _ => return,
        };
        let _ = tx.lock().unwrap().send(said);
    });
    worker.models_by_test(greycard_ai::Store::at(dir.join("models")));
    if let Some(v) = lama {
        worker.lama_by_test(v);
    }
    if let Some(ctx) = gpu {
        worker.set_context(ctx);
    }
    worker.set_thumb_cache(Some(
        greycard_library::thumbs::Thumbs::at(
            dir.join("thumbs"),
            greycard_library::thumbs::DEFAULT_CAP,
        )
        .with_previews(
            crate::edited_pictures::BIG,
            greycard_library::thumbs::DEFAULT_PREVIEW_CAP,
        ),
    ));
    worker.send(Job::Open {
        path: path.clone(),
        version: None,
        edit: edit.clone(),
        generation: 1,
        seed_blend: false,
        turn: 0,
        stance_known: false,
        learned: Vec::new(),
    });
    let open = Open {
        worker,
        heard,
        path,
        dir,
        go: Some(go),
    };
    assert!(matches!(open.next(), Said::Developed(1)));
    open
}

impl Open {
    fn next(&self) -> Said {
        self.heard
            .recv_timeout(std::time::Duration::from_secs(120))
            .expect("the worker answers")
    }

    /// Nothing said for well past the quiet the worker waits.
    fn quiet(&self) {
        let said = self.heard.recv_timeout(super::keep::QUIET * 4);
        assert!(said.is_err(), "{said:?}");
    }

    fn develop(&self, edit: &Edit, generation: u64) {
        self.worker.send(Job::Develop {
            edit: edit.clone(),
            generation,
            turn: 0,
            of: None,
        });
    }

    fn save(&self, edit: &Edit) {
        self.worker.send(Job::Keep {
            frame: Frame::file(self.path.clone()),
            edit: edit.clone(),
            turn: 0,
            iso: None,
            start: None,
        });
    }

    fn ask(&self, edit: &Edit, generation: u64) {
        self.worker.send(Job::Edges {
            reach: reach_of(edit),
            generation,
            again: false,
        });
    }

    fn kept(&self, edit: &Edit) -> Option<Thumb> {
        let edited = self.worker.edited();
        let hash = greycard_library::hash_file(&self.path).unwrap();
        let key = edited.key_of(&self.path, edit);
        edited.lookup(
            &hash,
            crate::edited_pictures::BIG,
            crate::edited_pictures::Shows::Edit(key),
        )
    }

    fn done(self) {
        self.worker.stop();
        crate::testing::remove_dir_retry(&self.dir);
    }
}

/// The frame at `path` walked for an export under `edit`, on the CPU.
fn walked(
    path: &std::path::Path,
    edit: &Edit,
    models: &mut WorkerModels<'_>,
) -> (Arc<WorkingImage>, crate::finish::FinishInput, Vec<String>) {
    super::export::walk_for_export(
        crate::reduced::open(path).unwrap(),
        edit,
        0,
        models,
        None,
        &greycard_render::export::Settings::default(),
        &mut crate::walk::Kept::new(),
        &mut None,
    )
    .unwrap()
}

/// The devices these run on: none, and one where there is one.
fn gpus() -> Vec<Option<greycard_gpu::Context>> {
    let mut gpus = vec![None];
    match greycard_gpu::Context::own() {
        Ok(ctx) => gpus.push(Some(ctx)),
        Err(_) => skipped("the corners of a develop on the device"),
    }
    gpus
}

/// A save of a picture whose corners are filled waits for them, and its
/// pictures show them; one refused keeps none, and one with the fill off
/// is kept black at once.
#[test]
fn a_save_waits_for_the_corners_and_shows_them() {
    for gpu in gpus() {
        let device = gpu.is_some();
        let edit = turned(6.0);
        let open = open(&format!("edges-save-{device}"), &edit, gpu, Some(0.5));
        open.save(&edit);
        open.quiet();
        open.ask(&edit, 1);
        let Said::Edges(1, reach, Ok(made)) = open.next() else {
            panic!("filled");
        };
        assert_eq!((reach, made.size()), (reach_of(&edit), (W, H)));
        assert!(matches!(open.next(), Said::Kept));
        let picture = open.kept(&edit).expect("kept");
        let corner = &picture.rgb[..3];
        assert!(corner.iter().all(|&v| v > 60), "{corner:?} on {device}");
        // The fill off: another edit, black, with nothing to wait for.
        let mut off = edit.clone();
        off.geometry.fill_edge = false;
        open.save(&off);
        assert!(matches!(open.next(), Said::Kept));
        let picture = open.kept(&off).expect("kept");
        assert_eq!(picture.rgb[..3], [0, 0, 0]);
        open.done();
    }
}

/// With no model the corners are refused, and the edit's pictures are not
/// kept as though they were filled.
#[test]
fn refused_corners_keep_no_picture() {
    let edit = turned(6.0);
    let open = open("edges-refused", &edit, None, None);
    open.save(&edit);
    open.ask(&edit, 1);
    let Said::Edges(1, _, Err(why)) = open.next() else {
        panic!("refused");
    };
    assert!(!matches!(why, NoFill::GivenUp), "{why:?}");
    assert!(matches!(open.next(), Said::Kept));
    assert!(open.kept(&edit).is_none());
    open.done();
}

/// The corners asked of a develop a newer one has replaced are not
/// answered with the newer picture's, and the newer develop's are made
/// of it.
#[test]
fn a_newer_develop_has_corners_of_its_own() {
    for gpu in gpus() {
        let device = gpu.is_some();
        let edit = turned(6.0);
        let open = open(&format!("edges-newer-{device}"), &edit, gpu, Some(0.5));
        open.ask(&edit, 1);
        assert!(matches!(open.next(), Said::Edges(1, _, Ok(_))));
        let mut warm = edit.clone();
        warm.detail.clarity = 0.6;
        open.worker.send(Job::Develop {
            edit: warm.clone(),
            generation: 2,
            turn: 0,
            of: None,
        });
        assert!(matches!(open.next(), Said::Developed(2)));
        open.ask(&warm, 1);
        assert!(matches!(
            open.next(),
            Said::Edges(1, _, Err(NoFill::GivenUp))
        ));
        // The save of the newer edit is not given the older's.
        open.save(&warm);
        assert!(open.heard.recv_timeout(super::keep::QUIET * 4).is_err());
        open.ask(&warm, 2);
        assert!(matches!(open.next(), Said::Edges(2, _, Ok(_))));
        assert!(matches!(open.next(), Said::Kept));
        open.done();
    }
}

/// The corners the window is shown are those an export of the same edit
/// writes: the picture the export walks to is the one the worker has in
/// hand, on the CPU to the bit.
#[test]
fn the_window_and_the_export_fill_alike() {
    let edit = turned(6.0);
    let open = open("edges-export", &edit, None, Some(0.5));
    open.ask(&edit, 1);
    let Said::Edges(1, _, Ok(shown)) = open.next() else {
        panic!("filled");
    };
    let mut ai = Ai::for_test_on_disk(greycard_ai::Store::at(open.dir.join("models")));
    ai.set_providers_by_test(vec![greycard_ai::Provider::Cpu]);
    ai.forget(Some(open.path.clone()));
    // Another answer than the window's: the same strips are read from the
    // disk only where the export's picture is the window's.
    ai.fill_by_test = Some(0.9);
    let deliver: Deliver = Arc::new(|_| {});
    let mut models = WorkerModels::new(&mut ai, None, &deliver, 0);
    let (_, finish, left_out) = walked(&open.path, &edit, &mut models);
    assert!(left_out.is_empty(), "{left_out:?}");
    let written = finish.edges.expect("filled");
    assert_eq!(written.reach(), shown.reach());
    for (a, b) in written.strips().iter().zip(shown.strips()) {
        assert_eq!(
            a.as_ref().map(|s| (s.at, s.data.clone())),
            b.as_ref().map(|s| (s.at, s.data.clone()))
        );
    }
    open.done();
}

/// An export refused its corners writes them black and says so.
#[test]
fn an_export_refused_its_corners_says_so() {
    let edit = turned(6.0);
    let dir = crate::testing::scratch_dir("edges-export-refused");
    let path = dir.join("frame.dng");
    crate::testing::linear_dng(&path, W, H, "Test", "Cam");
    let deliver: Deliver = Arc::new(|_| {});
    let walk = |ai: &mut Ai, edit: &Edit| {
        let mut models = WorkerModels::new(ai, None, &deliver, 0);
        walked(&path, edit, &mut models)
    };
    let mut ai = Ai::for_test(
        greycard_ai::Store::at(dir.join("models")),
        vec![greycard_ai::Provider::Cpu],
    );
    ai.fill_by_test = Some(0.5);
    ai.ram_by_test = Some(Arc::new(std::sync::atomic::AtomicU64::new(1)));
    let (image, finish, left_out) = walk(&mut ai, &edit);
    assert!(finish.edges.is_none());
    assert_eq!(left_out.len(), 1, "{left_out:?}");
    assert!(left_out[0].starts_with("the corners: "), "{left_out:?}");
    let mut off = edit.clone();
    off.geometry.fill_edge = false;
    let (plain, unfilled, none) = walk(&mut ai, &off);
    assert!(none.is_empty());
    let settings = greycard_render::export::Settings::default();
    let file = |image: &WorkingImage, edit: &Edit, finish: &crate::finish::FinishInput| {
        let r = crate::finish::render(image, edit, finish, &settings).unwrap();
        let greycard_render::export::Pixels::Eight(px) = r.pixels else {
            panic!("eight bits")
        };
        px
    };
    assert!(file(&image, &edit, &finish) == file(&plain, &off, &unfilled));
    crate::testing::remove_dir_retry(&dir);
}

/// A frame whose removals borrowed the window's card memory has its
/// corners made of the picture it was left in memory, though they were
/// not to be filled as it developed, and at each reach asked.
#[test]
fn the_corners_are_filled_after_a_loan_of_the_windows_card() {
    let Some(ctx) = greycard_gpu::Context::own().ok() else {
        skipped("the corners after a loan");
        return;
    };
    let dir = crate::testing::scratch_dir("edges-loan");
    let path = dir.join("frame.dng");
    crate::testing::linear_dng(&path, 128, 96, "Test", "Cam");
    let (tx, heard) = std::sync::mpsc::channel();
    let tx = Mutex::new(tx);
    let worker = Worker::new(move |o| {
        let said = match o {
            Outcome::Developed { image, fills, .. } => {
                let in_memory = matches!(image, Developed::Halves(_));
                (fills.pending.is_empty().then_some(in_memory), None)
            }
            Outcome::Edges { reach, edges, .. } => (None, Some((reach, edges))),
            _ => return,
        };
        let _ = tx.lock().unwrap().send(said);
    });
    let next = || {
        heard
            .recv_timeout(std::time::Duration::from_secs(120))
            .expect("the worker answers")
    };
    worker.fill_by_test(0.5);
    worker.set_context(ctx);
    worker.free_by_test(crate::ai::remove_needs(512, false) - (1 << 29), 0, 0);
    worker.set_window_card(Arc::new(super::tests::HoldingWindow::default()));
    let mut edit = super::tests::three_removes();
    edit.geometry = turned(6.0).geometry;
    edit.geometry.fill_edge = false;
    worker.send(Job::Open {
        path: path.clone(),
        version: None,
        edit: edit.clone(),
        generation: 1,
        seed_blend: false,
        turn: 0,
        stance_known: false,
        learned: Vec::new(),
    });
    let in_memory = loop {
        if let (Some(in_memory), _) = next() {
            break in_memory;
        }
    };
    assert!(in_memory, "the last picture was sent in memory");
    for angle in [6.0, 20.0] {
        edit.geometry.angle = angle;
        edit.geometry.fill_edge = true;
        let reach = Reach::of(&edit.geometry, 128, 96, None).unwrap().unwrap();
        worker.send(Job::Edges {
            reach,
            generation: 1,
            again: false,
        });
        let (_, Some((at, made))) = next() else {
            panic!("the corners");
        };
        assert_eq!(at, reach);
        assert!(made.is_ok(), "at {angle}: {made:?}");
    }
    worker.stop();
    crate::testing::remove_dir_retry(&dir);
}

/// LaMa or its runtime not downloaded leaves the tile of a frame saved
/// unmarked, as a Fill without its model does; corners that failed mark it.
#[test]
fn only_corners_that_failed_mark_the_tile() {
    use crate::edited_pictures::Picture;
    use crate::reduced::Why;
    let says = |why| super::keep::why_no_corners(&why, false);
    let missing = says(NoFill::Missing(&greycard_ai::FILL));
    assert!(matches!(missing, Why::NoModel(_)), "{missing:?}");
    assert!(matches!(says(NoFill::Memory), Why::Without(_)));
    for (lama, picture) in [(None, Picture::Camera), (Some(-1.0), Picture::Unmade)] {
        let edit = turned(6.0);
        let open = open("edges-tile", &edit, None, lama);
        open.ask(&edit, 1);
        assert!(matches!(open.next(), Said::Edges(1, _, Err(_))));
        greycard_edit::Sidecar {
            line: greycard_edit::Line::of(edit.clone(), 0).unwrap(),
            ..Default::default()
        }
        .save(&open.path)
        .unwrap();
        open.save(&edit);
        assert!(matches!(open.next(), Said::Kept));
        let background = open.worker.background.as_ref().expect("a reducer");
        let frame = Frame::file(open.path.clone());
        let shown = background.reducer.wanted(&open.worker.edited(), &frame);
        assert_eq!(shown.picture, picture, "{lama:?}");
        open.done();
    }
}

/// A panic as the corners are made is answered, so the window waits for
/// nothing, and the next develop has its corners.
#[test]
fn a_panic_in_the_corners_is_answered() {
    let edit = turned(6.0);
    let open = open("edges-panic", &edit, None, Some(f32::NAN));
    open.ask(&edit, 1);
    let Said::Edges(1, reach, Err(NoFill::Failed(_))) = open.next() else {
        panic!("failed");
    };
    assert_eq!(reach, reach_of(&edit));
    open.worker.lama_by_test(0.5);
    open.develop(&edit, 2);
    assert!(matches!(open.next(), Said::Developed(2)));
    open.ask(&edit, 2);
    assert!(matches!(open.next(), Said::Edges(2, _, Ok(_))));
    open.done();
}

/// The making is given up for corners asked at another reach, for a newer
/// develop, and as the worker stops.
#[test]
fn the_making_gives_way() {
    let edit = turned(6.0);
    let open = open("edges-gives-way", &edit, None, Some(f32::INFINITY));
    let at_work = || std::thread::sleep(super::keep::QUIET * 4);
    open.ask(&edit, 1);
    at_work();
    let less = turned(30.0);
    assert_ne!(reach_of(&less), reach_of(&edit));
    open.ask(&less, 1);
    let Said::Edges(1, at, Err(NoFill::GivenUp)) = open.next() else {
        panic!("given up for the other reach");
    };
    assert_eq!(at, reach_of(&edit));
    at_work();
    open.develop(&less, 2);
    let Said::Edges(1, at, Err(NoFill::GivenUp)) = open.next() else {
        panic!("given up for the develop");
    };
    assert_eq!(at, reach_of(&less));
    assert!(matches!(open.next(), Said::Developed(2)));
    open.ask(&less, 2);
    at_work();
    assert!(open.worker.stop(), "ended at once");
    open.done();
}

/// Corners asked for while the edit's fills are still to be made, held up
/// by the editor being left, wait for them.
#[test]
fn the_corners_wait_for_the_fills() {
    let mut edit = super::tests::three_fills().1;
    edit.geometry = turned(6.0).geometry;
    let mut open = open("edges-fills", &edit, None, Some(0.5));
    open.worker.set_open_frame(None);
    open.go.take();
    open.ask(&edit, 1);
    open.quiet();
    open.worker
        .set_open_frame(Some(Frame::file(open.path.clone())));
    let mut rounds = 0;
    loop {
        match open.next() {
            Said::Developed(1) => rounds += 1,
            Said::Edges(1, _, made) => {
                assert!(made.is_ok(), "{made:?}");
                break;
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(rounds > 0);
    open.done();
}

/// Corners whose run failed are not run again until they are asked for
/// again (Try again).
#[test]
fn failed_corners_are_made_when_asked_again() {
    let edit = turned(6.0);
    let open = open("edges-again", &edit, None, Some(f32::NEG_INFINITY));
    let ask = |again| {
        open.worker.send(Job::Edges {
            reach: reach_of(&edit),
            generation: 1,
            again,
        });
        let Said::Edges(1, _, made) = open.next() else {
            panic!("the corners");
        };
        made
    };
    assert!(matches!(ask(false), Err(NoFill::Failed(_))));
    open.worker.lama_by_test(0.5);
    let kept = ask(false);
    assert!(matches!(kept, Err(NoFill::Failed(_))), "{kept:?}");
    assert!(ask(true).is_ok());
    open.done();
}

/// A save is given the corners made at its own crop, not those of the
/// angle before it.
#[test]
fn a_save_waits_for_the_corners_of_its_crop() {
    let (edit, less) = (turned(6.0), turned(30.0));
    assert_ne!(reach_of(&less), reach_of(&edit));
    let open = open("edges-crop", &edit, None, Some(0.5));
    open.ask(&edit, 1);
    assert!(matches!(open.next(), Said::Edges(1, _, Ok(_))));
    open.save(&less);
    open.quiet();
    open.ask(&less, 1);
    assert!(matches!(open.next(), Said::Edges(1, _, Ok(_))));
    assert!(matches!(open.next(), Said::Kept));
    assert!(open.kept(&less).is_some());
    open.done();
}

/// An export canceled as its corners are made ends there, with no file to
/// write.
#[test]
fn an_export_canceled_in_its_corners_stops() {
    let edit = turned(6.0);
    let mut ai = Ai::for_test(
        greycard_ai::Store::at("no-store"),
        vec![greycard_ai::Provider::Cpu],
    );
    ai.fill_by_test = Some(f32::INFINITY);
    let deliver: Deliver = Arc::new(|_| {});
    let stop = greycard_core::stop::Stop::new();
    let mut models = WorkerModels::new(&mut ai, None, &deliver, 0).with_stop(stop.clone());
    let cancel = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        stop.stop();
    });
    let image = WorkingImage::new(W, H);
    let mut finish = FrameDevelop::of_image(image.clone()).finish_input();
    let mut left_out = Vec::new();
    let ended = super::export::fill_edges(&image, &edit, &mut finish, &mut models, &mut left_out);
    assert!(ended.is_err());
    assert!(finish.edges.is_none() && left_out.is_empty());
    cancel.join().unwrap();
}

/// A picture kept as halves is copied for the corners, and the copy is
/// asked for with them before it is made: refused there, no strip was
/// tried, whose own refusal would be kept.
#[test]
fn the_copy_for_the_corners_is_asked_for_before_it_is_made() {
    let reach = reach_of(&turned(6.0));
    let raw = Arc::new(super::tests::aberrated_frame(32, 24));
    let mut base = FrameKept::walked(&raw, &Edit::default(), 0);
    base.kept.take_working(crate::stages::Keep::Developed);
    let picture = WorkingImage::new(W, H);
    base.for_edges = Some(Arc::new(greycard_render::halves::Halves::from_image(
        &picture, None,
    )));
    let mut ai = Ai::for_test(
        greycard_ai::Store::at("no-store"),
        vec![greycard_ai::Provider::Cpu],
    );
    ai.fill_by_test = Some(0.5);
    let canvas = reach.canvas(W, H);
    // Enough for the strips, and not for the copy beside them.
    let strips = ((canvas.0 * canvas.1) * 12 + (canvas.0 * canvas.1 - W * H) * 28) as u64;
    let free = Arc::new(std::sync::atomic::AtomicU64::new(strips));
    ai.ram_by_test = Some(free.clone());
    let mut make = || super::edges::make(&mut base, None, None, &mut ai, reach, Arc::new(|| true));
    assert!(matches!(make(), Err(NoFill::Memory)));
    free.store(u64::MAX, std::sync::atomic::Ordering::SeqCst);
    let made = make();
    assert!(made.is_ok(), "{made:?}");
}
