use super::*;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

fn stroke() -> (Patch, Arc<Region>, WorkingImage) {
    let image = WorkingImage::new(200, 100);
    let patch = Patch {
        id: 7,
        method: greycard_edit::retouch::Method::Fill,
        points: vec![[0.5, 0.25]],
        radius: 0.05,
        ..Default::default()
    };
    let region = patch.region(200, 100).unwrap();
    (patch, region, image)
}

fn on_disk(dir: &Path) -> Ai {
    let mut ai = Ai::for_test_on_disk(Store::at(dir.join("models")));
    ai.providers = vec![Provider::Cpu];
    ai.fill_by_test = Some(0.5);
    ai.forget(Some(PathBuf::from("open.CR3")));
    ai
}

fn marks(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("masks")).map_or(0, |entries| {
        entries
            .filter(|e| {
                let path = e.as_ref().unwrap().path();
                path.extension().is_some_and(|e| e == "making")
            })
            .count()
    })
}

/// A fill's mark is on the disk while it is made, and gone once it
/// ends, however it does.
#[test]
fn a_mark_stands_while_a_fill_is_made() {
    let dir = crate::testing::scratch_dir("fill-mark-stands");
    let (patch, region, image) = stroke();
    let mut ai = on_disk(&dir);
    let stood = Arc::new(AtomicBool::new(false));
    let asked = |ai: &mut Ai, then: fn() -> bool| {
        let (dir, stood) = (dir.to_path_buf(), stood.clone());
        stood.store(false, SeqCst);
        ai.set_fill_wanted(Some(Arc::new(move |_| {
            stood.store(marks(&dir) == 1, SeqCst);
            then()
        })));
    };
    asked(&mut ai, || false);
    let given_up = ai.fill(&patch, &region, &image);
    assert!(matches!(given_up, Err(NoFill::GivenUp)));
    assert!(stood.load(SeqCst));
    assert_eq!(marks(&dir), 0, "given up");

    asked(&mut ai, || panic!("in the making"));
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ai.fill(&patch, &region, &image).is_ok()
    }));
    assert!(caught.is_err() && stood.load(SeqCst));
    assert_eq!(marks(&dir), 0, "panicked");

    asked(&mut ai, || true);
    ai.fill_by_test = Some(-1.0);
    let failed = ai.fill(&patch, &region, &image);
    assert!(matches!(failed, Err(NoFill::Failed(_))) && stood.load(SeqCst));
    assert_eq!(marks(&dir), 0, "failed");

    asked(&mut ai, || true);
    ai.fill_by_test = Some(0.5);
    ai.fill(&patch, &region, &image).expect("made");
    assert!(stood.load(SeqCst));
    assert_eq!(marks(&dir), 0, "made");
}

/// The folder of [`a_fill_the_process_died_in_waits_for_its_row`], in
/// the process that dies there, and whether it dies in an export.
const DIES_IN: &str = "GREYCARD_TEST_DIES_IN";
const EXPORTING: &str = "GREYCARD_TEST_DIES_EXPORTING";

#[test]
#[ignore = "run by a_fill_the_process_died_in_waits_for_its_row, and ends the process"]
fn dies_in_a_fill() {
    let Some(dir) = std::env::var_os(DIES_IN) else {
        return;
    };
    let (patch, region, image) = stroke();
    let mut ai = on_disk(Path::new(&dir));
    if std::env::var_os(EXPORTING).is_some() {
        ai.set_patience(Some(Patience::of(1)));
    }
    ai.set_fill_wanted(Some(Arc::new(|_| std::process::exit(9))));
    let _ = ai.fill(&patch, &region, &image);
}

