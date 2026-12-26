use std::cell::{Cell, RefCell};

use super::*;

/// A folder in memory: its time, and its names with their kinds.
type FakeFolder = (SystemTime, Vec<(OsString, Kind)>);

/// A disk in memory: folders with their times and names, files with
/// their stamps and kinds and what their heads say, folders that do not
/// answer, links, and a count of the listings and of the stats asked of
/// it.
#[derive(Default)]
struct Fake {
    folders: RefCell<HashMap<PathBuf, FakeFolder>>,
    files: RefCell<HashMap<PathBuf, (Stamp, Kind)>>,
    heads: RefCell<HashMap<PathBuf, TiffIdentity>>,
    down: RefCell<HashSet<PathBuf>>,
    /// Files that do not say how they stand.
    mute: RefCell<HashSet<PathBuf>>,
    links: RefCell<HashSet<PathBuf>>,
    /// The exports of ours, by their packets.
    marked: RefCell<HashSet<PathBuf>>,
    lists: Cell<usize>,
    stats: Cell<usize>,
}

fn at(secs: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + secs)
}

fn pureraw() -> TiffIdentity {
    TiffIdentity {
        dng: true,
        software: Some("DxO PureRAW 6.0".into()),
    }
}

impl Fake {
    fn folder(&self, dir: &str, secs: u64) {
        let mut f = self.folders.borrow_mut();
        let e = f
            .entry(PathBuf::from(dir))
            .or_insert((at(secs), Vec::new()));
        e.0 = at(secs);
        if let Some(parent) = Path::new(dir).parent()
            && let Some(p) = f.get_mut(parent)
        {
            let name: OsString = Path::new(dir).file_name().unwrap().into();
            if !p.1.iter().any(|(n, _)| *n == name) {
                p.1.push((name, Kind::Folder));
                p.0 = at(secs);
            }
        }
    }

    /// A file written at `secs`: its folder's time moves when it is new.
    fn write(&self, path: &str, secs: u64, size: u64, kind: Kind, head: Option<TiffIdentity>) {
        let path = PathBuf::from(path);
        let dir = path.parent().unwrap().to_path_buf();
        let name: OsString = path.file_name().unwrap().into();
        let new = self
            .files
            .borrow_mut()
            .insert(
                path.clone(),
                (
                    Stamp {
                        modified: Some(at(secs)),
                        size,
                    },
                    kind,
                ),
            )
            .is_none();
        if new {
            let mut f = self.folders.borrow_mut();
            let e = f.get_mut(&dir).expect("its folder");
            e.1.push((name, kind));
            e.0 = at(secs);
        }
        match head {
            Some(h) => self.heads.borrow_mut().insert(path, h),
            None => self.heads.borrow_mut().remove(&path),
        };
    }
}

impl Disk for Fake {
    fn sub_time(&self, dir: &Path) -> std::io::Result<Option<SystemTime>> {
        if self.links.borrow().contains(dir) {
            self.stats.set(self.stats.get() + 1);
            return Ok(None);
        }
        self.folder_time(dir)
    }

    fn folder_time(&self, dir: &Path) -> std::io::Result<Option<SystemTime>> {
        self.stats.set(self.stats.get() + 1);
        if self.down.borrow().contains(dir) {
            return Err(std::io::Error::other("the share is gone"));
        }
        Ok(self.folders.borrow().get(dir).map(|f| f.0))
    }

    fn list(&self, dir: &Path, max: usize) -> std::io::Result<Vec<(OsString, Kind)>> {
        self.lists.set(self.lists.get() + 1);
        if self.down.borrow().contains(dir) {
            return Err(std::io::Error::other("the share is gone"));
        }
        Ok(self
            .folders
            .borrow()
            .get(dir)
            .map(|f| f.1.iter().take(max).cloned().collect())
            .unwrap_or_default())
    }

    fn stamp(&self, path: &Path) -> std::io::Result<Option<(Stamp, Kind)>> {
        self.stats.set(self.stats.get() + 1);
        if self.mute.borrow().contains(path) {
            return Err(std::io::Error::other("the share is slow"));
        }
        if path
            .parent()
            .is_some_and(|p| self.down.borrow().contains(p))
        {
            return Err(std::io::Error::other("the share is gone"));
        }
        Ok(self.files.borrow().get(path).copied())
    }

    fn identity(&self, path: &Path, size: u64) -> Option<(TiffIdentity, Option<String>)> {
        let files = self.files.borrow();
        let (stamp, kind) = files.get(path)?;
        (*kind == Kind::File && stamp.size == size)
            .then(|| self.heads.borrow().get(path).cloned())?
            .map(|id| (id, self.hash(path)))
    }

