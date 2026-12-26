//! Sidecars owed to moved frames: one that could not follow its frame
//! (the destination refused the write, the disk was full, the share
//! dropped) is recorded, and tried again at the end of every later pass
//! over the folder it is in or the one its frame is in, so by the walks
//! of the next launch too, until it lands or there is nothing left to
//! carry. Until then no Lightroom develop is taken for the frame, which
//! would stand where its own edit is to go.
//!
//! A record is a row of the library's `meta`, as the walked marks are,
//! so no schema step is needed and an older build passes it over. It is
//! kept by the frame's row, whose id a later move keeps, with the
//! frame's hash, since SQLite may give a forgotten row's id to another
//! file.
//!
//! Nothing here writes over a file. An edit the frame has at its new
//! place stays the frame's, and the old one is left where it is.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::AtomicUsize;

use greycard_edit::looked_not_there;

use super::*;

/// How a record's name in `meta` starts; the row's id follows.
const MARK: &str = "owed_sidecar ";

/// How many sidecars a pass sees refused before it leaves the rest to
/// the next: one a destination folder, so a folder that takes no write
/// costs a pass one try however many frames went there.
const REFUSALS: usize = 8;

/// A record's value, as JSON.
#[derive(serde::Serialize, serde::Deserialize)]
struct Value {
    /// The frame's hash.
    hash: String,
    /// The path the raw had where its sidecar still is: its bytes as the
    /// index stores them, in hex, since a path need not be UTF-8.
    from: String,
    /// The tries that failed, the fewest tried first, so one that always
    /// fails holds up no other.
    tries: u32,
    /// A sidecar cut off as it was written is at the new place, and that
    /// was said.
    #[serde(default)]
    cut: bool,
}

/// A sidecar owed.
pub(super) struct Owed {
    id: i64,
    from: PathBuf,
    value: Value,
    /// The record's text as read: a try takes a while on the disk, and
    /// what another connection wrote meanwhile is not this try's to
    /// touch.
    text: String,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes();
    if !digits.len().is_multiple_of(2) {
        return None;
    }
    digits
        .chunks(2)
        .map(|d| u8::from_str_radix(std::str::from_utf8(d).ok()?, 16).ok())
        .collect()
}

/// The record `owed` was read as, gone.
fn settle(conn: &Connection, owed: &Owed) -> Result<()> {
    conn.prepare_cached("DELETE FROM meta WHERE name = ? AND value = ?")?
        .execute(params![format!("{MARK}{}", owed.id), owed.text])?;
    Ok(())
}

/// The record `owed` was read as, brought to its value now.
fn update(conn: &Connection, owed: &Owed) -> Result<()> {
    conn.prepare_cached("UPDATE meta SET value = ? WHERE name = ? AND value = ?")?
        .execute(params![
            json(&owed.value),
            format!("{MARK}{}", owed.id),
            owed.text
        ])?;
    Ok(())
}

fn json(value: &Value) -> String {
    serde_json::to_string(value).expect("a record serializes")
}

/// Record that the frame of row `id`, whose hash is `hash`, is owed the
/// sidecar left where the raw was `from`. One owed from an earlier move
/// gives way to it, this one being the later edit, but not where none was
/// `seen`, only a place that would not be looked at.
pub(crate) fn record(
    conn: &Connection,
    id: i64,
    hash: &str,
    from: &Path,
    seen: bool,
) -> Result<()> {
    log::info!("{}: its sidecar to be tried again", from.display());
    let value = json(&Value {
        hash: hash.to_string(),
        from: hex(&path_bytes(from)),
        tries: 0,
        cut: false,
    });
    // A record with another hash is of a row that had the id before.
    conn.prepare_cached(
        "INSERT INTO meta (name, value) VALUES (?1, ?2) \
         ON CONFLICT (name) DO UPDATE SET value = ?2 WHERE ?3 OR NOT instr(value, ?4)",
    )?
    .execute(params![format!("{MARK}{id}"), value, seen, hash])?;
    Ok(())
}

