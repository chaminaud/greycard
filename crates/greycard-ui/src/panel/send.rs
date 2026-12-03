//! Send to on the export sheet: once a set's files are written, an
//! account (a plugin of `greycard_publish`, set up for one server)
//! sends them on to its service, into an album chosen from the
//! service's or one made by name.
//!
//! The sheet keeps which account, whether the files are also kept in
//! the folder, and which album (`Sheet::send`, `send_keep`,
//! `send_album`, `send_album_name`), so a preset and a queued set carry
//! them. The accounts themselves (a plugin, a name, a server, a key)
//! are set up in a window of their own, over the sheet from its Config
//! button, with + and - to add and remove them; they are kept in
//! `plugins.json` beside the settings, written as they are typed, and
//! never go into the settings, a preset, the queue or the log.
//!
//! The fields are drawn from what the plugin says it needs, so a
//! plugin added to `greycard_publish::all` shows here with no code of
//! its own. A set with somewhere to go is noted as it starts, its files
//! gathered as they are written, and sent on a thread of its own once
//! the set is done; the status line says how it goes and how it ended.
//! A set sent and not kept is written to a scratch folder, removed once
//! the send is over. A batch run sends nothing: it quits once the files
//! are written.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use greycard_publish::store::{Account, Accounts};
use greycard_publish::{self as publish, Config, Destination, FieldKind, Plugin, Target};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::sheet::{NEW_ALBUM, Sheet};
use crate::{App, SendField, queue, settings, tr};

/// Where a set goes once written: the account's plugin and name, the
/// place, and the scratch folder the files were written to when they
/// are not kept, removed once they are sent.
#[derive(Clone)]
pub(crate) struct SendTo {
    pub(crate) plugin: &'static dyn Plugin,
    pub(crate) account: String,
    pub(crate) name: String,
    pub(crate) to: Destination,
    pub(crate) scratch: Option<PathBuf>,
}

impl std::fmt::Debug for SendTo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({}) {:?}", self.account, self.plugin.id(), self.to)
    }
}

/// A set on its way, to be sent once done, and the files it has
/// written so far.
struct Going {
    set: Arc<queue::Set>,
    send: SendTo,
    files: Vec<PathBuf>,
}

/// What the window holds of Send to. The window's thread alone.
#[derive(Default)]
struct Held {
    /// Every account, and the file they are kept in; none for a test
    /// or a machine with no configuration directory.
    accounts: Accounts,
    file: Option<PathBuf>,
    /// The albums the last Connect listed, by account.
    albums: HashMap<String, Vec<Target>>,
    /// The accounts Connect has been asked of this run: the sheet
    /// opened on one of them lists its albums again only when asked.
    fetched: Vec<String>,
    /// Counts the Connects: an answer to an earlier one is dropped.
    turn: u64,
    going: Vec<Going>,
    /// The scratch folders made this run, to number the next.
    scratches: u32,
}

thread_local! {
    static HELD: RefCell<Held> = RefCell::new(Held::default());
    /// The sends a test's window would have started: no network in a test.
    #[cfg(test)]
    pub(crate) static SENT: RefCell<Vec<(SendTo, Vec<PathBuf>)>> = const { RefCell::new(Vec::new()) };
}

/// A plugin field's words in the window's language, by its key; the
/// plugin's own English for a key this window does not know.
fn field_words(key: &str, english: &str) -> String {
    match key {
        // Send to: the address of the service's server
        "server" => tr!("Server"),
        // Send to: the key the service gives for a program to use it
        "api_key" => tr!("API key"),
        // Send to: the program run on each exported file, and its arguments
        "command" => tr!("Command"),
        _ => english.to_string(),
    }
}

/// A plugin's name in the window's language: a product's own name as
/// it is, the command plugin's in words.
fn plugin_words(plugin: &dyn Plugin) -> String {
    match plugin.id() {
        // Send to: the plugin that runs a program of the user's choice on each file
        "command" => tr!("plugin" => "Command"),
        _ => plugin.name().to_string(),
    }
}

/// What the accounts window says under a plugin's fields, when it has
/// more to say than their names.
fn plugin_hint(plugin: &dyn Plugin) -> String {
    match plugin.id() {
        "command" => tr!(
            "Run once for each file written. {file} is the file's path, {name} its name, {folder} its folder; with none of them, the path goes last. No shell runs it: quote a word with spaces.",
            file = "{file}",
            name = "{name}",
            folder = "{folder}"
        ),
        _ => String::new(),
    }
}