    fn ours(&self, path: &Path) -> bool {
        self.marked.borrow().contains(path)
    }

    fn hash(&self, path: &Path) -> Option<String> {
        let stamp = self.files.borrow().get(path)?.0;
        Some(format!("{} of {}", path.display(), stamp.size))
    }
}

fn sent(raw: &str) -> Sent {
    Sent {
        raw: raw.into(),
        version: None,
        edit: Edit::default(),
        turn: 0,
    }
}

/// `raws` of `disk` handed over now, as they are.
fn hand(a: &mut Awaits, disk: &Fake, raws: &[&str], app: &str, lens: bool, now: Instant) {
    let before = Snapshot::of(disk, raws.iter().map(Path::new));
    let sent = raws.iter().map(|r| sent(r)).collect();
    let names = [app.to_string()];
    a.add(sent, app, &names, lens, now, &before).unwrap();
}

/// A folder `/p` holding the raws `names`, all handed over, and the
/// awaits for them.
fn handed(names: &[&str]) -> (Fake, Awaits, Instant) {
    let disk = Fake::default();
    disk.folder("/p", 0);
    for n in names {
        disk.write(&format!("/p/{n}"), 0, 50, Kind::File, None);
    }
    let mut awaits = Awaits::default();
    let now = Instant::now();
    let raws: Vec<String> = names.iter().map(|n| format!("/p/{n}")).collect();
    let raws: Vec<&str> = raws.iter().map(String::as_str).collect();
    hand(&mut awaits, &disk, &raws, "DxO PureRAW 6", true, now);
    (disk, awaits, now)
}

fn look(a: &mut Awaits, d: &Fake, now: Instant) -> Vec<Found> {
    a.look(d, now, &HashSet::new())
}

/// What `n` looks take.
fn looks(a: &mut Awaits, d: &Fake, now: Instant, n: usize) -> Vec<Found> {
    (0..n).flat_map(|_| look(a, d, now)).collect()
}

/// A file the tool writes beside the raw is taken once it has held across
/// two looks, once, with what the result needs; while nothing changes, a
/// look lists nothing.
#[test]
fn a_result_beside_the_raw_is_taken_once_it_settles() {
    let (d, mut a, now) = handed(&["IMG_0001.CR3"]);
    assert!(looks(&mut a, &d, now, 2).is_empty());
    let first = d.lists.get();
    assert!(looks(&mut a, &d, now, 100).is_empty());
    assert_eq!(d.lists.get(), first, "nothing changed, nothing listed");

    let name = "/p/IMG_0001-DxO_DeepPRIME XD3.dng";
    d.write(name, 200, 10, Kind::File, Some(pureraw()));
    assert!(look(&mut a, &d, now).is_empty(), "seen once");
    d.write(name, 202, 90, Kind::File, Some(pureraw()));
    assert!(look(&mut a, &d, now).is_empty(), "still being written");
    let found = look(&mut a, &d, now);
    assert_eq!(found.len(), 1);
    let f = &found[0];
    assert_eq!(f.file, Path::new(name));
    assert_eq!(f.raw, Path::new("/p/IMG_0001.CR3"));
    assert_eq!(f.app, "DxO PureRAW 6");
    assert!(f.corrects_lens && f.again.is_none());
    assert!(f.file_hash.is_some() && f.raw_hash.is_some());
    assert!(looks(&mut a, &d, now, 5).is_empty(), "taken once");
}

/// The tool's own folder beside the raw, made after the hand-over, is
/// found and its file taken; a hidden folder is not looked in, nor one
/// swapped for a link.
#[test]
fn a_result_in_a_folder_of_the_tool_s_own_is_taken() {
    let (d, mut a, now) = handed(&["IMG_0001.CR3"]);
    looks(&mut a, &d, now, 2);
    for (dir, name) in [("DxO", "IMG_0001-a.dng"), (".hidden", "IMG_0001-b.dng")] {
        d.folder(&format!("/p/{dir}"), 100);
        let path = format!("/p/{dir}/{name}");
        d.write(&path, 101, 5, Kind::File, Some(pureraw()));
    }
    let found = looks(&mut a, &d, now, 4);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].file, Path::new("/p/DxO/IMG_0001-a.dng"));
    d.links.borrow_mut().insert("/p/DxO".into());
    d.write("/p/DxO/IMG_0001-c.dng", 110, 5, Kind::File, Some(pureraw()));
    assert!(looks(&mut a, &d, now, 40).is_empty(), "a link now");
}