/// Whether the picture whose EXIF is now `exif` is the one row `id` was
/// read from, its file rewritten since: taken at the same moment by the
/// same camera at the same settings. One with no capture time is not
/// known to be. The lens is left out, a name other tools put right.
fn same_picture(conn: &Connection, id: i64, exif: &Exif) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM files WHERE id = ? AND taken = ? AND make IS ? \
             AND model IS ? AND iso IS ? AND focal IS ? AND aperture IS ? AND shutter IS ?)",
        )?
        .query_row(
            params![
                id,
                exif.taken,
                exif.make,
                exif.model,
                exif.iso,
                exif.focal,
                exif.aperture,
                exif.shutter
            ],
            |r| r.get(0),
        )?)
}

/// Whether the frame whose row is at `path` is owed its sidecar. `now`
/// is the EXIF of a file there that is not the one its row is of: another
/// picture is owed nothing ([`rehashed`]).
pub(super) fn owes(conn: &Connection, path: &[u8], now: Option<&Exif>) -> Result<bool> {
    let owes = conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM files f \
             JOIN meta m ON m.name = 'owed_sidecar ' || f.id AND instr(m.value, f.hash) \
             WHERE f.path = ?)",
        )?
        .query_row(params![path], |r| r.get(0))?;
    match (owes, now, row_at(conn, path)?) {
        (true, Some(exif), Some(row)) => same_picture(conn, row.id, exif),
        _ => Ok(owes),
    }
}

/// The record of row `id`, if it has one, kept with the frame when the
/// file's hash is now `hash`: a file rewritten in place is still owed.
/// Another picture that took the path, by its EXIF, is not, and the
/// record goes: the sidecar stays where it was left. Before the row
/// takes either.
pub(super) fn rehashed(conn: &Connection, id: i64, hash: &str, exif: &Exif) -> Result<()> {
    use rusqlite::OptionalExtension;
    let name = format!("{MARK}{id}");
    // Touched and no more: the same file.
    let same_file: bool = conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM files WHERE id = ? AND hash = ?)")?
        .query_row(params![id, hash], |r| r.get(0))?;
    if same_file {
        return Ok(());
    }
    let record: Option<String> = conn
        .prepare_cached("SELECT value FROM meta WHERE name = ?")?
        .query_row(params![name], |r| r.get(0))
        .optional()?;
    let Some(record) = record else {
        return Ok(());
    };
    if !same_picture(conn, id, exif)? {
        let from = serde_json::from_str::<Value>(&record)
            .ok()
            .and_then(|v| unhex(&v.from));
        if let Some(from) = from {
            log::warn!(
                "{}: another picture has its frame's place; its edit is left where it is",
                path_from_bytes(&from).display()
            );
        }
        conn.prepare_cached("DELETE FROM meta WHERE name = ?")?
            .execute(params![name])?;
        return Ok(());
    }
    conn.prepare_cached(
        "UPDATE meta SET value = replace(value, (SELECT hash FROM files WHERE id = ?1), ?2) \
         WHERE name = ?3",
    )?
    .execute(params![id, hash, name])?;
    Ok(())
}

/// Where a frame owed a sidecar is, and what its row says of it there.
struct Frame {
    path: PathBuf,
    missing: bool,
    /// The file's size and mtime.
    stat: (i64, i64),
    /// It has a `.gcd` of its own on record.
    gcd: bool,
}

/// The frame a sidecar is owed to; none when its row is gone, or is
/// another file's.
fn frame_of(conn: &Connection, owed: &Owed) -> Result<Option<Frame>> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .prepare_cached(
            "SELECT path, missing_since IS NOT NULL, sidecar IS NOT NULL, size, mtime FROM files \
             WHERE id = ? AND hash = ?",
        )?
        .query_row(params![owed.id, owed.value.hash], |r| {
            Ok(Frame {
                path: path_from_bytes(&r.get::<_, Vec<u8>>(0)?),
                missing: r.get(1)?,
                gcd: r.get(2)?,
                stat: (r.get(3)?, r.get(4)?),
            })
        })
        .optional()?)
}