/// Whether the sheet's account sends into albums.
fn lists_albums(id: &str) -> bool {
    account_of(id).is_some_and(|(_, p)| p.lists_targets())
}

/// The account of that id and its plugin; none for none, one gone, or
/// one whose plugin this build lacks.
fn account_of(id: &str) -> Option<(Account, &'static dyn Plugin)> {
    if id.is_empty() {
        return None;
    }
    let account = HELD.with(|h| h.borrow().accounts.get(id).cloned())?;
    let plugin = publish::by_id(&account.plugin)?;
    Some((account, plugin))
}

/// Where the sheet `s` sends a set: none when it sends nowhere. The
/// scratch folder is the caller's to add.
pub(crate) fn send_of(s: &Sheet) -> Option<SendTo> {
    let (account, plugin) = account_of(&s.send)?;
    let to = match s.send_album.as_str() {
        _ if !plugin.lists_targets() => Destination::Nowhere,
        "" => Destination::Nowhere,
        NEW_ALBUM => Destination::New {
            name: s.send_album_name.trim().to_string(),
        },
        id => Destination::Existing {
            id: id.to_string(),
            name: s.send_album_name.clone(),
        },
    };
    Some(SendTo {
        plugin,
        account: account.id,
        name: account.name,
        to,
        scratch: None,
    })
}

/// Why the sheet `s` cannot send yet, as the status line says it: an
/// account gone, a setup missing a field, a new album with no name.
/// None when it can, or sends nowhere.
pub(crate) fn problem(s: &Sheet) -> Option<String> {
    if s.send.is_empty() {
        return None;
    }
    let Some((account, plugin)) = account_of(&s.send) else {
        return Some(tr!(
            "the account {id} to send to is gone: choose another in Publish to",
            id = s.send
        ));
    };
    if let Some(missing) = missing(plugin, &account.config) {
        return Some(tr!(
            "{account} is not set up: {missing}",
            account = account.name,
            missing = missing
        ));
    }
    if plugin.lists_targets() && s.send_album == NEW_ALBUM && s.send_album_name.trim().is_empty() {
        return Some(tr!("the new album has no name"));
    }
    None
}

/// The first of `plugin`'s fields empty in `config`, in the window's
/// words.
fn missing(plugin: &dyn Plugin, config: &Config) -> Option<String> {
    plugin
        .fields()
        .iter()
        .find(|f| config.get(f.key).is_none_or(|v| v.trim().is_empty()))
        .map(|f| tr!("{field} is empty", field = field_words(f.key, f.label)))
}

/// A folder of its own for a set sent and not kept, in the system's
/// temporary folder, removed once the send is over.
pub(crate) fn scratch_folder() -> std::io::Result<PathBuf> {
    let n = HELD.with(|h| {
        let mut h = h.borrow_mut();
        h.scratches += 1;
        h.scratches
    });
    let dir = std::env::temp_dir().join(format!("greycard-send-{}-{n}", std::process::id()));
    // One left by an earlier run of this process id holds nothing of ours.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// A scratch folder taken away, files and all.
fn discard(dir: &Path) {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => tracing::info!("removed {}", dir.display()),
        Err(e) => tracing::warn!("{}: {e}", dir.display()),
    }
}

/// Everything Send to shows: the sheet's picker and albums, and the
/// accounts window.
pub(crate) fn show(app: &App) {
    let id = app.get_export_send().to_string();
    let (mut labels, index) = HELD.with(|h| {
        let h = h.borrow();
        let labels: Vec<slint::SharedString> = h
            .accounts
            .accounts
            .iter()
            .map(|a| a.name.as_str().into())
            .collect();
        let index = h.accounts.accounts.iter().position(|a| a.id == id);
        (labels, index)
    });
    let config: Vec<slint::SharedString> = labels.clone();
    labels.insert(0, tr!("send to" => "None").into());
    // An account the sheet names that is gone shows as None; the
    // export says why it will not go.
    app.set_send_account_labels(ModelRc::new(VecModel::from(labels)));
    app.set_send_account_index(index.map_or(0, |i| i as i32 + 1));
    app.set_send_config_accounts(ModelRc::new(VecModel::from(config)));
    app.set_send_plugin_names(ModelRc::new(VecModel::from(
        publish::all()
            .iter()
            .map(|p| slint::SharedString::from(plugin_words(*p)))
            .collect::<Vec<_>>(),
    )));
    app.set_send_albums(lists_albums(&id));
    show_config(app);
    show_albums(app);
}

