//! A new folder made from a row's menu in FOLDERS: its name asked on
//! the folder sheet, checked as it is typed, and the folder made on
//! disk inside the row's own.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use slint::ComponentHandle;

use crate::{App, Shared, State, tr};

/// Why `typed` will not do as the name of a new folder in `parent`, or
/// the folder it would be. Nothing is made.
pub(crate) fn checked(parent: &Path, typed: &str) -> Result<PathBuf, String> {
    let name = typed.trim();
    if name.is_empty() {
        return Err(String::new());
    }
    if name == "." || name == ".." {
        return Err(tr!("That name cannot be used for a folder."));
    }
    if name.contains(['/', '\\']) {
        return Err(tr!("A folder's name cannot have a slash."));
    }
    // On Windows `D:new` joined to the parent is a path on another drive.
    if name.contains(':') {
        return Err(tr!("A folder's name cannot have a colon."));
    }
    let path = parent.join(name);
    if path.symlink_metadata().is_ok() {
        return Err(tr!("\"{name}\" is there already.", name = name));
    }
    Ok(path)
}

/// Make the folder `typed` in `parent`, and only that one: the parent
/// is not made when it has gone.
pub(crate) fn make_folder(parent: &Path, typed: &str) -> Result<PathBuf, String> {
    let path = checked(parent, typed)?;
    std::fs::create_dir(&path).map_err(|e| tr!("The folder was not made: {e}", e = e))?;
    Ok(path)
}

/// The folder sheet put up for a new folder in the folder of `row`,
/// unless another sheet is up or the tree's root is offline or an
/// archive.
fn ask(st: &mut State, app: &App, row: i32) {
    if app.invoke_sheet_open() {
        return;
    }
    if app.get_folder_tree_offline() {
        tracing::info!("library: no new folder under an offline root");
        return;
    }
    if app.get_folder_tree_archive() {
        tracing::info!("library: no new folder under an archive root");
        return;
    }
    let Some(parent) = super::row_folder(st, row) else {
        return;
    };
    app.set_folder_sheet_name("".into());
    app.set_folder_sheet_error("".into());
    app.set_folder_sheet_note(parent.to_string_lossy().into_owned().into());
    st.views.tree.making = Some(parent);
    app.set_folder_sheet_open(true);
}

/// The folder sheet answered: the folder made, or the sheet kept up
/// with why it was not.
fn sheet_done(st: &mut State, app: &App) {
    if !app.get_folder_sheet_open() {
        return;
    }
    let Some(parent) = st.views.tree.making.clone() else {
        app.set_folder_sheet_open(false);
        return;
    };
    let typed = app.get_folder_sheet_name();
    match make_folder(&parent, &typed) {
        Ok(made) => {
            tracing::info!("library: folder {} made", made.display());
            st.views.tree.making = None;
            app.set_folder_sheet_open(false);
            app.set_status(tr!("{} made", made.display()).into());
            super::made(st, app, &parent, made);
        }
        Err(why) => app.set_folder_sheet_error(why.into()),
    }
}

pub(super) fn install(app: &App, state: &Rc<Shared>) {
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_folder_tree_new_folder(move |row| {
            if let Some(app) = app_weak.upgrade() {
                ask(&mut state.borrow_mut(), &app, row);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_folder_sheet_edited(move |typed| {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let st = state.borrow();
            let error = match &st.views.tree.making {
                Some(parent) => checked(parent, &typed).err().unwrap_or_default(),
                None => String::new(),
            };
            app.set_folder_sheet_error(error.into());
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_folder_sheet_done(move || {
            if let Some(app) = app_weak.upgrade() {
                sheet_done(&mut state.borrow_mut(), &app);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(what: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("greycard-ui-make-{what}-{}", std::process::id()));
        crate::testing::remove_dir_retry(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_folder_is_made_inside_its_parent() {
        let dir = scratch("made");
        let made = make_folder(&dir, "  Prints ").unwrap();
        assert_eq!(made, dir.join("Prints"));
        assert!(made.is_dir());
        crate::testing::remove_dir_retry(&dir);
    }

    #[test]
    fn a_name_that_will_not_do_makes_nothing() {
        let dir = scratch("refused");
        std::fs::create_dir(dir.join("there")).unwrap();
        assert_eq!(make_folder(&dir, "   "), Err(String::new()));
        for typed in [".", "..", "a/b", "a\\b", "D:new", "there"] {
            assert!(make_folder(&dir, typed).is_err(), "{typed}");
        }
        assert!(!dir.join("a").exists());
        let gone = dir.join("gone");
        assert!(make_folder(&gone, "x").is_err(), "the parent is not made");
        assert!(!gone.exists());
        crate::testing::remove_dir_retry(&dir);
    }
}
