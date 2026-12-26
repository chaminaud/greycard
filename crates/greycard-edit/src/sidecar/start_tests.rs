//! A line nobody developed holds no state (§724): its reader makes its
//! start, a seed changes the start before any id exists, and the first
//! thing that needs a state records the start whole as the root.

use super::*;
use crate::{Exported, Line};

/// Every recorded state's id checks against its parent's and its
/// content as written: nothing was changed under an id.
fn ids_hold(line: &Line) {
    let mut parent = sync::ZERO_ID.to_string();
    for step in &line.history {
        let id = step.id.clone().expect("an id");
        assert_eq!(
            id,
            sync::state_id(&parent, &step.written(), step.label.as_deref()),
            "a state's id is its content's"
        );
        parent = id;
    }
    assert_eq!(
        line.current_id.as_deref(),
        Some(
            sync::state_id(
                &parent,
                &line.current_written(),
                line.current_label.as_deref()
            )
            .as_str()
        ),
        "the current state's id is its content's"
    );
}

/// The keys of the file's top level.
fn keys(s: &Sidecar) -> Vec<String> {
    let file: serde_json::Value = serde_json::from_str(&s.to_json()).unwrap();
    file.as_object().unwrap().keys().cloned().collect()
}

/// A line nobody developed writes no state, and a seed changes its start
/// without one: the first step records the seeded start as its root,
/// under an id made from it, and nothing was ever rewritten.
#[test]
fn a_seed_changes_the_start_and_the_first_step_records_it_as_the_root() {
    let mut s = Sidecar::default();
    s.meta.rating = 2;
    assert!(!s.line.recorded());
    let written = keys(&s);
    for key in ["current", "history", "snapshots", "id"] {
        assert!(!written.contains(&key.to_string()), "{key}: {written:?}");
    }
    // The ISO's blend, as the open, the export, and a preset seed it.
    assert!(s.line.seed(|e| e.noise.learned_strength = 0.4));
    assert!(
        !s.line.seed(|e| e.noise.learned_strength = 0.4),
        "no change"
    );
    assert!(!s.line.recorded());
    assert_eq!(s.current_id, None);
    assert!(!keys(&s).contains(&"current".to_string()));
    // Read back, it is still no state; the reader makes the start again.
    let mut back = Sidecar::from_json(&s.to_json(), &crate::Edit::default()).unwrap();
    assert!(!back.line.recorded());
    assert_eq!(back.meta.rating, 2);
    back.set_start(&Edit::for_picture());
    assert_eq!(*back.current(), Edit::for_picture());
    // A step: the seeded start is the root, the step on top of it.
    let seeded = s.current().clone();
    let mut brighter = seeded.clone();
    brighter.light.exposure = 0.5;
    assert!(s.record(brighter.clone()));
    assert!(s.line.recorded());
    assert_eq!(s.history.len(), 1);
    assert_eq!(s.history[0].edit, seeded);
    assert_eq!(*s.current(), brighter);
    ids_hold(&s.line);
    // A recorded line takes no seed.
    assert!(!s.line.seed(|e| e.noise.learned_strength = 0.9));
    let back = Sidecar::from_json(&s.to_json(), &crate::Edit::default()).unwrap();
    assert_eq!(back.line, s.line);
}

/// An export of a frame nobody developed, its start seeded as the export
/// rendered it, records that start as the root the export is noted on.
#[test]
fn an_export_from_the_start_records_the_seeded_start_as_the_root() {
    let mut s = Sidecar::default();
    s.line.seed(|e| {
        e.noise.learned_strength = 0.4;
        e.lens.enabled = false;
    });
    let edit = s.current().clone();
    let exported = Exported {
        file: "/out/a.jpg".into(),
        preset: None,
        at: 7,
        fingerprint: None,
        bytes: None,
        hash: None,
    };
    assert!(s.record_export(&edit, exported.clone()));
    assert!(s.line.recorded());
    assert!(s.history.is_empty());
    assert_eq!(*s.current(), edit);
    assert_eq!(s.current_exports, [exported]);
    ids_hold(&s.line);
    assert!(keys(&s).contains(&"current".to_string()));
}

