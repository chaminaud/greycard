//! A catalog the size of an archive, what an import of one costs, and
//! that the import's cheaper reads write what its dearer ones did.
//!
//! The measurement is run by hand, `cargo test --release -p
//! greycard-library lrcat_bench -- --ignored --nocapture`, with
//! `LRCAT_BENCH_RAWS` a folder of raws to link the catalog's files to
//! (hard links, so each frame is a file of its own on the scratch
//! folder's volume), `LRCAT_BENCH_N` the frames (2,000 by default), and
//! `LRCAT_BENCH_DIR` where to build it. Under a preloaded counter of
//! the file calls (`COUNT_OUT` its file) it asserts their bounds a frame.

use super::tests::empty_catalog;
use super::*;
use crate::index::tests::scratch;
use std::sync::Mutex;
use std::time::Instant;

/// The folders whose imports read as the import did before it read a
/// raw's pieces, listed folders, and kept its reads' hashes: a raw's
/// ends or the whole of it, a look at each file and at each sidecar's
/// places, and a hash read of each member after the write.
static OLD_WAY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Whether `path` is read the old way.
pub(super) fn the_old_way(path: &Path) -> bool {
    OLD_WAY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|d| path.starts_with(d))
}

/// Read every file under `dir` the old way from now.
fn read_the_old_way(dir: &Path) {
    OLD_WAY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(dir.to_path_buf());
}

/// Every file under `dir` but the catalog, by its path under `dir`, its
/// text with what differs between two writes of the same import taken
/// out: the save's time, the session's id, and the ids made at random
/// for a version and a line, each replaced by its place in the order
/// met (in sorted paths, a JSON object's keys sorted), so a collection
/// naming a version names the same one in both trees. A file named at
/// random (a collection's, a stack's) is keyed by its folder and its
/// text instead, read after the rest so the ids it names are known.
fn written_under(dir: &Path) -> BTreeMap<String, String> {
    fn files(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                files(&p, out);
            } else {
                out.push(p);
            }
        }
    }
    let at_random = |p: &Path| {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let stem = name.split('.').next().unwrap_or_default().to_string();
        stem.len() == 32 && stem.chars().all(|c| c.is_ascii_hexdigit())
    };
    let mut paths = Vec::new();
    files(dir, &mut paths);
    paths.retain(|p| !p.to_string_lossy().contains(".lrcat"));
    paths.sort_by_key(|p| (at_random(p), p.clone()));
    let mut ids: HashMap<String, usize> = HashMap::new();
    let here = dir.to_string_lossy().into_owned();
    let mut out = BTreeMap::new();
    for p in paths {
        // The folder as JSON holds it too: on Windows its separators
        // are escaped there.
        let text = String::from_utf8_lossy(&std::fs::read(&p).unwrap())
            .replace(&here.replace('\\', "\\\\"), "<dir>")
            .replace(&here, "<dir>");
        let random = at_random(&p);
        let text = match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(mut v) => {
                same_ids(&mut v, &mut ids, !random);
                v.to_string()
            }
            Err(_) => text,
        };
        let under = p.strip_prefix(dir).unwrap();
        let key = if random {
            format!("{} {text}", under.parent().unwrap().display())
        } else {
            under.display().to_string()
        };
        out.insert(key, text);
    }
    out
}

/// `v` with its times and random ids made the same: see
/// [`written_under`]. An id not met before is numbered when `new`, and
/// said to be new otherwise.
fn same_ids(v: &mut serde_json::Value, ids: &mut HashMap<String, usize>, new: bool) {
    use serde_json::Value;
    match v {
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                match key.as_str() {
                    "at" | "made" | "revisions" => *value = Value::Null,
                    _ => same_ids(value, ids, new),
                }
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|x| same_ids(x, ids, new)),
        Value::String(s) => {
            let words: Vec<String> = s
                .split(' ')
                .map(|w| {
                    let hex = w.chars().all(|c| c.is_ascii_hexdigit());
                    if w.len() == 10 && w.chars().all(|c| c.is_ascii_digit()) {
                        "T".to_string()
                    } else if hex && (w.len() == 16 || w.len() == 32) {
                        let n = ids.len();
                        match ids.get(w) {
                            Some(i) => format!("id{i}"),
                            None if new => {
                                format!("id{}", ids.entry(w.to_string()).or_insert(n))
                            }
                            None => "a new id".to_string(),
                        }
                    } else {
                        w.to_string()
                    }
                })
                .collect();
            *s = words.join(" ");
        }
        _ => {}
    }
}

/// A folder of small mosaic DNGs, of two bodies and two sizes, each
/// larger than the head a read starts with, so their pieces are read
/// rather than all of them.
fn dngs(dir: &Path) -> PathBuf {
    let raws = dir.join("raws");
    std::fs::create_dir_all(&raws).unwrap();
    for (i, (make, model, size)) in [
        ("Canon", "Canon EOS R5", (420, 300)),
        ("SONY", "ILCE-7M4", (300, 420)),
        ("Canon", "Canon EOS R5", (360, 360)),
    ]
    .into_iter()
    .enumerate()
    {
        crate::fixture::write_mosaic_dng_of(
            &raws.join(format!("s{i}.dng")),
            "RGGB",
            make,
            model,
            size,
        );
    }
    raws
}

/// The archive built twice, alike, and imported once each way; what
/// each wrote, and what each import read and hashed.
struct BothWays {
    dirs: [PathBuf; 2],
    written: [BTreeMap<String, String>; 2],
    reports: [Report; 2],
    hashed: [usize; 2],
}

fn both_ways(what: &str, n: usize, raws: Option<&Path>) -> BothWays {
    // Real raws are linked to, so on their own volume: under
    // `LRCAT_BENCH_DIR`.
    let place = |way: &str| match (raws, std::env::var_os("LRCAT_BENCH_DIR")) {
        (Some(_), Some(base)) => {
            let dir = PathBuf::from(base).join(format!("{what}-{way}"));
            if dir.exists() {
                greycard_core::testing::remove_dir_retry(&dir);
            }
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }
        // Kept: the bench removes its folders itself.
        _ => scratch(&format!("lrcat-{what}-{way}")).keep(),
    };
    let dirs = [place("old"), place("new")];
    read_the_old_way(&dirs[0]);
    let reports = dirs.clone().map(|dir| {
        let raws = raws.map_or_else(|| dngs(&dir), Path::to_path_buf);
        let (catalog, here) = (dir.join("Archive.lrcat"), dir.join("photos"));
        archive(&catalog, &here, &raws, n, Fill::Small);
        // A frame with a sidecar of its own beside it, and a folder whose
        // sidecars live under its `.greycard`, one of them there.
        let shoot = std::fs::read_dir(here.join("2015"))
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .min()
            .unwrap();
        let mut frames: Vec<PathBuf> = std::fs::read_dir(&shoot)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        frames.sort();
        let mut own = Sidecar::starting_at(&Edit::default());
        own.meta.rating = 5;
        own.save_unchecked(&frames[0], Placement::Beside).unwrap();
        std::fs::create_dir_all(shoot.join(greycard_edit::SIDECAR_FOLDER)).unwrap();
        let mut under = Sidecar::starting_at(&Edit::default());
        under.meta.rating = 2;
        under.save_unchecked(&frames[1], Placement::Folder).unwrap();
        crate::hash::tests::watch_hashes_under(&dir);
        let options = Options {
            roots: vec![("D:/Archive".into(), here.clone())],
            library: dir.join("library").join("library.sqlite"),
            write: true,
            ..Options::default()
        };
        import(&catalog, &options).unwrap()
    });
    let written = dirs.clone().map(|d| written_under(&d));
    let hashed = dirs.clone().map(|d| crate::hash::tests::hashes_under(&d));
    BothWays {
        dirs,
        written,
        reports,
        hashed,
    }
}

