use super::*;
use crate::library::{Indexer, Told};
use crate::testing::{state_for, window};
use std::time::Duration;

/// The window's state and settings let go however the test ends.
struct Held;
impl Drop for Held {
    fn drop(&mut self) {
        crate::STATE.with(|s| *s.borrow_mut() = None);
    }
}

/// The button `id` pressed, wherever the menu is scrolled to.
fn press_id(app: &App, id: &str) {
    crate::testing::settle(app);
    crate::testing::all_by_id(app, id)
        .first()
        .unwrap_or_else(|| panic!("no {id}"))
        .invoke_accessible_default_action();
}

/// Frames gone from a root that answers are counted, asked about once,
/// and forgotten; those on a root that is offline, on one that reads
/// empty as a bare mount point does, and in a folder gone from under no
/// root are said and kept, their rows still there.
#[test]
fn settings_forgets_the_gone_and_keeps_what_may_be_away() {
    let dir = crate::testing::scratch_dir("missing-frames");
    let _held = Held;
    let [photos, drive, bare, loose] = ["photos", "drive", "bare", "loose"].map(|n| {
        let d = dir.join(n);
        std::fs::create_dir_all(&d).unwrap();
        d
    });
    let shoot = photos.join("shoot");
    std::fs::create_dir_all(&shoot).unwrap();
    let put = |p: PathBuf| {
        std::fs::write(&p, p.to_string_lossy().as_bytes()).unwrap();
        p
    };
    let kept = put(photos.join("kept.tif"));
    let gone = [
        put(photos.join("one.tif")),
        put(shoot.join("two.CR3")),
        put(shoot.join("two.JPG")),
    ];
    let away = [
        put(drive.join("a.tif")),
        put(bare.join("b.tif")),
        put(loose.join("c.tif")),
    ];
    let db = dir.join("index").join("library.sqlite");
    let index = |lib: &mut greycard_library::Library| {
        for d in [&photos, &drive, &bare, &loose] {
            lib.index_tree(d, &mut |_| {}).unwrap();
        }
    };
    {
        let mut lib = greycard_library::Library::open(&db).unwrap();
        // Another file in each, so a pass that finds the first gone does
        // not take the whole folder for a mount point with nothing on it.
        let others = [&drive, &bare, &shoot, &loose].map(|d| put(d.join("other.tif")));
        index(&mut lib);
        for p in gone.iter().chain(&away) {
            std::fs::remove_file(p).unwrap();
        }
        index(&mut lib);
        assert_eq!(lib.missing_files().unwrap().len(), 6);
        for p in others {
            std::fs::remove_file(p).unwrap();
        }
    }
    std::fs::remove_dir(&shoot).unwrap();
    std::fs::remove_dir(&drive).unwrap();
    std::fs::remove_dir(&loose).unwrap();

    let app = window(0);
    // Tall enough that the whole category is in view.
    app.window()
        .set_size(slint::LogicalSize::new(1400.0, 2000.0));
    let (state, worker) = state_for(&app, Vec::new());
    crate::STATE.with(|s| *s.borrow_mut() = Some(state.clone()));
    let (tx, rx) = std::sync::mpsc::channel();
    let indexer = Indexer::start(db.clone(), move |told| {
        let _ = tx.send(told);
    })
    .unwrap();
    let wait = |want: &dyn Fn(&Told) -> bool| loop {
        let told = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        if want(&told) {
            return told;
        }
    };
    wait(&|t| matches!(t, Told::Opened(_)));
    let idle = || {
        for _ in 0..2000 {
            if !indexing(&state.borrow()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the indexer never went idle");
    };
    {
        let mut st = state.borrow_mut();
        st.views.index = Some(indexer);
        st.views.index_reader = Some(greycard_library::Library::open_read_only(&db).unwrap());
        for root in [&photos, &bare] {
            st.views.library.roots.add(root).unwrap();
        }
        // Pulled, and the window has yet to notice.
        st.views.library.roots.add_checked(drive.clone()).unwrap();
        // Launch passes are not part of this.
        st.views.library.starting = false;
        st.views.library.launch_left = 0;
    }
    idle();
    let rows = || {
        let lib = greycard_library::Library::open_read_only(&db).unwrap();
        lib.missing_files().unwrap().len()
    };

    app.invoke_settings_asked();
    // The raw and its JPEG are one frame.
    assert_eq!(app.get_missing_frames(), 2);
    let said = app.get_missing_words().to_string();
    assert!(
        said.starts_with("2 missing frames, the oldest since 20"),
        "{said}"
    );
    let others = "3 others may be on an offline drive or a network folder, and are kept.";
    assert_eq!(app.get_missing_note(), others);

    // A pass under way: nothing offered, and a press does nothing.
    state.borrow_mut().views.library.launch_left = 1;
    app.invoke_missing_forget();
    assert_eq!(app.get_missing_frames(), 0);
    assert_eq!(
        app.get_missing_note(),
        "Nothing forgotten: the library is being indexed."
    );
    assert_eq!(rows(), 6);
    state.borrow_mut().views.library.launch_left = 0;

    // The first press asks, and forgets nothing; the second does.
    app.invoke_settings_asked();
    app.set_settings_category("Library".into());
    press_id(&app, "SettingsSheet::missing-ask");
    assert_eq!(rows(), 6);
    press_id(&app, "SettingsSheet::missing-confirm");
    let told = wait(&|t| matches!(t, Told::ForgotMissing(_)));
    idle();
    crate::library::told(&app, told);
    assert_eq!(app.get_missing_frames(), 0);
    assert_eq!(app.get_missing_words(), "No missing frames.");
    assert_eq!(
        app.get_missing_note(),
        format!("Forgot 2 missing frames. {others}")
    );
    assert_eq!(rows(), 3);
    assert!(kept.exists());

    let indexer = state.borrow_mut().views.index.take().unwrap();
    indexer.stop(Duration::from_secs(20));
    state.borrow_mut().views.index_reader = None;
    drop((app, worker, state));
}

/// A file there again that no pass has read, and one in a folder that is
/// there under no root: the first is neither offered nor kept as away,
/// the second is gone, since its folder says so.
#[test]
fn the_look_believes_the_disk_over_the_index() {
    let dir = crate::testing::scratch_dir("missing-look");
    std::fs::write(dir.join("back.tif"), b"x").unwrap();
    let missing = |n: &str| Missing {
        path: dir.join(n),
        since: 7,
    };
    let look = |far: Vec<PathBuf>| Look {
        rows: vec![missing("back.tif"), missing("gone.tif")],
        roots: Roots::default(),
        away: Vec::new(),
        far,
        apart: false,
    };
    assert_eq!(
        look(Vec::new()).run(),
        Found {
            gone: vec![missing("gone.tif")],
            away: Vec::new(),
            back: 1,
        }
    );
    // On a network mount neither is looked at.
    let found = look(vec![dir.to_path_buf()]).run();
    assert_eq!((found.gone.len(), found.away.len(), found.back), (0, 2, 0));
}

/// A file in a folder's place is "not there" for what was in it, as a
/// pass and a prune have it: gone under a root that answers, and kept
/// under none, as any folder that is gone.
#[test]
fn a_folder_that_is_a_file_now_has_lost_its_frames() {
    let dir = crate::testing::scratch_dir("missing-folder-file");
    std::fs::write(dir.join("shoot"), b"x").unwrap();
    let lost = Missing {
        path: dir.join("shoot").join("a.tif"),
        since: 7,
    };
    let look = |roots: Roots| Look {
        rows: vec![lost.clone()],
        roots,
        away: Vec::new(),
        far: Vec::new(),
        apart: false,
    };
    let mut under = Roots::default();
    under.add(&dir).unwrap();
    assert_eq!(look(under).run().gone, std::slice::from_ref(&lost));
    assert_eq!(
        look(Roots::default()).run().away,
        std::slice::from_ref(&lost)
    );
}
