//! A sidecar that could not follow its moved frame, on real files.

use std::path::{Path, PathBuf};

use greycard_edit::{Placement, SIDECAR_FOLDER, Sidecar};

use super::tests::scratch;
use super::*;
use crate::Library;
use crate::fixture::{A7, R5, write_frame};
#[cfg(unix)]
use crate::fixture::{Frame, R6};

fn quiet() -> impl FnMut(Progress<'_>) {
    |_| {}
}

/// A folder made to refuse writes until this is dropped or opened, so a
/// test that fails still has its scratch folder removed.
#[cfg(unix)]
struct Shut(PathBuf);

#[cfg(unix)]
impl Shut {
    /// None when the run writes there anyway (as root).
    fn new(dir: &Path) -> Option<Self> {
        let shut = Shut(dir.to_path_buf());
        shut.mode(0o555);
        let probe = dir.join("probe");
        if std::fs::write(&probe, "").is_ok() {
            std::fs::remove_file(&probe).unwrap();
            return None;
        }
        Some(shut)
    }

    fn mode(&self, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(mode)).unwrap();
    }
}

#[cfg(unix)]
impl Drop for Shut {
    fn drop(&mut self) {
        self.mode(0o755);
    }
}

/// `from/x.tif` with a hidden sidecar of `rating` stars and an aside
/// beside it, `to` with a hidden folder of its own, a frame in each so
/// neither is ever empty, and both indexed in a library on disk.
struct Shoot {
    dir: greycard_core::testing::Scratch,
    from: PathBuf,
    to: PathBuf,
    lib: Library,
}

impl Shoot {
    fn new(what: &str) -> Self {
        let dir = scratch(what);
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir(&from).unwrap();
        std::fs::create_dir(&to).unwrap();
        write_frame(&from.join("keep.tif"), &A7, 900);
        write_frame(&to.join("keep.tif"), &A7, 901);
        write_frame(&from.join("x.tif"), &R5, 1);
        rate(&from.join("x.tif"), 4);
        std::fs::write(aside(&from), "theirs").unwrap();
        Sidecar::folder_under(&to).unwrap();
        let mut lib = Library::open(&dir.join("library.db")).unwrap();
        lib.index_folder(&from, &mut quiet()).unwrap();
        lib.index_folder(&to, &mut quiet()).unwrap();
        Shoot { dir, from, to, lib }
    }

    /// The raw alone moved, as a file manager does.
    fn move_raw(&self) {
        std::fs::rename(self.from.join("x.tif"), self.to.join("x.tif")).unwrap();
    }

    fn pass(&mut self, dir: &Path) -> Report {
        self.lib.index_folder(dir, &mut quiet()).unwrap()
    }

    fn rating(&self) -> u8 {
        let row = self.lib.by_path(&self.to.join("x.tif")).unwrap().unwrap();
        row.meta.rating
    }

    fn done(self) {
        drop(self.lib);
        greycard_core::testing::remove_dir_retry(&self.dir);
    }
}

fn rate(raw: &Path, rating: u8) {
    let mut s = Sidecar::default();
    s.meta.rating = rating;
    s.save_unchecked(raw, Placement::Folder).unwrap();
}

fn hidden(folder: &Path) -> PathBuf {
    folder.join(SIDECAR_FOLDER)
}

fn gcd(folder: &Path) -> PathBuf {
    hidden(folder).join("x.tif.gcd")
}

fn aside(folder: &Path) -> PathBuf {
    hidden(folder).join("x.tif.gcd.other")
}

/// The bug: a destination that refuses the sidecar once. The row takes
/// the new path, and the pass after the folder takes writes again brings
/// the edit and its aside over, whichever of the two folders it is over.
#[cfg(unix)]
#[test]
fn a_sidecar_that_could_not_follow_lands_at_a_later_pass() {
    for over_the_old in [false, true] {
        let mut s = Shoot::new("owed-lands");
        let (from, to) = (s.from.clone(), s.to.clone());
        let Some(shut) = Shut::new(&hidden(&to)) else {
            return s.done();
        };
        s.move_raw();
        let report = s.pass(&to);
        assert_eq!((report.moved, report.carried), (1, 0), "{report:?}");
        assert!(gcd(&from).is_file(), "the edit is still whole");
        drop(shut);

        let report = s.pass(if over_the_old { &from } else { &to });
        assert_eq!(report.carried, 1, "over the old: {over_the_old}");
        assert!(gcd(&to).is_file() && !gcd(&from).exists());
        assert_eq!(std::fs::read_to_string(aside(&to)).unwrap(), "theirs");
        assert!(!aside(&from).exists());
        assert_eq!(s.rating(), 4, "the row says what landed");
        s.done();
    }
}

/// How many tries each sidecar owed has had.
fn tries(lib: &Library) -> Vec<u64> {
    let mut stmt = lib
        .conn
        .prepare("SELECT value FROM meta WHERE name LIKE 'owed_sidecar %' ORDER BY name")
        .unwrap();
    stmt.query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|v| serde_json::from_str::<serde_json::Value>(&v.unwrap()).unwrap())
        .map(|v| v["tries"].as_u64().unwrap())
        .collect()
}