/// A snapshot or a step on a frame nobody developed records the start
/// first, as the state it is made in.
#[test]
fn a_snapshot_or_a_step_records_the_start_first() {
    let mut s = Sidecar::default();
    s.take_snapshot("kept", 1);
    assert!(s.line.recorded());
    ids_hold(&s.line);
    let mut s = Sidecar::default();
    s.line.seed(|e| e.noise.learned_strength = 0.4);
    let start = s.current().clone();
    let root = sync::state_id(sync::ZERO_ID, &start, None);
    {
        let mut e = s.current().clone();
        e.light.exposure = 1.0;
        s.record(e);
    }
    assert!(s.line.recorded());
    assert_eq!(s.history[0].id.as_deref(), Some(root.as_str()));
    assert_eq!(s.current_parent.as_deref(), Some(root.as_str()));
    ids_hold(&s.line);
}

/// A file a build before version 10 wrote with its one state, `edit`,
/// and nothing else: at the sharpen's twenty, as every edit then was.
fn version_nine(edit: &Edit) -> String {
    let line = Line::of(edit.clone().with_left_out(), 0).unwrap();
    let s = Sidecar {
        line,
        ..Sidecar::default()
    };
    let mut file: serde_json::Value = serde_json::from_str(&s.to_json()).unwrap();
    file["current"]["version"] = 9.into();
    file.to_string()
}

/// A line a build before version 10 wrote untouched, at the start its
/// reader makes (its blend seeded or not), holds no state from here: its
/// blend is kept, so the picture is the one it was, and nothing of it is
/// written back. A state the start would not give (a raw's default on a
/// picture), one with a step, and one this build wrote all stay.
#[test]
fn a_version_nine_line_untouched_at_its_start_holds_no_state_from_here() {
    let mut seeded = Edit::for_picture();
    seeded.noise.learned_strength = 0.4;
    let picture = Edit::for_picture();
    let s = Sidecar::from_json(&version_nine(&seeded), &picture).unwrap();
    assert!(!s.line.recorded());
    assert_eq!(*s.current(), seeded, "the blend kept");
    assert_eq!(s.current_id, None);
    assert!(!keys(&s).contains(&"current".to_string()));

    // A raw's default on a picture is a picture the start does not give.
    let s = Sidecar::from_json(&version_nine(&Edit::default()), &picture).unwrap();
    assert!(s.line.recorded());
    assert_eq!(*s.current(), Edit::default().with_left_out());

    // With steps, it was developed, though it is back at its start.
    // At the sharpen's twenty, as that build made them, so the steps
    // are what keep it.
    let then = Edit::for_picture().with_left_out();
    let mut stepped = Sidecar {
        line: Line::of(then.clone(), 0).unwrap(),
        ..Sidecar::default()
    };
    let mut e = then.clone();
    e.light.exposure = 0.3;
    assert!(stepped.record(e));
    assert!(stepped.record(then));
    let mut file: serde_json::Value = serde_json::from_str(&stepped.to_json()).unwrap();
    file["current"]["version"] = 9.into();
    let s = Sidecar::from_json(&file.to_string(), &picture).unwrap();
    assert!(s.line.recorded());

    // One this build wrote reads as it was written.
    let s = Sidecar {
        line: Line::of(Edit::for_picture(), 0).unwrap(),
        ..Sidecar::default()
    };
    let back = Sidecar::from_json(&s.to_json(), &picture).unwrap();
    assert!(back.line.recorded());
    assert_eq!(back.line, s.line);
}