/// The pieces of a raw, a folder's listing, and the hash from the read
/// write what the ends or the whole raw, a look at each file, and a
/// hash read after did: every sidecar, collection, stack, and the roots
/// file the same but for the save's time and the ids made at random;
/// from fewer bytes, and with no file opened again for its hash.
#[test]
fn an_import_writes_what_it_wrote_before_from_fewer_reads() {
    let both = both_ways("same", 240, None);
    let [old, new] = &both.written;
    assert_eq!(
        old.keys().collect::<Vec<_>>(),
        new.keys().collect::<Vec<_>>()
    );
    let sidecars = old.keys().filter(|p| p.ends_with(".gcd"));
    assert!(sidecars.count() > 150, "{}", both.reports[1]);
    for (path, text) in old {
        assert_eq!(Some(text), new.get(path), "{path}");
    }
    let (o, w) = (
        both.reports[0].written.as_ref().unwrap(),
        both.reports[1].written.as_ref().unwrap(),
    );
    assert_eq!(
        (w.sidecars, w.left_alone, w.collections, w.stacks, w.crops),
        (o.sidecars, o.left_alone, o.collections, o.stacks, o.crops)
    );
    assert!(w.left_alone >= 2 && w.stacks > 0 && w.crops > 0, "{w:?}");
    // The pieces: under half of each raw read where the old read took
    // it whole.
    assert!(w.read * 2 < o.read, "{} against {}", w.read, o.read);
    // Every frame written had its hash from its read; only those left
    // alone are hashed after.
    assert!(both.hashed[0] > 50, "{}", both.hashed[0]);
    assert!(both.hashed[1] <= w.left_alone, "{}", both.hashed[1]);
    for dir in &both.dirs {
        greycard_core::testing::remove_dir_retry(dir);
    }
}

/// A catalog's stack that names one frame thousands of times over, and
/// a hundred stacks after it that share that frame: counted as a scan
/// counts them, and at once. The write has no stop, so what a catalog
/// can make it do is bounded by the catalog's size, not its square.
#[test]
fn a_frame_named_over_and_over_in_a_stack_does_not_hold_the_write() {
    let dir = scratch("lrcat-one-frame-stack").keep();
    let (catalog, here) = (dir.join("Archive.lrcat"), dir.join("photos"));
    archive(&catalog, &here, &dngs(&dir), 120, Fill::Small);
    let mut c = read(&catalog).unwrap();
    c.images.retain(|i| i.master.is_none());
    let at: HashMap<i64, PathBuf> = c
        .images
        .iter()
        .filter_map(|i| Some((i.id, under(&here, &i.relative)?)))
        .filter(|(_, p)| p.is_file())
        .collect();
    // Three frames of one folder, and none of them the same file.
    let beside = |a: &i64, b: &i64| a != b && at[a].parent() == at[b].parent() && at[a] != at[b];
    let ids: Vec<i64> = c
        .images
        .iter()
        .map(|i| i.id)
        .filter(|i| at.contains_key(i))
        .collect();
    let (one, two, three) = ids
        .windows(3)
        .find(|w| beside(&w[0], &w[1]) && beside(&w[1], &w[2]) && beside(&w[0], &w[2]))
        .map(|w| (w[0], w[1], w[2]))
        .unwrap();
    const OVER: usize = 4_000;
    let stack = |images: Vec<i64>| CatalogStack {
        images,
        collapsed: false,
    };
    let mut over = vec![one; OVER];
    over.push(three);
    c.stacks = vec![stack(over)];
    // Fifty that share its frame and hold another, and fifty all of
    // whose frames it holds.
    c.stacks.extend((0..50).map(|_| stack(vec![one, two])));
    c.stacks.extend((0..50).map(|_| stack(vec![one, three])));
    let into = dir.join("library").join(collections::DIR);
    for (made, there) in [(1, 50), (0, 51)] {
        let mut written = Written::default();
        let started = Instant::now();
        write_stacks(
            &c,
            &at,
            &HashMap::new(),
            (&mut HashMap::new(), &mut crate::KeyPaths::default()),
            (&into, 4),
            &mut written,
        )
        .unwrap();
        let took = started.elapsed();
        assert_eq!((written.stacks, written.stacks_there), (made, there));
        let shared = "a frame of it in another stack already";
        assert_eq!(written.stacks_not_written.get(shared), Some(&50));
        assert!(took < std::time::Duration::from_secs(5), "{took:?}");
    }
    greycard_core::testing::remove_dir_retry(&dir);
}

/// Files written side by side: every one of them, no more at once than
/// asked for; and one that fails ends it with its own error, those not
/// begun by then left alone.
#[test]
fn a_file_that_fails_ends_those_written_beside_it() {
    use std::sync::atomic::AtomicUsize;
    let files: Vec<usize> = (0..200).collect();
    let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let done = Mutex::new(Vec::new());
    let write = |n: &usize| {
        most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(1));
        now.fetch_sub(1, Ordering::SeqCst);
        done.lock().unwrap().push(*n);
        Ok(())
    };
    side_by_side(&files, 4, write).unwrap();
    let mut all = std::mem::take(&mut *done.lock().unwrap());
    all.sort();
    assert_eq!(all, files);
    let most = most.load(Ordering::SeqCst);
    assert!((2..=4).contains(&most), "{most} at once");

    for at_once in [1, 4] {
        let begun = AtomicUsize::new(0);
        let said = side_by_side(&files, at_once, |n| {
            begun.fetch_add(1, Ordering::SeqCst);
            if *n == 10 {
                return Err(std::io::Error::other("no room for the tenth"));
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
            Ok(())
        });
        assert_eq!(said.unwrap_err().to_string(), "no room for the tenth");
        let begun = begun.into_inner();
        assert!(
            (11..100).contains(&begun),
            "{begun} begun, {at_once} at once"
        );
    }
}

/// The settings counted on a few threads are the counts of one image
/// after another, and the report says them: over several parts' worth of
/// images, some of their files gone, some of their settings unreadable,
/// some with a crop or a Transform, and some with what is not carried.
#[test]
fn settings_counted_side_by_side_are_the_counts_one_by_one() {
    let dir = scratch("lrcat-counts").keep();
    let (catalog, here) = (dir.join("Archive.lrcat"), dir.join("photos"));
    archive(
        &catalog,
        &here,
        &dngs(&dir),
        COUNTED_AT_ONCE * 3 + 7,
        Fill::Real,
    );
    // Texts of our own over the first images': one that does not read,
    // and one with a Transform that is carried.
    let db = Connection::open(&catalog).unwrap();
    for (from, text) in [
        (0, "s = { Exposure2012 = "),
        (90, "s = { Exposure2012 = 0.5, PerspectiveRotate = 5 }"),
    ] {
        let set = db
            .execute(
                "UPDATE Adobe_imageDevelopSettings SET text = ?1 WHERE image IN \
                 (SELECT id_local FROM Adobe_images ORDER BY id_local LIMIT 90 OFFSET ?2)",
                rusqlite::params![text, from],
            )
            .unwrap();
        assert!(set > 0);
    }
    drop(db);
    let options = Options {
        roots: vec![("D:/Archive".into(), here.clone())],
        library: dir.join("library").join("library.sqlite"),
        ..Options::default()
    };
    let never = AtomicBool::new(false);
    let (report, look) = import_from(&catalog, &options, None, &mut |_| {}, &never).unwrap();
    let images = read(&catalog).unwrap().images;
    assert!(images.len() > COUNTED_AT_ONCE * 3);
    let mut one_by_one = Develops::default();
    for image in &images {
        one_by_one.count(image, look.at.contains_key(&image.id));
    }
    assert_eq!(Develops::of(&images, &look.at), one_by_one);
    let said = Develops {
        transforms: report.transforms,
        transforms_found: report.transforms_found,
        crops: report.crops,
        crops_found: report.crops_found,
        unreadable: report.unreadable_develop,
        not_carried: report.not_carried.clone(),
    };
    assert_eq!(said, one_by_one, "{report}");
    // Each of the counts has something to say.
    let c = &one_by_one;
    assert!(c.unreadable > 0 && !c.not_carried.is_empty(), "{c:?}");
    assert!(c.crops > c.crops_found && c.crops_found > 0, "{c:?}");
    assert!(c.transforms > 0 && c.transforms_found > 0, "{c:?}");
    greycard_core::testing::remove_dir_retry(&dir);
}

