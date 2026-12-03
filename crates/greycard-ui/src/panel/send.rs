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
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use greycard_publish::store::{Account, Accounts};
use greycard_publish::{
    self as publish, Config, Connection, Destination, FieldKind, Plugin, Target, Then,
};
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
    /// The sends waiting their turn, and the one going.
    waiting: VecDeque<Job>,
    current: Option<Current>,
    /// Refreshes the card while a send goes.
    ticker: Option<slint::Timer>,
    /// The window is to close once the send going has stopped.
    closing: bool,
}

thread_local! {
    static HELD: RefCell<Held> = RefCell::new(Held::default());
    /// The sends a test's window would have started: no network in a test.
    #[cfg(test)]
    pub(crate) static SENT: RefCell<Vec<(SendTo, Vec<PathBuf>)>> = const { RefCell::new(Vec::new()) };
    /// A test's sends kept going, so their card can be looked at.
    #[cfg(test)]
    static HOLD: RefCell<bool> = const { RefCell::new(false) };
    /// The pages Connect would have opened in the browser.
    #[cfg(test)]
    static VISITED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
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
        // Send to: the longest a command may run on one file, in minutes
        "timeout" => tr!("Timeout (min)"),
        // Send to: the secret a service gives with its API key
        "api_secret" => tr!("Secret"),
        // Send to: the code a service's page shows once greycard is authorized there
        "code" => tr!("Code"),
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
        "flickr" => tr!(
            "Make a key and its secret at flickr.com/services/apps/create. Connect then opens Flickr to authorize greycard: type the code it shows, and Connect again."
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
    if let Some(missing) = not_ready(plugin, &account.config) {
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
    let said = plugin.missing(config)?;
    // An empty field in the window's words; anything else (a timeout
    // that is not a number) as the plugin says it.
    Some(
        plugin
            .fields()
            .iter()
            .find(|f| {
                said == format!("{} is empty", f.label)
                    && config.get(f.key).is_none_or(|v| v.trim().is_empty())
            })
            .map(|f| tr!("{field} is empty", field = field_words(f.key, f.label)))
            .unwrap_or(said),
    )
}

/// Why `plugin` cannot send with `config` yet, in the window's words:
/// a field empty, or an authorization not given yet.
fn not_ready(plugin: &dyn Plugin, config: &Config) -> Option<String> {
    missing(plugin, config).or_else(|| {
        let said = plugin.ready(config)?;
        Some(if said.starts_with("not authorized yet") {
            // Send to: a service whose authorization is still to give, in the accounts window
            tr!("not authorized yet: Connect to authorize greycard")
        } else {
            said
        })
    })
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
    // Not before it is authorized: a Connect that opens the browser is
    // the user's to ask for.
    if !asked && not_ready(plugin, &account.config).is_none() {
        connect(app, account, plugin);
    }
}

/// Check an account's setup and list its albums, or take the next step
/// of its authorization, off the window's thread.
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
    let answered = move |albums: publish::Result<Connection>| {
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
        .spawn(move || answered(plugin.connect(&account.config)))
        .map(|_| ())
        .unwrap_or_else(|e| tracing::warn!("send to: no thread to connect on: {e}"));
}

/// What Connect came to for the account `id`: what it keeps written to
/// the account, then the albums listed, a page to visit, or why not.
fn listed(app: &App, id: &str, answer: publish::Result<Connection>) {
    let albums = match answer {
        Ok(Connection { keep: kept, then }) => {
            if !kept.is_empty() {
                HELD.with(|h| {
                    let mut h = h.borrow_mut();
                    if let Some(a) = h.accounts.accounts.iter_mut().find(|a| a.id == id) {
                        for (key, value) in kept {
                            match value {
                                Some(v) => a.config.insert(key, v),
                                None => a.config.remove(&key),
                            };
                        }
                        keep(&h);
                    }
                });
                // The fields shown follow: a code used is taken out.
                show_config(app);
            }
            match then {
                Then::Listed(albums) => Ok(albums),
                Then::Visit(url) => {
                    visit(app, id, url);
                    return;
                }
                Then::Refused(why) => Err(why),
            }
        }
        Err(e) => Err(e.to_string()),
    };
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
            app.set_send_line(e.into());
            app.set_send_line_warn(true);
        }
    }
    if app.get_export_send() == id {
        show_albums(app);
    }
}