/// A folder that was there at the hand-over, the tool's from before: what
/// it writes there is found, though the raw's folder does not move.
#[test]
fn a_result_in_a_folder_already_there_is_taken() {
    let disk = Fake::default();
    disk.folder("/p", 0);
    disk.write("/p/IMG_0001.CR3", 0, 50, Kind::File, None);
    for i in 0..200 {
        disk.folder(&format!("/p/a{i:03}"), 1);
    }
    disk.folder("/p/DxO", 0);
    disk.write("/p/DxO/IMG_0001-old.dng", 1, 5, Kind::File, Some(pureraw()));
    let mut a = Awaits::default();
    let now = Instant::now();
    hand(&mut a, &disk, &["/p/IMG_0001.CR3"], "PureRAW", true, now);
    looks(&mut a, &disk, now, 3);
    disk.write(
        "/p/DxO/IMG_0001-new.dng",
        100,
        5,
        Kind::File,
        Some(pureraw()),
    );
    let found = looks(&mut a, &disk, now, 200 / POLL + 4);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].file, Path::new("/p/DxO/IMG_0001-new.dng"));
}

/// What was there at the hand-over is not the tool's, however new its
/// time, unless it is rewritten, in place or not; and what came after is,
/// however old its time: a share's clock says nothing.
#[test]
fn what_was_there_is_told_without_a_clock() {
    let disk = Fake::default();
    disk.folder("/p", 0);
    disk.write("/p/IMG_0001.CR3", 0, 50, Kind::File, None);
    for n in ["XD3", "XD2s", "DP3"] {
        // A clock an hour ahead.
        let name = format!("/p/IMG_0001-DxO_{n}.dng");
        disk.write(&name, 4000, 50, Kind::File, Some(pureraw()));
    }
    let mut a = Awaits::default();
    let now = Instant::now();
    hand(&mut a, &disk, &["/p/IMG_0001.CR3"], "PureRAW", true, now);
    assert!(looks(&mut a, &disk, now, 5).is_empty());
    // A clock a day behind, and before the first look is long past.
    disk.write("/p/IMG_0001-new.dng", 1, 60, Kind::File, Some(pureraw()));
    let found = looks(&mut a, &disk, now, 4);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].file, Path::new("/p/IMG_0001-new.dng"));
    // Rewritten in place: its folder's time does not move.
    let old = "/p/IMG_0001-DxO_XD3.dng";
    disk.write(old, 4100, 60, Kind::File, Some(pureraw()));
    let found = looks(&mut a, &disk, now, 4);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].file, Path::new(old));
    assert!(found[0].again.is_none(), "never taken before");
}

/// A file made between the hand-over and the first look is the tool's:
/// what was there was listed before it was started.
#[test]
fn a_file_made_before_the_first_look_is_taken() {
    let (d, mut a, now) = handed(&["IMG_0001.CR3"]);
    d.write("/p/IMG_0001-x.dng", 0, 5, Kind::File, Some(pureraw()));
    assert_eq!(looks(&mut a, &d, now, 3).len(), 1);
}

/// A file that stops a while before its head is whole (a tool computing
/// between two writes) is asked again at each look, whether or not its
/// stamp says it moved, until the hand-over is let go.
#[test]
fn a_file_not_whole_yet_is_asked_again() {
    for moves in [true, false] {
        let (d, mut a, now) = handed(&["IMG_0001.CR3"]);
        looks(&mut a, &d, now, 2);
        let name = "/p/IMG_0001-DxO.dng";
        d.write(name, 100, 90, Kind::File, None);
        assert!(looks(&mut a, &d, now, 6).is_empty(), "no head yet");
        let secs = if moves { 130 } else { 100 };
        d.write(name, secs, 90, Kind::File, Some(pureraw()));
        assert_eq!(looks(&mut a, &d, now, 3).len(), 1, "whole now");
    }
}

/// A file taken in a pause of its writer's is taken again once it has
/// been written on, as one it was: with the hash it had.
#[test]
fn a_file_taken_too_soon_is_taken_again() {
    let (d, mut a, now) = handed(&["IMG_0001.CR3"]);
    looks(&mut a, &d, now, 2);
    let name = "/p/IMG_0001-DxO.dng";
    d.write(name, 100, 40, Kind::File, Some(pureraw()));
    let found = looks(&mut a, &d, now, 3);
    assert_eq!(found.len(), 1);
    let was = found[0].file_hash.clone();
    d.write(name, 130, 90, Kind::File, Some(pureraw()));
    let found = looks(&mut a, &d, now, 4);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].again, Some(was.clone()));
    assert_ne!(found[0].file_hash, was);
    assert!(looks(&mut a, &d, now, 4).is_empty());
}