/// The rows an index of `here` gives, each a line of its columns, with
/// what differs between two writes of one import taken out: the ids,
/// the times of the files, and the sidecar's hash and length (its save's
/// time is in it).
fn rows_of(library: &Path, here: &Path) -> Vec<String> {
    let mut lib = crate::Library::open(library).unwrap();
    lib.index_tree(here, &mut |_| {}).unwrap();
    let conn = lib.conn_mut();
    let here = here.to_string_lossy().into_owned();
    let mut rows = Vec::new();
    for (sql, leave) in [
        (
            "SELECT * FROM files ORDER BY path",
            &[
                "id",
                "mtime",
                "sidecar_mtime",
                "sidecar_hash",
                "sidecar_size",
            ][..],
        ),
        (
            "SELECT f.path, k.word FROM keywords k JOIN files f ON f.id = k.file \
             ORDER BY f.path, k.word",
            &[],
        ),
        (
            "SELECT f.path, v.name FROM versions v JOIN files f ON f.id = v.file \
             ORDER BY f.path, v.rowid",
            &[],
        ),
    ] {
        let mut st = conn.prepare(sql).unwrap();
        let names: Vec<String> = st.column_names().map(|n| n.to_string()).collect();
        let mut got = st.query([]).unwrap();
        while let Some(r) = got.next().unwrap() {
            let mut line = String::new();
            for (i, name) in names.iter().enumerate() {
                if !leave.contains(&name.as_str()) {
                    // A path's column holds the path's own bytes, UTF-16
                    // on Windows, so it is read as a path.
                    let value = match r.get_ref(i).unwrap() {
                        rusqlite::types::ValueRef::Blob(b)
                            if ["path", "folder", "sidecar"].contains(&name.as_str()) =>
                        {
                            crate::path_from_bytes(b).to_string_lossy().into_owned()
                        }
                        _ => text(r, i).unwrap(),
                    };
                    line += &format!("{name}={} ", value.replace(&here, "<here>"));
                }
            }
            rows.push(line);
        }
    }
    rows
}

thread_local! {
    /// The folders a write asked the disks of.
    static ASKED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Ours, but for what is below a folder named `NAS`; each folder asked
/// of is noted.
fn ours_but_the_nas(folder: &Path) -> bool {
    ASKED.with(|a| a.borrow_mut().push(folder.to_path_buf()));
    !folder.components().any(|c| c.as_os_str() == "NAS")
}

/// How many files a write has in flight is asked of the folders the
/// catalog's roots were found at and of the library's: many only where
/// every one is on our own disks. One on a share, none found, or nobody
/// to ask makes it a share's.
#[test]
fn one_folder_on_a_share_makes_the_write_a_share_s() {
    let library = PathBuf::from("/disk/library/library.sqlite");
    let asked = |on: Option<fn(&Path) -> bool>, library: &Path, roots: &[&str]| {
        let options = Options {
            library: library.to_path_buf(),
            on_own_disks: on,
            ..Options::default()
        };
        let roots = (1..).zip(roots.iter().map(PathBuf::from)).collect();
        let w = Writers::of(&options, &roots);
        (w.sidecars, w.files)
    };
    let ours: Option<fn(&Path) -> bool> = Some(ours_but_the_nas);
    let (few, many) = (WRITE_THREADS, LOCAL_THREADS);
    assert_eq!(asked(ours, &library, &["/disk/a", "/disk/b"]), (many, many));
    assert_eq!(asked(ours, &library, &["/disk/a", "/NAS/b"]), (few, many));
    assert_eq!(asked(ours, &library, &[]), (few, many), "none found");
    let away = Path::new("/NAS/library/library.sqlite");
    assert_eq!(asked(ours, away, &["/disk/a"]), (many, few));
    assert_eq!(asked(None, &library, &["/disk/a"]), (few, few));
}

/// A root found by the write's own look alone (its folder not there at
/// the dry run, so not among those given) is asked of the disks as the
/// others are.
#[test]
fn a_root_only_the_write_found_is_asked_of_the_disks() {
    let dir = scratch("lrcat-late-root").keep();
    let catalog = dir.join("Archive.lrcat");
    let (here, away) = (dir.join("NAS"), dir.join("not mounted"));
    archive(&catalog, &here, &dngs(&dir), 40, Fill::Small);
    // The catalog's own path for it, where the look goes first.
    Connection::open(&catalog)
        .unwrap()
        .execute(
            "UPDATE AgLibraryRootFolder SET absolutePath = ?1",
            [format!("{}/", here.to_string_lossy().replace('\\', "/"))],
        )
        .unwrap();
    std::fs::rename(&here, &away).unwrap();
    let mut options = Options {
        library: dir.join("library").join("library.sqlite"),
        on_own_disks: Some(ours_but_the_nas),
        ..Options::default()
    };
    let never = AtomicBool::new(false);
    let (dry, look) = import_from(&catalog, &options, None, &mut |_| {}, &never).unwrap();
    assert!(!dry.roots[0].confirmed && !look.whole(), "{dry}");
    std::fs::rename(&away, &here).unwrap();
    options.write = true;
    ASKED.with(|a| a.borrow_mut().clear());
    let (report, _) = import_from(&catalog, &options, None, &mut |_| {}, &never).unwrap();
    assert!(
        report.roots[0].confirmed && report.written.is_some(),
        "{report}"
    );
    let asked = ASKED.with(|a| a.borrow().clone());
    assert!(asked.contains(&crate::key_folder(&here)), "{asked:?}");
    greycard_core::testing::remove_dir_retry(&dir);
}

/// An import on this machine's own disks, its sidecars, collections,
/// and stacks written many at once, writes what one written a frame at
/// a time does: every file, and every row of the index after it. A real
/// catalog's shapes: long settings, packets, a tree of keywords, large
/// collections, copies, and stacks.
#[test]
fn an_import_on_our_own_disks_writes_what_one_at_a_time_does() {
    let runs = [1, LOCAL_THREADS].map(|threads| {
        let dir = scratch(&format!("lrcat-local-{threads}")).keep();
        let (catalog, here) = (dir.join("Archive.lrcat"), dir.join("photos"));
        archive(&catalog, &here, &dngs(&dir), 300, Fill::Real);
        let options = Options {
            roots: vec![("D:/Archive".into(), here.clone())],
            library: dir.join("library").join("library.sqlite"),
            write: true,
            ..Options::default()
        };
        let never = AtomicBool::new(false);
        let report = import_on(&catalog, &options, &mut |_| {}, &never, threads).unwrap();
        let written = written_under(&dir);
        let rows = rows_of(&options.library, &here);
        greycard_core::testing::remove_dir_retry(&dir);
        (report, written, rows)
    });
    let [(one, files, rows), (many, theirs, their_rows)] = &runs;
    let (o, m) = (
        one.written.as_ref().unwrap(),
        many.written.as_ref().unwrap(),
    );
    assert!(
        o.sidecars > 250 && o.stacks > 1 && o.collections == 300,
        "{one}"
    );
    assert_eq!(
        (m.sidecars, m.collections, m.smart, m.stacks, m.crops),
        (o.sidecars, o.collections, o.smart, o.stacks, o.crops)
    );
    assert_eq!(m.stacks_not_written, o.stacks_not_written);
    assert_eq!(many.not_carried, one.not_carried);
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        theirs.keys().collect::<Vec<_>>()
    );
    for (path, text) in files {
        assert_eq!(Some(text), theirs.get(path), "{path}");
    }
    assert!(rows.len() > 300);
    assert_eq!(rows, their_rows);
}