/// The sidecars owed that are in `dir` or its hidden folder, or whose
/// frames are in it, the least tried first. One read of the records a
/// pass, picked over in SQL: a walk asks this of every folder.
pub(super) fn over(conn: &Connection, dir: &Path) -> Result<Vec<Owed>> {
    let folder = path_bytes(dir);
    // The names that start with the mark, by the key's own index: `!`
    // is the character after its last, a space.
    let rows = conn
        .prepare_cached(
            "SELECT m.name, m.value, f.id IS NOT NULL FROM meta m \
             LEFT JOIN files f ON f.id = CAST(substr(m.name, ?1) AS INTEGER) AND f.folder = ?2 \
             WHERE m.name > 'owed_sidecar ' AND m.name < 'owed_sidecar!' \
             AND (f.id IS NOT NULL OR instr(m.value, ?3))",
        )?
        .query_map(params![MARK.len() as i64 + 1, folder, hex(&folder)], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut owed: Vec<Owed> = rows
        .into_iter()
        .filter_map(|(name, text, here)| {
            let value: Value = serde_json::from_str(&text).ok()?;
            let from = path_from_bytes(&unhex(&value.from)?);
            // The text found may be a folder under this one.
            (here || from.parent() == Some(dir)).then_some(Owed {
                id: name.strip_prefix(MARK)?.parse().ok()?,
                from,
                value,
                text,
            })
        })
        .collect();
    owed.sort_by_key(|o| (o.value.tries, o.id));
    Ok(owed)
}

/// What a try came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tried {
    /// Nothing is owed any more: all of it landed, or what is left is
    /// not this frame's to take.
    Done,
    /// Refused: tried again.
    Refused,
    /// The new folder or the old is not to be seen (a drive away): not a
    /// try, and the pass makes no other from the one to the other.
    Away,
    /// The file there is not the one the row is of: another picture may
    /// have the frame's place, which the pass over it says first
    /// ([`rehashed`]). Not a try.
    Unread,
    /// A sidecar cut off as it was written (a power cut during a copy) is
    /// at the new place. It is not taken away, nor for the frame's edit:
    /// the whole one is still owed, and lands once the name is free.
    Cut,
}

/// Whether the sidecar the frame at `raw` has is whole; none for none.
fn has_whole(raw: &Path) -> Option<bool> {
    let there = Sidecar::look(raw).ok()??;
    Some(Sidecar::copy_is(&there) != CopyIs::Broken)
}

/// Said when the frame at `to` has an edit of its own, made there before
/// the one it left at `from` could follow: that one is not taken.
fn left_for_good(from: &Path, to: &Path) {
    if let Ok(Some(left)) = Sidecar::look(from) {
        log::warn!(
            "{}: has an edit of its own by now; the one from before its move is left at {}",
            to.display(),
            left.display()
        );
    }
}

/// Carry what a frame left where it was `from` to where it is, `to`,
/// whose file has the size and mtime `stat` in its row, and whether its
/// sidecar went.
fn follow(from: &Path, to: &Path, stat: (i64, i64), listings: &mut Listings) -> (bool, Tried) {
    // Before anything is made there: a folder made under a mount point
    // whose share is away would be made on the local disk.
    match to.metadata() {
        Ok(m) if !m.is_file() => return (false, Tried::Away),
        Err(_) => return (false, Tried::Away),
        Ok(m) if (m.len() as i64, mtime_of(&m)) != stat => return (false, Tried::Unread),
        Ok(_) => {}
    }
    // Its own edit stays the frame's, wherever the old one is by now: a
    // record kept for that would keep a Lightroom develop out for good.
    let whole = has_whole(to);
    if whole == Some(true) {
        // One at a path with a file again is that file's.
        if std::fs::symlink_metadata(from).is_err_and(|e| looked_not_there(&e)) {
            left_for_good(from, to);
        }
        return (false, Tried::Done);
    }
    match std::fs::symlink_metadata(from) {
        Ok(_) => {
            log::info!(
                "{}: a file is there again; its sidecar is left to it",
                from.display()
            );
            return (false, Tried::Done);
        }
        Err(e) if looked_not_there(&e) => {}
        Err(_) => return (false, Tried::Away),
    }
    if !matches!(Sidecar::look(from), Ok(None)) {
        if whole == Some(false) {
            return (false, Tried::Cut);
        }
        let carry = carry_sidecar(from, to, listings);
        let tried = if carry.owed {
            Tried::Refused
        } else {
            Tried::Done
        };
        return (carry.carried, tried);
    }
    // None left there; a folder gone or empty is a drive not mounted, as
    // likely as not.
    let there = from.parent().map(is_empty_dir);
    let tried = if matches!(there, Some(Ok(false))) {
        Tried::Done
    } else {
        Tried::Away
    };
    (false, tried)
}