/// What is not a result: another raw of a longer name, a JPEG, a name
/// greycard writes, a file this session wrote, an export of ours the app
/// saved over, whose packet still says so, the raw itself, a link
/// or anything that is not a regular file, a TIFF that is not one, a
/// `.dng` that is no DNG, and greycard's own DNG.
#[test]
fn what_is_not_a_result_is_left() {
    let (d, mut a, now) = handed(&["IMG_0001.dng"]);
    looks(&mut a, &d, now, 2);
    let written: HashSet<PathBuf> = [PathBuf::from("/p/IMG_0001 export.tif")].into();
    d.marked.borrow_mut().insert("/p/IMG_0001.tif".into());
    let ours = TiffIdentity {
        dng: true,
        software: Some("greycard 0.13.0".into()),
    };
    let tiff = TiffIdentity {
        dng: false,
        software: Some("DxO PureRAW 6.9".into()),
    };
    for (name, kind, head) in [
        ("IMG_00012.dng", Kind::File, Some(pureraw())),
        ("IMG_0001-x.jpg", Kind::File, None),
        ("IMG_0001-edit.greycard.tif", Kind::File, Some(tiff.clone())),
        ("IMG_0001-edit.tif", Kind::File, Some(tiff.clone())),
        ("IMG_0001-edit-1.tif", Kind::File, Some(tiff.clone())),
        ("IMG_0001.tif", Kind::File, Some(tiff.clone())),
        ("IMG_0001 export.tif", Kind::File, Some(tiff.clone())),
        ("IMG_0001-link.dng", Kind::Other, Some(pureraw())),
        ("IMG_0001-noise.tif", Kind::File, None),
        ("IMG_0001-fake.dng", Kind::File, Some(tiff.clone())),
        ("IMG_0001-HDR.dng", Kind::File, Some(ours)),
        ("IMG_0001-ok.tif", Kind::File, Some(tiff)),
    ] {
        d.write(&format!("/p/{name}"), 100, 5, kind, head);
    }
    let found: Vec<Found> = (0..6).flat_map(|_| a.look(&d, now, &written)).collect();
    let files: Vec<&Path> = found.iter().map(|f| f.file.as_path()).collect();
    assert_eq!(files, [Path::new("/p/IMG_0001-ok.tif")]);
}

/// A TIFF is the tool's when what it says wrote it is the app the raw
/// went to, whichever when it went to two; another editor's, or one that
/// does not say, is left, until the app itself writes it. A DNG is taken
/// whatever wrote it.
#[test]
fn a_tiff_is_taken_from_the_app_its_raw_went_to() {
    let (d, mut a, now) = handed(&["IMG_0001.CR3"]);
    looks(&mut a, &d, now, 2);
    let tiff = |software: Option<&str>| {
        Some(TiffIdentity {
            dng: false,
            software: software.map(str::to_string),
        })
    };
    let photoshop = tiff(Some("Adobe Photoshop 26.0 (Windows)"));
    d.write("/p/IMG_0001-Edit.tif", 100, 5, Kind::File, photoshop);
    d.write("/p/IMG_0001-none.tif", 100, 5, Kind::File, tiff(None));
    d.write(
        "/p/IMG_0001-a.tif",
        100,
        5,
        Kind::File,
        tiff(Some("DxO PureRAW 6.9")),
    );
    let files = |found: Vec<Found>| -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = found.into_iter().map(|f| f.file).collect();
        files.sort();
        files
    };
    assert_eq!(
        files(looks(&mut a, &d, now, 6)),
        [PathBuf::from("/p/IMG_0001-a.tif")]
    );
    // Written by the app itself since.
    let pureraw = tiff(Some("DxO PureRAW 6.9"));
    d.write("/p/IMG_0001-Edit.tif", 200, 9, Kind::File, pureraw);
    let found = looks(&mut a, &d, now, 6);
    assert!(
        found.iter().all(|f| f.again.is_none()),
        "never taken before"
    );
    assert_eq!(files(found), [PathBuf::from("/p/IMG_0001-Edit.tif")]);
    // To a second app: either's.
    hand(
        &mut a,
        &d,
        &["/p/IMG_0001.CR3"],
        "Topaz Photo AI",
        true,
        now,
    );
    d.write(
        "/p/IMG_0001-b.tif",
        300,
        5,
        Kind::File,
        tiff(Some("DxO PureRAW 6.9")),
    );
    d.write(
        "/p/IMG_0001-c.tif",
        300,
        5,
        Kind::File,
        tiff(Some("Topaz Photo AI 3")),
    );
    d.write(
        "/p/IMG_0001-d.tif",
        300,
        5,
        Kind::File,
        tiff(Some("GIMP 3.0")),
    );
    assert_eq!(
        files(looks(&mut a, &d, now, 6)),
        [
            PathBuf::from("/p/IMG_0001-b.tif"),
            PathBuf::from("/p/IMG_0001-c.tif")
        ]
    );
}