/// The account the accounts window shows, by its place in the list.
fn config_account(app: &App) -> Option<(Account, &'static dyn Plugin)> {
    let index = usize::try_from(app.get_send_config_index()).ok()?;
    let id = HELD.with(|h| {
        h.borrow()
            .accounts
            .accounts
            .get(index)
            .map(|a| a.id.clone())
    })?;
    account_of(&id)
}

/// The accounts window's right half: the account shown, its service,
/// its name and its fields.
fn show_config(app: &App) {
    let count = HELD.with(|h| h.borrow().accounts.accounts.len()) as i32;
    if app.get_send_config_index() >= count {
        app.set_send_config_index(count - 1);
    }
    let (lists, hint) = config_account(app)
        .map(|(_, p)| (p.lists_targets(), plugin_hint(p)))
        .unwrap_or((true, String::new()));
    app.set_send_config_lists(lists);
    app.set_send_config_hint(hint.into());
    let (service, name, fields) = match config_account(app) {
        Some((account, plugin)) => (
            plugin_words(plugin),
            account.name.clone(),
            plugin
                .fields()
                .iter()
                .map(|f| SendField {
                    label: field_words(f.key, f.label).into(),
                    value: account
                        .config
                        .get(f.key)
                        .cloned()
                        .unwrap_or_default()
                        .into(),
                    secret: f.kind == FieldKind::Secret,
                    placeholder: f.placeholder.into(),
                })
                .collect(),
        ),
        None => (String::new(), String::new(), Vec::new()),
    };
    app.set_send_config_service(service.into());
    app.set_send_config_name(name.into());
    app.set_send_fields(ModelRc::new(VecModel::from(fields)));
}

/// The album picker: No album, New album, then the albums Connect
/// listed for the sheet's account; the sheet's own album, when the
/// list is not fetched or lacks it, by the name the sheet keeps.
fn show_albums(app: &App) {
    let id = app.get_export_send().to_string();
    let album = app.get_export_send_album().to_string();
    let name = app.get_export_send_album_name().to_string();
    let mut labels: Vec<slint::SharedString> =
        vec![tr!("No album").into(), tr!("New album").into()];
    let chosen = HELD.with(|h| {
        let mut h = h.borrow_mut();
        let albums = h.albums.entry(id).or_default();
        let real = !album.is_empty() && album != NEW_ALBUM;
        if real && !albums.iter().any(|a| a.id == album) {
            albums.push(Target {
                id: album.clone(),
                name: name.clone(),
                count: None,
            });
        }
        labels.extend(albums.iter().map(|a| match a.count {
            Some(n) => format!("{} ({n})", a.name).into(),
            None => a.name.as_str().into(),
        }));
        match album.as_str() {
            "" => 0,
            NEW_ALBUM => 1,
            id => albums.iter().position(|a| a.id == id).map_or(0, |i| i + 2),
        }
    });
    app.set_send_album_labels(ModelRc::new(VecModel::from(labels)));
    app.set_send_album_index(chosen as i32);
}

/// The sheet's picker moved to `index`: None (0) or an account.
fn account_chosen(app: &App, index: i32) {
    let id = usize::try_from(index - 1)
        .ok()
        .and_then(|i| HELD.with(|h| h.borrow().accounts.accounts.get(i).map(|a| a.id.clone())))
        .unwrap_or_default();
    choose(app, &id);
}

/// The sheet sends to the account `id` (empty for none): its album
/// starts at none, and its albums are listed once a run.
fn choose(app: &App, id: &str) {
    if app.get_export_send() != id {
        app.set_export_send(id.into());
        app.set_export_send_album("".into());
        app.set_export_send_album_name("".into());
        app.set_send_line("".into());
        app.set_send_line_warn(false);
    }
    show(app);
    connect_once(app);
}