/// The next start: the library closed and opened again, and its launch
/// walk of the root brings the edit over.
#[cfg(unix)]
#[test]
fn a_sidecar_owed_lands_in_the_walk_after_a_restart() {
    let mut s = Shoot::new("owed-restart");
    let (from, to) = (s.from.clone(), s.to.clone());
    let Some(shut) = Shut::new(&hidden(&to)) else {
        return s.done();
    };
    s.move_raw();
    s.pass(&to);
    drop(shut);
    drop(s.lib);
    s.lib = Library::open(&s.dir.join("library.db")).unwrap();
    let report = s.lib.index_tree(&s.dir, &mut quiet()).unwrap();
    assert_eq!(report.carried, 1, "{report:?}");
    assert!(gcd(&to).is_file() && !gcd(&from).exists());
    assert_eq!(s.rating(), 4);
    assert!(tries(&s.lib).is_empty(), "nothing owed any more");
    s.done();
}

/// Both exist: the frame was edited at its new place meanwhile. That
/// edit stays, the old one stays where it was, and it is not tried for
/// ever.
#[cfg(unix)]
#[test]
fn an_edit_made_at_the_new_place_is_never_written_over() {
    let mut s = Shoot::new("owed-both");
    let (from, to) = (s.from.clone(), s.to.clone());
    let Some(shut) = Shut::new(&hidden(&to)) else {
        return s.done();
    };
    s.move_raw();
    s.pass(&to);
    drop(shut);
    rate(&to.join("x.tif"), 2);
    let (theirs, ours) = (
        std::fs::read(gcd(&from)).unwrap(),
        std::fs::read(gcd(&to)).unwrap(),
    );
    assert_eq!(tries(&s.lib), [0]);
    let report = s.pass(&to);
    assert_eq!(report.carried, 0, "{report:?}");
    assert_eq!(std::fs::read(gcd(&to)).unwrap(), ours);
    assert_eq!(std::fs::read(gcd(&from)).unwrap(), theirs);
    assert!(aside(&from).is_file() && !aside(&to).exists());
    assert_eq!(s.rating(), 2);
    assert!(tries(&s.lib).is_empty(), "settled");
    s.done();
}

/// A destination that never takes a write: every frame is in the index
/// all the same, no edit is lost, and a pass makes one try there however
/// many frames are owed one, each in its turn.
#[cfg(unix)]
#[test]
fn a_destination_that_takes_no_write_costs_a_pass_one_try() {
    let mut s = Shoot::new("owed-refused");
    let (from, to) = (s.from.clone(), s.to.clone());
    for i in 0..3 {
        let raw = from.join(format!("y{i}.tif"));
        write_frame(&raw, &R5, 10 + i);
        rate(&raw, 3);
    }
    s.pass(&from);
    let Some(shut) = Shut::new(&hidden(&to)) else {
        return s.done();
    };
    s.move_raw();
    for i in 0..3 {
        let name = format!("y{i}.tif");
        std::fs::rename(from.join(&name), to.join(&name)).unwrap();
    }
    let report = s.pass(&to);
    assert_eq!((report.moved, report.missing), (4, 0), "{report:?}");
    for pass in 1..=8 {
        let report = s.pass(if pass % 2 == 0 { &to } else { &from });
        assert_eq!((report.carried, report.stopped), (0, false), "{report:?}");
        assert!(report.errors.is_empty(), "{report:?}");
        let tries = tries(&s.lib);
        assert_eq!(tries.iter().sum::<u64>(), pass, "{tries:?}");
        assert!(tries.iter().max().unwrap() - tries.iter().min().unwrap() <= 1);
    }
    let listed = s.lib.query(&crate::Filter::parse("").unwrap()).unwrap();
    assert_eq!(listed.len(), 6, "both folders' frames, each once");
    assert!(gcd(&from).is_file());
    drop(shut);
    assert_eq!(s.pass(&to).carried, 4, "all of them at once, then");
    s.done();
}

/// A move the editor made itself, its row told rather than found, or
/// told of a file that had none: what stayed behind is recorded and
/// follows at the next pass, with its aside.
#[test]
fn what_the_editors_own_move_left_behind_follows() {
    for had_row in [true, false] {
        let mut s = Shoot::new("owed-editor");
        let (from, to) = (s.from.clone(), s.to.clone());
        let (old, new) = (from.join("x.tif"), to.join("x.tif"));
        if !had_row {
            s.lib
                .conn
                .execute("DELETE FROM files WHERE path = ?", [path_bytes(&old)])
                .unwrap();
        }
        s.move_raw();
        assert_eq!(s.lib.file_moved(&old, &new).unwrap(), had_row);
        if !had_row {
            assert_eq!(
                s.lib
                    .index_moved(std::slice::from_ref(&old), &new)
                    .unwrap()
                    .0
                    .added,
                1
            );
        }
        assert_eq!(tries(&s.lib), [0], "had a row: {had_row}");
        let report = s.pass(&to);
        assert_eq!(report.carried, 1, "{report:?}");
        assert!(gcd(&to).is_file() && !gcd(&from).exists());
        assert!(aside(&to).is_file() && !aside(&from).exists());
        assert_eq!(s.rating(), 4);
        assert!(tries(&s.lib).is_empty());
        s.done();
    }
}