/// Which of a catalog's stacks are made, found there already, and
/// passed over is as a scan of every stack before each one says, for
/// stacks that share frames, stacks within a stack, and a second import.
#[test]
fn stacks_are_made_as_a_scan_of_each_would_make_them() {
    let dir = scratch("lrcat-stacks").keep();
    let (catalog, here) = (dir.join("Archive.lrcat"), dir.join("photos"));
    archive(&catalog, &here, &dngs(&dir), 120, Fill::Small);
    let read_now = || {
        let mut c = read(&catalog).unwrap();
        c.images.retain(|i| i.master.is_none());
        c
    };
    let first = read_now();
    let at: HashMap<i64, PathBuf> = first
        .images
        .iter()
        .filter_map(|i| Some((i.id, under(&here, &i.relative)?)))
        .filter(|(_, p)| p.is_file())
        .collect();
    // Runs of two to four frames, many over one another.
    let mut c = first;
    let mut r = Rng(0x51ac);
    let ids: Vec<i64> = c.images.iter().map(|i| i.id).collect();
    c.stacks = (0..90)
        .map(|_| {
            let from = r.below(ids.len() as u64 - 4) as usize;
            CatalogStack {
                images: ids[from..from + 2 + r.below(3) as usize].to_vec(),
                collapsed: r.chance(50),
            }
        })
        .collect();
    let into = dir.join("library").join(collections::DIR);
    let mut scanned: Vec<Vec<String>> = Vec::new();
    for run in ["first", "again"] {
        let (mut there, mut elsewhere, mut made) = (0, 0, 0);
        for st in &c.stacks {
            let found: Vec<&PathBuf> = st.images.iter().filter_map(|i| at.get(i)).collect();
            let one_folder = found.windows(2).all(|w| w[0].parent() == w[1].parent());
            if found.len() < 2 || !one_folder {
                continue;
            }
            let hints: Vec<String> = found
                .iter()
                .map(|p| collections::hint_of(&crate::key_path(p)))
                .collect();
            if scanned.iter().any(|t| hints.iter().all(|h| t.contains(h))) {
                there += 1;
            } else if scanned.iter().any(|t| hints.iter().any(|h| t.contains(h))) {
                elsewhere += 1;
            } else {
                scanned.push(hints);
                made += 1;
            }
        }
        let mut written = Written::default();
        write_stacks(
            &c,
            &at,
            &HashMap::new(),
            (&mut HashMap::new(), &mut crate::KeyPaths::default()),
            (&into, 4),
            &mut written,
        )
        .unwrap();
        assert_eq!(
            (written.stacks, written.stacks_there),
            (made, there),
            "{run}"
        );
        let said = written
            .stacks_not_written
            .get("a frame of it in another stack already");
        assert_eq!(said.copied().unwrap_or(0), elsewhere, "{run}");
        assert!(there > 0 && elsewhere > 0, "{run}: {there}, {elsewhere}");
        let mut on_disk: Vec<Vec<String>> =
            stacks::read_folder(&stacks::dir_in(&into), stacks::VERSION)
                .list
                .iter()
                .map(|s| s.refs.iter().map(|r| r.hint.clone()).collect())
                .collect();
        on_disk.sort();
        let mut expected = scanned.clone();
        expected.sort();
        assert_eq!(on_disk, expected, "{run}");
    }
    greycard_core::testing::remove_dir_retry(&dir);
}

/// The hash a frame's read gives is the library's own of the file, for
/// a raw shorter than the head the hash reads, one just at it, one just
/// past it, and one well past it.
#[test]
fn a_reads_hash_is_the_librarys_hash_of_the_file() {
    let dir = scratch("lrcat-read-hash");
    let mut sizes = Vec::new();
    for (i, (shape, to)) in [
        ((16, 16), None),
        ((16, 16), Some(crate::hash::HEAD - 1)),
        ((16, 16), Some(crate::hash::HEAD)),
        ((16, 16), Some(crate::hash::HEAD + 1)),
        ((420, 300), None),
    ]
    .into_iter()
    .enumerate()
    {
        let raw = dir.join(format!("r{i}.dng"));
        crate::fixture::write_mosaic_dng_of(&raw, "RGGB", "Canon", "Canon EOS R5", shape);
        if let Some(to) = to {
            // Past the TIFF's end: bytes no reader looks at.
            let mut bytes = std::fs::read(&raw).unwrap();
            assert!(bytes.len() < to, "{}", bytes.len());
            bytes.resize(to, 0x5a);
            std::fs::write(&raw, bytes).unwrap();
        }
        let read = FrameRead::of(&raw);
        assert!(read.stance.and_then(|s| s.size).is_some(), "r{i}");
        assert_eq!(read.hash, Some(crate::hash_file(&raw).unwrap()), "r{i}");
        sizes.push(std::fs::metadata(&raw).unwrap().len());
    }
    assert!(sizes[0] < crate::hash::HEAD as u64 && sizes[4] > crate::hash::HEAD as u64);
    greycard_core::testing::remove_dir_retry(&dir);
}

/// [`a_reads_hash_is_the_librarys_hash_of_the_file`] on real raws:
/// `LRCAT_BENCH_RAWS` a folder of them.
#[test]
#[ignore = "wants a folder of raws"]
fn a_reads_hash_is_the_librarys_hash_of_real_raws() {
    let raws = PathBuf::from(std::env::var("LRCAT_BENCH_RAWS").expect("LRCAT_BENCH_RAWS"));
    let mut hashed = 0;
    for (raw, _) in sources(&raws) {
        let read = FrameRead::of(&raw);
        eprintln!(
            "{}: {} bytes read, hash {}",
            raw.display(),
            read.bytes,
            if read.hash.is_some() {
                "from the read"
            } else {
                "none"
            }
        );
        if let Some(hash) = read.hash {
            assert_eq!(hash, crate::hash_file(&raw).unwrap(), "{}", raw.display());
            hashed += 1;
        }
    }
    assert!(hashed > 0);
}

/// [`an_import_writes_what_it_wrote_before_from_fewer_reads`] on real
/// raws: `LRCAT_BENCH_RAWS` a folder of them.
#[test]
#[ignore = "wants a folder of raws"]
fn an_import_of_real_raws_writes_what_it_wrote_before() {
    let raws = PathBuf::from(std::env::var("LRCAT_BENCH_RAWS").expect("LRCAT_BENCH_RAWS"));
    let both = both_ways("real", 300, Some(&raws));
    let [old, new] = &both.written;
    assert_eq!(old.len(), new.len());
    for (path, text) in old {
        assert_eq!(Some(text), new.get(path), "{path}");
    }
    let (o, w) = (
        both.reports[0].written.as_ref().unwrap(),
        both.reports[1].written.as_ref().unwrap(),
    );
    eprintln!(
        "{} frames written: {:.1} MB of raws read before, {:.1} MB now",
        w.sidecars,
        o.read as f64 / 1e6,
        w.read as f64 / 1e6
    );
    // Under a MB a frame, where every raw but a CR3 was read whole.
    assert!(w.read < w.sidecars as u64 * 1_000_000, "{}", w.read);
    for dir in &both.dirs {
        greycard_core::testing::remove_dir_retry(dir);
    }
}

/// A small deterministic generator, so two runs build one catalog.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