/// A version 9 line with words of its own says what it is, at its start
/// or not: an import that came out at the start, and a virtual copy made
/// from it, stay recorded, words and all; the line beside them with none
/// holds no state from here (§724).
#[test]
fn a_version_nine_line_with_words_stays_recorded() {
    let start = Edit::default();
    // The start then, at the sharpen's twenty.
    let then = start.clone().with_left_out();
    let mut s = Sidecar {
        line: Line::of(then.clone(), 0).unwrap(),
        ..Sidecar::default()
    };
    s.line.current_label = Some(crate::history::import_label("Lightroom"));
    let copy = s.new_version(None, Some("Copy")).unwrap();
    let copy_label = s.version(&copy).unwrap().line.current_label.clone();
    assert!(copy_label.is_some());
    s.line.current_label = None;
    let mut file: serde_json::Value = serde_json::from_str(&s.to_json()).unwrap();
    file["current"]["version"] = 9.into();
    file["versions"][0]["line"]["current"]["version"] = 9.into();
    let read = Sidecar::from_json(&file.to_string(), &start).unwrap();
    assert!(!read.line.recorded(), "no words: no state");
    let version = &read.version(&copy).unwrap().line;
    assert!(version.recorded());
    assert_eq!(version.current_label, copy_label);
    // And an import's own line with its words.
    let mut lr = Sidecar {
        line: Line::of(then, 0).unwrap(),
        ..Sidecar::default()
    };
    lr.line.current_label = Some(crate::history::import_label("Lightroom"));
    let mut file: serde_json::Value = serde_json::from_str(&lr.to_json()).unwrap();
    file["current"]["version"] = 9.into();
    let read = Sidecar::from_json(&file.to_string(), &start).unwrap();
    assert!(read.line.recorded());
    assert_eq!(read.current_label, lr.current_label);
}

/// A version 9 raw nobody opened, its blend never seeded, written with
/// the lens section the other way from this reader's setting, reads as a
/// frame with no sidecar: at this reader's start (§724). One that was
/// opened, its blend seeded, keeps the picture it showed.
#[test]
fn a_version_nine_raw_never_opened_takes_either_lens_as_the_start() {
    let unseeded = Edit::raw_without_lens();
    let s = Sidecar::from_json(&version_nine(&unseeded), &Edit::default()).unwrap();
    assert!(!s.line.recorded());
    assert_eq!(*s.current(), Edit::default(), "this reader's start");
    let mut seeded = Edit::raw_without_lens();
    seeded.noise.learned_strength = 0.4;
    let s = Sidecar::from_json(&version_nine(&seeded), &Edit::default()).unwrap();
    assert!(s.line.recorded());
    assert_eq!(*s.current(), seeded.with_left_out());
}

/// A rating-only sidecar another writer saved meanwhile is the same
/// frame's: a copy of it read for a save or a join, under whatever start
/// that reader gave it, shows the window's start, never the other's
/// (§724). Before, a join handed a picture a raw's default and a raw the
/// lens the setting had turned off.
#[test]
fn another_writer_s_copy_of_a_line_nobody_developed_keeps_the_reader_s_start() {
    let dir = crate::testing::scratch("start-join");
    // A picture, read as its own; and a raw, read with lens corrections
    // off for new edits.
    for (name, start) in [
        ("IMG_0001.jpg", Edit::for_picture()),
        ("IMG_0002.CR3", Edit::raw_without_lens()),
    ] {
        let frame = dir.join(name);
        std::fs::write(&frame, b"frame").unwrap();
        let mut rated = Sidecar::default();
        rated.meta.rating = 3;
        rated.save(&frame).unwrap();
        let local = Sidecar::load(&frame, &start).unwrap().unwrap();
        assert_eq!(*local.current(), start, "{name}");
        // Another writer, with no settings, rates it again.
        let mut other = Sidecar::load_as_file(&frame).unwrap().unwrap();
        other.meta.rating = 4;
        other.save(&frame).unwrap();
        let path = Sidecar::path_for(&frame);
        // As the other writer's own reader read it, it is at that start.
        let theirs = Sidecar::read_as_file(&path).unwrap();
        let joined = sync::join(&local, &theirs);
        assert_eq!(joined.meta.rating, 4, "{name}");
        assert_eq!(*joined.current(), start, "{name}: the reader's start");
        // The checked save's read of the copy on disk takes ours.
        let Ok(checked::Read::Sidecar(disk)) = checked::read_changed(&path, &local.start) else {
            panic!("{name}: read");
        };
        assert_eq!(*disk.current(), start, "{name}");
    }
    greycard_core::testing::remove_dir_retry(&dir);
}

