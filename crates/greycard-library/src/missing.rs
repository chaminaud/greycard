//! The files the index last found gone, listed and forgotten by name:
//! what the editor's "Forget missing frames" is made of. Neither asks
//! anything of the disk, as [`Library::prune_missing_but`] does; here the
//! caller has looked first, on a thread of its own, and only the rows it
//! names go.

use std::collections::HashSet;
use std::path::PathBuf;

use rusqlite::params;

use crate::{Library, Result, pairs, path_bytes, path_from_bytes};

/// A file the index holds a row for and last found gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    pub path: PathBuf,
    /// When a pass first found it gone, in seconds since 1970.
    pub since: i64,
}

/// How many frames `files` are: a camera's JPEG goes with a raw of its
/// stem among them, one frame, unless JPEGs are frames of their own
/// (`apart`). A JPEG whose raw is not among them counts.
pub fn frames(files: &[Missing], apart: bool) -> usize {
    if apart {
        return files.len();
    }
    let key = |m: &Missing, kind: &str| {
        let folder = m.path.parent().map(path_bytes).unwrap_or_default();
        pairs::pair_key(&folder, m.path.file_name()?.as_ref(), kind)
    };
    let raws: HashSet<Vec<u8>> = files.iter().filter_map(|m| key(m, "raw")).collect();
    files
        .iter()
        .filter(|m| key(m, "jpeg").is_none_or(|k| !raws.contains(&k)))
        .count()
}

impl Library {
    /// Every file last found missing, the longest gone first, wherever
    /// it was: whether its drive is away is the caller's to ask.
    pub fn missing_files(&self) -> Result<Vec<Missing>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT path, missing_since FROM files WHERE missing_since IS NOT NULL \
             ORDER BY missing_since, path",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Missing {
                path: path_from_bytes(&r.get::<_, Vec<u8>>(0)?),
                since: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Forget the rows of `files`, each only if it is still missing
    /// since the same moment: one found again since it was listed, or
    /// found and lost anew, stays. Those that went. The keywords and the
    /// versions go with the row; the archive writes owed (`pending`) are
    /// kept, as [`Library::prune_missing`] keeps them.
    pub fn forget_missing(&mut self, files: &[Missing]) -> Result<Vec<Missing>> {
        let tx = self.conn.transaction()?;
        let mut gone = Vec::new();
        {
            let mut stmt =
                tx.prepare_cached("DELETE FROM files WHERE path = ? AND missing_since = ?")?;
            for m in files {
                if stmt.execute(params![path_bytes(&m.path), m.since])? > 0 {
                    gone.push(m.clone());
                }
            }
        }
        tx.commit()?;
        Ok(gone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn missing(path: &str) -> Missing {
        Missing {
            path: path.into(),
            since: 1,
        }
    }

    #[test]
    fn a_raw_and_its_jpeg_are_one_missing_frame() {
        let files = ["/s/A.CR3", "/s/A.JPG", "/s/B.JPG", "/t/A.JPG"].map(missing);
        assert_eq!(frames(&files, false), 3);
        assert_eq!(frames(&files, true), 4);
        assert_eq!(frames(&[], false), 0);
    }

    /// Only the rows named go, and of those only the ones still as they
    /// were listed: one found again since stays, and so does a missing
    /// one that was not named.
    #[test]
    fn only_the_named_rows_still_missing_are_forgotten() {
        let dir = greycard_core::testing::Scratch::new("forget-named");
        let paths: Vec<PathBuf> = ["a.tif", "b.tif", "c.tif", "d.tif"]
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let p = dir.join(n);
                std::fs::write(&p, format!("frame {i}")).unwrap();
                p
            })
            .collect();
        let mut lib = Library::open_in_memory().unwrap();
        lib.index_folder(&dir, &mut |_| {}).unwrap();
        assert_eq!(lib.missing_files().unwrap(), []);
        let bytes = std::fs::read(&paths[1]).unwrap();
        for p in &paths[..3] {
            std::fs::remove_file(p).unwrap();
        }
        lib.index_folder(&dir, &mut |_| {}).unwrap();
        let listed = lib.missing_files().unwrap();
        let names = |l: &[Missing]| -> Vec<String> {
            l.iter()
                .map(|m| m.path.file_name().unwrap().to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(names(&listed), ["a.tif", "b.tif", "c.tif"]);
        assert!(listed.iter().all(|m| m.since > 0));

        // b comes back between the list and the forget.
        std::fs::write(&paths[1], bytes).unwrap();
        lib.index_folder(&dir, &mut |_| {}).unwrap();
        let gone = lib.forget_missing(&listed[..2]).unwrap();
        assert_eq!(names(&gone), ["a.tif"]);
        let row = |lib: &Library, p: &Path| lib.by_path(p).unwrap().is_some();
        assert!(!row(&lib, &paths[0]));
        assert!(row(&lib, &paths[1]), "found again");
        assert_eq!(names(&lib.missing_files().unwrap()), ["c.tif"], "not named");
        assert!(row(&lib, &paths[3]), "never missing");
    }
}