/// A file the editor moved that will not be read, with no row, or with
/// one there of the file it was moved over: nothing is recorded, which
/// is said, and once it is read its sidecar is owed and follows.
#[cfg(unix)]
#[test]
fn a_moved_file_that_would_not_be_read_is_asked_for_again() {
    use std::os::unix::fs::PermissionsExt;
    for over_another in [false, true] {
        let mut s = Shoot::new("owed-unread");
        let (from, to) = (s.from.clone(), s.to.clone());
        let (old, new) = (from.join("x.tif"), to.join("x.tif"));
        s.lib
            .conn
            .execute("DELETE FROM files WHERE path = ?", [path_bytes(&old)])
            .unwrap();
        if over_another {
            write_frame(&new, &A7, 9);
            s.lib.index_file(&new).unwrap();
            std::fs::remove_file(&new).unwrap();
        }
        s.move_raw();
        if over_another {
            let later = std::time::SystemTime::now() + std::time::Duration::from_secs(100);
            let file = std::fs::File::options().write(true).open(&new).unwrap();
            file.set_modified(later).unwrap();
        }
        let mode = |m| std::fs::set_permissions(&new, std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o000);
        if std::fs::File::open(&new).is_ok() {
            // Root reads it whatever its mode.
            mode(0o644);
            return s.done();
        }
        let was = std::slice::from_ref(&old);
        let (report, again) = s.lib.index_moved(was, &new).unwrap();
        assert!(again && !report.errors.is_empty(), "{report:?}");
        assert!(tries(&s.lib).is_empty());
        mode(0o644);
        let (_, again) = s.lib.index_moved(was, &new).unwrap();
        assert!(!again);
        assert_eq!(tries(&s.lib), [0]);
        assert_eq!(s.pass(&to).carried, 1);
        assert_eq!(s.rating(), 4);
        s.done();
    }
}

/// A look that says the file is not there, in whatever words the system
/// has for it (a folder on its way that is a file now), leaves the row it
/// had there owed the sidecar: only a look that says nothing asks again.
#[test]
fn a_moved_file_not_there_in_other_words_is_owed_by_its_row() {
    let mut s = Shoot::new("owed-not-there");
    let (old, new) = (s.from.join("x.tif"), s.to.join("x.tif"));
    s.lib
        .conn
        .execute("DELETE FROM files WHERE path = ?", [path_bytes(&old)])
        .unwrap();
    s.move_raw();
    s.lib.index_file(&new).unwrap();
    greycard_core::testing::remove_dir_retry(&s.to);
    std::fs::write(&s.to, b"a file").unwrap();
    let e = new.metadata().unwrap_err();
    assert!(greycard_edit::looked_not_there(&e), "{e}");
    let was = std::slice::from_ref(&old);
    let (_, again) = s.lib.index_moved(was, &new).unwrap();
    assert!(!again);
    assert_eq!(tries(&s.lib), [0]);
    s.done();
}

/// A file with no row the editor moved twice before it was read: what it
/// left at the first place follows, and of one left at each, the later.
#[test]
fn a_file_moved_twice_before_it_was_read_is_owed_what_it_left_last() {
    for left_at_both in [false, true] {
        let mut s = Shoot::new("owed-twice");
        let (from, mid, to) = (s.from.clone(), s.dir.join("mid"), s.to.clone());
        std::fs::create_dir(&mid).unwrap();
        let was = [from.join("x.tif"), mid.join("x.tif")];
        s.lib
            .conn
            .execute("DELETE FROM files WHERE path = ?", [path_bytes(&was[0])])
            .unwrap();
        s.move_raw();
        if left_at_both {
            rate(&was[1], 2);
        }
        s.lib.index_moved(&was, &to.join("x.tif")).unwrap();
        assert_eq!(s.pass(&to).carried, 1);
        assert_eq!(s.rating(), if left_at_both { 2 } else { 4 });
        assert_eq!(gcd(&from).exists(), left_at_both);
        s.done();
    }
}

/// The old folder away (its drive unplugged) is not the old sidecar
/// gone: the record waits, no try counted, and lands once it is back.
/// Once the folder is there and the sidecar is not, nothing is owed.
#[test]
fn an_old_folder_away_is_waited_for() {
    for gone in [false, true] {
        let mut s = Shoot::new("owed-away");
        let (from, to) = (s.from.clone(), s.to.clone());
        s.move_raw();
        s.lib
            .file_moved(&from.join("x.tif"), &to.join("x.tif"))
            .unwrap();
        let away = s.dir.join("away");
        std::fs::rename(&from, &away).unwrap();
        s.pass(&to);
        assert_eq!(tries(&s.lib), [0], "waited for");
        std::fs::rename(&away, &from).unwrap();
        if gone {
            std::fs::remove_file(gcd(&from)).unwrap();
            std::fs::remove_file(aside(&from)).unwrap();
        }
        assert_eq!(s.pass(&to).carried, usize::from(!gone));
        assert!(tries(&s.lib).is_empty());
        s.done();
    }
}