/// A step of an authorization to take in the browser: its page opened,
/// off the window's thread, and the next step said.
fn visit(app: &App, id: &str, url: String) {
    tracing::info!("{id}: the browser opened to authorize greycard");
    app.set_send_line(
        // Send to: Connect opened the service's page in the browser
        tr!("authorize greycard in the browser, then type the code shown and Connect again").into(),
    );
    app.set_send_line_warn(false);
    #[cfg(test)]
    VISITED.with(|v| v.borrow_mut().push(url));
    #[cfg(not(test))]
    std::thread::Builder::new()
        .name("send-authorize".into())
        .spawn(move || {
            if let Err(e) = crate::web::open_url(&url) {
                tracing::warn!("the browser did not open ({e}): {url}");
            }
        })
        .map(|_| ())
        .unwrap_or_else(|e| tracing::warn!("send to: no thread to open the browser on: {e}"));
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
    enqueue(
        app,
        Job {
            send: going.send,
            config: account.config,
            files: going.files,
        },
    );
}

/// A send waiting its turn: sends go one at a time, in the order their
/// sets ended, so two never share the uplink.
struct Job {
    send: SendTo,
    config: Config,
    files: Vec<PathBuf>,
}

/// The send going now, as its card shows it.
struct Current {
    run: Arc<publish::Run>,
    name: String,
    /// Each file's size, read as the send began: the bar's measure.
    sizes: Vec<u64>,
    /// The file going now, by its place and name.
    index: usize,
    file: String,
    /// The album being filed into, once the files have gone.
    filing: Option<String>,
    /// When it began, for the log's line as it ends.
    started: std::time::Instant,
}

/// When the window was asked to close with a send going: how long it
/// waits for the send to stop and file what went before it closes
/// anyway.
const CLOSE_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// A job in line: started now when nothing else is going.
fn enqueue(app: &App, job: Job) {
    let idle = HELD.with(|h| {
        let mut h = h.borrow_mut();
        if h.current.is_some() {
            tracing::info!(
                "send to: {} waits its turn, {} ahead",
                job.send.name,
                h.waiting.len() + 1
            );
        }
        h.waiting.push_back(job);
        h.current.is_none()
    });
    if idle {
        start_next(app);
    } else {
        refresh(app);
    }
}

/// The next job in line started, or the card taken away when there is
/// none.
fn start_next(app: &App) {
    let Some(job) = HELD.with(|h| h.borrow_mut().waiting.pop_front()) else {
        app.set_send_running(false);
        app.set_send_stopping(false);
        HELD.with(|h| h.borrow_mut().ticker = None);
        return;
    };
    let run = publish::Run::new();
    let sizes: Vec<u64> = job
        .files
        .iter()
        .map(|f| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0))
        .collect();
    tracing::info!(
        "send to: {} ({}) starts: {}, {}, to {}",
        job.send.name,
        job.send.plugin.id(),
        queue::frames(job.files.len()),
        bytes(sizes.iter().sum()),
        match &job.send.to {
            Destination::Nowhere => "no album".to_string(),
            Destination::Existing { name, .. } => format!("the album {name}"),
            Destination::New { name } => format!("the album {name}, new or found by name"),
        }
    );
    HELD.with(|h| {
        let mut h = h.borrow_mut();
        h.current = Some(Current {
            run: run.clone(),
            name: job.send.name.clone(),
            sizes,
            index: 0,
            file: job
                .files
                .first()
                .map(|f| publish_name(f))
                .unwrap_or_default(),
            filing: None,
            started: std::time::Instant::now(),
        });
        if h.ticker.is_none() {
            let timer = slint::Timer::default();
            let weak = app.as_weak();
            timer.start(
                slint::TimerMode::Repeated,
                std::time::Duration::from_millis(250),
                move || {
                    if let Some(app) = weak.upgrade() {
                        refresh(&app);
                    }
                },
            );
            h.ticker = Some(timer);
        }
    });
    app.set_send_running(true);
    app.set_send_stopping(false);
    refresh(app);
    launch(app, job, run);
}

fn publish_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A size as the status line says it.
fn bytes(n: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let n = n as f64;
    if n >= MB {
        format!("{:.1} MB", n / MB)
    } else {
        format!("{:.0} KB", (n / 1024.0).ceil())
    }
}

/// Part of a size against the whole, in the whole's unit: "48.2/121.6 MB".
fn part_of(done: u64, size: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    if size as f64 >= MB {
        format!("{:.1}/{:.1} MB", done as f64 / MB, size as f64 / MB)
    } else {
        format!(
            "{:.0}/{:.0} KB",
            (done as f64 / 1024.0).ceil(),
            (size as f64 / 1024.0).ceil()
        )
    }
}

