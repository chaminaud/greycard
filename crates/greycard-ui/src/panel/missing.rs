//! Settings' missing frames: how many the index has found gone and since
//! when, and the button that forgets them. A frame is offered only when
//! the disk says its file is not there; one that may be on a drive that
//! is away is left out of the count and kept, as a collection's Forget
//! missing keeps it (`collections::forget_missing`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use greycard_edit::looked_not_there;
use greycard_library::Roots;
use greycard_library::missing::{Missing, frames};
use slint::ComponentHandle;

use crate::panel::collections::indexing;
use crate::{App, Shared, State, tr};

/// What a look at the disk needs, taken from the window so the look can
/// run on a thread of its own.
struct Look {
    rows: Vec<Missing>,
    roots: Roots,
    /// The roots offline, and the network mounts, which are never looked
    /// at: a share gone away can hold a look for good.
    away: Vec<PathBuf>,
    far: Vec<PathBuf>,
    apart: bool,
}

/// What a look found of the index's missing files.
#[derive(Debug, Default, PartialEq)]
struct Found {
    /// The files not there, the longest gone first: what may be forgotten.
    gone: Vec<Missing>,
    /// Those that may be on a drive that is away.
    away: Vec<Missing>,
    /// Those there again, which a pass has yet to read.
    back: usize,
}

impl Look {
    /// `None` when there is no index to ask, or it will not answer.
    fn of(st: &State) -> Option<Look> {
        let lib = st.views.index_reader.as_ref()?;
        let rows = lib
            .missing_files()
            .map_err(|e| tracing::warn!("missing frames: {e}"))
            .ok()?;
        let library = &st.views.library;
        Some(Look {
            rows,
            roots: library.roots.clone(),
            away: library.offline.iter().cloned().collect(),
            far: library.remote.iter().map(|(m, _)| m.clone()).collect(),
            apart: st.views.jpegs_apart,
        })
    }

    /// Look at the disk. A file is gone when its folder reads and lacks
    /// it, or when the folder is gone from under a root that answers and
    /// holds something (an empty one may be a mount point with nothing
    /// mounted). Under no root, a folder that is gone may as well be on a
    /// drive that is away: kept. So is a file on any other error.
    fn run(self) -> Found {
        let held = |p: &Path| {
            self.away.iter().any(|r| p.starts_with(r)) || self.far.iter().any(|m| p.starts_with(m))
        };
        let mut over: Vec<PathBuf> = self
            .rows
            .iter()
            .filter(|m| !held(&m.path))
            .filter_map(|m| self.roots.root_of(&m.path))
            .map(Path::to_path_buf)
            .collect();
        over.sort();
        over.dedup();
        let answered = crate::roots::answers_of(&over, crate::roots::ROOT_WAIT);
        let live: HashSet<&Path> = over
            .iter()
            .filter(|r| answered.get(*r).copied().flatten() == Some(true))
            .filter(|r| std::fs::read_dir(r).is_ok_and(|mut d| d.next().is_some()))
            .map(PathBuf::as_path)
            .collect();
        // Whether each folder is there: `None` when the disk will not say.
        let mut folders: HashMap<PathBuf, Option<bool>> = HashMap::new();
        let mut found = Found::default();
        for m in self.rows {
            let root = self.roots.root_of(&m.path);
            let dir = m.path.parent().unwrap_or(Path::new(""));
            if held(&m.path) || root.is_some_and(|r| !live.contains(r)) {
                found.away.push(m);
                continue;
            }
            let there =
                *folders
                    .entry(dir.to_path_buf())
                    .or_insert_with(|| match std::fs::read_dir(dir) {
                        Ok(_) => Some(true),
                        Err(e) if looked_not_there(&e) => Some(false),
                        Err(_) => None,
                    });
            match there {
                Some(true) => match std::fs::symlink_metadata(&m.path) {
                    Ok(_) => found.back += 1,
                    Err(e) if looked_not_there(&e) => found.gone.push(m),
                    Err(_) => found.away.push(m),
                },
                Some(false) if root.is_some() => found.gone.push(m),
                Some(false) | None => found.away.push(m),
            }
        }
        found
    }
}

/// The number of the last look asked for: one that lands after a newer
/// was asked for is dropped.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// Run `look` on a thread of its own and hand what it found to `land` on
/// the window's, unless a newer was asked for. A test looks in place.
fn look_then(app: &App, look: Look, land: impl FnOnce(&App, Found) + Send + 'static) {
    let ask = ASKED.fetch_add(1, Ordering::SeqCst) + 1;
    if cfg!(test) {
        land(app, look.run());
        return;
    }
    let app_weak = app.as_weak();
    let spawned = std::thread::Builder::new()
        .name("missing frames".into())
        .spawn(move || {
            let found = look.run();
            let _ = slint::invoke_from_event_loop(move || {
                if ASKED.load(Ordering::SeqCst) == ask
                    && let Some(app) = app_weak.upgrade()
                {
                    land(&app, found);
                }
            });
        });
    if let Err(e) = spawned {
        tracing::warn!("missing frames: {e}");
        say(app, 0, unreadable(), String::new());
    }
}