/// The album picker moved to `index`.
fn album_chosen(app: &App, index: i32) {
    match index {
        0 => {
            app.set_export_send_album("".into());
            app.set_export_send_album_name("".into());
        }
        1 => {
            // A name typed before is kept, should New album be chosen
            // again after a look at the list.
            if app.get_export_send_album() != NEW_ALBUM {
                app.set_export_send_album_name("".into());
            }
            app.set_export_send_album(NEW_ALBUM.into());
        }
        i => {
            let id = app.get_export_send().to_string();
            let album = HELD.with(|h| {
                h.borrow()
                    .albums
                    .get(&id)
                    .and_then(|a| a.get(i as usize - 2))
                    .cloned()
            });
            if let Some(a) = album {
                app.set_export_send_album(a.id.as_str().into());
                app.set_export_send_album_name(a.name.as_str().into());
            }
        }
    }
}

/// The accounts window opened from the sheet: on the sheet's account,
/// or the first.
fn config_opened(app: &App) {
    let id = app.get_export_send().to_string();
    let index = HELD.with(|h| {
        h.borrow()
            .accounts
            .accounts
            .iter()
            .position(|a| a.id == id)
            .unwrap_or(0)
    });
    app.set_send_config_index(index as i32);
    show(app);
}

/// The accounts window shows the account at `index`.
fn config_selected(app: &App, index: i32) {
    app.set_send_config_index(index);
    app.set_send_line("".into());
    app.set_send_line_warn(false);
    show_config(app);
}

/// Change the account the accounts window shows, and write them all.
fn edit_shown(app: &App, change: impl FnOnce(&mut Account)) {
    let Ok(index) = usize::try_from(app.get_send_config_index()) else {
        return;
    };
    HELD.with(|h| {
        let mut h = h.borrow_mut();
        if let Some(account) = h.accounts.accounts.get_mut(index) {
            change(account);
            keep(&h);
        }
    });
}

/// The shown account's name typed in: kept, and the lists follow.
fn renamed(app: &App, text: &str) {
    edit_shown(app, |a| a.name = text.to_string());
    let names: Vec<slint::SharedString> = HELD.with(|h| {
        h.borrow()
            .accounts
            .accounts
            .iter()
            .map(|a| a.name.as_str().into())
            .collect()
    });
    let mut labels = names.clone();
    labels.insert(0, tr!("send to" => "None").into());
    app.set_send_config_accounts(ModelRc::new(VecModel::from(names)));
    app.set_send_account_labels(ModelRc::new(VecModel::from(labels)));
}

/// Field `index` of the shown account typed in: kept, and written.
fn field_edited(app: &App, index: i32, text: &str) {
    let Some((_, plugin)) = config_account(app) else {
        return;
    };
    let Some(field) = usize::try_from(index)
        .ok()
        .and_then(|i| plugin.fields().get(i))
    else {
        return;
    };
    edit_shown(app, |a| {
        a.config.insert(field.key.to_string(), text.to_string());
    });
}

/// The + button: an account of the plugin at `index` added and shown;
/// the sheet, sending nowhere, sends to it.
fn add(app: &App, index: i32) {
    let Some(plugin) = usize::try_from(index)
        .ok()
        .and_then(|i| publish::all().get(i))
    else {
        return;
    };
    let (id, at) = HELD.with(|h| {
        let mut h = h.borrow_mut();
        let id = h.accounts.add(*plugin);
        keep(&h);
        (id, h.accounts.accounts.len() - 1)
    });
    tracing::info!("send to: the account {id} added");
    app.set_send_config_index(at as i32);
    app.set_send_line("".into());
    app.set_send_line_warn(false);
    if app.get_export_send().is_empty() {
        app.set_export_send(id.as_str().into());
    }
    show(app);
}

/// The - button: the shown account taken out; the sheet sending to it
/// sends nowhere.
fn remove(app: &App) {
    let Some((account, _)) = config_account(app) else {
        return;
    };
    HELD.with(|h| {
        let mut h = h.borrow_mut();
        h.accounts.remove(&account.id);
        h.albums.remove(&account.id);
        h.fetched.retain(|f| *f != account.id);
        keep(&h);
    });
    tracing::info!("send to: the account {} removed", account.id);
    if app.get_export_send() == account.id {
        app.set_export_send("".into());
        app.set_export_send_album("".into());
        app.set_export_send_album_name("".into());
    }
    app.set_send_line("".into());
    app.set_send_line_warn(false);
    show(app);
}