/// A line nobody developed, seeded with its ISO's blend as an open seeds
/// it, keeps the seed through a join either way, a join with itself, and
/// the checked save's read of a copy another writer saved meanwhile; and
/// so does a version 9 line opened before, whose seeded blend the
/// migration kept (§724). Before, each of them put the start's default
/// blend back.
#[test]
fn a_seeded_start_survives_a_join_and_a_checked_read() {
    let dir = crate::testing::scratch("seed-join");
    let blend = |s: &Sidecar| s.current().noise.learned_strength;
    // A rating-only raw, seeded; and a version 9 raw opened before.
    let mut opened = Edit::default();
    opened.noise.learned_strength = 0.37;
    for (name, v9) in [("IMG_0001.CR3", false), ("IMG_0002.CR3", true)] {
        let raw = dir.join(name);
        std::fs::write(&raw, b"raw").unwrap();
        let path = Sidecar::path_for(&raw);
        if v9 {
            std::fs::write(&path, version_nine(&opened)).unwrap();
        } else {
            let mut rated = Sidecar::default();
            rated.meta.rating = 3;
            rated.save(&raw).unwrap();
        }
        let mut local = Sidecar::load_as_file(&raw).unwrap().unwrap();
        assert!(!local.line.recorded(), "{name}");
        if !v9 {
            local.line.seed(|e| e.noise.learned_strength = 0.37);
        }
        assert_eq!(blend(&local), 0.37, "{name}");
        // Another writer rates the file.
        let mut other = Sidecar::load_as_file(&raw).unwrap().unwrap();
        other.meta.rating = 4;
        other.save(&raw).unwrap();
        let theirs = Sidecar::read_as_file(&path).unwrap();
        for (how, joined) in [
            ("local first", sync::join(&local, &theirs)),
            ("theirs first", sync::join(&theirs, &local)),
            ("itself", sync::join(&local, &local.clone())),
        ] {
            assert_eq!(blend(&joined), 0.37, "{name}: {how}");
            assert!(!joined.line.recorded(), "{name}: {how}");
        }
        assert_eq!(sync::join(&local, &theirs).meta.rating, 4, "{name}");
        // The checked save weighs the other writer's file: whatever it
        // makes of it, the line is as this copy holds it, seed and all.
        let (checked, _) = local.reconciled(&raw, Placement::Beside, &sync::Stamp::now());
        let (_, taken) = checked.unwrap();
        let taken = taken.expect("the file on disk weighed");
        assert_eq!(blend(&taken), 0.37, "{name}: the save's read");
    }
    greycard_core::testing::remove_dir_retry(&dir);
}

/// A copy kept beside a picture's sidecar (`X.JPG.gcd.other`) is read at
/// a picture's start, by the frame's name up to its `.gcd` (§724).
#[test]
fn a_kept_copy_of_a_picture_s_sidecar_reads_as_a_picture_s() {
    let dir = crate::testing::scratch("kept-copy-start");
    let kept = dir.join("X.JPG.gcd.other");
    let mut rated = Sidecar::default();
    rated.meta.rating = 2;
    std::fs::write(&kept, rated.to_json()).unwrap();
    let read = Sidecar::read_as_file(&kept).unwrap();
    assert_eq!(*read.current(), Edit::for_picture());
    greycard_core::testing::remove_dir_retry(&dir);
}