/// A TIFF whose `Software` says nothing, as Evoto's does, is the tool's
/// when it is named for it past its raw's stem; one that says another
/// app is not, whatever its name, nor one by its raw's own words.
#[test]
fn a_tiff_that_does_not_say_is_taken_by_its_name() {
    let disk = Fake::default();
    disk.folder("/p", 0);
    disk.write("/p/Evoto_1.CR3", 0, 50, Kind::File, None);
    let mut a = Awaits::default();
    let now = Instant::now();
    hand(&mut a, &disk, &["/p/Evoto_1.CR3"], "Evoto", true, now);
    looks(&mut a, &disk, now, 2);
    let libtiff = "LIBTIFF, Version 4.6.0\nCopyright (c) 1988-1996 Sam Leffler";
    for (name, software) in [
        ("Evoto_1-a.tif", Some(libtiff)),
        ("Evoto_1-b.tif", None),
        (
            "Evoto_1-c-Evoto.tif",
            Some("Adobe Photoshop 26.0 (Windows)"),
        ),
        ("Evoto_1-d-Evoto_(2).tif", Some(libtiff)),
        ("Evoto_1-e-Evoto.tif", None),
    ] {
        let head = TiffIdentity {
            dng: false,
            software: software.map(str::to_string),
        };
        let path = format!("/p/{name}");
        disk.write(&path, 100, 5, Kind::File, Some(head));
    }
    let found = looks(&mut a, &disk, now, 6);
    let mut files: Vec<PathBuf> = found.into_iter().map(|f| f.file).collect();
    files.sort();
    assert_eq!(
        files,
        [
            PathBuf::from("/p/Evoto_1-d-Evoto_(2).tif"),
            PathBuf::from("/p/Evoto_1-e-Evoto.tif")
        ]
    );
}

/// A folder that fails right after it answered, or a file in it that will
/// not say how it stands, says nothing of what was there: nothing there
/// is taken for new, and it is asked again until it does say.
#[test]
fn what_will_not_say_is_not_known_yet() {
    for mute in ["/p/IMG_1-old.dng", "/p/DxO/IMG_1-old.dng"] {
        let disk = Fake::default();
        disk.folder("/p", 0);
        disk.write("/p/IMG_1.CR3", 0, 50, Kind::File, None);
        disk.folder("/p/DxO", 1);
        for old in ["/p/IMG_1-old.dng", "/p/DxO/IMG_1-old.dng"] {
            disk.write(old, 2, 5, Kind::File, Some(pureraw()));
        }
        disk.mute.borrow_mut().insert(mute.into());
        let mut a = Awaits::default();
        let now = Instant::now();
        hand(&mut a, &disk, &["/p/IMG_1.CR3"], "PureRAW", true, now);
        assert!(looks(&mut a, &disk, now, 5).is_empty(), "{mute}: mute");
        disk.mute.borrow_mut().clear();
        let found = looks(&mut a, &disk, now, 6);
        assert!(found.is_empty(), "{mute}: {found:?}");
        disk.write("/p/DxO/IMG_1-new.dng", 90, 5, Kind::File, Some(pureraw()));
        assert_eq!(looks(&mut a, &disk, now, 5).len(), 1, "{mute}");
    }
    // A folder under the raw's that was not listed at the hand-over, whose
    // file will not say how it stands when it first is.
    let disk = Fake::default();
    disk.folder("/p", 0);
    disk.write("/p/IMG_1.CR3", 0, 50, Kind::File, None);
    disk.folder("/p/DxO", 1);
    let old = "/p/DxO/IMG_1-old.dng";
    disk.write(old, 2, 5, Kind::File, Some(pureraw()));
    disk.down.borrow_mut().insert("/p/DxO".into());
    let mut a = Awaits::default();
    let now = Instant::now();
    hand(&mut a, &disk, &["/p/IMG_1.CR3"], "PureRAW", true, now);
    disk.down.borrow_mut().clear();
    disk.mute.borrow_mut().insert(old.into());
    assert!(looks(&mut a, &disk, now, 4).is_empty());
    disk.mute.borrow_mut().clear();
    let found = looks(&mut a, &disk, now, 8);
    assert!(found.is_empty(), "{found:?}");
    disk.write("/p/DxO/IMG_1-new.dng", 90, 5, Kind::File, Some(pureraw()));
    assert_eq!(looks(&mut a, &disk, now, 5).len(), 1);
}