/// A folder of raws: each one's name and the catalog's shape for it.
fn sources(dir: &Path) -> Vec<(PathBuf, Option<(u32, u32)>)> {
    let mut out: Vec<(PathBuf, Option<(u32, u32)>)> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| greycard_core::decode::is_raw_path(p))
        .map(|p| {
            let size = greycard_core::decode::stance_path_unmapped(&p)
                .ok()
                .and_then(|s| s.size);
            (p, size)
        })
        .collect();
    out.sort();
    out
}

/// Develop settings as Lightroom writes them, varied by `r`.
fn develop(r: &mut Rng, fill: Fill) -> String {
    let mut s = format!(
        "s = {{ AutoLateralCA = 1,\nCameraProfile = \"Adobe Standard\",\n\
         Exposure2012 = {:.2},\nContrast2012 = {},\nHighlights2012 = {},\n\
         Shadows2012 = {},\nWhites2012 = {},\nBlacks2012 = {},\nClarity2012 = {},\n\
         Vibrance = {},\nSaturation = {},\nSharpness = {},\nLuminanceSmoothing = {},\n\
         ProcessVersion = \"15.4\",\nToneCurvePV2012 = {{ 0,\n0,\n128,\n140,\n255,\n255 }},\n\
         Version = \"18.3\",\nWhiteBalance = \"As Shot\",\n",
        (r.below(400) as f32 - 200.0) / 100.0,
        r.below(60) as i64 - 30,
        -(r.below(80) as i64),
        r.below(80),
        r.below(40) as i64 - 20,
        -(r.below(30) as i64),
        r.below(30),
        r.below(30),
        r.below(20) as i64 - 10,
        r.below(60),
        r.below(30),
    );
    if r.chance(33) {
        let l = r.below(20) as f32 / 100.0;
        let t = r.below(20) as f32 / 100.0;
        s += &format!(
            "CropLeft = {l},\nCropTop = {t},\nCropRight = {},\nCropBottom = {},\n\
             CropAngle = {},\nCropConstrainAspectRatio = true,\n",
            1.0 - r.below(20) as f32 / 100.0,
            1.0 - r.below(20) as f32 / 100.0,
            (r.below(60) as f32 - 30.0) / 10.0,
        );
    }
    if r.chance(15) {
        s += "MaskGroupBasedCorrections = { { CorrectionActive = true,\n\
              CorrectionName = \"Sky\",\nLocalExposure2012 = -0.5,\n\
              What = \"Correction\" } },\n";
    }
    if fill == Fill::Real {
        s += untouched();
    }
    s += "}\n";
    s
}

/// What a real catalog holds that the small one of the tests does
/// without, for the measurement at an archive's size ([`lrcat_build`]):
/// develop settings of the length Lightroom writes, an XMP packet and
/// some history steps an image, cameras and lenses, 2,000 keywords four
/// levels deep, 300 collections of all sizes, and the indexes on them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fill {
    Small,
    Real,
}

/// The rest of a develop table as Lightroom writes it, every slider of
/// an untouched panel named: about six kilobytes of text.
fn untouched() -> &'static str {
    static TEXT: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let mut s = String::new();
        let colors = [
            "Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta",
        ];
        for of in [
            "HueAdjustment",
            "SaturationAdjustment",
            "LuminanceAdjustment",
            "GrayMixer",
        ] {
            for c in colors {
                s += &format!("{of}{c} = 0,\n");
            }
        }
        for of in ["Shadow", "Midtone", "Highlight", "Global"] {
            for what in ["Hue", "Sat", "Lum"] {
                s += &format!("ColorGrade{of}{what} = 0,\n");
            }
        }
        for key in [
            "ParametricShadows",
            "ParametricDarks",
            "ParametricLights",
            "ParametricHighlights",
            "PostCropVignetteAmount",
            "GrainAmount",
            "LensManualDistortionAmount",
            "VignetteAmount",
            "DefringePurpleAmount",
            "DefringeGreenAmount",
            "Dehaze",
            "Texture",
            "ShadowTint",
            "RedHue",
            "RedSaturation",
            "GreenHue",
            "GreenSaturation",
            "BlueHue",
            "BlueSaturation",
            "PerspectiveVertical",
            "PerspectiveHorizontal",
            "PerspectiveRotate",
            "PerspectiveAspect",
            "PerspectiveUpright",
            "SplitToningBalance",
        ] {
            s += &format!("{key} = 0,\n");
        }
        for curve in [
            "ToneCurvePV2012Red",
            "ToneCurvePV2012Green",
            "ToneCurvePV2012Blue",
        ] {
            s += &format!("{curve} = {{ 0,\n0,\n255,\n255 }},\n");
        }
        let mut k = 0;
        while s.len() < 5500 {
            s += &format!("LensProfileSetup{k} = \"LensDefaults\",\n");
            k += 1;
        }
        s
    });
    &TEXT
}

/// An image's XMP packet as the catalog keeps it, four bytes of length
/// and the text deflated, of a real one's length.
fn packet(r: &mut Rng, title: Option<String>) -> Vec<u8> {
    use std::io::Write;
    let mut text = format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF \
         xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description \
         rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
         xmlns:exif=\"http://ns.adobe.com/exif/1.0/\" \
         xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\" \
         xmlns:stEvt=\"http://ns.adobe.com/xap/1.0/sType/ResourceEvent#\" \
         exif:FocalLength=\"{}/1\" exif:FocalLengthIn35mmFilm=\"{}\">",
        24 + r.below(80),
        24 + r.below(80),
    );
    if let Some(t) = title {
        text += &format!(
            "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{t}</rdf:li></rdf:Alt></dc:title>"
        );
    }
    text += "<xmpMM:History><rdf:Seq>";
    for _ in 0..8 {
        text += &format!(
            "<rdf:li stEvt:action=\"saved\" stEvt:instanceID=\"xmp.iid:{:016x}{:016x}\" \
             stEvt:softwareAgent=\"Adobe Photoshop Lightroom Classic\" \
             stEvt:changed=\"/metadata\"/>",
            r.next(),
            r.next()
        );
    }
    text += "</rdf:Seq></xmpMM:History></rdf:Description></rdf:RDF></x:xmpmeta>";
    let mut out = (text.len() as u32).to_be_bytes().to_vec();
    let mut z = flate2::write::ZlibEncoder::new(&mut out, flate2::Compression::default());
    z.write_all(text.as_bytes()).unwrap();
    z.finish().unwrap();
    out
}

/// A copy of `src` at `to` that is a file of its own to the library:
/// a few bytes no reader looks at after its end, the `i`th's, so its
/// hash, which is of its first 64 KB and its length, is not the next
/// one's. By reference where the volume can.
fn laid(src: &Path, to: &Path, i: usize) {
    use std::io::Write;
    let len = std::fs::copy(src, to).unwrap();
    // A box of nothing, so a CR3 (a row of boxes) still reads: `i` in
    // it where the hash reads that far, `i` its length where not.
    let mut held = (i as u64).to_be_bytes().to_vec();
    if len + 16 > crate::hash::HEAD as u64 {
        held.resize(4 * (i + 1), 0);
    }
    let mut tail = (8 + held.len() as u32).to_be_bytes().to_vec();
    tail.extend(b"free");
    tail.extend(held);
    let mut f = std::fs::OpenOptions::new().append(true).open(to).unwrap();
    f.write_all(&tail).unwrap();
}