/// The status line's words for the send going now, at length for the
/// Loupe's plate and short for the grid's header, and its bar.
fn refresh(app: &App) {
    let shown = HELD.with(|h| {
        let h = h.borrow();
        let c = h.current.as_ref()?;
        let n = c.sizes.len().max(1);
        let total: u64 = c.sizes.iter().sum();
        let before: u64 = c.sizes.iter().take(c.index).sum();
        let size = c.sizes.get(c.index).copied().unwrap_or(0);
        // The body holds the form's head and tail besides the file:
        // never more than the file is counted.
        let read = c.run.read().min(size);
        let fraction = if c.filing.is_some() {
            1.0
        } else if total > 0 {
            (before + read) as f32 / total as f32
        } else {
            c.index as f32 / n as f32
        };
        let (mut long, short) = match &c.filing {
            Some(album) => (
                tr!(
                    "{account}: filing into {album}...",
                    account = c.name,
                    album = album
                ),
                tr!("{account}: filing...", account = c.name),
            ),
            None => (
                if read > 0 {
                    tr!(
                        "{account}: {i}/{n} {file}, {part}",
                        account = c.name,
                        i = c.index + 1,
                        n = n,
                        file = c.file,
                        part = part_of(read, size)
                    )
                } else {
                    tr!(
                        "{account}: {i}/{n} {file}",
                        account = c.name,
                        i = c.index + 1,
                        n = n,
                        file = c.file
                    )
                },
                tr!(
                    "{account} {i}/{n}, {percent} %",
                    account = c.name,
                    i = c.index + 1,
                    n = n,
                    percent = (fraction.clamp(0.0, 1.0) * 100.0).floor() as u32
                ),
            ),
        };
        let waiting = h.waiting.len();
        if waiting > 0 {
            long.push_str(&tr!(" (+{n} set)" | " (+{n} sets)" % waiting));
        }
        Some((long, short, fraction.clamp(0.0, 1.0)))
    });
    if let Some((long, short, fraction)) = shown {
        app.set_send_progress(long.into());
        app.set_send_progress_short(short.into());
        app.set_send_fraction(fraction);
    }
}

/// A step the send's thread said: the card follows it.
fn stepped(app: &App, step: publish::Step) {
    HELD.with(|h| {
        if let Some(c) = h.borrow_mut().current.as_mut() {
            match step {
                publish::Step::Sending { index, name, .. } => {
                    c.index = index;
                    c.file = name;
                }
                publish::Step::Filing { album } => c.filing = Some(album),
            }
        }
    });
    refresh(app);
}

/// The send going now ended, as `line` says, `failed` in whole or in
/// part: said, and the next in line started. A window waiting to
/// close closes once nothing is left going.
fn finished(app: &App, line: String, failed: bool) {
    if let Some(c) = HELD.with(|h| h.borrow_mut().current.take()) {
        let seconds = c.started.elapsed().as_secs_f64();
        let total: u64 = c.sizes.iter().sum();
        let line = format!(
            "send to: {} ended after {seconds:.1} s ({} at {}/s on average): {line}",
            c.name,
            bytes(total),
            bytes((total as f64 / seconds.max(0.001)) as u64)
        );
        if failed {
            tracing::warn!("{line}");
        } else {
            tracing::info!("{line}");
        }
    }
    if failed {
        app.set_send_alert(line.as_str().into());
    }
    app.set_status(line.into());
    if HELD.with(|h| h.borrow().closing) {
        // Stopped to close: what was waiting goes nowhere.
        discard_waiting();
        tracing::info!("send to: stopped and filed; the window closes");
        let _ = slint::quit_event_loop();
        return;
    }
    start_next(app);
}

/// The jobs in line dropped, their scratch folders with them.
fn discard_waiting() {
    let dropped: Vec<Job> = HELD.with(|h| h.borrow_mut().waiting.drain(..).collect());
    for job in dropped {
        tracing::info!("send to: {} not sent, stopped", job.send.name);
        if let Some(dir) = &job.send.scratch {
            discard(dir);
        }
    }
}