/// A hundred raws handed over at once cost one listing a change of their
/// folder and one more after it, and each file goes to its own raw.
#[test]
fn many_raws_in_one_folder_cost_one_listing() {
    let names: Vec<String> = (0..100).map(|i| format!("DSC{i:04}.NEF")).collect();
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let (d, mut a, now) = handed(&refs);
    looks(&mut a, &d, now, 2);
    let before = d.lists.get();
    d.write("/p/DSC0007-DxO.dng", 100, 5, Kind::File, Some(pureraw()));
    d.write("/p/DSC0042-DxO.dng", 100, 5, Kind::File, Some(pureraw()));
    let found = looks(&mut a, &d, now, 10);
    assert_eq!(d.lists.get() - before, 2, "one for the change, one after");
    // As paths, which Windows writes with another separator.
    let mut pairs: Vec<(&Path, &Path)> = found
        .iter()
        .map(|f| (f.raw.as_path(), f.file.as_path()))
        .collect();
    pairs.sort();
    assert_eq!(
        pairs,
        [
            (Path::new("/p/DSC0007.NEF"), Path::new("/p/DSC0007-DxO.dng")),
            (Path::new("/p/DSC0042.NEF"), Path::new("/p/DSC0042-DxO.dng")),
        ]
    );
}

/// What an idle look costs, however much is watched: the raws' folder's
/// time, and at most [`POLL`] of the folders under it and as many of the
/// files there, never one a raw.
#[test]
fn an_idle_look_costs_the_same_however_much_is_watched() {
    let disk = Fake::default();
    disk.folder("/p", 0);
    for i in 0..300 {
        disk.folder(&format!("/p/a{i:03}"), 1);
    }
    let names: Vec<String> = (0..500).map(|i| format!("/p/DSC{i:04}.NEF")).collect();
    for n in &names {
        disk.write(n, 0, 50, Kind::File, None);
        let old = n.replace(".NEF", "-old.dng");
        disk.write(&old, 1, 5, Kind::File, Some(pureraw()));
    }
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut a = Awaits::default();
    let now = Instant::now();
    hand(&mut a, &disk, &refs, "PureRAW", true, now);
    looks(&mut a, &disk, now, 3);
    let (lists, stats) = (disk.lists.get(), disk.stats.get());
    assert!(looks(&mut a, &disk, now, 50).is_empty());
    assert_eq!(disk.lists.get(), lists);
    let each = (disk.stats.get() - stats) / 50;
    assert!(each <= 1 + 2 * POLL, "{each} stats a look");
}

/// A hand-over is let go an hour after it was made, or an hour after its
/// last file: a tool's long queue is followed while files keep coming.
#[test]
fn a_hand_over_is_kept_an_hour_after_its_last_file() {
    let (d, mut a, now) = handed(&["A.CR3", "B.CR3"]);
    looks(&mut a, &d, now, 2);
    let later = now + Duration::from_secs(50 * 60);
    d.write("/p/A-x.dng", 3000, 5, Kind::File, Some(pureraw()));
    let found: Vec<Found> = (0..3)
        .flat_map(|i| look(&mut a, &d, later + Duration::from_secs(i)))
        .collect();
    assert_eq!(found.len(), 1);
    // Past the first hour, still awaited, since a file came.
    let past = now + Duration::from_secs(70 * 60);
    assert!(look(&mut a, &d, past).is_empty());
    assert_eq!(a.len(), 2);
    // An hour after that file, let go.
    look(&mut a, &d, later + Duration::from_secs(61 * 60));
    assert!(a.is_empty());
}

/// A folder that does not answer keeps its raws and lists nothing; a raw
/// gone from a folder that answers is let go after a while, and one that
/// comes back is not.
#[test]
fn a_share_that_drops_keeps_its_raws_and_a_raw_gone_is_let_go() {
    let (d, mut a, now) = handed(&["IMG_0001.CR3"]);
    looks(&mut a, &d, now, 2);
    d.down.borrow_mut().insert(PathBuf::from("/p"));
    looks(&mut a, &d, now, GONE_LOOKS as usize + 5);
    assert_eq!(a.len(), 1);
    d.down.borrow_mut().clear();
    let raw = Path::new("/p/IMG_0001.CR3");
    let move_folder = |secs| d.folders.borrow_mut().get_mut(Path::new("/p")).unwrap().0 = at(secs);
    let was = d.files.borrow_mut().remove(raw).unwrap();
    move_folder(100);
    looks(&mut a, &d, now, GONE_LOOKS as usize - 2);
    assert_eq!(a.len(), 1);
    d.files.borrow_mut().insert(raw.into(), was);
    move_folder(101);
    looks(&mut a, &d, now, GONE_LOOKS as usize + 5);
    assert_eq!(a.len(), 1, "back");
    d.files.borrow_mut().remove(raw);
    move_folder(102);
    looks(&mut a, &d, now, GONE_LOOKS as usize);
    assert!(a.is_empty());
}

