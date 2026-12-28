//! What was sent where, kept in `export-plugin/sent.json` beside the
//! accounts: for each frame sent into an album, the id the service gave
//! the file and its SHA-1.
//!
//! It is what lets a frame edited again and exported again take the
//! place of the version sent before. A search of the album by name
//! would find other people's `IMG_0001.jpg` too, and what is replaced
//! goes to the service's trash, so only a file this record says we sent
//! is ever put up for it.
//!
//! No key is in it, but it names the user's files, so it is written as
//! privately as the accounts. Losing it loses nothing but the offer to
//! replace. A frame whose raw was moved or renamed is a new frame here.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Destination, Earlier, Report};

/// The record's file, in the accounts' folder.
pub const FILE: &str = "sent.json";

/// Which export this is: the raw, the version of it, and the name the
/// sheet gave the file, before any number a taken name added. Two
/// exports of one frame under two names are two.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Key {
    pub source: PathBuf,
    /// The version's id; empty for the file's own line.
    pub version: String,
    pub name: String,
}

/// One file on a service.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Entry {
    account: String,
    /// The album's id, and its name, which is all a sheet knows of an
    /// album it asked to be made. Both empty for no album.
    album: String,
    album_name: String,
    #[serde(flatten)]
    key: Key,
    id: String,
    sha1: String,
}

impl Entry {
    fn is_in(&self, to: &Destination) -> bool {
        match to {
            Destination::Nowhere => self.album.is_empty(),
            Destination::Existing { id, .. } => self.album == *id,
            Destination::New { name } => !self.album.is_empty() && self.album_name == name.trim(),
        }
    }
}

/// Everything sent, as far as the record goes back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sent {
    sent: Vec<Entry>,
}

impl Sent {
    /// What `account` last sent to `to` for `key`.
    pub fn earlier(&self, account: &str, to: &Destination, key: &Key) -> Option<Earlier> {
        self.sent
            .iter()
            .rev()
            .find(|e| e.account == account && e.key == *key && e.is_in(to))
            .map(|e| Earlier {
                id: e.id.clone(),
                sha1: e.sha1.clone(),
            })
    }

    /// Note what `account`'s send came to; `keys` are its files' own,
    /// in order. A frame's line gives way to its new one.
    pub fn note(&mut self, account: &str, keys: &[Key], report: &Report) {
        let album = report.album_id.clone().unwrap_or_default();
        for w in &report.went {
            let Some(key) = keys.get(w.index) else {
                continue;
            };
            self.sent
                .retain(|e| !(e.account == account && e.album == album && e.key == *key));
            self.sent.push(Entry {
                account: account.to_string(),
                album: album.clone(),
                album_name: report.album.clone().unwrap_or_default(),
                key: key.clone(),
                id: w.id.clone(),
                sha1: w.sha1.clone(),
            });
        }
    }

    /// Forget an account taken out: its id may be given to another.
    pub fn forget(&mut self, account: &str) {
        self.sent.retain(|e| e.account != account);
    }
}

/// The record beside the accounts' file.
pub fn path_beside(accounts: &Path) -> PathBuf {
    accounts.with_file_name(FILE)
}

/// The record in `path`; empty when there is none or it will not read.
pub fn load(path: &Path) -> Sent {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            log::warn!("{}: {e}; what was sent before is not known", path.display());
            Sent::default()
        }),
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                log::warn!("{}: {e}", path.display());
            }
            Sent::default()
        }
    }
}

/// Write the record, as privately as the accounts.
pub fn save(path: &Path, sent: &Sent) -> std::io::Result<()> {
    crate::store::write_private(path, sent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Went;

    fn key(name: &str) -> Key {
        Key {
            source: "/raws/IMG_1.CR3".into(),
            version: String::new(),
            name: name.into(),
        }
    }

    fn report(id: &str) -> Report {
        Report {
            went: vec![Went {
                index: 0,
                id: id.into(),
                sha1: format!("sha-{id}"),
            }],
            album: Some("Trip".into()),
            album_id: Some("alb".into()),
            ..Report::default()
        }
    }

    #[test]
    fn a_frame_is_found_in_its_own_album_alone() {
        let mut sent = Sent::default();
        sent.note("immich", &[key("a.jpg")], &report("x1"));
        let into = |id: &str| Destination::Existing {
            id: id.into(),
            name: String::new(),
        };
        let found = |account: &str, to: &Destination, name: &str| {
            sent.earlier(account, to, &key(name)).map(|e| e.id)
        };
        assert_eq!(
            found("immich", &into("alb"), "a.jpg").as_deref(),
            Some("x1")
        );
        // An album asked for by name is the same album.
        let named = Destination::New {
            name: " Trip ".into(),
        };
        assert_eq!(found("immich", &named, "a.jpg").as_deref(), Some("x1"));
        assert_eq!(found("immich", &into("other"), "a.jpg"), None);
        assert_eq!(found("immich", &Destination::Nowhere, "a.jpg"), None);
        assert_eq!(found("immich-2", &into("alb"), "a.jpg"), None);
        assert_eq!(found("immich", &into("alb"), "b.jpg"), None);
    }

    #[test]
    fn the_last_version_sent_is_the_one_known_and_it_round_trips() {
        let mut sent = Sent::default();
        sent.note("immich", &[key("a.jpg")], &report("x1"));
        sent.note("immich", &[key("a.jpg")], &report("x2"));
        assert_eq!(sent.sent.len(), 1);
        let dir = std::env::temp_dir().join(format!("greycard-sent-{}", std::process::id()));
        greycard_core::testing::remove_dir_retry(&dir);
        let path = path_beside(&dir.join("accounts.json"));
        assert_eq!(load(&path), Sent::default());
        save(&path, &sent).unwrap();
        let mut back = load(&path);
        assert_eq!(back, sent);
        back.forget("immich");
        assert_eq!(back, Sent::default());
        greycard_core::testing::remove_dir_retry(&dir);
    }
}