/// The catalog of `n` frames under `here`, its files copies of
/// `raws`, at `catalog`. Its root on the machine it came from is
/// `D:/Archive/`.
pub(crate) fn archive(catalog: &Path, here: &Path, raws: &Path, n: usize, fill: Fill) {
    let real = fill == Fill::Real;
    let sources = sources(raws);
    assert!(!sources.is_empty(), "no raws in {}", raws.display());
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    let db = empty_catalog(catalog, "1504001");
    db.execute_batch(
        "ALTER TABLE Adobe_images ADD COLUMN fileWidth;
         ALTER TABLE Adobe_images ADD COLUMN fileHeight;
         ALTER TABLE Adobe_images ADD COLUMN orientation;
         ALTER TABLE Adobe_images ADD COLUMN captureTime;
         ALTER TABLE AgLibraryFile ADD COLUMN importHash;
         ALTER TABLE AgLibraryFolderStack ADD COLUMN collapsed;
         CREATE TABLE AgLibraryFolderStackImage (id_local INTEGER PRIMARY KEY,
             collapsed, image, position, stack);
         INSERT INTO AgLibraryRootFolder VALUES (1, 'r', 'D:/Archive/', 'Archive', NULL);",
    )
    .unwrap();
    if real {
        // As Lightroom indexes them; the rest are read whole.
        db.execute_batch(
            "ALTER TABLE Adobe_libraryImageDevelopHistoryStep ADD COLUMN text;
             CREATE INDEX steps_image ON Adobe_libraryImageDevelopHistoryStep (image);
             CREATE INDEX develop_image ON Adobe_imageDevelopSettings (image);
             CREATE INDEX meta_image ON Adobe_AdditionalMetadata (image);
             CREATE INDEX tag_image ON AgLibraryKeywordImage (image);
             CREATE INDEX held_image ON AgLibraryCollectionImage (image);
             CREATE TABLE AgInternedExifCameraModel (id_local INTEGER PRIMARY KEY, value);
             CREATE TABLE AgInternedExifLens (id_local INTEGER PRIMARY KEY, value);
             CREATE TABLE AgHarvestedExifMetadata (id_local INTEGER PRIMARY KEY, image,
                 cameraModelRef, lensRef);",
        )
        .unwrap();
        for i in 0..5 {
            db.execute(
                "INSERT INTO AgInternedExifCameraModel VALUES (?1, ?2)",
                rusqlite::params![i, format!("Canon EOS R{}", i + 3)],
            )
            .unwrap();
        }
        for i in 0..10 {
            db.execute(
                "INSERT INTO AgInternedExifLens VALUES (?1, ?2)",
                rusqlite::params![i, format!("RF{}mm F1.8 STM", 20 + 5 * i)],
            )
            .unwrap();
        }
    }
    let keywords: i64 = if real { 2000 } else { 400 };
    for k in 0..keywords {
        // A tree: ten tops, the rest under them; four deep in a real one.
        let parent = match k {
            0..10 => None,
            _ if real => Some(1000 + k / 7),
            _ => Some(1000 + k % 10),
        };
        db.execute(
            "INSERT INTO AgLibraryKeyword VALUES (?1, 'k', ?2, ?3)",
            rusqlite::params![1000 + k, format!("word {k}"), parent],
        )
        .unwrap();
    }
    let mut image_id = 100_000i64;
    let mut file_id = 10_000i64;
    let mut folder_id = 10i64;
    let mut frames: Vec<i64> = Vec::new();
    let mut in_folder: Vec<i64> = Vec::new();
    let mut stack_id = 1i64;
    let mut done = 0;
    let mut shoot = 0;
    while done < n {
        let year = 2015 + (shoot * 10 / (n / 40 + 1)).min(9);
        let size = (20 + r.below(80) as usize).min(n - done);
        let relative = format!(
            "{year}/{year}-{:02}-{:02} shoot {shoot}/",
            shoot % 12 + 1,
            shoot % 28 + 1
        );
        folder_id += 1;
        db.execute(
            "INSERT INTO AgLibraryFolder VALUES (?1, 'f', NULL, ?2, 1)",
            rusqlite::params![folder_id, relative],
        )
        .unwrap();
        let dir = here.join(&relative);
        std::fs::create_dir_all(&dir).unwrap();
        in_folder.clear();
        for _ in 0..size {
            done += 1;
            let (src, shape) = &sources[r.below(sources.len() as u64) as usize];
            let ext = src.extension().unwrap().to_string_lossy().into_owned();
            let base = format!("IMG_{done:05}");
            file_id += 1;
            image_id += 1;
            // A few files gone from the disk.
            if !r.chance(2) {
                laid(src, &dir.join(format!("{base}.{ext}")), done);
            }
            let bytes = std::fs::metadata(src).unwrap().len();
            db.execute(
                "INSERT INTO AgLibraryFile VALUES (?1, 'g', ?2, ?3, ?4, ?5)",
                rusqlite::params![
                    file_id,
                    base,
                    ext,
                    folder_id,
                    format!("2020-01-01T00:00:00:{base}.{ext}:{bytes}")
                ],
            )
            .unwrap();
            let (w, h) = shape.unwrap_or((6000, 4000));
            let master = image_id;
            let copies = if r.chance(5) { 1 + r.below(2) } else { 0 };
            for c in 0..=copies {
                if c > 0 {
                    image_id += 1;
                }
                let id = image_id;
                let label = ["", "Red", "Green", "Blue", "Yellow"][r.below(5) as usize];
                db.execute(
                    "INSERT INTO Adobe_images (id_local, id_global, rootFile, masterImage, \
                     copyName, rating, pick, colorLabels, fileWidth, fileHeight, orientation, \
                     captureTime) VALUES (?1, 'i', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'AB', ?10)",
                    rusqlite::params![
                        id,
                        file_id,
                        (c > 0).then_some(master),
                        (c > 0).then(|| format!("Copy {c}")),
                        r.below(6) as f64,
                        r.below(3) as f64 - 1.0,
                        label,
                        f64::from(w),
                        f64::from(h),
                        format!("2020-01-01T00:00:{:02}", r.below(60)),
                    ],
                )
                .unwrap();
                if r.chance(85) {
                    db.execute(
                        "INSERT INTO Adobe_imageDevelopSettings (image, text, processVersion, \
                         hasDevelopAdjustmentsEx) VALUES (?1, ?2, '15.4', 1.0)",
                        rusqlite::params![id, develop(&mut r, fill)],
                    )
                    .unwrap();
                }
                if c == 0 && r.chance(80) {
                    for _ in 0..1 + r.below(5) {
                        db.execute(
                            "INSERT INTO AgLibraryKeywordImage (image, tag) VALUES (?1, ?2)",
                            rusqlite::params![id, 1000 + r.below(keywords as u64) as i64],
                        )
                        .unwrap();
                    }
                }
                if c == 0 && r.chance(10) {
                    db.execute(
                        "INSERT INTO AgLibraryIPTC (image, caption) VALUES (?1, ?2)",
                        rusqlite::params![id, format!("caption {id}")],
                    )
                    .unwrap();
                }
                if real {
                    let title = r.chance(10).then(|| format!("title {id}"));
                    db.execute(
                        "INSERT INTO Adobe_AdditionalMetadata (image, xmp) VALUES (?1, ?2)",
                        rusqlite::params![id, packet(&mut r, title)],
                    )
                    .unwrap();
                    for step in 0..1 + r.below(8) {
                        // Deflated text to Lightroom; of no use to us but
                        // for the room it takes.
                        let text: Vec<u8> = (0..80).flat_map(|_| r.next().to_be_bytes()).collect();
                        db.execute(
                            "INSERT INTO Adobe_libraryImageDevelopHistoryStep \
                             (image, name, text) VALUES (?1, ?2, ?3)",
                            rusqlite::params![id, format!("Step {step}"), text],
                        )
                        .unwrap();
                    }
                    db.execute(
                        "INSERT INTO AgHarvestedExifMetadata (image, cameraModelRef, lensRef) \
                         VALUES (?1, ?2, ?3)",
                        rusqlite::params![id, r.below(5) as i64, r.below(10) as i64],
                    )
                    .unwrap();
                }
                frames.push(id);
            }
            in_folder.push(master);
        }
        // Stacks of two or three within the shoot.
        let mut i = 0;
        while i + 3 <= in_folder.len() {
            if r.chance(4) {
                let members = 2 + r.below(2) as usize;
                db.execute(
                    "INSERT INTO AgLibraryFolderStack VALUES (?1, 's', 1)",
                    [stack_id],
                )
                .unwrap();
                for (p, image) in in_folder[i..i + members].iter().enumerate() {
                    db.execute(
                        "INSERT INTO AgLibraryFolderStackImage (collapsed, image, position, \
                         stack) VALUES (1, ?1, ?2, ?3)",
                        rusqlite::params![image, format!("{}.0", p + 1), stack_id],
                    )
                    .unwrap();
                }
                stack_id += 1;
                i += members;
            } else {
                i += 1;
            }
        }
        shoot += 1;
    }
    // A collection for every fifty frames, 300 in a real catalog,
    // under a set for every ten, and a few smart ones.
    let collections = if real { 300 } else { (n / 50).max(4) };
    let mut cid = 1i64;
    for s in 0..collections / 10 + 1 {
        db.execute(
            "INSERT INTO AgLibraryCollection VALUES (?1, 'com.adobe.ag.library.group', ?2, \
             NULL, 0.0)",
            rusqlite::params![cid, format!("Set {s}")],
        )
        .unwrap();
        cid += 1;
    }
    let sets = cid - 1;
    let mut position = 0i64;
    for c in 0..collections {
        let id = cid;
        cid += 1;
        db.execute(
            "INSERT INTO AgLibraryCollection VALUES (?1, 'com.adobe.ag.library.collection', \
             ?2, ?3, 0.0)",
            rusqlite::params![id, format!("Collection {c}"), 1 + (c as i64) % sets],
        )
        .unwrap();
        // Most a shoot's picks; in a real one, a few of a fiftieth of the
        // frames and one of a tenth.
        let held = match c {
            0 if real => n as u64 / 10,
            1..6 if real => n as u64 / 50,
            _ if real => 10 + r.below(300),
            _ => 10 + r.below(40),
        };
        for _ in 0..held {
            position += 1;
            db.execute(
                "INSERT INTO AgLibraryCollectionImage (collection, image, \
                 positionInCollection) VALUES (?1, ?2, ?3)",
                rusqlite::params![
                    id,
                    frames[r.below(frames.len() as u64) as usize],
                    format!("{position}")
                ],
            )
            .unwrap();
        }
    }
    for k in 0..10 {
        let id = cid;
        cid += 1;
        db.execute(
            "INSERT INTO AgLibraryCollection VALUES (?1, \
             'com.adobe.ag.library.smart_collection', ?2, NULL, 0.0)",
            rusqlite::params![id, format!("Smart {k}")],
        )
        .unwrap();
        db.execute(
            "INSERT INTO AgLibraryCollectionContent (collection, content, owningModule) \
             VALUES (?1, ?2, 'ag.library.smart_collection')",
            rusqlite::params![
                id,
                format!(
                    "s = {{\n{{ criteria = \"rating\", operation = \">=\", value = {}, }},\n\
                     combine = \"intersect\",\n}}\n",
                    k % 5 + 1
                )
            ],
        )
        .unwrap();
    }
}