/// Another frame come to the old place under the old name has the
/// sidecar there for its own: it is not taken from it. Nor does a
/// record go to a row whose file is another than the one moved.
#[test]
fn a_sidecar_is_taken_from_no_other_frame_and_given_to_none() {
    let mut s = Shoot::new("owed-other");
    let (from, to) = (s.from.clone(), s.to.clone());
    s.move_raw();
    s.lib
        .file_moved(&from.join("x.tif"), &to.join("x.tif"))
        .unwrap();
    write_frame(&from.join("x.tif"), &A7, 77);
    assert_eq!(s.pass(&to).carried, 0);
    assert!(gcd(&from).is_file() && !gcd(&to).exists());
    assert!(tries(&s.lib).is_empty());

    std::fs::remove_file(from.join("x.tif")).unwrap();
    let id = row_at(&s.lib.conn, &path_bytes(&to.join("x.tif")))
        .unwrap()
        .unwrap()
        .id;
    owed::record(&s.lib.conn, id, "another file's", &from.join("x.tif"), true).unwrap();
    assert_eq!(s.pass(&to).carried, 0);
    assert!(gcd(&from).is_file() && !gcd(&to).exists());
    assert!(tries(&s.lib).is_empty());
    s.done();
}

/// A frame rewritten in place or moved on while it is owed its sidecar
/// still gets it, from where it was left to where the frame is now.
#[cfg(unix)]
#[test]
fn a_frame_changed_or_moved_on_is_still_owed() {
    let mut s = Shoot::new("owed-on");
    let (from, to) = (s.from.clone(), s.to.clone());
    let Some(shut) = Shut::new(&hidden(&to)) else {
        return s.done();
    };
    s.move_raw();
    s.pass(&to);
    write_frame(&to.join("x.tif"), &R5, 555);
    let report = s.pass(&to);
    assert_eq!(report.changed, 1, "{report:?}");
    let on = s.dir.join("on");
    std::fs::create_dir(&on).unwrap();
    write_frame(&on.join("keep.tif"), &A7, 902);
    std::fs::rename(to.join("x.tif"), on.join("x.tif")).unwrap();
    let report = s.pass(&on);
    assert_eq!((report.moved, report.carried), (1, 1), "{report:?}");
    assert!(gcd(&on).is_file() && !gcd(&from).exists());
    let row = s.lib.by_path(&on.join("x.tif")).unwrap().unwrap();
    assert_eq!(row.meta.rating, 4);
    drop(shut);
    s.done();
}

/// Another picture put where a frame owed its sidecar was, of another
/// camera or a moment later, is owed nothing: the old edit is not carried
/// to it, by a pass over either folder, and stays where it was left.
#[cfg(unix)]
#[test]
fn another_picture_in_the_frames_place_gets_no_edit_of_its() {
    let later = Frame {
        taken: "2024:08:24 15:32:40",
        ..R5
    };
    for other in [&R6, &later] {
        let mut s = Shoot::new("owed-another");
        let (from, to) = (s.from.clone(), s.to.clone());
        let Some(shut) = Shut::new(&hidden(&to)) else {
            return s.done();
        };
        s.move_raw();
        s.pass(&to);
        assert_eq!(tries(&s.lib), [0]);
        drop(shut);
        std::fs::remove_file(to.join("x.tif")).unwrap();
        write_frame(&to.join("x.tif"), other, 7);
        // The old folder's pass first: the row is still the frame's.
        assert_eq!(s.pass(&from).carried, 0);
        assert!(!gcd(&to).exists(), "carried to a file not read yet");
        let report = s.pass(&to);
        assert_eq!((report.changed, report.carried), (1, 0), "{report:?}");
        assert!(tries(&s.lib).is_empty());
        s.pass(&to);
        assert!(gcd(&from).is_file() && !gcd(&to).exists());
        assert_eq!(s.rating(), 0);
        s.done();
    }
}

/// Nor does it keep that picture from its own Lightroom develop.
#[cfg(unix)]
#[test]
fn another_picture_in_the_frames_place_takes_its_own_develop() {
    let mut s = Shoot::new("owed-another-lightroom");
    let to = s.to.clone();
    let Some((new, edit, lock)) = locked_edit(&mut s, true) else {
        return s.done();
    };
    s.lib.set_lightroom_takes(Some(Placement::Beside));
    s.pass(&to);
    assert!(Sidecar::find(&new).is_none(), "owed");
    std::fs::remove_file(&new).unwrap();
    write_frame(&new, &R6, 2);
    s.pass(&to);
    let taken = Sidecar::find(&new).expect("the develop taken");
    assert!(std::fs::read(taken).unwrap() != edit);
    drop(lock);
    assert_eq!(s.pass(&to).carried, 0);
    s.done();
}

