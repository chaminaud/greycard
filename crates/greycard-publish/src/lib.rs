//! Where an export goes once it is written: a plugin takes the files a
//! set wrote and sends them to a service, into one of the service's
//! collections (an Immich album) or a new one, or hands each to a
//! command of the user's choice ([`command`]), so any uploader can take
//! them.
//!
//! A plugin says what it needs to be set up ([`Plugin::fields`]: a
//! server, a key), lists the places it can send to once it is
//! ([`Plugin::targets`]), and sends ([`Plugin::send`]). The window
//! draws the fields and the list from those alone, so a plugin added
//! to [`all`] needs no window code of its own. Nothing here knows of a
//! window, an edit or the export: a plugin is handed files.
//!
//! What is sent to is an account ([`store::Account`]): a plugin, a name
//! and its setup, so one plugin can serve two servers. The accounts are
//! kept in their own file ([`store`]), apart from the settings, the
//! presets and the export queue, since they hold keys: a preset or a
//! queued set names the account and the place, never the key.

pub mod command;
pub mod immich;
pub mod multipart;
pub mod run;
pub mod sent;
pub mod store;
mod time;
pub mod transport;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use run::Run;

/// A plugin's setup as typed: each [`Field`]'s value by its key.
pub type Config = BTreeMap<String, String>;

/// What a field holds, which says how the window shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// Plain text.
    Text,
    /// A server's address.
    Url,
    /// A key or a password: never shown as typed, never logged.
    Secret,
}

/// One thing a plugin asks to be set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// The key it is kept under; the window also finds its words by it.
    pub key: &'static str,
    /// Its label in English, for a window with no words of its own.
    pub label: &'static str,
    pub kind: FieldKind,
    /// What the empty field shows.
    pub placeholder: &'static str,
}

/// A place a plugin sends to: an album, by the service's id and the
/// name the user gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub id: String,
    pub name: String,
    /// How many items it holds, when the service says.
    pub count: Option<u64>,
}

/// Where a set goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
    /// Sent, and put in no album.
    Nowhere,
    /// Into the target of that id.
    Existing { id: String, name: String },
    /// Into the target of that name, made first when there is none: a
    /// second set sent under the same name joins the first's.
    New { name: String },
}

/// A file to send, and what is known of it besides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    /// Words for the service's description that the file does not hold
    /// itself: a title, where there is no caption. None leaves the
    /// description to what the file says.
    pub description: Option<String>,
    /// What this file takes the place of, once it is in. Only what the
    /// user agreed to have replaced.
    pub replaces: Option<Earlier>,
}

impl From<PathBuf> for Item {
    fn from(path: PathBuf) -> Self {
        Self {
            path,
            ..Self::default()
        }
    }
}

/// A file sent before: its id on the service, and its SHA-1, which
/// together say that what has the id is still that file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Earlier {
    pub id: String,
    pub sha1: String,
}

/// A file that is on the service once a send is over, whether it went
/// now or was there already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Went {
    /// Its place among the items.
    pub index: usize,
    pub id: String,
    pub sha1: String,
}

/// What a plugin says as it goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    /// The files are read, and the server asked which it has.
    Checking,
    /// File `index` of `total` is going.
    Sending {
        index: usize,
        total: usize,
        name: String,
    },
    /// The files are in; they are being put in the album.
    Filing { album: String },
    /// The versions sent before are giving way to the new.
    Replacing,
}

/// What came of a send.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// The files the service took as new.
    pub sent: usize,
    /// The files it had already, by their content; still filed.
    pub duplicates: usize,
    /// The files that did not go, by name, and why.
    pub failed: Vec<(String, String)>,
    /// The album they went into, by name; none for none.
    pub album: Option<String>,
    /// Whether that album was made by this send.
    pub made: bool,
    /// The send was stopped before every file had gone.
    pub canceled: bool,
    /// Every file that is on the service now.
    pub went: Vec<Went>,
    /// How many took the place of a version sent before.
    pub replaced: usize,
    /// The files that went but did not take the place asked for, by
    /// name, and why: both versions are there.
    pub unreplaced: Vec<(String, String)>,
    /// The album's id on the service.
    pub album_id: Option<String>,
    /// The album's page, for a browser.
    pub link: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The setup lacks something or says something unusable.
    #[error("{0}")]
    Setup(String),
    /// The server could not be reached.
    #[error("{0}")]
    Transport(String),
    /// The server answered, with a refusal.
    #[error("{0}")]
    Refused(String),
    /// The server's answer made no sense.
    #[error("unexpected answer: {0}")]
    Answer(String),
    /// The send was stopped while a file was going.
    #[error("stopped")]
    Canceled,
    #[error("{path}: {source}")]
    File {
        path: PathBuf,
        source: std::io::Error,
    },
}

pub type Result<T> = std::result::Result<T, Error>;