/// The checked save takes another machine's file whole when this copy
/// has nothing new: a seed writes nothing, so a seeded line nobody
/// developed is nothing new. The file it takes holds that line as this
/// copy does, seed and all (§724).
#[test]
fn a_save_that_takes_another_machine_s_file_keeps_the_seed() {
    let dir = crate::testing::scratch("seed-took");
    let raw = dir.join("IMG_0001.CR3");
    std::fs::write(&raw, b"raw").unwrap();
    let mut rated = Sidecar::default();
    rated.meta.rating = 3;
    rated.save(&raw).unwrap();
    let mut local = Sidecar::load_as_file(&raw).unwrap().unwrap();
    local.line.seed(|e| e.noise.learned_strength = 0.37);
    // Another machine makes a virtual copy from the defaults.
    let mut other = Sidecar::load_as_file(&raw).unwrap().unwrap();
    other
        .new_version_from_original(Edit::default(), None)
        .unwrap();
    other.save(&raw).unwrap();
    let (checked, _) = local.reconciled(&raw, Placement::Beside, &sync::Stamp::now());
    let (how, taken) = checked.unwrap();
    assert!(matches!(how, checked::Checked::Took), "{how:?}");
    let taken = taken.expect("the file taken");
    assert_eq!(taken.versions.len(), 1);
    assert_eq!(taken.current().noise.learned_strength, 0.37);
    greycard_core::testing::remove_dir_retry(&dir);
}

/// A version made from a line nobody developed that took its seed takes
/// the seed with it, and a join keeps it (§724).
#[test]
fn a_version_made_from_a_seeded_start_is_seeded() {
    let mut s = Sidecar::default();
    s.line.seed(|e| e.noise.learned_strength = 0.37);
    let id = s.new_version(None, Some("Copy")).unwrap();
    let version = &s.version(&id).unwrap().line;
    assert!(!version.recorded());
    assert!(version.seeded);
    // Against a copy whose version took no seed, a join keeps this one.
    let mut unseeded = s.clone();
    let line = &mut unseeded.versions[0].line;
    line.current.noise.learned_strength = Edit::default().noise.learned_strength;
    line.seeded = false;
    for joined in [sync::join(&unseeded, &s), sync::join(&s, &unseeded)] {
        let line = &joined.version(&id).unwrap().line;
        assert_eq!(line.current().noise.learned_strength, 0.37);
    }
}

/// A file with a history but no current state (found by the
/// `sidecar_json` fuzz target; no build writes one) reads as the line
/// nobody developed it writes as: no history held that the write drops,
/// so the shape that history asked for is not written once and lost on
/// the next read.
#[test]
fn a_history_with_no_current_state_is_not_held() {
    let json = r#"{"history":[{"retouch":{"patches":[{}]},"version":10}],
        "snapshots":[{"name":"S","taken":1,"edit":{"version":10}}],
        "versions":[{"id":"9e3779b97f4a7c15","line":{"history":[{"version":10}]}}],
        "turn":1,"shape":{"turn":0,"aspect":1}}"#;
    let s = Sidecar::from_json(json, &Edit::default()).unwrap();
    assert!(!s.line.recorded());
    assert!(s.line.history.is_empty());
    assert!(s.line.snapshots.is_empty());
    assert!(s.versions[0].line.history.is_empty());
    let written = s.to_json();
    let back = Sidecar::from_json(&written, &Edit::default()).unwrap();
    assert_eq!(back.to_json(), written, "the round trip is stable");
    assert_eq!(back, s);
}

/// A start with a default preset in it: no start a frame has of itself.
fn preset_start() -> Edit {
    let mut e = Edit::default();
    e.sharpen.iterations = 7;
    e.light.tone.contrast = 0.3;
    e
}

/// `edit` with its Exposure moved.
fn exposed(edit: &Edit, stops: f32) -> Edit {
    let mut e = edit.clone();
    e.light.exposure = stops;
    e
}

/// The first change records the whole start as the root and notes it as
/// the start, across a write; the file then holds the start's level, so
/// a build that would drop the note refuses to write it.
#[test]
fn a_preset_s_start_is_noted_with_the_first_change() {
    let start = preset_start();
    let mut s = Sidecar::starting_at(&start);
    assert_eq!(s.noted_start(None), Some(&start), "nobody developed it");
    assert!(!keys(&s).contains(&"start".to_string()));
    s.line.seed(|e| e.noise.learned_strength = 0.4);
    let seeded = s.current().clone();
    assert!(s.record(exposed(&seeded, 1.0)));
    assert_eq!(s.history[0].edit, seeded);
    ids_hold(&s.line);
    let file: serde_json::Value = serde_json::from_str(&s.to_json()).unwrap();
    assert_eq!(file["start"].as_str(), s.history[0].id.as_deref());
    assert_eq!(file["floors"]["write"], crate::levels::START_LEVEL);
    // Read under another setting, it is what the file says.
    let back = Sidecar::from_json(&s.to_json(), &Edit::default()).unwrap();
    assert_eq!(back.line, s.line);
    assert_eq!(back.noted_start(None), Some(&seeded));
}