/// The warnings said, by the test's own paths.
#[cfg(unix)]
struct Warned;

#[cfg(unix)]
static WARNED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

#[cfg(unix)]
impl log::Log for Warned {
    fn enabled(&self, meta: &log::Metadata<'_>) -> bool {
        meta.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            WARNED.lock().unwrap().push(record.args().to_string());
        }
    }

    fn flush(&self) {}
}

/// A first save at the new place ends the retry: the edit left behind is
/// said in the log, with where it is.
#[cfg(unix)]
#[test]
fn an_edit_left_for_good_by_a_save_at_the_new_place_is_said() {
    let _ = log::set_logger(&Warned);
    log::set_max_level(log::LevelFilter::Warn);
    let mut s = Shoot::new("owed-said");
    let (from, to) = (s.from.clone(), s.to.clone());
    let Some(shut) = Shut::new(&hidden(&to)) else {
        return s.done();
    };
    s.move_raw();
    s.pass(&to);
    drop(shut);
    rate(&to.join("x.tif"), 2);
    s.pass(&to);
    assert!(tries(&s.lib).is_empty(), "settled");
    let left = gcd(&from).display().to_string();
    let said = WARNED.lock().unwrap().clone();
    assert!(
        said.iter()
            .any(|l| l.contains("left at") && l.contains(&left)),
        "{said:?}"
    );
    s.done();
}

/// A Lightroom packet with a develop of `exposure` stops.
#[cfg(unix)]
fn packet(exposure: &str) -> String {
    format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about=""
    xmlns:xmp="http://ns.adobe.com/xap/1.0/"
    xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/"
   xmp:Rating="3" crs:Exposure2012="{exposure}" crs:HasSettings="True"/>
 </rdf:RDF>
</x:xmpmeta>"#
    )
}

/// A raw with an edit of ours moved to a folder where a Lightroom
/// develop is beside it, its own `.gcd` locked in where it was so that
/// the new folder would take the develop. The raw's new path, the edit's
/// bytes, and the lock; None where nothing locks (as root).
#[cfg(unix)]
fn locked_edit(s: &mut Shoot, indexed: bool) -> Option<(PathBuf, Vec<u8>, Shut)> {
    let raw = "IMG_1.CR3";
    let (old, new) = (s.from.join(raw), s.to.join(raw));
    write_frame(&old, &R5, 3);
    let mut edit = greycard_edit::Edit::default();
    edit.light.exposure = -0.5;
    let mut ours = Sidecar::default();
    assert!(ours.record(edit));
    ours.save_unchecked(&old, Placement::Folder).unwrap();
    if indexed {
        let from = s.from.clone();
        s.pass(&from);
    }
    let edit = std::fs::read(hidden(&s.from).join("IMG_1.CR3.gcd")).unwrap();
    let lock = Shut::new(&hidden(&s.from))?;
    lock.mode(0o000);
    std::fs::rename(&old, &new).unwrap();
    std::fs::write(s.to.join("IMG_1.xmp"), packet("+1.00")).unwrap();
    Some((new, edit, lock))
}

/// The lock off, the next pass lands the edit as it was.
#[cfg(unix)]
fn lands_whole(mut s: Shoot, new: &Path, edit: &[u8], lock: Shut) {
    assert!(Sidecar::find(new).is_none(), "a develop taken");
    drop(lock);
    let to = s.to.clone();
    assert_eq!(s.pass(&to).carried, 1);
    let landed = Sidecar::find(new).unwrap();
    assert!(std::fs::read(landed).unwrap() == edit, "the edit as it was");
    s.done();
}

/// A Lightroom develop beside a frame whose own edit is still to come is
/// not taken in its place, which would keep the edit out for good: not
/// by the pass that finds the move, nor by a later one for which the XMP
/// was rewritten, the raw changed, or takes were switched on since.
#[cfg(unix)]
#[test]
fn no_lightroom_develop_is_taken_while_the_edit_is_owed() {
    for later in ["none", "xmp", "raw", "takes"] {
        let mut s = Shoot::new("owed-lightroom");
        let to = s.to.clone();
        let Some((new, edit, lock)) = locked_edit(&mut s, true) else {
            return s.done();
        };
        if later != "takes" {
            s.lib.set_lightroom_takes(Some(Placement::Beside));
        }
        let report = s.pass(&to);
        assert_eq!((report.moved, report.carried), (1, 0), "{report:?}");
        match later {
            "xmp" => std::fs::write(to.join("IMG_1.xmp"), packet("+2.00")).unwrap(),
            "raw" => write_frame(&new, &R5, 4),
            _ => s.lib.set_lightroom_takes(Some(Placement::Beside)),
        }
        s.pass(&to);
        assert!(Sidecar::find(&new).is_none(), "taken after: {later}");
        lands_whole(s, &new, &edit, lock);
    }
}

