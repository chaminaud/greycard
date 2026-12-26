use std::path::Path;

use slint::Model;

use super::*;
use crate::panel::deliver::{deliver, read_sheet, show_sheet};
use crate::sheet::Sheet;
use crate::worker::Outcome;

/// A window whose sheet runs `script`, with the frames' names after it,
/// on what an export of `n` frames writes into `dir`.
fn window(dir: &Path, n: usize, script: &str, timeout: &str) -> (App, std::rc::Rc<crate::Shared>) {
    std::fs::create_dir_all(dir).unwrap();
    let sh = dir.join("up.sh");
    std::fs::write(&sh, script).unwrap();
    let app = crate::testing::window(n);
    let (state, _worker) = crate::testing::state_for(&app, crate::testing::folder(n));
    {
        let mut st = state.borrow_mut();
        st.current = Some(0);
        st.views.picked = (0..n).collect();
        st.work.export_last_folder = Some(dir.to_path_buf());
    }
    show_sheet(
        &app,
        &Sheet {
            command: format!("sh \"{}\" {{file}} {{name}}", sh.display()),
            command_timeout: timeout.into(),
            ..Sheet::default()
        },
    );
    (app, state)
}

/// Export pressed, `names` said written into `dir`, and the set done.
fn export(app: &App, state: &crate::Shared, dir: &Path, names: &[&str], stopped: bool) {
    app.invoke_export();
    let set = state.borrow().work.exporting.clone().expect("the set");
    let source = state.borrow().files[0].clone();
    for (index, name) in names.iter().enumerate() {
        let path = dir.join(name);
        std::fs::write(&path, name).unwrap();
        let done = queue::Done::Exported {
            path,
            seconds: 1.0,
            note: None,
            left_out: Vec::new(),
            proof: Default::default(),
        };
        deliver(
            app,
            Outcome::SetFrameDone {
                set: set.clone(),
                index,
                source: source.clone(),
                edit: Default::default(),
                version: None,
                done,
            },
        );
    }
    if stopped {
        set.cancel();
    }
    let tally = queue::Tally {
        exported: names.len(),
        ..queue::Tally::default()
    };
    deliver(app, Outcome::SetDone { set, tally });
}

fn job(app: &App) -> crate::JobRow {
    app.get_jobs()
        .iter()
        .find(|j| j.name.starts_with("Command after export"))
        .expect("the command's job")
}

/// The preset's command is run once on each file the set wrote, when
/// the set is done.
#[test]
fn the_command_runs_on_each_file_written() {
    let dir = crate::testing::scratch_dir("after-export-each");
    let script = "echo \"$2\" >> \"$(dirname \"$0\")/ran\"\n";
    let (app, state) = window(&dir, 2, script, "");
    export(&app, &state, &dir, &["a b.jpg", "c.jpg"], false);
    let ran = std::fs::read_to_string(dir.join("ran")).unwrap();
    assert_eq!(ran, "a b.jpg\nc.jpg\n");
    assert_eq!(job(&app).phase, "done");
    assert_eq!(job(&app).line, "The command ran on 2 files");
    assert!(state.borrow().work.export_commands.is_empty());
    assert!(state.borrow().work.command_stops.is_empty());
    crate::testing::remove_dir_retry(&dir);
}

/// A command that fails takes nothing with it: the files stay, the
/// other files are still run on, and the window says why.
#[test]
fn a_command_that_fails_leaves_the_files() {
    let dir = crate::testing::scratch_dir("after-export-fails");
    let script = "echo \"$2\" >> \"$(dirname \"$0\")/ran\"\n\
                  test \"$2\" = c.jpg || { echo 'no such album' >&2; exit 3; }\n";
    let (app, state) = window(&dir, 2, script, "");
    export(&app, &state, &dir, &["a.jpg", "c.jpg"], false);
    let ran = std::fs::read_to_string(dir.join("ran")).unwrap();
    assert_eq!(ran, "a.jpg\nc.jpg\n");
    for name in ["a.jpg", "c.jpg"] {
        assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), name);
    }
    assert_eq!(job(&app).phase, "failed");
    assert_eq!(
        app.get_status(),
        "the command failed on 1 file, which is kept: a.jpg: no such album"
    );
    // One that does not start at all, likewise.
    app.set_export_command("no-such-program-greycard {file}".into());
    export(&app, &state, &dir, &["d.jpg"], false);
    assert!(
        app.get_status().starts_with("the command did not start: "),
        "{}",
        app.get_status()
    );
    assert!(dir.join("d.jpg").exists());
    crate::testing::remove_dir_retry(&dir);
}

/// Neither an export that was stopped nor one with no command runs
/// anything.
#[test]
fn a_stopped_export_and_a_blank_command_run_nothing() {
    let dir = crate::testing::scratch_dir("after-export-none");
    let script = "touch \"$(dirname \"$0\")/ran\"\n";
    let (app, state) = window(&dir, 2, script, "");
    export(&app, &state, &dir, &["a.jpg"], true);
    assert_eq!(
        app.get_status(),
        "the command was not run: the export was stopped"
    );
    app.set_export_command(" ".into());
    export(&app, &state, &dir, &["b.jpg"], false);
    assert!(!dir.join("ran").exists());
    assert!(
        !app.get_jobs()
            .iter()
            .any(|j| j.name.starts_with("Command after export"))
    );
    crate::testing::remove_dir_retry(&dir);
}

/// A timeout that is no number is refused before anything is written,
/// and a huge one, which panicked, exports.
#[test]
fn a_timeout_is_checked_before_the_export() {
    let dir = crate::testing::scratch_dir("after-export-timeout");
    let (app, state) = window(&dir, 1, "exit 0\n", "soon");
    app.invoke_export();
    assert!(state.borrow().work.exporting.is_none());
    assert!(app.get_export_open());
    assert_eq!(
        app.get_status(),
        "not exported: the timeout \"soon\" is not a number of minutes"
    );
    app.set_export_open(false);
    app.set_export_command_timeout("1e300".into());
    export(&app, &state, &dir, &["a.jpg"], false);
    assert_eq!(job(&app).phase, "done");
    crate::testing::remove_dir_retry(&dir);
}

/// The command is the preset's: chosen, it fills the sheet, and a
/// change to it is an edit of the preset.
#[test]
fn the_command_is_kept_in_the_preset() {
    let app = crate::testing::window(1);
    let (state, _worker) = crate::testing::state_for(&app, crate::testing::folder(1));
    let sheet = Sheet {
        command: "up {file}".into(),
        command_timeout: "5".into(),
        ..Sheet::default()
    };
    state.borrow_mut().work.export_presets = vec![crate::sheet::ExportPreset {
        name: "Web".into(),
        sheet: sheet.clone(),
    }];
    app.invoke_export_preset_chosen("Web".into());
    assert_eq!(read_sheet(&app), sheet);
    assert!(!app.get_export_preset_edited());
    app.set_export_command("up --album Trip {file}".into());
    app.invoke_export_sheet_changed();
    assert!(app.get_export_preset_edited());
}