/// The accounts written to their file, when there is one.
fn keep(h: &Held) {
    if let Some(file) = &h.file
        && let Err(e) = publish::store::save(file, &h.accounts)
    {
        tracing::warn!("{}: {e}", file.display());
    }
}

/// Connect, once a run for each account, as the sheet opens on it or
/// it is chosen, when its setup is complete.
pub(crate) fn connect_once(app: &App) {
    let Some((account, plugin)) = account_of(&app.get_export_send()) else {
        return;
    };
    let asked = HELD.with(|h| h.borrow().fetched.contains(&account.id));
    if !asked && missing(plugin, &account.config).is_none() {
        connect(app, account, plugin);
    }
}

/// Check an account's setup and list its albums, off the window's
/// thread.
fn connect(app: &App, account: Account, plugin: &'static dyn Plugin) {
    if let Some(missing) = missing(plugin, &account.config) {
        app.set_send_line(missing.into());
        app.set_send_line_warn(true);
        return;
    }
    let turn = HELD.with(|h| {
        let mut h = h.borrow_mut();
        h.turn += 1;
        if !h.fetched.contains(&account.id) {
            h.fetched.push(account.id.clone());
        }
        h.turn
    });
    app.set_send_connecting(true);
    let weak = app.as_weak();
    let id = account.id.clone();
    let answered = move |albums: publish::Result<Vec<Target>>| {
        let _ = weak.upgrade_in_event_loop(move |app| {
            if HELD.with(|h| h.borrow().turn) != turn {
                return;
            }
            app.set_send_connecting(false);
            listed(&app, &id, albums);
        });
    };
    #[cfg(test)]
    {
        answered(Err(publish::Error::Transport(
            "no network in a test".into(),
        )));
    }
    #[cfg(not(test))]
    std::thread::Builder::new()
        .name("send-connect".into())
        .spawn(move || answered(plugin.targets(&account.config)))
        .map(|_| ())
        .unwrap_or_else(|e| tracing::warn!("send to: no thread to connect on: {e}"));
}

/// What Connect came to for the account `id`: the albums listed, or
/// why not.
fn listed(app: &App, id: &str, albums: publish::Result<Vec<Target>>) {
    match albums {
        Ok(_) if !lists_albums(id) => {
            // Send to: a command plugin checked, its program found
            app.set_send_line(tr!("ready: the program is found").into());
            app.set_send_line_warn(false);
            tracing::info!("{id}: ready");
        }
        Ok(albums) => {
            let n = albums.len();
            HELD.with(|h| h.borrow_mut().albums.insert(id.to_string(), albums));
            app.set_send_line(tr!("connected: {n} album" | "connected: {n} albums" % n).into());
            app.set_send_line_warn(false);
            tracing::info!("{id}: connected, {n} albums");
        }
        Err(e) => {
            tracing::warn!("{id}: {e}");
            app.set_send_line(e.to_string().into());
            app.set_send_line_warn(true);
        }
    }
    if app.get_export_send() == id {
        show_albums(app);
    }
}

/// A set started that has somewhere to go: noted, so its files are
/// gathered and sent once it is done.
pub(crate) fn begin(set: &Arc<queue::Set>, send: SendTo) {
    tracing::info!("the set {} will be sent to {}", set.place(), send.account);
    HELD.with(|h| {
        h.borrow_mut().going.push(Going {
            set: set.clone(),
            send,
            files: Vec::new(),
        })
    });
}

/// A file of `set` written.
pub(crate) fn written(set: &Arc<queue::Set>, path: &std::path::Path) {
    HELD.with(|h| {
        if let Some(g) = h
            .borrow_mut()
            .going
            .iter_mut()
            .find(|g| Arc::ptr_eq(&g.set, set))
        {
            g.files.push(path.to_path_buf());
        }
    });
}