/// The same for a move the editor made itself, whose row is read again
/// at the new place at once, with or without a row before it, and for
/// one moved on by hand while its edit is owed.
#[cfg(unix)]
#[test]
fn no_lightroom_develop_is_taken_after_the_editors_own_move() {
    for had_row in [true, false] {
        let mut s = Shoot::new("owed-lightroom-own");
        let Some((new, edit, lock)) = locked_edit(&mut s, had_row) else {
            return s.done();
        };
        let old = s.from.join("IMG_1.CR3");
        s.lib.set_lightroom_takes(Some(Placement::Beside));
        assert_eq!(s.lib.file_moved(&old, &new).unwrap(), had_row);
        if had_row {
            s.lib.index_file(&new).unwrap();
        } else {
            s.lib.index_moved(std::slice::from_ref(&old), &new).unwrap();
        }
        assert!(Sidecar::find(&new).is_none(), "had a row: {had_row}");
        let on = s.dir.join("on");
        std::fs::create_dir(&on).unwrap();
        for name in ["IMG_1.CR3", "IMG_1.xmp"] {
            std::fs::rename(s.to.join(name), on.join(name)).unwrap();
        }
        s.to = on.clone();
        assert_eq!(s.pass(&on).moved, 1);
        lands_whole(s, &on.join("IMG_1.CR3"), &edit, lock);
    }
}

/// Nor by an open, which reads the frame as its row knows it. One of a
/// frame owed nothing takes the develop.
#[cfg(unix)]
#[test]
fn an_open_takes_no_develop_while_the_edit_is_owed() {
    use crate::held::{FromRow, Knows, from_disk_knowing};
    let mut s = Shoot::new("owed-lightroom-open");
    let to = s.to.clone();
    let Some((new, edit, lock)) = locked_edit(&mut s, true) else {
        return s.done();
    };
    s.pass(&to);
    let row = s.lib.by_path(&new).unwrap().unwrap();
    let rows = s
        .lib
        .rows_of_with(std::slice::from_ref(&new), &mut |p| p.to_path_buf());
    let rows = rows.unwrap();
    let meta = rows[0].as_ref().unwrap();
    assert!(meta.owed && meta.id == row.id);
    let open = |path: &Path, knows: Knows| {
        let beside = Some(Placement::Beside);
        from_disk_knowing(path, beside, &Default::default(), |_, _| None, knows)
    };
    let held = open(&new, FromRow::of(meta).knows());
    assert!(held.from_row.owed && held.trouble.is_some());
    assert!(Sidecar::find(&new).is_none(), "a develop taken");
    let other = to.join("IMG_2.CR3");
    std::fs::write(&other, b"not a raw").unwrap();
    std::fs::write(to.join("IMG_2.xmp"), packet("+1.00")).unwrap();
    open(&other, Knows::NOTHING);
    assert!(Sidecar::find(&other).is_some(), "nothing to take");
    lands_whole(s, &new, &edit, lock);
}

/// The record of the frame at `path`, as its text.
fn record_of(lib: &Library, path: &Path) -> Option<String> {
    use rusqlite::OptionalExtension;
    lib.conn
        .query_row(
            "SELECT m.value FROM meta m JOIN files f ON m.name = 'owed_sidecar ' || f.id \
             WHERE f.path = ?",
            [path_bytes(path)],
            |r| r.get(0),
        )
        .optional()
        .unwrap()
}

/// A newer move of the frame recorded by another connection while a try
/// is out on the disk is kept, whatever the try comes to.
#[test]
fn a_record_written_during_a_try_is_kept() {
    // The try lands the sidecar, or, unanswered, is counted as failed.
    for lands in [true, false] {
        let mut s = Shoot::new("owed-raced");
        let (from, to) = (s.from.clone(), s.to.clone());
        let (old, new) = (from.join("x.tif"), to.join("x.tif"));
        s.move_raw();
        s.lib.file_moved(&old, &new).unwrap();
        let limit = std::time::Duration::from_secs(if lands { 20 } else { 1 });
        s.lib
            .set_network(|_| false, crate::NetworkReads { limit, at_once: 2 });
        let row = row_at(&s.lib.conn, &path_bytes(&new)).unwrap().unwrap();
        let (db, elsewhere) = (s.dir.join("library.db"), s.dir.join("elsewhere/x.tif"));
        let (hash, newer) = (row.hash.clone(), elsewhere.clone());
        let holding = super::tests::hold(
            &s.dir,
            Arc::new(move |p: &Path| {
                if p == old {
                    let other = Library::open(&db).unwrap();
                    owed::record(&other.conn, row.id, &hash, &newer, true).unwrap();
                    if !lands {
                        std::thread::sleep(std::time::Duration::from_secs(3));
                    }
                }
            }),
        );
        let report = s.pass(&to);
        assert_eq!(report.carried, usize::from(lands), "{report:?}");
        let kept = record_of(&s.lib, &new).expect("the newer record gone");
        let hex: String = path_bytes(&elsewhere)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert!(kept.contains(&hex), "lands: {lands}, {kept}");
        // The try left behind done with the folder before it goes.
        while !lands && !gcd(&to).is_file() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        drop(holding);
        s.done();
    }
}