/// A frame started with no default preset writes no note, and no level.
#[test]
fn a_plain_start_is_not_noted() {
    let mut without = Edit::raw_without_lens();
    without.noise.learned_strength = 0.4;
    for start in [Edit::default(), without, Edit::for_picture()] {
        let mut s = Sidecar::starting_at(&start);
        assert!(s.record(exposed(&start, 1.0)));
        assert_eq!(s.start_id, None);
        assert!(!keys(&s).contains(&"start".to_string()));
        assert_eq!(s.floors(), Floors::OURS);
    }
}

/// A line whose first state is not the noted one knows no start.
#[test]
fn a_first_state_that_is_not_the_noted_one_is_no_start() {
    let mut s = Sidecar::starting_at(&preset_start());
    s.record(exposed(&preset_start(), 1.0));
    assert!(s.line.noted_start().is_some());
    s.line.start_id = Some("another".into());
    assert_eq!(s.line.noted_start(), None);
    s.line.start_id = None;
    assert_eq!(s.line.noted_start(), None);
}

/// A join keeps the start either copy noted, from either side: an
/// undeveloped copy met by a developed one, and two that both went on.
#[test]
fn a_join_keeps_the_noted_start() {
    let at = |at: u64, host: &str| sync::Stamp {
        at,
        host: host.into(),
    };
    let start = preset_start();
    let fresh = Sidecar::starting_at(&start);
    let mut a = fresh.clone();
    a.record(exposed(&start, 1.0));
    a.advance(&at(10, "a"));
    let mut b = Sidecar::from_json(&a.to_json(), &Edit::default()).unwrap();
    b.record(exposed(&start, 2.0));
    b.advance(&at(20, "b"));
    a.record(exposed(&start, -1.0));
    a.advance(&at(30, "a"));
    let none = Sidecar::starting_at(&Edit::default());
    for (x, y) in [(&a, &b), (&b, &a), (&a, &none), (&none, &a), (&fresh, &b)] {
        let j = sync::join(x, y);
        assert_eq!(j.noted_start(None), Some(&start));
        assert!(j.line.recorded());
    }
}

/// A version copied from the edit is judged by the start the file's own
/// line noted; one from the Original by its own.
#[test]
fn a_version_goes_by_the_frame_s_start() {
    let start = preset_start();
    let mut s = Sidecar::starting_at(&start);
    s.record(exposed(&start, 1.0));
    let copy = s.new_version(None, None).unwrap();
    assert_eq!(s.noted_start(Some(&copy)), Some(&start));
    assert_eq!(s.noted_start(Some("none such")), None);
    let fresh = s.new_version_from_original(start.clone(), None).unwrap();
    assert_eq!(s.noted_start(Some(&fresh)), Some(&start));
    let brighter = exposed(&start, 2.0);
    s.line_mut(Some(&fresh)).unwrap().record(brighter);
    assert_eq!(s.noted_start(Some(&fresh)), Some(&start));
}