fn unreadable() -> String {
    tr!("The library index could not be read.")
}

fn say(app: &App, n: usize, words: String, note: String) {
    app.set_missing_frames(n.min(i32::MAX as usize) as i32);
    app.set_missing_words(words.into());
    app.set_missing_note(note.into());
}

/// The row's words: how many, and the day the longest gone was missed.
fn words(n: usize, oldest: i64) -> String {
    if n == 0 {
        return tr!("No missing frames.");
    }
    let when = crate::panel::history::local_date_of(oldest.max(0) as u64);
    let date = when.split(' ').next().unwrap_or_default();
    tr!(
        "{n} missing frame, since {date}." | "{n} missing frames, the oldest since {date}." % n,
        date = date
    )
}

fn show_found(app: &App, found: &Found, apart: bool, said: String) {
    let n = frames(&found.gone, apart);
    let oldest = found.gone.iter().map(|m| m.since).min().unwrap_or(0);
    let away = frames(&found.away, apart);
    let mut note = said;
    if away > 0 {
        if !note.is_empty() {
            note.push(' ');
        }
        note.push_str(&tr!(
            "{n} other may be on an offline drive or a network folder, and is kept."
                | "{n} others may be on an offline drive or a network folder, and are kept." % away
        ));
    }
    say(app, n, words(n, oldest), note);
}

/// The row filled in, `said` first in the note under it. While the
/// library is being indexed nothing is offered, since a frame moved is
/// missing until the pass reaches where it went; the row is asked again
/// until that is done or Settings is closed.
pub(crate) fn show(st: &State, app: &App, said: String) {
    if indexing(st) {
        // A look still out would offer what was found before.
        ASKED.fetch_add(1, Ordering::SeqCst);
        say(
            app,
            0,
            tr!("Shown when the library has been indexed."),
            said.clone(),
        );
        if !cfg!(test) {
            let app_weak = app.as_weak();
            let ask = ASKED.load(Ordering::SeqCst);
            slint::Timer::single_shot(std::time::Duration::from_secs(1), move || {
                if let (Some(app), Some(state)) = (
                    app_weak.upgrade(),
                    crate::STATE.with(|s| s.borrow().clone()),
                ) && app.get_settings_open()
                    && ASKED.load(Ordering::SeqCst) == ask
                {
                    show(&state.borrow(), &app, said);
                }
            });
        }
        return;
    }
    let Some(look) = Look::of(st) else {
        say(app, 0, unreadable(), said);
        return;
    };
    say(app, 0, tr!("Counting..."), said.clone());
    let apart = look.apart;
    look_then(app, look, move |app, found| {
        if found.back > 0 {
            tracing::info!("missing frames: {} there again, not yet read", found.back);
        }
        show_found(app, &found, apart, said);
    });
}

/// Forget missing frames, confirmed: the disk is looked at again, and
/// the rows of the files still gone are the indexer's to forget.
fn forget(state: &Rc<Shared>, app: &App) {
    let st = state.borrow();
    if indexing(&st) {
        show(
            &st,
            app,
            tr!("Nothing forgotten: the library is being indexed."),
        );
        return;
    }
    let Some(look) = Look::of(&st) else {
        say(app, 0, unreadable(), String::new());
        return;
    };
    drop(st);
    say(
        app,
        0,
        tr!("Forgetting the missing frames..."),
        String::new(),
    );
    look_then(app, look, |app, found| {
        let Some(state) = crate::STATE.with(|s| s.borrow().clone()) else {
            return;
        };
        let st = state.borrow();
        // Asked again: a pass may have begun while the disk was looked at.
        if indexing(&st) {
            show(
                &st,
                app,
                tr!("Nothing forgotten: the library is being indexed."),
            );
            return;
        }
        if found.gone.is_empty() {
            show(&st, app, String::new());
            return;
        }
        let asked = st
            .views
            .index
            .as_ref()
            .is_some_and(|i| i.forget_missing(found.gone));
        if !asked {
            show(&st, app, failed());
        }
    });
}

fn failed() -> String {
    tr!("The missing frames could not be forgotten; see the log.")
}

/// The indexer's answer: said in the row, which is counted again.
pub(crate) fn forgotten(state: &Rc<Shared>, app: &App, gone: Option<Vec<Missing>>) {
    let st = state.borrow();
    let said = match gone {
        None => failed(),
        Some(gone) => {
            let n = frames(&gone, st.views.jpegs_apart);
            tracing::info!("missing frames: {n} forgotten, {} files", gone.len());
            tr!("Forgot {n} missing frame." | "Forgot {n} missing frames." % n)
        }
    };
    show(&st, app, said);
}

pub(crate) fn install(app: &App, state: &Rc<Shared>) {
    let (state, app_weak) = (state.clone(), app.as_weak());
    app.on_missing_forget(move || {
        if let Some(app) = app_weak.upgrade() {
            forget(&state, &app);
        }
    });
}

#[cfg(test)]
mod tests;