/// Owed from one folder, then moved on out of another whose hidden
/// folder will not be looked at: the edit known of is still the one
/// owed. One seen there is the later edit, and takes its place.
#[cfg(unix)]
#[test]
fn a_look_refused_replaces_no_record() {
    for own_move in [true, false] {
        let mut s = Shoot::new("owed-unseen");
        let (from, to) = (s.from.clone(), s.to.clone());
        let (new, on) = (to.join("x.tif"), s.dir.join("on"));
        let Some(shut) = Shut::new(&hidden(&to)) else {
            return s.done();
        };
        s.move_raw();
        s.pass(&to);
        let was = record_of(&s.lib, &new).unwrap();
        shut.mode(0o000);
        std::fs::create_dir(&on).unwrap();
        write_frame(&on.join("keep.tif"), &A7, 902);
        let now = on.join("x.tif");
        std::fs::rename(&new, &now).unwrap();
        if own_move {
            s.lib.file_moved(&new, &now).unwrap();
            assert_eq!(record_of(&s.lib, &now).unwrap(), was);
        }
        let report = s.pass(&on);
        assert_eq!(report.carried, 1, "own move: {own_move}, {report:?}");
        assert!(gcd(&on).is_file() && !gcd(&from).exists());

        let row = row_at(&s.lib.conn, &path_bytes(&now)).unwrap().unwrap();
        let record = |hash: &str, raw: &Path, seen| {
            owed::record(&s.lib.conn, row.id, hash, raw, seen).unwrap();
            record_of(&s.lib, &now).unwrap()
        };
        let first = record(&row.hash, &from.join("x.tif"), true);
        assert_eq!(record(&row.hash, &new, false), first);
        let second = record(&row.hash, &new, true);
        assert_ne!(second, first, "one seen takes its place");
        let other = record("the id given to another file", &new, false);
        assert_ne!(other, second, "a record of a row since forgotten");
        drop(shut);
        s.done();
    }
}

