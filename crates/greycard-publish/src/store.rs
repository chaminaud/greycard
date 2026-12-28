//! The accounts sent to, kept in `export-plugin/accounts.json` beside
//! the settings (`~/.config/greycard/` on Linux): each a plugin, a name
//! the user gave it, and the plugin's fields.
//!
//! An account rather than a plugin is what a sheet sends to, so two
//! Immich servers (home and a family's) are two accounts of one
//! plugin. An account's id is made once, as it is added, and never
//! changed: a preset or a queued set names it, never the key.
//!
//! A file of its own, not a part of `settings.json`, because it holds
//! keys: the settings file is one people copy between machines and
//! paste into bug reports, and this one should not travel with it. On
//! Unix the folder is its owner's alone and the file readable by its
//! owner alone. A file that will
//! not read is no accounts; it is not set aside, as the next write
//! replaces it with what the window holds.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Config, Plugin};

/// The folder the plugins keep their setup in, beside `settings.json`.
pub const FOLDER: &str = "export-plugin";
/// The accounts' file in it.
pub const FILE: &str = "accounts.json";

/// One place set up to send to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// What a sheet names it by: made as it is added, never changed.
    pub id: String,
    /// Its plugin, by `Plugin::id`.
    pub plugin: String,
    /// The name the window shows it under, the user's to change.
    pub name: String,
    /// The plugin's fields as typed.
    pub config: Config,
}

/// Every account, in the order they were added.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Accounts {
    pub accounts: Vec<Account>,
}

impl Accounts {
    /// The account of that id.
    pub fn get(&self, id: &str) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Account> {
        self.accounts.iter_mut().find(|a| a.id == id)
    }

    /// A new account of `plugin`, at the end, with nothing set up: its
    /// id the plugin's own for the first, then numbered on from 2 past
    /// any taken; its name the plugin's, numbered the same way. The
    /// new account's id.
    pub fn add(&mut self, plugin: &dyn Plugin) -> String {
        let taken = |id: &str| self.accounts.iter().any(|a| a.id == id);
        let id = std::iter::once(plugin.id().to_string())
            .chain((2..).map(|n| format!("{}-{n}", plugin.id())))
            .find(|id| !taken(id))
            .expect("the numbers do not run out");
        let named = |name: &str| self.accounts.iter().any(|a| a.name == name);
        let name = std::iter::once(plugin.name().to_string())
            .chain((2..).map(|n| format!("{} {n}", plugin.name())))
            .find(|name| !named(name))
            .expect("the numbers do not run out");
        self.accounts.push(Account {
            id: id.clone(),
            plugin: plugin.id().to_string(),
            name,
            config: Config::new(),
        });
        id
    }

    /// The account of that id taken out; whether there was one.
    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.accounts.len();
        self.accounts.retain(|a| a.id != id);
        self.accounts.len() != before
    }
}

/// The accounts' file, in its folder beside the settings file
/// `settings`.
pub fn path_beside(settings: &Path) -> PathBuf {
    settings.with_file_name(FOLDER).join(FILE)
}

/// The accounts in `path`; none when there is no file or it will not
/// read.
pub fn load(path: &Path) -> Accounts {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            log::warn!("{}: {e}; no accounts to send to", path.display());
            Accounts::default()
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Accounts::default(),
        Err(e) => {
            log::warn!("{}: {e}", path.display());
            Accounts::default()
        }
    }
}

/// Write `accounts` to `path`, through a file beside it renamed over
/// it so a crash leaves the old file or the new, and on Unix readable
/// by the owner alone from the moment it is made.
pub fn save(path: &Path, accounts: &Accounts) -> std::io::Result<()> {
    write_private(path, accounts)
}

/// `value` as JSON to `path`, as [`save`] says.
pub(crate) fn write_private(path: &Path, value: &impl Serialize) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(dir)?;
    }
    let text = serde_json::to_string_pretty(value).expect("strings write as JSON");
    let part = path.with_extension("json.part");
    // One left by a crash may have been made with other permissions,
    // which an open keeps.
    let _ = std::fs::remove_file(&part);
    {
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut f = options.open(&part)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&part, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::immich::Immich;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("greycard-publish-{name}-{}", std::process::id()));
        greycard_core::testing::remove_dir_retry(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn accounts_round_trip_and_are_private() {
        let dir = scratch("store");
        let path = path_beside(&dir.join("settings.json"));
        assert_eq!(path, dir.join("export-plugin").join("accounts.json"));
        assert!(load(&path).accounts.is_empty());
        let mut accounts = Accounts::default();
        let id = accounts.add(&Immich);
        accounts.get_mut(&id).unwrap().config.extend([
            ("server".to_string(), "http://nas:2283".to_string()),
            ("api_key".to_string(), "secret".to_string()),
        ]);
        save(&path, &accounts).unwrap();
        assert_eq!(load(&path), accounts);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
            let folder = std::fs::metadata(path.parent().unwrap()).unwrap();
            assert_eq!(folder.permissions().mode() & 0o777, 0o700);
        }
        std::fs::write(&path, b"{ not json").unwrap();
        assert!(load(&path).accounts.is_empty());
        greycard_core::testing::remove_dir_retry(&dir);
    }

    #[test]
    fn an_added_account_takes_the_next_free_id_and_name() {
        let mut accounts = Accounts::default();
        assert_eq!(accounts.add(&Immich), "immich");
        assert_eq!(accounts.add(&Immich), "immich-2");
        assert_eq!(accounts.get("immich-2").unwrap().name, "Immich 2");
        // The first renamed and taken out: its id is free again, and
        // the name follows what is there, not what was.
        accounts.get_mut("immich").unwrap().name = "Home".into();
        assert!(accounts.remove("immich"));
        assert!(!accounts.remove("immich"));
        assert_eq!(accounts.add(&Immich), "immich");
        assert_eq!(accounts.get("immich").unwrap().name, "Immich");
        assert_eq!(
            accounts
                .accounts
                .iter()
                .map(|a| a.id.as_str())
                .collect::<Vec<_>>(),
            ["immich-2", "immich"]
        );
    }
}