/// `set` done: what it wrote sent on, unless it was stopped or wrote
/// nothing, and its scratch folder, if any, removed once it is.
pub(crate) fn set_done(app: &App, set: &Arc<queue::Set>, tally: &queue::Tally) {
    let Some(going) = HELD.with(|h| {
        let mut h = h.borrow_mut();
        let at = h.going.iter().position(|g| Arc::ptr_eq(&g.set, set))?;
        Some(h.going.remove(at))
    }) else {
        return;
    };
    let name = going.send.name.clone();
    let unsent = if going.files.is_empty() {
        Some("nothing written")
    } else if tally.canceled > 0 {
        Some("the export was stopped")
    } else {
        None
    };
    if let Some(why) = unsent {
        tracing::info!("{why}: nothing sent to {name}");
        if let Some(dir) = &going.send.scratch {
            discard(dir);
        }
        return;
    }
    // The account as it is now: a key changed since the set started
    // is the one used.
    let Some((account, _)) = account_of(&going.send.account) else {
        tracing::warn!("the account {} is gone: nothing sent", going.send.account);
        let line = tr!("not sent: the account {name} is gone", name = name);
        app.set_status(line.as_str().into());
        app.set_send_alert(line.into());
        if let Some(dir) = &going.send.scratch {
            discard(dir);
        }
        return;
    };
    tracing::info!("sending {} to {name}", queue::frames(going.files.len()));
    #[cfg(test)]
    {
        let _ = account;
        if let Some(dir) = &going.send.scratch {
            discard(dir);
        }
        SENT.with(|s| s.borrow_mut().push((going.send, going.files)));
    }
    #[cfg(not(test))]
    spawn(app, going.send, account.config, going.files);
}

/// The send on a thread of its own, saying how it goes on the status
/// line, and how it failed, in whole or in part, on the window's
/// warning too.
#[cfg(not(test))]
fn spawn(app: &App, send: SendTo, config: Config, files: Vec<PathBuf>) {
    use greycard_publish::Step;
    use std::sync::atomic::AtomicBool;
    let weak = app.as_weak();
    let warned = app.as_weak();
    let warn = move |line: String| {
        let _ = warned.upgrade_in_event_loop(move |app| app.set_send_alert(line.into()));
    };
    let say = move |line: String| {
        let _ = weak.upgrade_in_event_loop(move |app| app.set_status(line.into()));
    };
    let run = move || {
        let name = send.name.as_str();
        let cancel = AtomicBool::new(false);
        let mut step = |s: Step| {
            say(match s {
                Step::Sending {
                    index,
                    total,
                    name: file,
                } => tr!(
                    "sending {i} of {n} to {plugin}: {file}...",
                    i = index + 1,
                    n = total,
                    plugin = name,
                    file = file
                ),
                Step::Filing { album } => tr!("filing into the album {album}...", album = album),
            })
        };
        let (line, failed) = match send
            .plugin
            .send(&config, &send.to, &files, &mut step, &cancel)
        {
            Ok(report) => {
                for (file, why) in &report.failed {
                    tracing::warn!("{name}: {file}: {why}");
                }
                let line = report_line(name, &report);
                tracing::info!("{line}");
                let failed = !report.failed.is_empty();
                (line, failed)
            }
            Err(e) => {
                tracing::error!("{name}: {e}");
                (
                    tr!("not sent to {plugin}: {why}", plugin = name, why = e),
                    true,
                )
            }
        };
        if let Some(dir) = &send.scratch {
            discard(dir);
        }
        if failed {
            warn(line.clone());
        }
        say(line);
    };
    if let Err(e) = std::thread::Builder::new().name("send".into()).spawn(run) {
        tracing::error!("send to: no thread to send on: {e}");
    }
}

/// What a send came to, for the status line.
pub(crate) fn report_line(plugin: &str, r: &publish::Report) -> String {
    let n = r.sent + r.duplicates;
    let mut line = match (&r.album, r.made) {
        (Some(album), true) => tr!(
            "{n} file sent to {plugin}, into the new album {album}"
                | "{n} files sent to {plugin}, into the new album {album}" % n,
            plugin = plugin,
            album = album
        ),
        (Some(album), false) => tr!(
            "{n} file sent to {plugin}, into {album}"
                | "{n} files sent to {plugin}, into {album}" % n,
            plugin = plugin,
            album = album
        ),
        (None, _) => tr!(
            "{n} file sent to {plugin}" | "{n} files sent to {plugin}" % n,
            plugin = plugin
        ),
    };
    if r.duplicates > 0 {
        line.push_str(&tr!(" ({n} there already)", n = r.duplicates));
    }
    if let Some((file, why)) = r.failed.first() {
        line.push_str(&tr!(
            "; {n} failed, {file} first: {why}",
            n = r.failed.len(),
            file = file,
            why = why
        ));
    }
    line
}