/// A drive unplugged with every frame's edit on it costs a pass one try
/// at it, not one a frame.
#[test]
fn a_folder_away_costs_a_pass_one_try() {
    let mut s = Shoot::new("owed-away-many");
    let (from, to) = (s.from.clone(), s.to.clone());
    let mut names = vec!["x.tif".to_string()];
    for i in 0..4 {
        let name = format!("y{i}.tif");
        write_frame(&from.join(&name), &R5, 10 + i);
        rate(&from.join(&name), 3);
        names.push(name);
    }
    s.pass(&from);
    for name in &names {
        let (old, new) = (from.join(name), to.join(name));
        std::fs::rename(&old, &new).unwrap();
        s.lib.file_moved(&old, &new).unwrap();
    }
    let away = s.dir.join("away");
    std::fs::rename(&from, &away).unwrap();
    let tried = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let (count, old) = (tried.clone(), from.clone());
    let holding = super::tests::hold(
        &s.dir,
        Arc::new(move |p: &Path| {
            if p.parent() == Some(&old) {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        }),
    );
    s.pass(&to);
    assert_eq!(tried.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(tries(&s.lib), [0; 5], "waited for");
    drop(holding);
    std::fs::rename(&away, &from).unwrap();
    assert_eq!(s.pass(&to).carried, 5);
    s.done();
}

/// The old folder deleted while edits left there are owed: a frame given
/// a sidecar of its own since is owed nothing more, so a Lightroom
/// develop beside it is taken again, by the pass and by an open. One
/// ahead of it with none, still waiting on that folder, does not hold it
/// up.
#[cfg(unix)]
#[test]
fn a_frame_with_its_own_sidecar_is_owed_nothing_by_a_folder_gone() {
    let mut s = Shoot::new("owed-settles");
    let (from, to) = (s.from.clone(), s.to.clone());
    let Some((new, _, lock)) = locked_edit(&mut s, true) else {
        return s.done();
    };
    s.move_raw();
    s.lib.set_lightroom_takes(Some(Placement::Beside));
    s.pass(&to);
    assert_eq!(tries(&s.lib).len(), 2);
    drop(lock);
    std::fs::remove_file(from.join("keep.tif")).unwrap();
    greycard_core::testing::remove_dir_retry(&from);
    rate(&new, 5);
    // The save's own row, as the editor has it written.
    s.lib.index_file(&new).unwrap();
    assert!(record_of(&s.lib, &new).is_some());
    s.pass(&to);
    assert!(record_of(&s.lib, &new).is_none(), "owed for good");
    assert!(record_of(&s.lib, &to.join("x.tif")).is_some());
    let rows = s
        .lib
        .rows_of_with(std::slice::from_ref(&new), &mut |p| p.to_path_buf());
    assert!(
        !rows.unwrap()[0].as_ref().unwrap().owed,
        "an open takes none"
    );
    let taken = Sidecar::load_as_file(&new).unwrap().unwrap();
    assert_eq!(taken.current().light.exposure, 1.0, "the develop not taken");
    s.done();
}

/// A look the share did not answer records a move whose sidecar did
/// follow; it is settled at the next pass, the old folder emptied by the
/// move or not.
#[test]
fn a_record_made_of_no_answer_settles_on_the_sidecar_that_followed() {
    let mut s = Shoot::new("owed-no-answer");
    let (from, to) = (s.from.clone(), s.to.clone());
    let (old, new) = (from.join("x.tif"), to.join("x.tif"));
    s.move_raw();
    std::fs::rename(gcd(&from), gcd(&to)).unwrap();
    std::fs::rename(aside(&from), aside(&to)).unwrap();
    std::fs::remove_file(from.join("keep.tif")).unwrap();
    std::fs::remove_dir(hidden(&from)).unwrap();
    let limit = std::time::Duration::from_millis(200);
    s.lib
        .set_network(|_| true, crate::NetworkReads { limit, at_once: 2 });
    let holding = super::tests::hold(
        &s.dir,
        Arc::new(|_: &Path| std::thread::sleep(std::time::Duration::from_secs(1))),
    );
    s.lib.file_moved(&old, &new).unwrap();
    assert!(record_of(&s.lib, &new).is_some(), "no answer, no record");
    std::thread::sleep(std::time::Duration::from_secs(1));
    drop(holding);
    let limit = std::time::Duration::from_secs(20);
    s.lib
        .set_network(|_| false, crate::NetworkReads { limit, at_once: 2 });
    s.pass(&to);
    assert!(record_of(&s.lib, &new).is_none(), "owed for good");
    assert_eq!(s.rating(), 4);
    s.done();
}

/// A copy a power cut left short at the new place is not taken for the
/// frame's edit, by a try, by the pass that finds the move, or by the
/// editor's own: the whole one stays owed, the cut one is not touched,
/// and once it is gone the whole one lands. It holds up no other frame.
#[test]
fn a_cut_sidecar_at_the_new_place_settles_nothing() {
    for found_by in ["a try", "the pass", "the editor"] {
        let mut s = Shoot::new("owed-cut");
        let (from, to) = (s.from.clone(), s.to.clone());
        let (old, new) = (from.join("x.tif"), to.join("x.tif"));
        let (y_old, y_new) = (from.join("y.tif"), to.join("y.tif"));
        write_frame(&y_old, &R5, 12);
        rate(&y_old, 3);
        s.pass(&from);
        let cut = "{\"meta\":{\"rat";
        s.move_raw();
        if found_by == "a try" {
            s.lib.file_moved(&old, &new).unwrap();
        }
        std::fs::write(gcd(&to), cut).unwrap();
        if found_by == "the editor" {
            s.lib.file_moved(&old, &new).unwrap();
        }
        for _ in 0..3 {
            s.pass(&to);
            assert!(record_of(&s.lib, &new).is_some(), "settled: {found_by}");
        }
        assert!(record_of(&s.lib, &new).unwrap().contains("\"cut\":true"));
        assert_eq!(std::fs::read_to_string(gcd(&to)).unwrap(), cut);
        assert!(gcd(&from).is_file());

        std::fs::rename(&y_old, &y_new).unwrap();
        s.lib.file_moved(&y_old, &y_new).unwrap();
        assert_eq!(s.pass(&to).carried, 1, "held up: {found_by}");

        std::fs::remove_file(gcd(&to)).unwrap();
        assert_eq!(s.pass(&to).carried, 1, "{found_by}");
        assert_eq!(s.rating(), 4);
        assert!(tries(&s.lib).is_empty());
        s.done();
    }
}

/// A share that stops answering while a sidecar owed is tried ends the
/// tries and not the pass, which has listed its files by then.
#[test]
fn a_try_that_goes_unanswered_does_not_stop_the_pass() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let mut s = Shoot::new("owed-stall");
    let (from, to) = (s.from.clone(), s.to.clone());
    s.move_raw();
    s.lib
        .file_moved(&from.join("x.tif"), &to.join("x.tif"))
        .unwrap();
    let limit = std::time::Duration::from_millis(300);
    s.lib
        .set_network(|_| false, crate::NetworkReads { limit, at_once: 2 });
    let asleep = Arc::new(AtomicBool::new(true));
    let (a, old) = (asleep.clone(), from.join("x.tif"));
    let _holding = super::tests::hold(
        &s.dir,
        Arc::new(move |p: &Path| {
            while a.load(SeqCst) && p == old {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }),
    );
    write_frame(&to.join("new.tif"), &R5, 60);
    let report = s.pass(&to);
    assert_eq!((report.added, report.stopped), (1, false), "{report:?}");
    assert_eq!(report.carried, 0, "{report:?}");
    assert_eq!(tries(&s.lib), [1]);
    asleep.store(false, SeqCst);
    // The try left behind lands on its own, or the next pass's does.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while s.rating() != 4 {
        assert!(std::time::Instant::now() < until, "the edit never landed");
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.pass(&to);
    }
    assert!(gcd(&to).is_file() && !gcd(&from).exists());
    s.done();
}