/// The shim's counts so far, when the bench runs under it
/// (`LD_PRELOAD` of a counter that answers a look at this path).
fn snapshot(label: &str) {
    let _ = Path::new(&format!("/count-snapshot/{label}")).exists();
}

/// Under the counter (`COUNT_OUT` its file), the file calls between the
/// snapshots `from` and `to`, each a frame of `frames` written, held to
/// their bounds: what a share pays a round trip each for.
fn bounded(from: &str, to: &str, frames: usize) {
    let Ok(out) = std::env::var("COUNT_OUT") else {
        eprintln!("no COUNT_OUT: the file calls not counted");
        return;
    };
    let text = std::fs::read_to_string(out).unwrap();
    let counts = |label: &str| -> HashMap<String, f64> {
        let line = text
            .lines()
            .rev()
            .find(|l| l.split(' ').next() == Some(label))
            .unwrap_or_else(|| panic!("no snapshot {label}"));
        line.split(' ')
            .skip(1)
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| (k.to_string(), v.parse().unwrap()))
            .collect()
    };
    let (a, b) = (counts(from), counts(to));
    let per = |k: &str| (b[k] - a[k]) / frames as f64;
    eprintln!(
        "a frame, {from} to {to}: {:.2} opens, {:.2} stats, {:.2} syncs, {:.2} renames, \
         {:.2} reads, {:.2} writes, {:.3} folders listed",
        per("open"),
        per("stat"),
        per("fsync"),
        per("rename"),
        per("read"),
        per("write"),
        per("opendir")
    );
    // Before: 3.0 opens and 14 stats a frame; a sidecar's sync and its
    // rename, one each, are the save's own.
    assert!(per("open") <= 2.2, "{} opens", per("open"));
    assert!(per("stat") <= 8.5, "{} stats", per("stat"));
    assert!(per("fsync") <= 1.1, "{} syncs", per("fsync"));
    assert!(per("rename") <= 1.1, "{} renames", per("rename"));
}

/// Bytes this process has read so far, the page cache's among them.
fn read_so_far() -> u64 {
    std::fs::read_to_string("/proc/self/io")
        .ok()
        .and_then(|s| {
            s.lines().find_map(|l| {
                l.strip_prefix("rchar: ")
                    .and_then(|v| v.trim().parse().ok())
            })
        })
        .unwrap_or(0)
}

#[test]
#[ignore = "a measurement, run by hand"]
fn lrcat_bench() {
    let n: usize = std::env::var("LRCAT_BENCH_N")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2000);
    let raws = PathBuf::from(std::env::var("LRCAT_BENCH_RAWS").expect("LRCAT_BENCH_RAWS"));
    let dir = PathBuf::from(std::env::var("LRCAT_BENCH_DIR").expect("LRCAT_BENCH_DIR"));
    let work = dir.join(format!("n{n}"));
    if work.exists() {
        greycard_core::testing::remove_dir_retry(&work);
    }
    std::fs::create_dir_all(&work).unwrap();
    let catalog = work.join("Archive.lrcat");
    let here = work.join("photos");
    // What a frame's read of its raw costs, by file.
    for (src, _) in sources(&raws) {
        let at = Instant::now();
        let read = FrameRead::of(&src);
        let took = at.elapsed().as_secs_f64() * 1000.0;
        let len = std::fs::metadata(&src).unwrap().len();
        eprintln!(
            "read {:>14}: {took:7.1} ms, {:6.1} of {:6.1} MB",
            src.file_name().unwrap().to_string_lossy(),
            read.bytes as f64 / 1e6,
            len as f64 / 1e6
        );
    }
    let built = Instant::now();
    archive(&catalog, &here, &raws, n, Fill::Small);
    eprintln!("built {n} frames in {:.1} s", built.elapsed().as_secs_f64());
    let options = Options {
        roots: vec![("D:/Archive".into(), here.clone())],
        library: work.join("library").join("library.sqlite"),
        write: true,
        ..Options::default()
    };
    for run in ["first", "again"] {
        snapshot(&format!("{run}-start"));
        let start = Instant::now();
        let mut phases: Vec<(&'static str, Instant, u64)> = vec![("read", start, read_so_far())];
        let report = import_with(&catalog, &options, &mut |p| {
            let name = match p {
                Progress::Mapping { .. } => "map",
                Progress::Looking { .. } => "look",
                Progress::Writing { .. } => "write",
                Progress::Finishing => "finish",
            };
            if phases.last().map(|(n, _, _)| *n) != Some(name) {
                snapshot(&format!("{run}-{name}"));
                phases.push((name, Instant::now(), read_so_far()));
            }
        })
        .unwrap();
        let end = Instant::now();
        let end_read = read_so_far();
        snapshot(&format!("{run}-end"));
        let w = report.written.as_ref().unwrap();
        let total = (end - start).as_secs_f64();
        eprintln!(
            "{run}: {n} frames, {} found, {} written, {} left alone, {} failed, \
             {} collections: {total:.2} s, {:.2} ms a frame",
            report.found,
            w.sidecars,
            w.left_alone,
            w.failed.len(),
            w.collections + w.joined,
            total * 1000.0 / n as f64
        );
        if run == "first" {
            bounded(&format!("{run}-look"), &format!("{run}-end"), w.sidecars);
        }
        for (i, (name, at, bytes)) in phases.iter().enumerate() {
            let (until, until_read) = phases
                .get(i + 1)
                .map_or((end, end_read), |(_, t, b)| (*t, *b));
            eprintln!(
                "  {name:>7}: {:8.3} s, {:9.1} MB read",
                (until - *at).as_secs_f64(),
                (until_read - bytes) as f64 / 1e6
            );
        }
    }
}