/// An old file's one state is judged by the start a frame has with no
/// default preset: one that comes to the preset's start was made, and
/// keeps every value of it with the preset and without; one at the plain
/// start, its blend seeded or not, is at the preset's from here.
#[test]
fn a_version_nine_line_is_judged_by_the_plain_start() {
    let over = |start: Edit| Start::over(Edit::default(), start);
    // The state as that build wrote it, and a start equal to it but for
    // the sharpen's iterations, which such a state leaves out.
    let mut made = Edit::default();
    made.light.tone.contrast = 0.3;
    let old = version_nine(&made);
    let kept = made.clone().with_left_out();
    assert_ne!(kept.sharpen.iterations, made.sharpen.iterations);
    let read = Sidecar::from_json(&old, &over(made.clone())).unwrap();
    assert!(read.line.recorded(), "an edit, whatever the preset");
    assert_eq!(*read.current(), kept);
    let cleared = Sidecar::from_json(&read.to_json(), &Edit::default()).unwrap();
    assert_eq!(*cleared.current(), kept, "the preset taken off");

    let start = preset_start();
    let mut seeded = Edit::default();
    seeded.noise.learned_strength = 0.4;
    let read = Sidecar::from_json(&version_nine(&seeded), &over(start.clone())).unwrap();
    assert!(!read.line.recorded());
    let mut want = start.clone();
    want.noise.learned_strength = 0.4;
    assert_eq!(*read.current(), want, "the preset's, the blend kept");
    // Read again at the start it holds, as a save reads the disk.
    let again = Sidecar::from_json(&version_nine(&seeded), &read.start).unwrap();
    assert!(!again.line.recorded());
    let joined = sync::join(&read, &again);
    assert!(!joined.line.recorded());
    assert_eq!(*joined.current(), want);
    let again = Sidecar::from_json(&version_nine(&seeded), &joined.start).unwrap();
    assert!(!again.line.recorded(), "a join keeps the plain start");
}

/// A start made afresh on a line that knew none is noted where it
/// stands, through a write and a join; a plain one is not.
#[test]
fn a_start_come_back_to_is_noted_where_it_stands() {
    let start = preset_start();
    let mut s = Sidecar {
        line: Line::of(exposed(&Edit::default(), 1.0), 0).unwrap(),
        ..Sidecar::default()
    };
    assert_eq!(s.noted_start(None), None);
    s.record(start.clone());
    s.line.note_start();
    assert_eq!(s.noted_start(None), Some(&start));
    let stamp = |at: u64, host: &str| sync::Stamp {
        at,
        host: host.into(),
    };
    s.advance(&stamp(10, "a"));
    let mut b = Sidecar::from_json(&s.to_json(), &Edit::default()).unwrap();
    assert_eq!(b.noted_start(None), Some(&start));
    b.record(exposed(&start, 2.0));
    b.advance(&stamp(20, "b"));
    s.record(exposed(&start, -1.0));
    s.advance(&stamp(30, "a"));
    assert_eq!(sync::join(&s, &b).noted_start(None), Some(&start));
    assert!(s.undo() && s.undo());
    assert_eq!(s.noted_start(None), Some(&start), "undone, known still");

    s.record(Edit::default());
    s.line.start_id = None;
    s.line.note_start();
    assert_eq!(s.line.start_id, None);
}

/// A version of a frame whose learned blend alone was moved is no start:
/// it goes by the frame's, the blend moved from it.
#[test]
fn a_version_with_the_blend_moved_is_not_at_the_start() {
    let start = preset_start();
    let mut s = Sidecar::starting_at(&start);
    let mut moved = start.clone();
    moved.noise.learned_strength = 0.4;
    s.record(moved);
    assert!(!s.at_preset_start(None));
    let copy = s.new_version(None, None).unwrap();
    assert_eq!(s.noted_start(Some(&copy)), Some(&start));
}

/// A version made at the frame's start, made the original, is at its
/// start still, the line it came from there or gone; and an edit's copy
/// made the original goes by the start the other line noted.
#[test]
fn a_version_made_the_original_keeps_the_start() {
    let start = preset_start();
    let mut s = Sidecar::starting_at(&start);
    s.record(exposed(&start, 1.0));
    let edited = s.new_version(None, None).unwrap();
    s.record(start.clone());
    let at_start = s.new_version(None, None).unwrap();
    let mut swapped = s.clone();
    assert!(swapped.swap_with_original(&edited));
    assert_eq!(swapped.noted_start(None), Some(&start));
    assert!(s.swap_with_original(&at_start));
    assert_eq!(s.noted_start(None), Some(&start));
    s.delete_version(&at_start).unwrap();
    s.delete_version(&edited).unwrap();
    let back = Sidecar::from_json(&s.to_json(), &Edit::default()).unwrap();
    assert_eq!(back.noted_start(None), Some(&start));
    assert!(back.at_preset_start(None));
}
