//! A mark on disk while a fill is made, so a fill the process died in
//! waits for its row to be pressed rather than run again at each open
//! of its frame, whose edit has it.
//!
//! A file beside the fills kept on disk, by the name of the fill's slot
//! there: the file, the patch, and its window. It holds the print of the
//! picture under the window, as the slot's fills do. It is locked
//! while the fill is made and removed when the making ends, made,
//! failed, given up, or panicked. One found with no lock is of a
//! process that ended in the making. A disk that cannot hold one never
//! holds a fill back.
//!
//! An export sets none and heeds none, someone having asked for its
//! file: it goes on after the editor has let go of the marks to leave,
//! and its end then is no crash.

use super::*;
use std::fs::{File, TryLockError};
use std::io::Write;
use std::sync::{Mutex, PoisonError};

/// The marks of the fills this process is making.
static HELD: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// The marks let go that the disk kept, heeded no more in this process.
static STUCK: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn of(marks: &'static Mutex<Vec<PathBuf>>) -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    marks.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The mark of a fill being made, gone when this is dropped.
pub(super) struct Mark {
    path: PathBuf,
    /// Held for its lock, which ends with the process.
    _file: File,
}

impl Mark {
    /// The mark at `path` set, over one a process left; none where one
    /// is set already, here or by another process, or the disk takes
    /// none: the fill is made without.
    fn set(path: PathBuf, print: &[[u16; 3]]) -> Option<Self> {
        // On the disk before the fill starts: a machine out of memory may
        // be switched off.
        Self::set_synced(path, print, File::sync_all)
    }

    /// [`Mark::set`], put on the disk by `sync`.
    fn set_synced(
        path: PathBuf,
        print: &[[u16; 3]],
        sync: impl Fn(&File) -> std::io::Result<()>,
    ) -> Option<Self> {
        if of(&HELD).contains(&path) {
            return None;
        }
        let set = || {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let mut file = File::options()
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)?;
            match file.try_lock() {
                Err(TryLockError::WouldBlock) => return Ok(None),
                // A disk with no locks still keeps the mark.
                Err(TryLockError::Error(_)) | Ok(()) => {}
            }
            let bytes: Vec<u8> = print
                .iter()
                .flatten()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            let written = file
                .set_len(0)
                .and_then(|()| file.write_all(&bytes))
                .and_then(|()| sync(&file));
            if let Err(e) = written {
                // Left there, it would be taken for a crash's.
                drop(file);
                let_go(&path);
                return Err(e);
            }
            Ok(Some(file))
        };
        match set() {
            Ok(file) => file.map(|file| {
                of(&HELD).push(path.clone());
                Self { path, _file: file }
            }),
            Err(e) => {
                let e: std::io::Error = e;
                tracing::debug!("a fill's mark not set at {}: {e}", path.display());
                None
            }
        }
    }
}

impl Drop for Mark {
    fn drop(&mut self) {
        let_go(&self.path);
        of(&HELD).retain(|p| *p != self.path);
    }
}

/// Whether the process that set the mark at `path` ended before its
/// fill did.
fn left(path: &Path) -> bool {
    if [&HELD, &STUCK]
        .iter()
        .any(|m| of(m).iter().any(|p| p == path))
    {
        return false;
    }
    File::open(path)
        .is_ok_and(|file| !matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)))
}

/// The print the mark at `path` was set with; empty where it cannot be
/// read.
fn print_at(path: &Path) -> WindowPrint {
    let bytes = std::fs::read(path).unwrap_or_default();
    let values = bytes.as_chunks::<2>().0;
    let values: Vec<u16> = values.iter().map(|b| u16::from_le_bytes(*b)).collect();
    values.as_chunks::<3>().0.to_vec()
}

/// The mark at `path` removed, or heeded no more where the disk keeps
/// it.
pub(super) fn let_go(path: &Path) {
    if let Err(e) = std::fs::remove_file(path)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::debug!("a fill's mark still at {}: {e}", path.display());
        of(&STUCK).push(path.to_path_buf());
    }
}

/// The marks of the fills being made let go: the editor leaves with one
/// still in hand, which is no crash.
pub fn let_go_of_fill_marks() {
    for path in of(&HELD).iter() {
        let_go(path);
    }
}

impl Ai {
    /// Where the mark of the patch's fill lives; none off the disk.
    fn mark_path(
        &self,
        patch: &Patch,
        region: &Region,
        size: (usize, usize),
        window: Window,
    ) -> Option<PathBuf> {
        Some(
            self.fill_path(patch, region, size, window)?
                .with_extension("making"),
        )
    }

    /// The patch's fill marked as being made until what this gives is
    /// dropped; not an export's.
    pub(super) fn mark_making(
        &self,
        patch: &Patch,
        region: &Region,
        size: (usize, usize),
        window: Window,
        print: &[[u16; 3]],
    ) -> Option<Mark> {
        if self.patience.is_some() {
            return None;
        }
        Mark::set(self.mark_path(patch, region, size, window)?, print)
    }

    /// The patch's fill is on the disk for the picture of `print`, by
    /// whoever made it: a mark left for it holds nothing back any more.
    /// One left for another picture, a virtual copy's at another white
    /// balance, stays.
    pub(super) fn mark_made(
        &mut self,
        patch: &Patch,
        region: &Region,
        size: (usize, usize),
        window: Window,
        print: &[[u16; 3]],
    ) {
        let Some(path) = self.mark_path(patch, region, size, window) else {
            return;
        };
        if !prints_agree(&print_at(&path), print, PRINT_TOLERANCE, Compare::Every) {
            return;
        }
        let_go(&path);
        self.failed
            .retain(|_, (.., why)| !matches!(why, NoFill::CutShort(mark) if *mark == path));
    }

    /// The mark of the patch's fill, where the process that was making
    /// it ended first.
    pub(super) fn mark_left(
        &self,
        patch: &Patch,
        region: &Region,
        size: (usize, usize),
        window: Window,
    ) -> Option<PathBuf> {
        self.mark_path(patch, region, size, window)
            .filter(|path| left(path))
    }
}

#[cfg(test)]
mod tests;