/// A folder listed for a change is listed once more: a file made in the
/// same tick would not have moved it.
#[test]
fn a_folder_that_changed_is_listed_once_more() {
    let (d, mut a, now) = handed(&["IMG_0001.CR3"]);
    looks(&mut a, &d, now, 2);
    let before = d.lists.get();
    d.write("/p/IMG_0001-a.dng", 100, 5, Kind::File, Some(pureraw()));
    look(&mut a, &d, now);
    assert_eq!(d.lists.get(), before + 1);
    // A second file in the same second: the folder's time does not move.
    d.write("/p/IMG_0001-b.dng", 100, 5, Kind::File, Some(pureraw()));
    let found = looks(&mut a, &d, now, 4);
    assert_eq!(found.len(), 2, "both, the second by the listing after");
}

/// More raws or folders than a watch holds are refused whole.
#[test]
fn a_hand_over_past_the_limits_is_refused() {
    let mut a = Awaits::default();
    let now = Instant::now();
    let none = Snapshot::default();
    let of = |dir: usize, n: usize| sent(&format!("/p{dir}/IMG_{n:05}.CR3"));
    let many: Vec<Sent> = (0..=RAWS).map(|n| of(0, n)).collect();
    assert_eq!(
        a.add(many, "x", &[], true, now, &none),
        Err(Refused::TooManyRaws)
    );
    let spread: Vec<Sent> = (0..=FOLDERS).map(|d| of(d, 0)).collect();
    assert_eq!(
        a.add(spread, "x", &[], true, now, &none),
        Err(Refused::TooManyFolders)
    );
    assert!(a.is_empty());
}

/// Names and the stems they may be of.
#[test]
fn a_name_s_stems_and_kind() {
    let stems: Vec<String> = stems_of("IMG_0001-DxO_DeepPRIME XD3.dng").collect();
    assert!(stems.contains(&fold("IMG_0001")));
    assert!(!stems.contains(&fold("IMG_000")));
    assert!(result_name("a-b.DNG") && result_name("a.tif") && result_name("a.TIFF"));
    assert!(!result_name("a.jpg") && !result_name("a.Greycard.tif") && !result_name("dng"));
}