/// Read the accounts' file and wire the sheet's Send to rows and the
/// accounts window.
pub(crate) fn install(app: &App) {
    let file = settings::path().map(|s| publish::store::path_beside(&s));
    HELD.with(|h| {
        let mut h = h.borrow_mut();
        h.accounts = file
            .as_deref()
            .map(publish::store::load)
            .unwrap_or_default();
        h.file = file;
    });
    show(app);
    macro_rules! on {
        ($set:ident, |$app:ident $(, $arg:ident)*| $body:expr) => {{
            let weak = app.as_weak();
            app.$set(move |$($arg),*| {
                if let Some($app) = weak.upgrade() {
                    $body;
                }
            });
        }};
    }
    on!(on_send_account_chosen, |app, i| account_chosen(&app, i));
    on!(on_send_album_chosen, |app, i| album_chosen(&app, i));
    on!(on_send_config_opened, |app| config_opened(&app));
    on!(on_send_config_selected, |app, i| config_selected(&app, i));
    on!(on_send_config_renamed, |app, t| renamed(&app, &t));
    on!(on_send_field_edited, |app, i, t| field_edited(&app, i, &t));
    on!(on_send_account_add, |app, i| add(&app, i));
    on!(on_send_account_remove, |app| remove(&app));
    on!(on_send_connect, |app| {
        if let Some((account, plugin)) = config_account(&app) {
            connect(&app, account, plugin);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The accounts held set to `accounts` for a test; the file is
    /// none, so nothing is written.
    fn hold(accounts: Accounts) {
        HELD.with(|h| {
            let mut h = h.borrow_mut();
            h.accounts = accounts;
            h.file = None;
        });
    }

    #[test]
    fn a_sheet_says_where_it_sends() {
        let mut accounts = Accounts::default();
        let id = accounts.add(&publish::immich::Immich);
        accounts.get_mut(&id).unwrap().name = "Home".into();
        hold(accounts);
        let mut s = Sheet::default();
        assert!(send_of(&s).is_none());
        assert_eq!(problem(&s), None);
        s.send = "immich".into();
        let to = send_of(&s).unwrap();
        assert_eq!(to.plugin.id(), "immich");
        assert_eq!(to.name, "Home");
        assert_eq!(to.to, Destination::Nowhere);
        s.send_album = NEW_ALBUM.into();
        s.send_album_name = " Trip ".into();
        assert_eq!(
            send_of(&s).unwrap().to,
            Destination::New {
                name: "Trip".into()
            }
        );
        s.send_album = "abc".into();
        assert_eq!(
            send_of(&s).unwrap().to,
            Destination::Existing {
                id: "abc".into(),
                name: " Trip ".into()
            }
        );
        s.send = "gone".into();
        assert!(send_of(&s).is_none());
        assert!(problem(&s).is_some());
        hold(Accounts::default());
    }

    #[test]
    fn an_unset_account_is_a_problem() {
        let mut accounts = Accounts::default();
        accounts.add(&publish::immich::Immich);
        hold(accounts);
        let s = Sheet {
            send: "immich".into(),
            ..Sheet::default()
        };
        assert_eq!(
            problem(&s).as_deref(),
            Some("Immich is not set up: Server is empty")
        );
        HELD.with(|h| {
            h.borrow_mut()
                .accounts
                .get_mut("immich")
                .unwrap()
                .config
                .extend(
                    [("server", "nas"), ("api_key", "k")]
                        .into_iter()
                        .map(|(k, v)| (k.into(), v.into())),
                )
        });
        assert_eq!(problem(&s), None);
        let s = Sheet {
            send_album: NEW_ALBUM.into(),
            ..s
        };
        assert_eq!(problem(&s).as_deref(), Some("the new album has no name"));
        hold(Accounts::default());
    }

    #[test]
    fn a_command_sends_into_no_album() {
        let mut accounts = Accounts::default();
        let id = accounts.add(&publish::command::Command);
        assert_eq!(id, "command");
        hold(accounts);
        // An album left from another account is not asked of a command.
        let s = Sheet {
            send: id.clone(),
            send_album: NEW_ALBUM.into(),
            ..Sheet::default()
        };
        assert_eq!(
            problem(&s).as_deref(),
            Some("Command is not set up: Command is empty")
        );
        HELD.with(|h| {
            h.borrow_mut()
                .accounts
                .get_mut(&id)
                .unwrap()
                .config
                .insert("command".into(), "immich upload {file}".into())
        });
        assert_eq!(problem(&s), None);
        assert_eq!(send_of(&s).unwrap().to, Destination::Nowhere);
        assert!(!lists_albums(&id));
        hold(Accounts::default());
    }

    /// A failed send's warning stays over the window until its x.
    #[test]
    fn a_failed_send_warning_stays_until_closed() {
        let app = crate::testing::window(1);
        assert_eq!(crate::testing::count_id(&app, "App::send-alert-close"), 0);
        app.set_send_alert("not sent to Immich: refused".into());
        let mut close = crate::testing::all_by_id(&app, "App::send-alert-close");
        assert_eq!(close.len(), 1);
        let (at, size) = crate::testing::bounds_of(&close.pop().unwrap());
        crate::testing::click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
        assert_eq!(app.get_send_alert(), "");
        assert_eq!(crate::testing::count_id(&app, "App::send-alert-close"), 0);
    }

    #[test]
    fn a_report_reads_as_a_line() {
        let r = publish::Report {
            sent: 2,
            duplicates: 1,
            album: Some("Trip".into()),
            made: true,
            failed: vec![("a.jpg".into(), "HTTP 500".into())],
            canceled: false,
        };
        assert_eq!(
            report_line("Immich", &r),
            "3 files sent to Immich, into the new album Trip (1 there already); \
             1 failed, a.jpg first: HTTP 500"
        );
    }
}

#[cfg(test)]
mod shots_tmp {
    use super::*;
    use crate::testing::*;

    fn save(app: &App, path: &str) {
        for _ in 0..4 {
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(250));
            slint::platform::update_timers_and_animations();
        }
        let shot = app.window().take_snapshot().expect("a drawing backend");
        image::RgbaImage::from_raw(shot.width(), shot.height(), shot.as_bytes().to_vec())
            .unwrap()
            .save(path)
            .unwrap();
    }

    #[test]
    #[ignore]
    fn shots() {
        let out = std::env::var("SHOTS").unwrap();
        drawing_backend();
        let app = window(3);
        app.window()
            .set_size(slint::LogicalSize::new(1400.0, 1000.0));
        let (state, _worker) = state_for(&app, folder(3));
        app.invoke_select(0);
        state.borrow_mut().work.export_last_folder = Some("/home/me/Pictures/export".into());
        let mut accounts = Accounts::default();
        let id = accounts.add(&publish::immich::Immich);
        accounts.get_mut(&id).unwrap().name = "Immich (home NAS)".into();
        accounts.get_mut(&id).unwrap().config.extend([
            ("server".to_string(), "http://nas.local:2283".to_string()),
            ("api_key".to_string(), "abcdef123456".to_string()),
        ]);
        let id2 = accounts.add(&publish::immich::Immich);
        accounts.get_mut(&id2).unwrap().name = "Immich (family)".into();
        HELD.with(|h| {
            let mut h = h.borrow_mut();
            h.accounts = accounts;
            h.file = None;
            h.albums.insert(
                "immich".into(),
                vec![
                    Target {
                        id: "a1".into(),
                        name: "Iceland 2026".into(),
                        count: Some(212),
                    },
                    Target {
                        id: "a2".into(),
                        name: "Portraits".into(),
                        count: Some(48),
                    },
                ],
            );
            h.fetched.push("immich".into());
        });
        app.set_export_open(true);
        // 1: nothing sent.
        show(&app);
        save(&app, &format!("{out}/1-export-none.png"));
        // 2: sent to the home Immich, into an album, kept too.
        account_chosen(&app, 1);
        album_chosen(&app, 2);
        app.set_send_line("connected: 2 albums".into());
        save(&app, &format!("{out}/2-export-immich.png"));
        // 3: only sent.
        app.set_export_send_keep(false);
        save(&app, &format!("{out}/3-export-sent-only.png"));
        // 4: the accounts window.
        app.set_send_config_open(true);
        config_opened(&app);
        app.set_send_line("connected: 2 albums".into());
        save(&app, &format!("{out}/4-accounts.png"));
        // 5: a send that failed, over the window.
        app.set_send_config_open(false);
        app.set_export_open(false);
        app.set_send_alert(
            "not sent to Immich (home NAS): http://nas.local:2283 cannot be reached: \
             connection refused"
                .into(),
        );
        save(&app, &format!("{out}/5-send-failed.png"));
    }
}