/// What the process has used so far: seconds of its threads' own time
/// and of the system's for them, bytes written to the disk, and its
/// peak memory since the last [`peak_from_now`].
#[derive(Clone, Copy, Default)]
struct Used {
    cpu: f64,
    written: u64,
    peak: u64,
}

fn used() -> Used {
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
    let of = |text: &str, key: &str| -> u64 {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|v| v.split_whitespace().next()?.parse().ok())
            .unwrap_or(0)
    };
    let stat = read("/proc/self/stat");
    let ticks: u64 = stat
        .rsplit(')')
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .skip(11)
        .take(2)
        .filter_map(|v| v.parse::<u64>().ok())
        .sum();
    Used {
        // A hundred ticks a second on every Linux we run on.
        cpu: ticks as f64 / 100.0,
        written: of(&read("/proc/self/io"), "write_bytes:"),
        peak: of(&read("/proc/self/status"), "VmHWM:") * 1024,
    }
}

fn peak_from_now() {
    let _ = std::fs::write("/proc/self/clear_refs", "5");
}

/// `job` timed: its wall and processor time, bytes written, and the
/// peak memory during it, on a line named `what`.
fn timed<T>(what: &str, job: impl FnOnce() -> T) -> T {
    peak_from_now();
    let (before, at) = (used(), Instant::now());
    let out = job();
    let (wall, after) = (at.elapsed().as_secs_f64(), used());
    eprintln!(
        "{what:>16}: {wall:9.3} s, cpu {:9.2} s, {:9.1} MB written, peak {:7.0} MB",
        after.cpu - before.cpu,
        (after.written - before.written) as f64 / 1e6,
        after.peak as f64 / 1e6
    );
    out
}

/// Where the archive of `LRCAT_BENCH_N` frames is, under
/// `LRCAT_BENCH_DIR`.
fn bench_dir() -> (PathBuf, usize) {
    let n: usize = std::env::var("LRCAT_BENCH_N")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1000);
    let dir = PathBuf::from(std::env::var("LRCAT_BENCH_DIR").expect("LRCAT_BENCH_DIR"));
    (dir.join(format!("scale{n}")), n)
}

/// An archive of `LRCAT_BENCH_N` frames as [`Fill::Real`] has it, built
/// at `LRCAT_BENCH_DIR` for [`lrcat_scale`] to import in a process of
/// its own. Its frames are copies of `LRCAT_BENCH_RAWS`, or with none
/// tiny DNGs, so the import's own cost shows and not the raws'.
#[test]
#[ignore = "a measurement, run by hand"]
fn lrcat_build() {
    let (work, n) = bench_dir();
    if work.exists() {
        greycard_core::testing::remove_dir_retry(&work);
    }
    std::fs::create_dir_all(&work).unwrap();
    let raws = std::env::var_os("LRCAT_BENCH_RAWS").map_or_else(
        || {
            let raws = work.join("raws");
            std::fs::create_dir_all(&raws).unwrap();
            for (i, model) in ["Canon EOS R5", "Canon EOS R6"].into_iter().enumerate() {
                let to = raws.join(format!("s{i}.dng"));
                crate::fixture::write_mosaic_dng_for(&to, "RGGB", "Canon", model);
            }
            raws
        },
        PathBuf::from,
    );
    archive(
        &work.join("Archive.lrcat"),
        &work.join("photos"),
        &raws,
        n,
        Fill::Real,
    );
    let len = std::fs::metadata(work.join("Archive.lrcat")).unwrap().len();
    eprintln!("{n} frames, a catalog of {:.1} MB", len as f64 / 1e6);
}

/// The archive [`lrcat_build`] made, imported as the window does it:
/// the dry run, the write on its look, the index pass over the root
/// after it, and the folders of collections and stacks read again; each
/// timed, and the write by its steps. Then the floor: the catalog read
/// and its frames written to one table in one transaction.
#[test]
#[ignore = "a measurement, run by hand"]
fn lrcat_scale() {
    let (work, n) = bench_dir();
    let catalog = work.join("Archive.lrcat");
    let here = work.join("photos");
    let library = work.join("library").join("library.sqlite");
    let options = |write| Options {
        roots: vec![("D:/Archive".into(), here.clone())],
        library: library.clone(),
        write,
        on_own_disks: Some(|_| true),
        ..Options::default()
    };
    let never = AtomicBool::new(false);
    let steps = |look: Option<Look>, write: bool| {
        let mut at: Vec<(&'static str, Instant)> = vec![("read", Instant::now())];
        let out = import_from(
            &catalog,
            &options(write),
            look,
            &mut |p| {
                let name = match p {
                    Progress::Mapping { .. } => "map",
                    Progress::Looking { .. } => "look",
                    Progress::Writing { .. } => "sidecars",
                    Progress::Finishing => "finish",
                };
                if at.last().map(|(n, _)| *n) != Some(name) {
                    at.push((name, Instant::now()));
                }
            },
            &never,
        )
        .unwrap();
        at.push(("", Instant::now()));
        for two in at.windows(2) {
            eprintln!(
                "{:>28}: {:9.3} s",
                two[0].0,
                (two[1].1 - two[0].1).as_secs_f64()
            );
        }
        out
    };
    eprintln!("{n} frames");
    let (_, look) = timed("check", || steps(None, false));
    let (report, _) = timed("write", || steps(Some(look), true));
    let w = report.written.as_ref().unwrap();
    eprintln!(
        "{} sidecars, {} failed, {} collections, {} stacks",
        w.sidecars,
        w.failed.len(),
        w.collections,
        w.stacks
    );
    assert!(w.failed.is_empty() && w.sidecars > n * 9 / 10);
    let dir = collections::dir_beside(&library);
    timed("window reads", || {
        let c = collections::read_folder(&dir, collections::VERSION);
        let s = stacks::read_folder(&stacks::dir_in(&dir), stacks::VERSION);
        (c.list.len(), s.list.len())
    });
    let mut lib = crate::Library::open(&library).unwrap();
    let first = timed("index pass", || lib.index_tree(&here, &mut |_| {}).unwrap());
    assert!(first.added > n * 9 / 10, "{first:?}");
    timed("index again", || {
        lib.index_tree(&here, &mut |_| {}).unwrap()
    });
    drop(lib);
    timed("floor", || {
        let catalog = read(&catalog).unwrap();
        let mut db = Connection::open(work.join("floor.sqlite")).unwrap();
        db.execute_batch(
            "DROP TABLE IF EXISTS f; CREATE TABLE f (id INTEGER PRIMARY KEY, a, b, c)",
        )
        .unwrap();
        let tx = db.transaction().unwrap();
        for i in &catalog.images {
            tx.prepare_cached("INSERT INTO f VALUES (?1, ?2, ?3, ?4)")
                .unwrap()
                .execute(rusqlite::params![
                    i.id,
                    i.relative,
                    serde_json::to_string(&i.meta).unwrap(),
                    i.develop
                ])
                .unwrap();
        }
        tx.commit().unwrap();
    });
}