/// A service an export can be sent to.
pub trait Plugin: Send + Sync {
    /// Its key in the settings, a preset, and the plugin file. Never
    /// changed once released.
    fn id(&self) -> &'static str;
    /// Its name, as the window shows it: a product's own name, never
    /// translated.
    fn name(&self) -> &'static str;
    /// What it needs to be set up, in the order shown.
    fn fields(&self) -> &'static [Field];
    /// Whether it has places to list and send into (an Immich's
    /// albums). One that has none, a command, is checked by
    /// [`Plugin::targets`] and always sent to [`Destination::Nowhere`].
    fn lists_targets(&self) -> bool {
        true
    }
    /// Whether a file can take the place of one sent before
    /// ([`Item::replaces`]).
    fn replaces(&self) -> bool {
        false
    }
    /// What is missing from `config` before it can be used, as a
    /// sentence; none when nothing is.
    fn missing(&self, config: &Config) -> Option<String> {
        self.fields()
            .iter()
            .find(|f| config.get(f.key).is_none_or(|v| v.trim().is_empty()))
            .map(|f| format!("{} is empty", f.label))
    }
    /// The places it can send to under `config`, which also checks the
    /// setup: a wrong key or address is the error.
    fn targets(&self, config: &Config) -> Result<Vec<Target>>;
    /// Send `files` to `to` under `config`, saying each step to
    /// `step`, counting each file's bytes on `run`, and stopping once
    /// `run` is stopped, between files or in one. A file that fails is
    /// counted and the rest go on; an error is the send as a whole
    /// failing, before or after the files.
    fn send(
        &self,
        config: &Config,
        to: &Destination,
        files: &[Item],
        step: &mut dyn FnMut(Step),
        run: &Arc<Run>,
    ) -> Result<Report>;
}

/// Every plugin this build has, in the order the sheet lists them.
pub fn all() -> &'static [&'static dyn Plugin] {
    static ALL: [&dyn Plugin; 2] = [&immich::Immich, &command::Command];
    &ALL
}

/// The plugin of that id.
pub fn by_id(id: &str) -> Option<&'static dyn Plugin> {
    all().iter().copied().find(|p| p.id() == id)
}

/// A size for a log line: "48.2 MB", "312 KB".
pub(crate) fn size_words(n: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if n as f64 >= MB {
        format!("{:.1} MB", n as f64 / MB)
    } else {
        format!("{:.0} KB", (n as f64 / 1024.0).ceil())
    }
}

/// A rate for a log line, `n` bytes over `seconds`: "1.8 MB/s".
pub(crate) fn rate_words(n: u64, seconds: f64) -> String {
    if seconds <= 0.0 {
        return "-".into();
    }
    format!("{}/s", size_words((n as f64 / seconds) as u64))
}

/// A file's name for a line.
pub(crate) fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A report as a line: "3 sent to Immich, into Trip", with what did
/// not go after it.
pub fn report_line(plugin: &str, r: &Report) -> String {
    let mut line = match r.sent + r.duplicates {
        1 => format!("1 file sent to {plugin}"),
        n => format!("{n} files sent to {plugin}"),
    };
    if let Some(album) = &r.album {
        line.push_str(&format!(
            ", into {}{album}",
            if r.made { "the new album " } else { "" }
        ));
    }
    if r.duplicates > 0 {
        line.push_str(&format!(" ({} there already)", r.duplicates));
    }
    if !r.failed.is_empty() {
        let (name, why) = &r.failed[0];
        line.push_str(&format!("; {} failed: {name}: {why}", r.failed.len()));
    }
    if r.replaced > 0 {
        line.push_str(&format!("; {} replaced", r.replaced));
    }
    if let Some((name, why)) = r.unreplaced.first() {
        line.push_str(&format!(
            "; {} not replaced: {name}: {why}",
            r.unreplaced.len()
        ));
    }
    if r.canceled {
        line.push_str("; stopped");
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_plugin_is_found_by_its_id() {
        for p in all() {
            assert_eq!(by_id(p.id()).map(|q| q.name()), Some(p.name()));
        }
        assert!(by_id("nothing").is_none());
    }

    #[test]
    fn missing_names_the_first_empty_field() {
        let p = &immich::Immich;
        let mut c = Config::new();
        assert_eq!(p.missing(&c).as_deref(), Some("Server is empty"));
        c.insert("server".into(), "http://nas:2283".into());
        c.insert("api_key".into(), "  ".into());
        assert_eq!(p.missing(&c).as_deref(), Some("API key is empty"));
        c.insert("api_key".into(), "k".into());
        assert_eq!(p.missing(&c), None);
    }

    #[test]
    fn a_report_says_where_and_what_failed() {
        let r = Report {
            sent: 2,
            duplicates: 1,
            failed: vec![("a.jpg".into(), "HTTP 500".into())],
            album: Some("Trip".into()),
            made: true,
            ..Report::default()
        };
        assert_eq!(
            report_line("Immich", &r),
            "3 files sent to Immich, into the new album Trip (1 there already); \
             1 failed: a.jpg: HTTP 500"
        );
        let one = Report {
            sent: 1,
            ..Report::default()
        };
        assert_eq!(report_line("Immich", &one), "1 file sent to Immich");
    }
}