impl Library {
    /// Where the frame at `path` was when its sidecar could not follow it,
    /// while that is still owed: for a reader with no window (a headless
    /// export), which would take the frame for one with no edit. A look
    /// that fails says nothing, and the edit may be there. None, said in
    /// the log, where a look finds no sidecar: the folder may be gone for
    /// good, and the frame is not held up for ever by that.
    pub fn owed_from(&self, path: &Path) -> Result<Option<PathBuf>> {
        use rusqlite::OptionalExtension;
        let record: Option<String> = self
            .conn
            .prepare_cached(
                "SELECT m.value FROM files f \
                 JOIN meta m ON m.name = 'owed_sidecar ' || f.id AND instr(m.value, f.hash) \
                 WHERE f.path = ?",
            )?
            .query_row(params![path_bytes(&canonical_file(path))], |r| r.get(0))
            .optional()?;
        let from = record
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| Some(path_from_bytes(&unhex(&value.from)?)))
            // A file there again has the sidecar there.
            .filter(|from| std::fs::symlink_metadata(from).is_err());
        let Some(from) = from else {
            return Ok(None);
        };
        if matches!(Sidecar::look(&from), Ok(None)) {
            log::warn!(
                "{}: was still to get its edit from {}, and there is none there now; \
                 taken as it is",
                path.display(),
                from.display()
            );
            return Ok(None);
        }
        Ok(Some(from))
    }

    /// Whether a frame the editor moved `from` one path `to` another left
    /// a sidecar behind that it has none of its own for: none for no, else
    /// whether one was seen there. On a share under its time limit.
    pub(crate) fn left_behind(&self, from: &Path, to: &Path) -> Option<bool> {
        let (old, new) = (from.to_path_buf(), to.to_path_buf());
        let look = move || {
            #[cfg(any(test, feature = "fixtures"))]
            crate::fixture::held_read(&old);
            match Sidecar::look(&old) {
                _ if std::fs::symlink_metadata(&old).is_ok() => None,
                Err(_) => Some(false),
                Ok(Some(_)) if has_whole(&new) == Some(true) => {
                    left_for_good(&old, &new);
                    None
                }
                Ok(Some(_)) => Some(true),
                Ok(None) => None,
            }
        };
        match self.far_for(from.parent()?) {
            Some(far) => far.one(look).unwrap_or(Some(false)),
            None => look(),
        }
    }

    /// [`Library::index_file`] of a file the editor moved itself, by way of
    /// each of `from` in turn, none for one it did not, where it had no row
    /// for [`Library::file_moved`] to take along: a sidecar left at the last
    /// of them that has one is recorded once the file has a row to owe it
    /// to, and before a Lightroom develop is taken in its place. With the
    /// report, whether that is still to be done: the file would not be read
    /// ([`Report::errors`]), so no row is of it yet, and it is to be asked
    /// for again.
    pub fn index_moved(&mut self, from: &[PathBuf], to: &Path) -> Result<(Report, bool)> {
        let to = canonical_file(to);
        let mut left = None;
        for from in from.iter().rev() {
            let from = canonical_file(from);
            match self.left_behind(&from, &to) {
                Some(true) => {
                    left = Some((from, true));
                    break;
                }
                // It would not be looked at: one seen at an earlier is
                // likelier the frame's.
                Some(false) => left = left.or(Some((from, false))),
                None => {}
            }
        }
        let Some((from, seen)) = left else {
            return Ok((self.index_file(&to)?, false));
        };
        let takes = self.lightroom.take();
        let report = self.index_file(&to);
        self.lightroom = takes;
        // One there may be of the file that had the path before, a share
        // away saying nothing of which.
        let of_it = |row: &Row| match to.metadata() {
            Ok(m) => (row.size, row.mtime) == (m.len(), mtime_of(&m)),
            Err(e) => looked_not_there(&e),
        };
        let row = row_at(self.conn_mut(), &path_bytes(&to))?.filter(of_it);
        if let Some(row) = &row {
            record(self.conn_mut(), row.id, &row.hash, &from, seen)?;
        }
        Ok((report?, row.is_none()))
    }

    /// Try what is owed over `dir` at the end of the pass over it, except
    /// what the pass itself, `report`, just saw refused. Its rows are
    /// written by then, so no frame waits on a destination that takes no
    /// write. Every try is made under a limit of its own, on a local disk
    /// too: the other folder may be on a share the pass is not on, and one
    /// that does not answer ends the tries, not the pass. The rows of the
    /// frames that got theirs are written again.
    pub(super) fn try_owed(
        &mut self,
        dir: &Path,
        far: Option<&Far>,
        stop: &dyn Fn() -> bool,
        report: &mut Report,
    ) -> Result<()> {
        let mut owed = over(self.conn_mut(), dir)?;
        let just: HashSet<&PathBuf> = report.moved_files.iter().map(|(from, _)| from).collect();
        owed.retain(|o| !just.contains(&o.from));
        if owed.is_empty() {
            return Ok(());
        }
        let limit = Far::new(self.reads(), dir).detached();
        let mut listings = Listings::default();
        let mut refused: HashSet<PathBuf> = HashSet::new();
        let mut away: HashSet<(PathBuf, PathBuf)> = HashSet::new();
        let mut landed: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for mut owed in owed {
            if refused.len() >= REFUSALS || stop() {
                break;
            }
            let frame = frame_of(self.conn_mut(), &owed)?;
            if frame.is_none() {
                log::warn!(
                    "{}: the library no longer has the photo that was there; any sidecar \
                     still there is not tried again",
                    owed.from.display()
                );
            }
            let Some(frame) = frame.filter(|f| f.path != owed.from) else {
                settle(self.conn_mut(), &owed)?;
                continue;
            };
            let to = frame.path;
            let folder_of = |p: &Path| p.parent().unwrap_or(Path::new("")).to_path_buf();
            let folder = folder_of(&to);
            let pair = (folder_of(&owed.from), folder.clone());
            // One with a `.gcd` needs no look at the old folder.
            let away_too = away.contains(&pair) && !frame.gcd;
            if frame.missing || refused.contains(&folder) || away_too {
                continue;
            }
            let (old, new, stat) = (owed.from.clone(), to.clone(), frame.stat);
            let mut held = std::mem::take(&mut listings);
            let tried = limit.one(move || {
                #[cfg(any(test, feature = "fixtures"))]
                crate::fixture::held_read(&old);
                let tried = follow(&old, &new, stat, &mut held);
                (tried, held)
            });
            not_abandoned()?;
            let answered = tried.is_ok();
            let (carried, tried) = match tried {
                Ok((tried, held)) => {
                    listings = held;
                    tried
                }
                Err(e) => {
                    log::warn!("{}: its sidecar not carried: {e}", to.display());
                    (false, Tried::Refused)
                }
            };
            report.carried += usize::from(carried);
            if carried || tried == Tried::Done {
                // Looked at while a develop beside it was not to be taken:
                // looked at again, the record gone.
                self.conn_mut()
                    .prepare_cached("UPDATE files SET sidecar_hash = NULL WHERE id = ?")?
                    .execute(params![owed.id])?;
                landed.entry(folder.clone()).or_default().push(to);
            }
            match tried {
                Tried::Done => settle(self.conn_mut(), &owed)?,
                Tried::Away => {
                    away.insert(pair);
                }
                Tried::Unread => {}
                Tried::Cut if owed.value.cut => {}
                Tried::Cut => {
                    log::warn!(
                        "{}: its sidecar there is cut off; the whole one is left where the \
                         frame was, {}, until that one is taken away",
                        folder.display(),
                        owed.from.display()
                    );
                    owed.value.cut = true;
                    update(self.conn_mut(), &owed)?;
                }
                Tried::Refused => {
                    owed.value.tries = owed.value.tries.saturating_add(1);
                    update(self.conn_mut(), &owed)?;
                    refused.insert(folder);
                }
            }
            if !answered {
                break;
            }
        }
        for (folder, files) in landed {
            let mut existing = HashMap::new();
            for file in &files {
                let key = path_bytes(file);
                if let Some(row) = row_at(self.conn_mut(), &key)? {
                    existing.insert(key, row);
                }
            }
            let other = if folder == dir {
                None
            } else {
                self.far_for(&folder)
            };
            let far = if folder == dir { far } else { other.as_ref() };
            let takes = self.lightroom;
            let one = index_paths(
                self.conn_mut(),
                &folder,
                &files,
                Given::Named,
                existing,
                &mut |_| {},
                &|| false,
                far,
                takes,
                &[],
                &AtomicUsize::new(0),
            )?;
            report.meta_refreshed += one.meta_refreshed;
            report.errors.extend(one.errors);
        }
        Ok(())
    }
}