/// Stop: the send going now ends, between files or in one, filing what
/// went, and those waiting are dropped.
fn stop(app: &App) {
    let going = HELD.with(|h| h.borrow().current.as_ref().map(|c| c.run.clone()));
    discard_waiting();
    if let Some(run) = going {
        HELD.with(|h| {
            if let Some(c) = h.borrow().current.as_ref() {
                tracing::info!(
                    "send to: {}: stop asked at file {} of {}",
                    c.name,
                    c.index + 1,
                    c.sizes.len()
                );
            }
        });
        run.stop();
        app.set_send_stopping(true);
        refresh(app);
    }
}

/// Whether a send is going or waiting.
pub(crate) fn busy() -> bool {
    HELD.with(|h| {
        let h = h.borrow();
        h.current.is_some() || !h.waiting.is_empty()
    })
}

/// The window asked to close: with a send going, it stays, and asks
/// whether to stop it; once told to, it closes when the send has
/// stopped and filed what went. Whether the window stays.
pub(crate) fn close_asked(app: &App) -> bool {
    if !busy() {
        return false;
    }
    if !HELD.with(|h| h.borrow().closing) {
        tracing::info!("send to: the window asked to close during a send; asking first");
        app.set_send_quit_asked(true);
    }
    true
}

/// Stop and quit, from the question the closing window asked.
fn quit_confirmed(app: &App) {
    app.set_send_quit_asked(false);
    if !busy() {
        let _ = slint::quit_event_loop();
        return;
    }
    tracing::info!("send to: stop and close chosen");
    HELD.with(|h| h.borrow_mut().closing = true);
    stop(app);
    app.set_status(tr!("stopping the send... the window closes once what went is filed").into());
    slint::Timer::single_shot(CLOSE_WAIT, || {
        if busy() {
            tracing::warn!(
                "send to: still going after {:.0} s; closing without it",
                CLOSE_WAIT.as_secs_f64()
            );
            let _ = slint::quit_event_loop();
        }
    });
}