/// The disk itself: a link and a FIFO named as a result are neither
/// listed as files nor opened.
#[cfg(unix)]
#[test]
fn the_real_disk_opens_regular_files_only() {
    let dir = std::env::temp_dir().join(format!("greycard-tool-results-{}", std::process::id()));
    greycard_render::testing::remove_dir_retry(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let real = dir.join("IMG_0001-real.dng");
    std::fs::write(&real, b"II*\0\x08\0\0\0\0\0\0\0\0\0").unwrap();
    std::os::unix::fs::symlink(&real, dir.join("IMG_0001-link.dng")).unwrap();
    let fifo = dir.join("IMG_0001-fifo.dng");
    let made = std::process::Command::new("mkfifo").arg(&fifo).status();
    let disk = RealDisk;
    let listed = disk.list(&dir, ENTRIES).unwrap();
    let kind = |n: &str| listed.iter().find(|(m, _)| m == n).map(|(_, k)| *k);
    assert_eq!(kind("IMG_0001-real.dng"), Some(Kind::File));
    assert_eq!(kind("IMG_0001-link.dng"), Some(Kind::Other));
    let size = std::fs::metadata(&real).unwrap().len();
    let (_, hash) = disk.identity(&real, size).expect("a TIFF");
    assert_eq!(hash, disk.hash(&real), "the hash its path gives");
    assert!(disk.identity(&real, size + 1).is_none(), "another size");
    assert!(
        disk.identity(&dir.join("IMG_0001-link.dng"), size)
            .is_none()
    );
    assert!(open_no_follow(&dir.join("IMG_0001-link.dng")).is_err());
    let sub = dir.join("DxO");
    std::os::unix::fs::symlink(&dir, &sub).unwrap();
    assert!(disk.folder_time(&sub).unwrap().is_some());
    assert!(disk.sub_time(&sub).unwrap().is_none(), "a link");
    if made.is_ok_and(|s| s.success()) {
        assert_eq!(kind("IMG_0001-fifo.dng"), None.or(Some(Kind::Other)));
        assert!(disk.identity(&fifo, 0).is_none(), "never opened");
        // Put there after the check: the open waits on no writer.
        assert!(open_no_follow(&fifo).is_ok_and(|f| !f.metadata().unwrap().is_file()));
    }
    greycard_render::testing::remove_dir_retry(&dir);
}

/// A file is its longest-named raw's, awaited or not: `IMG_1-2-x.dng` is
/// never `IMG_1.CR3`'s.
#[test]
fn a_result_is_its_longest_stem_s() {
    for awaited in [&["IMG_1.CR3", "IMG_1-2.CR3"][..], &["IMG_1.CR3"][..]] {
        let (d, mut a, now) = handed(awaited);
        if awaited.len() == 1 {
            d.write("/p/IMG_1-2.CR3", 1, 50, Kind::File, None);
        }
        looks(&mut a, &d, now, 2);
        d.write("/p/IMG_1-2-DxO.dng", 100, 5, Kind::File, Some(pureraw()));
        let found = looks(&mut a, &d, now, 4);
        let raws: Vec<&Path> = found.iter().map(|f| f.raw.as_path()).collect();
        match awaited.len() {
            2 => assert_eq!(raws, [Path::new("/p/IMG_1-2.CR3")]),
            _ => assert!(raws.is_empty(), "{raws:?}"),
        }
    }
}

/// Past the folders a look watches, the ones written to last are.
#[test]
fn the_tool_s_folder_is_found_among_many() {
    let (d, mut a, now) = handed(&["IMG_1.CR3"]);
    for i in 0..SUBFOLDERS + 8 {
        d.folder(&format!("/p/a{i:03}"), 1);
    }
    looks(&mut a, &d, now, 2);
    d.folder("/p/DxO", 100);
    d.write("/p/DxO/IMG_1-DxO.dng", 101, 5, Kind::File, Some(pureraw()));
    assert_eq!(looks(&mut a, &d, now, 4).len(), 1);
}

/// A folder that did not answer at the hand-over, a raw's own or one
/// under it, keeps its old files old once it does; what comes after is
/// the tool's.
#[test]
fn a_folder_that_answers_late_keeps_its_old_files_old() {
    for down in ["/p/DxO", "/p"] {
        let disk = Fake::default();
        disk.folder("/p", 0);
        disk.write("/p/IMG_1.CR3", 0, 50, Kind::File, None);
        disk.folder("/p/DxO", 1);
        disk.write("/p/DxO/IMG_1-old.dng", 2, 5, Kind::File, Some(pureraw()));
        disk.down.borrow_mut().insert(down.into());
        let mut a = Awaits::default();
        let now = Instant::now();
        hand(&mut a, &disk, &["/p/IMG_1.CR3"], "PureRAW", true, now);
        assert!(looks(&mut a, &disk, now, 3).is_empty());
        disk.down.borrow_mut().clear();
        let found = looks(&mut a, &disk, now, 5);
        assert!(found.is_empty(), "{down}: {found:?}");
        disk.write("/p/DxO/IMG_1-new.dng", 90, 5, Kind::File, Some(pureraw()));
        assert_eq!(looks(&mut a, &disk, now, 5).len(), 1, "{down}");
    }
}

/// A raw handed to a second app while the first works: the first app's
/// file is still taken, for corrected since either app corrects; and a
/// file taken once is taken again only once written again.
#[test]
fn a_raw_handed_over_twice_is_taken_with_care() {
    let (d, mut a, now) = handed(&["IMG_1.CR3"]);
    looks(&mut a, &d, now, 2);
    let again = |a: &mut Awaits| hand(a, &d, &["/p/IMG_1.CR3"], "Photo AI", false, now);
    d.write("/p/IMG_1-a.dng", 100, 5, Kind::File, Some(pureraw()));
    look(&mut a, &d, now);
    again(&mut a);
    let found = looks(&mut a, &d, now, 4);
    assert_eq!(found.len(), 1, "the file being written is not an old one");
    assert!(found[0].corrects_lens);
    assert_eq!(found[0].app, "Photo AI");
    again(&mut a);
    assert!(looks(&mut a, &d, now, 4).is_empty(), "not again");
    d.write("/p/IMG_1-a.dng", 300, 9, Kind::File, Some(pureraw()));
    let found = looks(&mut a, &d, now, 4);
    assert_eq!(found.len(), 1, "written again");
    assert!(found[0].again.is_some());
}