/// A process that dies making the stroke's fill in `dir`.
fn die(dir: &Path, exporting: bool) {
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child
        .args([
            "--exact",
            "--ignored",
            "ai::fill_mark::tests::dies_in_a_fill",
        ])
        .env(DIES_IN, dir);
    if exporting {
        child.env(EXPORTING, "1");
    }
    let died = child.output().unwrap();
    assert_eq!(died.status.code(), Some(9), "{died:?}");
    // Windows may let go of a dead process's locks a little late.
    let (patch, region, image) = stroke();
    let mut ai = on_disk(dir);
    let (window, _) = ai.window_of(&patch, &region, &image);
    let asked = Instant::now();
    while !exporting
        && ai.mark_left(&patch, &region, (200, 100), window).is_none()
        && asked.elapsed().as_secs() < 10
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// A fill the process died in does not start by itself at the next
/// opens of its frame, and is made once its row is pressed; an export
/// makes it all the same, and its mark goes.
#[test]
fn a_fill_the_process_died_in_waits_for_its_row() {
    let dir = crate::testing::scratch_dir("fill-mark-left");
    let (patch, region, image) = stroke();
    let retouch = Retouch {
        enabled: true,
        patches: vec![patch.clone()],
    };
    die(&dir, false);
    assert_eq!(marks(&dir), 1);
    for _ in 0..2 {
        let mut ai = on_disk(&dir);
        assert_eq!(ai.fills_unmade(&retouch, &image), 0);
        let why = ai.why_unmade(&patch, &region, &image);
        assert!(matches!(why, Some(NoFill::CutShort(_))));
        let waits = ai.fill_or_run(
            &patch,
            &region,
            &image,
            |_| panic!("started by itself"),
            &mut |_, _| {},
        );
        assert!(matches!(waits, Err(NoFill::CutShort(_))));
        assert!(ai.refused_for_now(&patch));
        assert_eq!(marks(&dir), 1);
    }
    let mut ai = on_disk(&dir);
    assert!(ai.why_unmade(&patch, &region, &image).is_some());
    ai.try_fill_again(patch.id);
    assert_eq!(marks(&dir), 0, "pressed");
    assert_eq!(ai.fills_unmade(&retouch, &image), 1);

    die(&dir, false);
    let mut ai = on_disk(&dir);
    assert!(ai.why_unmade(&patch, &region, &image).is_some());
    ai.set_patience(Some(Patience::of(1)));
    ai.fill(&patch, &region, &image).expect("exported");
    assert_eq!(marks(&dir), 0, "exported");
}

/// An export the process died in holds nothing back in the window.
#[test]
fn an_export_the_process_died_in_leaves_no_mark() {
    let dir = crate::testing::scratch_dir("fill-mark-export");
    let (patch, region, image) = stroke();
    die(&dir, true);
    assert_eq!(marks(&dir), 0);
    on_disk(&dir).fill(&patch, &region, &image).expect("made");
}

/// One press is enough for a fill that waits, though an export of it was
/// refused for memory or its model failed since, or before the window
/// came to it.
#[test]
fn one_press_frees_a_waiting_fill_after_an_export_failed() {
    let dir = crate::testing::scratch_dir("fill-mark-press");
    let (patch, region, image) = stroke();
    let retouch = Retouch {
        enabled: true,
        patches: vec![patch.clone()],
    };
    for (seen_first, runs) in [(true, false), (false, false), (true, true), (false, true)] {
        let mut ai = on_disk(&dir);
        let (window, _) = ai.window_of(&patch, &region, &image);
        let mark = ai.mark_path(&patch, &region, (200, 100), window).unwrap();
        std::fs::create_dir_all(mark.parent().unwrap()).unwrap();
        std::fs::write(&mark, b"").unwrap();
        if seen_first {
            assert!(ai.why_unmade(&patch, &region, &image).is_some());
        }
        ai.set_patience(Some(Patience::of(1)));
        if runs {
            ai.fill_by_test = Some(-1.0);
            let failed = ai.fill(&patch, &region, &image);
            assert!(matches!(failed, Err(NoFill::Failed(_))));
            // As a model that ran and failed is kept.
            ai.remember_failure(&patch, window, (200, 100), NoFill::Failed("bad".into()));
        } else {
            ai.ram_by_test = Some(Arc::new(std::sync::atomic::AtomicU64::new(1)));
            let refused = ai.fill(&patch, &region, &image);
            assert!(matches!(refused, Err(NoFill::Memory)));
        }
        ai.set_patience(None);
        ai.ram_by_test = None;
        ai.fill_by_test = Some(0.5);
        let why = ai.why_unmade(&patch, &region, &image);
        assert!(matches!(why, Some(NoFill::CutShort(_))));
        ai.try_fill_again(patch.id);
        assert_eq!(marks(&dir), 0);
        assert_eq!(ai.fills_unmade(&retouch, &image), 1);
    }
}

/// An export's fill removes the window's mark once it is on the disk for
/// the mark's own picture: not where the disk did not take it, nor for
/// another white balance's.
#[test]
fn an_export_removes_only_the_mark_of_the_fill_it_kept() {
    let dir = crate::testing::scratch_dir("fill-mark-kept");
    let (patch, region, image) = stroke();
    let mut warmer = image.clone();
    warmer.data.fill(0.4);
    let export = |image: &WorkingImage| {
        let mut ai = on_disk(&dir);
        ai.set_patience(Some(Patience::of(1)));
        ai.fill(&patch, &region, image).expect("exported");
        ai.set_patience(None);
        ai.failed_before(&patch, &region, image).is_some()
    };
    let mut ai = on_disk(&dir);
    let (window, _) = ai.window_of(&patch, &region, &image);
    let size = (200, 100);
    let print = window_print(&image, &region, window);
    let mark = ai.mark_path(&patch, &region, size, window).unwrap();
    // Left as a process that died leaves it.
    drop(Mark::set(mark.clone(), &print).expect("set"));
    let bytes: Vec<u8> = print
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    std::fs::write(&mark, bytes).unwrap();

    assert!(export(&warmer), "still waits");
    assert_eq!(marks(&dir), 1, "another picture's");

    // No fill can be written where folders have the names of its files.
    let masks = dir.join("masks");
    let fills = |masks: &Path| -> Vec<PathBuf> {
        let stem = mark.file_stem().unwrap().to_str().unwrap();
        (0..8)
            .map(|n| masks.join(format!("{stem}-{n}.fill")))
            .collect()
    };
    for file in fills(&masks) {
        let _ = std::fs::remove_file(&file);
        std::fs::create_dir_all(file.join("in the way")).unwrap();
    }
    assert!(export(&image), "still waits");
    assert_eq!(marks(&dir), 1, "not on the disk");
    for file in fills(&masks) {
        std::fs::remove_dir(file.join("in the way")).unwrap();
        std::fs::remove_dir(&file).unwrap();
    }

    assert!(!export(&image), "waits no more");
    assert_eq!(marks(&dir), 0, "kept");
}

/// A disk that refuses the mark's sync keeps none, and one that will not
/// let go of a mark has it heeded no more.
#[test]
fn a_disk_that_cannot_hold_a_mark_holds_no_fill_back() {
    let dir = crate::testing::scratch_dir("fill-mark-odd-disk");
    let path = dir.join("a.making");
    let full = |_: &File| Err(std::io::Error::from(std::io::ErrorKind::StorageFull));
    assert!(Mark::set_synced(path.clone(), &[], full).is_none());
    assert!(!path.exists());
    // Over one a crash left too.
    std::fs::write(&path, b"").unwrap();
    assert!(Mark::set_synced(path.clone(), &[], full).is_none());
    assert!(!left(&path));

    // A folder by its name stands for a mark that cannot be removed.
    let stuck = dir.join("b.making");
    std::fs::create_dir(&stuck).unwrap();
    let_go(&stuck);
    std::fs::remove_dir(&stuck).unwrap();
    std::fs::write(&stuck, b"").unwrap();
    assert!(!left(&stuck));
}

/// A mark set by a process still at its fill is none left by a crash,
/// nor is this process's own, which is set once.
#[test]
fn a_mark_in_hand_is_not_one_left() {
    let dir = crate::testing::scratch_dir("fill-mark-held");
    let path = dir.join("a.making");
    let mark = Mark::set(path.clone(), &[]).expect("set");
    assert!(!left(&path));
    assert!(Mark::set(path.clone(), &[]).is_none());
    drop(mark);
    assert!(!path.exists());

    let other = File::create(&path).unwrap();
    other.lock().unwrap();
    assert!(!left(&path));
    assert!(Mark::set(path.clone(), &[]).is_none());
    drop(other);
    assert!(left(&path));
    drop(Mark::set(path.clone(), &[]).expect("set over one left"));
    assert!(!path.exists());
}