/// The send run on a thread of its own, saying each step to the card,
/// and how it ended to the status line, and to the window's warning
/// when it failed in whole or in part.
#[cfg(not(test))]
fn launch(app: &App, job: Job, run: Arc<publish::Run>) {
    let weak = app.as_weak();
    let ended = app.as_weak();
    let work = move || {
        let Job {
            send,
            config,
            files,
        } = job;
        let name = send.name.as_str();
        let mut step = |s: publish::Step| {
            let _ = weak.upgrade_in_event_loop(move |app| stepped(&app, s));
        };
        let (line, failed) = match send.plugin.send(&config, &send.to, &files, &mut step, &run) {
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
        let _ = ended.upgrade_in_event_loop(move |app| finished(&app, line, failed));
    };
    if let Err(e) = std::thread::Builder::new().name("send".into()).spawn(work) {
        tracing::error!("send to: no thread to send on: {e}");
        finished(app, tr!("not sent: {why}", why = e), true);
    }
}

/// In a test, no network: the send is noted in `SENT`, and ends at
/// once, unless the test holds it going (`HOLD`) to look at the card.
#[cfg(test)]
fn launch(app: &App, job: Job, _run: Arc<publish::Run>) {
    let _ = &job.config;
    if let Some(dir) = &job.send.scratch {
        discard(dir);
    }
    SENT.with(|s| s.borrow_mut().push((job.send, job.files)));
    if !HOLD.with(|h| *h.borrow()) {
        finished(app, String::new(), false);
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
    on!(on_send_stop, |app| stop(&app));
    on!(on_send_quit_confirmed, |app| quit_confirmed(&app));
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

    /// Flickr: not ready before its authorization; a Connect that asks
    /// for one keeps the request token, opens the page and says what to
    /// do; the next, with the code, keeps the access token and takes
    /// the code out.
    #[test]
    fn flickr_is_authorized_through_the_browser() {
        let app = crate::testing::window(1);
        install(&app);
        let mut accounts = Accounts::default();
        let id = accounts.add(&publish::flickr::Flickr);
        hold(accounts);
        let set = |pairs: &[(&str, &str)]| {
            HELD.with(|h| {
                let mut h = h.borrow_mut();
                let c = &mut h.accounts.get_mut(&id).unwrap().config;
                for (k, v) in pairs {
                    c.insert(k.to_string(), v.to_string());
                }
            })
        };
        let config = || HELD.with(|h| h.borrow().accounts.get(&id).unwrap().config.clone());
        let s = Sheet {
            send: id.clone(),
            ..Sheet::default()
        };
        assert_eq!(
            problem(&s).as_deref(),
            Some("Flickr is not set up: API key is empty")
        );
        set(&[("api_key", "k"), ("api_secret", "s")]);
        assert_eq!(
            problem(&s).as_deref(),
            Some("Flickr is not set up: not authorized yet: Connect to authorize greycard")
        );

        listed(
            &app,
            &id,
            Ok(Connection {
                keep: vec![("request_token".into(), Some("RT".into()))],
                then: Then::Visit("https://flickr.test/authorize".into()),
            }),
        );
        assert_eq!(
            config().get("request_token").map(String::as_str),
            Some("RT")
        );
        assert!(
            app.get_send_line()
                .starts_with("authorize greycard in the browser")
        );
        assert!(!app.get_send_line_warn());
        assert_eq!(
            VISITED.with(|v| v.borrow_mut().drain(..).collect::<Vec<_>>()),
            ["https://flickr.test/authorize"]
        );

        set(&[("code", "123-456-789")]);
        listed(
            &app,
            &id,
            Ok(Connection {
                keep: vec![
                    ("access_token".into(), Some("AT".into())),
                    ("access_secret".into(), Some("AS".into())),
                    ("request_token".into(), None),
                    ("code".into(), None),
                ],
                then: Then::Listed(Vec::new()),
            }),
        );
        let c = config();
        assert_eq!(c.get("access_token").map(String::as_str), Some("AT"));
        assert!(!c.contains_key("code") && !c.contains_key("request_token"));
        assert_eq!(app.get_send_line(), "connected: 0 albums");
        assert_eq!(problem(&s), None);

        listed(
            &app,
            &id,
            Ok(Connection {
                keep: vec![("access_token".into(), None)],
                then: Then::Refused("Flickr refused the authorization".into()),
            }),
        );
        assert!(app.get_send_line_warn());
        assert!(problem(&s).is_some());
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

    /// Two jobs for a command account, of two files each: their sizes
    /// read from a scratch folder.
    fn two_jobs(dir: &Path) -> (Job, Job) {
        let mut accounts = Accounts::default();
        let id = accounts.add(&publish::command::Command);
        accounts.get_mut(&id).unwrap().name = "Uploader".into();
        accounts
            .get_mut(&id)
            .unwrap()
            .config
            .insert("command".into(), "up {file}".into());
        hold(accounts);
        let sheet = Sheet {
            send: id,
            ..Sheet::default()
        };
        let job = |names: [&str; 2]| Job {
            send: send_of(&sheet).unwrap(),
            config: Config::new(),
            files: names
                .iter()
                .map(|n| {
                    let p = dir.join(n);
                    std::fs::write(&p, vec![0u8; 3 * 1024 * 1024]).unwrap();
                    p
                })
                .collect(),
        };
        (job(["a.jpg", "b.jpg"]), job(["c.jpg", "d.jpg"]))
    }

    /// A send going has a card: its account, its file and its bytes,
    /// a bar over the set, and what waits behind it; Stop ends it and
    /// drops what waits; ended, the card goes, and a failure stays up
    /// as the warning.
    #[test]
    fn a_send_going_is_on_its_card_until_it_ends() {
        let app = crate::testing::window(1);
        install(&app);
        let dir = crate::testing::scratch_dir("send-status");
        std::fs::create_dir_all(&dir).unwrap();
        let (first, second) = two_jobs(&dir);
        HOLD.with(|h| *h.borrow_mut() = true);
        SENT.with(|s| s.borrow_mut().clear());
        enqueue(&app, first);
        enqueue(&app, second);
        assert!(app.get_send_running());
        assert_eq!(app.get_send_progress(), "Uploader: 1/2 a.jpg (+1 set)");
        assert_eq!(app.get_send_fraction(), 0.0);
        // Only the first has started.
        assert_eq!(SENT.with(|s| s.borrow().len()), 1);

        // The second file, half read.
        stepped(
            &app,
            publish::Step::Sending {
                index: 1,
                total: 2,
                name: "b.jpg".into(),
            },
        );
        let run = HELD.with(|h| h.borrow().current.as_ref().unwrap().run.clone());
        let given_up = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut r = publish::run::Counted::new(
            std::io::Read::take(std::io::repeat(0), 1536 * 1024),
            run.clone(),
            given_up,
        );
        std::io::copy(&mut r, &mut std::io::sink()).unwrap();
        refresh(&app);
        assert_eq!(
            app.get_send_progress(),
            "Uploader: 2/2 b.jpg, 1.5/3.0 MB (+1 set)"
        );
        assert_eq!(app.get_send_fraction(), 0.75);
        assert_eq!(app.get_send_progress_short(), "Uploader 2/2, 75 %");

        // Stop: the send asked to stop, the one waiting dropped.
        crate::testing::click_id(&app, "Viewport::send-stop-text");
        assert!(run.stopped());
        assert!(app.get_send_stopping());
        assert!(!busy() || HELD.with(|h| h.borrow().waiting.is_empty()));

        // It ends, having failed a file: the card goes, the warning
        // stays.
        finished(&app, "1 file sent to Uploader; 1 failed".into(), true);
        assert!(!app.get_send_running());
        assert!(!busy());
        assert_eq!(app.get_send_alert(), "1 file sent to Uploader; 1 failed");
        assert_eq!(SENT.with(|s| s.borrow().len()), 1, "the second never went");
        HOLD.with(|h| *h.borrow_mut() = false);
        hold(Accounts::default());
        greycard_core::testing::remove_dir_retry(&dir);
    }

    /// The window closing with a send going stays up and asks; Keep
    /// sending leaves it be; Stop and close stops the send, and the
    /// window waits for it to end.
    #[test]
    fn closing_with_a_send_going_asks_first() {
        let app = crate::testing::window(1);
        install(&app);
        assert!(!close_asked(&app), "nothing going: it closes");
        let dir = crate::testing::scratch_dir("send-close");
        std::fs::create_dir_all(&dir).unwrap();
        let (first, _) = two_jobs(&dir);
        HOLD.with(|h| *h.borrow_mut() = true);
        enqueue(&app, first);
        assert!(close_asked(&app));
        assert!(app.get_send_quit_asked());
        crate::testing::click_id(&app, "App::send-keep-button");
        assert!(!app.get_send_quit_asked());
        let run = HELD.with(|h| h.borrow().current.as_ref().unwrap().run.clone());
        assert!(!run.stopped(), "kept going");

        assert!(close_asked(&app));
        crate::testing::click_id(&app, "App::send-quit-button");
        assert!(!app.get_send_quit_asked());
        assert!(run.stopped());
        assert!(HELD.with(|h| h.borrow().closing));
        // Asked again while it stops: no second question.
        assert!(close_asked(&app));
        assert!(!app.get_send_quit_asked());
        finished(&app, "1 file sent to Uploader; stopped".into(), false);
        assert!(!busy());
        HELD.with(|h| h.borrow_mut().closing = false);
        HOLD.with(|h| *h.borrow_mut() = false);
        hold(Accounts::default());
        greycard_core::testing::remove_dir_retry(&dir);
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
        // 4b: a Flickr account, its authorization asked.
        let flickr = HELD.with(|h| {
            let mut h = h.borrow_mut();
            let id = h.accounts.add(&publish::flickr::Flickr);
            h.accounts.get_mut(&id).unwrap().config.extend([
                ("api_key".to_string(), "0f3c9a2e5b7d4e1f".to_string()),
                ("api_secret".to_string(), "9a8b7c6d".to_string()),
            ]);
            h.accounts.accounts.len() - 1
        });
        show(&app);
        config_selected(&app, flickr as i32);
        visit(&app, "flickr", "https://flickr.test/".into());
        save(&app, &format!("{out}/4b-accounts-flickr.png"));
        // 5: a send that failed, over the window.
        app.set_send_config_open(false);
        app.set_export_open(false);
        app.set_send_alert(
            "not sent to Immich (home NAS): http://nas.local:2283 cannot be reached: \
             connection refused"
                .into(),
        );
        save(&app, &format!("{out}/5-send-failed.png"));
        // 6: a send going, on the status line after its words.
        app.set_send_alert("".into());
        app.set_status("2 frames exported".into());
        app.set_send_running(true);
        app.set_send_progress(
            "Immich (home NAS): 3/12 IMG_0003.tif, 48.2/121.6 MB (+1 set)".into(),
        );
        app.set_send_progress_short("Immich (home NAS) 3/12, 21 %".into());
        app.set_send_fraction(0.21);
        save(&app, &format!("{out}/6-send-status.png"));
        // 6b: the same in the grid.
        app.set_grid_open(true);
        save(&app, &format!("{out}/6b-send-status-grid.png"));
        app.set_grid_open(false);
        // 7: the window closing with it going.
        app.set_send_quit_asked(true);
        save(&app, &format!("{out}/7-send-close.png"));
    }
}
