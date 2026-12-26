//! Edit in another editor, as Lightroom hands a frame to one: the
//! command that gives an exported file to an app on the
//! Settings sheet's list, the name the sheet shows for that app, and the
//! stamp a written file is watched by. Nothing here starts a process
//! or needs a window; the window's side is `panel::edit_in`.
//!
//! Nothing goes through a shell: on a Mac `open -a App file`, on
//! Windows the program with the file as its argument, and elsewhere
//! the chosen executable, or a desktop entry through `gio launch`.
//!
//! An app takes either the frame rendered as a TIFF or the raw itself
//! ([`Takes`]): a raw-first tool (PureRAW, Photo AI) develops the raw
//! and writes a file of its own beside it. Either way the files go to
//! the app as arguments, as many to a launch as a command line safely
//! holds ([`launches`]), after or among arguments of the user's
//! ([`split_args`]): words as typed, `{file}` standing for the files,
//! and nothing else read in them.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// What goes after a frame's name in the name of the TIFF Edit in writes.
pub const SUFFIX: &str = "-edit";

/// What an app on the Edit in list is handed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Takes {
    /// The frame rendered with its edit, a 16-bit TIFF beside it.
    #[default]
    Tiff,
    /// The raw itself, for a tool that develops raws.
    Raw,
}

impl Takes {
    /// The word the settings file and the Settings sheet use.
    pub fn key(self) -> &'static str {
        match self {
            Takes::Tiff => "tiff",
            Takes::Raw => "raw",
        }
    }

    /// A word from the settings file or the sheet; none for one this
    /// build does not know.
    pub fn from_key(word: &str) -> Option<Takes> {
        match word.trim().to_ascii_lowercase().as_str() {
            "tiff" => Some(Takes::Tiff),
            "raw" => Some(Takes::Raw),
            _ => None,
        }
    }
}

/// An app on the Edit in list as the settings keep it: its path, what
/// it is handed, the name the user gave it, and the arguments the user
/// typed for it, none for none; for a raw app, whether it corrects the
/// lens, on unless said otherwise; and what the file says of it that
/// this build does not know, written back as it was.
///
/// A raw tool's file does not say whether it corrected the lens (eight
/// PureRAW 6 DNGs, made with the corrections on and off, differ only in
/// their date and digests), so the user says it of the app: PureRAW
/// corrects by default, hence on. What a result starts from follows it.
///
/// A TIFF app with none of it is written as its path alone, the form
/// every earlier build wrote and reads, so a file with only such apps
/// reads the same in a build from before them. Any other app is written
/// as an object, `{"path": ..., "takes": "raw", "name": ..., "args":
/// ..., "corrects_lens": false}` with only what it has, which such a build leaves out of its
/// list, with a word in the log, and out of the file at its next save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditInApp {
    pub path: String,
    pub takes: Takes,
    pub name: Option<String>,
    pub args: Option<String>,
    pub corrects_lens: bool,
    /// The keys of its object this build does not know, or whose value
    /// it does not (a `takes` of a later build's): kept for the build
    /// that does.
    pub other: serde_json::Map<String, serde_json::Value>,
}

impl Default for EditInApp {
    fn default() -> EditInApp {
        EditInApp {
            path: String::new(),
            takes: Takes::Tiff,
            name: None,
            args: None,
            corrects_lens: true,
            other: serde_json::Map::new(),
        }
    }
}

impl EditInApp {
    pub fn tiff(path: impl Into<String>) -> EditInApp {
        EditInApp {
            path: path.into(),
            ..EditInApp::default()
        }
    }

    /// One entry of the settings file's list, leniently: a path is a
    /// TIFF app; an object with a path is an app taking what its
    /// `takes` says, a word this build does not know being a TIFF for
    /// as long as this build has it, said in the log, with its `name`
    /// and `args` when they are text that is not blank; anything else,
    /// or an empty path, none.
    pub fn from_value(v: serde_json::Value) -> Option<EditInApp> {
        use serde_json::Value;
        match v {
            Value::String(s) if !s.is_empty() => Some(EditInApp::tiff(s)),
            Value::Object(mut other) => {
                let path = match other.remove("path") {
                    Some(Value::String(p)) if !p.is_empty() => p,
                    _ => return None,
                };
                let takes = other
                    .get("takes")
                    .and_then(Value::as_str)
                    .and_then(Takes::from_key);
                if takes.is_some() {
                    other.remove("takes");
                } else if let Some(w) = other.get("takes") {
                    tracing::warn!("settings: edit_in: {path} takes {w}, unknown; a TIFF here");
                }
                let mut text = |key: &str| match other.remove(key) {
                    Some(Value::String(t)) => filled(&t),
                    Some(odd) => {
                        other.insert(key.to_string(), odd);
                        None
                    }
                    None => None,
                };
                let (name, args) = (text("name"), text("args"));
                let corrects_lens = match other.get("corrects_lens") {
                    Some(Value::Bool(b)) => {
                        let b = *b;
                        other.remove("corrects_lens");
                        b
                    }
                    Some(odd) => {
                        tracing::warn!(
                            "settings: edit_in: {path} corrects_lens is {odd}; taken as on"
                        );
                        true
                    }
                    None => true,
                };
                Some(EditInApp {
                    path,
                    takes: takes.unwrap_or_default(),
                    name,
                    args,
                    corrects_lens,
                    other,
                })
            }
            _ => None,
        }
    }

    /// Whether it is written as its path alone.
    fn plain(&self) -> bool {
        self.takes == Takes::Tiff
            && self.corrects_lens
            && self.name.is_none()
            && self.args.is_none()
            && self.other.is_empty()
    }
}

/// `text` trimmed, none when nothing is left: a name or arguments as
/// typed, kept only when they say something.
pub fn filled(text: &str) -> Option<String> {
    let t = text.trim();
    (!t.is_empty()).then(|| t.to_string())
}

impl serde::Serialize for EditInApp {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        if self.plain() {
            return s.serialize_str(&self.path);
        }
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("path", &self.path)?;
        if self.takes != Takes::Tiff {
            m.serialize_entry("takes", self.takes.key())?;
        }
        if let Some(name) = &self.name {
            m.serialize_entry("name", name)?;
        }
        if let Some(args) = &self.args {
            m.serialize_entry("args", args)?;
        }
        // Written only off.
        if !self.corrects_lens {
            m.serialize_entry("corrects_lens", &false)?;
        }
        let ours = |key: &str| match key {
            "path" => true,
            "takes" => self.takes != Takes::Tiff,
            "name" => self.name.is_some(),
            "args" => self.args.is_some(),
            "corrects_lens" => !self.corrects_lens,
            _ => false,
        };
        for (key, value) in self.other.iter().filter(|(key, _)| !ours(key)) {
            m.serialize_entry(key, value)?;
        }
        m.end()
    }
}

/// What stands for the files in an app's arguments.
pub const FILE: &str = "{file}";

/// An app's arguments as typed, in words: split at white space, with a
/// pair of double quotes holding spaces in one word (and `""` an empty
/// word), the quotes themselves left out. Nothing else is read: no
/// escape, no variable, no wildcard, no redirection, and no shell ever
/// sees them. A quote left open runs to the end.
pub fn split_args(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

/// The platform a command is built for: this one at run time, any of
/// them in a test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
    Linux,
}

impl Platform {
    /// The platform this build runs on.
    pub fn this() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::Mac
        } else if cfg!(windows) {
            Platform::Windows
        } else {
            Platform::Linux
        }
    }
}

/// A command as it is started: the program and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
}

impl Launch {
    pub fn command(&self) -> std::process::Command {
        let mut cmd = std::process::Command::new(&self.program);
        cmd.args(&self.args);
        cmd
    }
}

/// `path`'s extension, lowercase.
fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Whether `app` is a desktop entry, which is launched rather than run.
pub fn is_desktop_entry(app: &Path) -> bool {
    extension(app) == "desktop"
}

/// The command that opens `file` in `app` on `platform`. A Mac's
/// application bundle goes through `open -a`, anything else chosen
/// there is run as a program; Windows runs the program; elsewhere a
/// desktop entry goes through `gio launch` and anything else is run.
/// The file is made absolute first, since the app starts in a folder
/// of its own.
pub fn launch(app: &Path, file: &Path, platform: Platform) -> Launch {
    launch_with(app, &[], file, platform)
}

/// [`launch`] with the app's arguments `args`, as [`launches_with`]
/// places them.
pub fn launch_with(app: &Path, args: &[String], file: &Path, platform: Platform) -> Launch {
    launches_with(app, args, &[file], platform)
        .pop()
        .expect("one file is one launch")
}

/// How many bytes of arguments one launch carries at most. Windows
/// takes a command line of 32,767 characters; this leaves room for the
/// program, the quoting, and a path in UTF-16 longer than in bytes.
/// Linux and macOS take far more.
pub const LAUNCH_BYTES: usize = 24_000;

/// The commands that open `files` in `app` on `platform`, in order:
/// as [`launch`] builds one, with every file that fits in
/// [`LAUNCH_BYTES`] on its command line, and as many launches as the
/// files need. A file too long for a launch of its own still gets one.
/// None for no files.
pub fn launches(app: &Path, files: &[&Path], platform: Platform) -> Vec<Launch> {
    launches_with(app, &[], files, platform)
}

/// One word of a launch: as typed, or one that stands for the files,
/// given once for each with every `{file}` in it the file's path.
enum Word {
    Fixed(OsString),
    Files(String),
}

impl Word {
    fn of(arg: &str) -> Word {
        if arg.contains(FILE) {
            Word::Files(arg.to_string())
        } else {
            Word::Fixed(arg.into())
        }
    }

    /// The bytes this word costs a launch for one file of `len` bytes,
    /// its quoting counted.
    fn cost(&self, len: usize) -> usize {
        match self {
            Word::Fixed(a) => a.len() + 3,
            Word::Files(t) => {
                t.len() - FILE.len() * t.matches(FILE).count() + len * t.matches(FILE).count() + 3
            }
        }
    }
}

/// [`launches`] with the app's arguments `args` ([`split_args`]): each
/// word given as typed, and a word holding `{file}` given once for each
/// file with the file's path in its place (`{file}` alone is the files,
/// one argument each; `--in={file}` is `--in=` before each). With no
/// `{file}`, the files follow the arguments. On a Mac an application
/// bundle is opened with `open -a`: the files go to `open`, before the
/// arguments, which follow `--args`, and again where `{file}` places
/// them, since `open` passes what follows `--args` only to an app it
/// starts: one running already has the files from `open` alone. A desktop entry takes no arguments of the user's
/// (`gio launch` passes none): they are left out, said in the log.
pub fn launches_with(
    app: &Path,
    args: &[String],
    files: &[&Path],
    platform: Platform,
) -> Vec<Launch> {
    runs_with(app, args, files, platform)
        .into_iter()
        .map(|(launch, _)| launch)
        .collect()
}

/// [`launches_with`], each launch beside how many of `files` it
/// carries: the first so many, then the next, in order.
pub fn runs_with(
    app: &Path,
    args: &[String],
    files: &[&Path],
    platform: Platform,
) -> Vec<(Launch, usize)> {
    let bundle = platform == Platform::Mac && extension(app) == "app";
    let entry = platform == Platform::Linux && is_desktop_entry(app);
    let (program, mut words): (PathBuf, Vec<Word>) = if bundle {
        ("open".into(), vec![Word::of("-a"), Word::Fixed(app.into())])
    } else if entry {
        (
            "gio".into(),
            vec![Word::of("launch"), Word::Fixed(app.into())],
        )
    } else {
        (app.to_path_buf(), Vec::new())
    };
    let theirs: Vec<Word> = if entry {
        if !args.is_empty() {
            tracing::warn!(
                "edit in: {} is a desktop entry, which takes no arguments; its own left out",
                app.display()
            );
        }
        Vec::new()
    } else {
        args.iter().map(|a| Word::of(a)).collect()
    };
    let placed = theirs.iter().any(|w| matches!(w, Word::Files(_)));
    if bundle {
        words.push(Word::Files(FILE.into()));
        if !theirs.is_empty() {
            words.push(Word::of("--args"));
        }
        words.extend(theirs);
    } else {
        words.extend(theirs);
        if !placed {
            words.push(Word::Files(FILE.into()));
        }
    }
    let base = program.as_os_str().len()
        + words
            .iter()
            .filter(|w| matches!(w, Word::Fixed(_)))
            .map(|w| w.cost(0))
            .sum::<usize>();
    let per_file = |len: usize| {
        words
            .iter()
            .filter(|w| matches!(w, Word::Files(_)))
            .map(|w| w.cost(len))
            .sum::<usize>()
    };
    let paths: Vec<OsString> = files
        .iter()
        .map(|f| {
            std::path::absolute(f)
                .unwrap_or_else(|_| f.to_path_buf())
                .into()
        })
        .collect();
    // The files in runs, each run as many as fit in one launch.
    let mut runs: Vec<Vec<&OsString>> = Vec::new();
    let mut used = usize::MAX;
    for path in &paths {
        let cost = per_file(path.len());
        if used.saturating_add(cost) > LAUNCH_BYTES {
            runs.push(Vec::new());
            used = base;
        }
        used += cost;
        runs.last_mut().expect("pushed above").push(path);
    }
    runs.into_iter()
        .map(|run| {
            let mut out: Vec<OsString> = Vec::new();
            for w in &words {
                match w {
                    Word::Fixed(a) => out.push(a.clone()),
                    Word::Files(t) => {
                        for p in &run {
                            let mut parts = t.split(FILE);
                            let mut arg = OsString::from(parts.next().unwrap_or_default());
                            for rest in parts {
                                arg.push(p);
                                arg.push(rest);
                            }
                            out.push(arg);
                        }
                    }
                }
            }
            let launch = Launch {
                program: program.clone(),
                args: out,
            };
            (launch, run.len())
        })
        .collect()
}

/// What a desktop entry falls back on when `gio` is not installed:
/// `xdg-open` on the file, which opens it in the desktop's own choice
/// of app for the format rather than the one chosen.
pub fn fallback(file: &Path) -> Launch {
    let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    Launch {
        program: "xdg-open".into(),
        args: vec![file.into()],
    }
}

/// The `Name` of a desktop entry's `[Desktop Entry]` group, the
/// untranslated one.
pub fn desktop_name(text: &str) -> Option<String> {
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if in_entry
            && let Some(name) = line.strip_prefix("Name")
            && let Some(name) = name.trim_start().strip_prefix('=')
        {
            let name = name.trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
    }
    None
}

/// Whether `a` and `b` are the same app: the same file once both
/// resolve, links and `..` followed, else the same path as written.
pub fn same_app(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// The name the Settings sheet shows for `app`: a desktop entry's own
/// name when `entry` holds its text, else the file's name without an
/// app's extension (`Photoshop.app`, `Topaz.exe`, `gimp.desktop`).
pub fn app_name(app: &Path, entry: Option<&str>) -> String {
    if let Some(name) = entry.and_then(desktop_name) {
        return name;
    }
    let stem = || {
        app.file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    match extension(app).as_str() {
        "app" | "exe" | "desktop" | "appimage" => stem(),
        _ => app
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| app.display().to_string()),
    }
}

/// The words of `text` in lowercase letters, up to a version: `DxO
/// PureRAW 6.9` is `dxo` and `pureraw`, and so is `DxO.PureRAWv6`.
fn app_words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take_while(|w| !w.starts_with(|c: char| c.is_ascii_digit()))
        .map(|word| {
            let bare = word.trim_end_matches(|c: char| c.is_ascii_digit());
            // A version run into the name, or alone: PureRAWv6, v6.
            let bare = match bare.strip_suffix(['v', 'V']) {
                Some(b) if bare.len() < word.len() => b,
                _ => bare,
            };
            bare.to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// What the app at `path` says it is called, beside its file's name: on
/// Windows, the product and the description its executable carries
/// (`Evoto` and `Evoto Photo Editor` of `Evoto Photo Editor.exe`, `DxO
/// FilmPack 7` of `dfpv7.exe`); elsewhere a desktop entry's own name.
/// Never its window's title, which comes late, in the user's language,
/// and with a document in it. Reads the disk.
pub fn own_names(path: &Path) -> Vec<String> {
    #[cfg(windows)]
    let mut names = version_names(path);
    #[cfg(not(windows))]
    let mut names: Vec<String> = match is_desktop_entry(path) {
        true => std::fs::read_to_string(path)
            .ok()
            .and_then(|text| desktop_name(&text))
            .into_iter()
            .collect(),
        false => Vec::new(),
    };
    names.extend(path.file_stem().map(|s| s.to_string_lossy().into_owned()));
    names
}

/// The `ProductName` and `FileDescription` of an executable's version
/// resource, in each language it has them in; none for a file without.
#[cfg(windows)]
fn version_names(path: &Path) -> Vec<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };
    /// The most a version resource is read.
    const MOST: u32 = 1 << 20;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut ignored = 0u32;
    // SAFETY: `wide` ends in a nul, and the handle is an out parameter.
    let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), &mut ignored) };
    if size == 0 || size > MOST {
        return Vec::new();
    }
    // In words of four bytes, as the block wants to be aligned.
    let mut block = vec![0u32; size.div_ceil(4) as usize];
    // SAFETY: `block` holds `size` bytes at least.
    let read = unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, block.as_mut_ptr().cast()) };
    if read == 0 {
        return Vec::new();
    }
    // A value of the block: its units of two bytes, as `len` counts them
    // for a string, or as `words` does for the table of languages.
    let value = |key: &str, words: bool| -> Vec<u16> {
        let key: Vec<u16> = key.encode_utf16().chain([0]).collect();
        let mut at: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        // SAFETY: the block is a version resource as the call above made
        // it, and the key ends in a nul.
        let found =
            unsafe { VerQueryValueW(block.as_ptr().cast(), key.as_ptr(), &mut at, &mut len) };
        let units = match words {
            true => len as usize / 2,
            false => len as usize,
        };
        let start = block.as_ptr() as usize;
        let whole = start..start + block.len() * 4;
        let first = at as usize;
        if found == 0
            || at.is_null()
            || !first.is_multiple_of(2)
            || !whole.contains(&first)
            || units > (whole.end - first) / 2
        {
            return Vec::new();
        }
        // SAFETY: `units` aligned units, all within `block`, which lives
        // past the copy.
        unsafe { std::slice::from_raw_parts(at.cast::<u16>(), units) }.to_vec()
    };
    let languages = value(r"\VarFileInfo\Translation", true);
    let mut names: Vec<String> = Vec::new();
    for pair in languages.as_chunks::<2>().0.iter().take(16) {
        for what in ["ProductName", "FileDescription"] {
            let key = format!(r"\StringFileInfo\{:04x}{:04x}\{what}", pair[0], pair[1]);
            let text = String::from_utf16_lossy(&value(&key, false));
            let text = text.trim_end_matches('\0').trim();
            if !text.is_empty() && !names.iter().any(|n| n == text) {
                names.push(text.to_string());
            }
        }
    }
    names
}

/// Whether a file's `Software` names the app that goes by one of `names`
/// ([`own_names`], and last the name the user gave it): the same words, case,
/// spacing, and version aside, or one's within the other's, `PureRAWv6`
/// being in `DxO PureRAW 6.9` and not `Photo` in `Topaz Photo AI`, too
/// short a word to tell one app from another.
pub fn software_names(software: &str, names: &[String]) -> bool {
    const TELLS: usize = 6;
    let says = app_words(software).concat();
    names.iter().any(|name| {
        let name = app_words(name).concat();
        let (short, long) = match name.chars().count() < says.chars().count() {
            true => (&name, &says),
            false => (&says, &name),
        };
        !short.is_empty()
            && (short == long || (short.chars().count() >= TELLS && long.contains(short.as_str())))
    })
}

/// Whether a file's `Software` says nothing of what wrote it: none, or
/// libtiff's own words, which a program that gives none leaves there
/// (Evoto 8's TIFFs: `LIBTIFF, Version 4.6.0`).
pub fn software_is_silent(software: Option<&str>) -> bool {
    software.is_none_or(|s| {
        let s = s.trim();
        s.is_empty()
            || s.get(..7)
                .is_some_and(|w| w.eq_ignore_ascii_case("libtiff"))
    })
}

/// Whether what a file is named past its raw's stem (`-1-Evoto_(2)` of
/// `IMG_0001-1-Evoto_(2).tif`) names the app that goes by one of `names`:
/// one of them whole, as words of it in a row, three letters at least,
/// or its first word, when that has five (`Evoto` of `Evoto AI`; not the
/// `DxO` of `DxO PureRAW 6`).
pub fn rest_names(rest: &str, names: &[String]) -> bool {
    const TELLS: usize = 3;
    const FIRST_TELLS: usize = 5;
    let words: Vec<String> = rest
        .split(|c: char| !c.is_alphanumeric())
        .flat_map(app_words)
        .collect();
    names.iter().any(|name| {
        let named = app_words(name);
        if named
            .first()
            .is_some_and(|w| w.chars().count() >= FIRST_TELLS && words.contains(w))
        {
            return true;
        }
        let name = named.concat();
        name.chars().count() >= TELLS
            && (0..words.len()).any(|from| {
                let mut left = name.as_str();
                for word in &words[from..] {
                    match left.strip_prefix(word.as_str()) {
                        Some("") => return true,
                        Some(more) => left = more,
                        None => return false,
                    }
                }
                false
            })
    })
}

/// The folder the chooser for the app opens on: where the platform
/// keeps its apps.
pub fn apps_folder(platform: Platform) -> PathBuf {
    match platform {
        Platform::Mac => PathBuf::from("/Applications"),
        Platform::Windows => std::env::var_os("ProgramFiles")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Program Files")),
        Platform::Linux => PathBuf::from("/usr/share/applications"),
    }
}

/// What a watched file is told apart by: when it was last written and
/// its size. A save in another editor moves one or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub modified: Option<SystemTime>,
    pub size: u64,
}

/// `path`'s stamp, none while it is not there.
pub fn stamp_of(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some(Stamp {
        modified: m.modified().ok(),
        size: m.len(),
    })
}

/// A watched file's stamps, looked at once a tick: a new one is taken
/// only once it has held across two looks, so a writer still at work
/// on the file is waited for rather than read at every look.
#[derive(Debug, Clone, Default)]
pub struct Settle {
    /// The stamp last taken, or the file's as it was handed over.
    taken: Option<Stamp>,
    /// A new stamp seen once, waiting for the next look to agree.
    seen: Option<Stamp>,
}

impl Settle {
    pub fn from(taken: Option<Stamp>) -> Settle {
        Settle { taken, seen: None }
    }

    /// The stamp last taken, or the file's as it was handed over.
    pub fn taken(&self) -> Option<Stamp> {
        self.taken
    }

    /// The file's stamp now, none while it is not there: true when a
    /// new one has held since the last look, and is taken.
    pub fn look(&mut self, now: Option<Stamp>) -> bool {
        match now {
            Some(now) if Some(now) != self.taken => {
                if self.seen == Some(now) {
                    self.taken = Some(now);
                    self.seen = None;
                    true
                } else {
                    self.seen = Some(now);
                    false
                }
            }
            _ => {
                self.seen = None;
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(l: &Launch) -> Vec<String> {
        l.args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_launch_is_built_per_platform() {
        let file = Path::new("/p/IMG_0001-edit.tif");
        // Handed over absolute, which on Windows puts the current
        // drive before a rooted path.
        let handed = std::path::absolute(file).unwrap();
        let handed = handed.to_str().unwrap();
        let mac = launch(
            Path::new("/Applications/Photoshop.app"),
            file,
            Platform::Mac,
        );
        assert_eq!(mac.program, Path::new("open"));
        assert_eq!(args(&mac), ["-a", "/Applications/Photoshop.app", handed]);
        // A plain program chosen on a Mac is run.
        let tool = launch(Path::new("/usr/local/bin/tool"), file, Platform::Mac);
        assert_eq!(tool.program, Path::new("/usr/local/bin/tool"));
        assert_eq!(args(&tool), [handed]);

        let exe = Path::new(r"C:\Program Files\Topaz\Topaz.exe");
        let win = launch(exe, file, Platform::Windows);
        assert_eq!(win.program, exe);
        assert_eq!(win.args.len(), 1);

        let entry = Path::new("/usr/share/applications/gimp.desktop");
        let gio = launch(entry, file, Platform::Linux);
        assert_eq!(gio.program, Path::new("gio"));
        assert_eq!(
            args(&gio),
            ["launch", "/usr/share/applications/gimp.desktop", handed]
        );
        let run = launch(Path::new("/usr/bin/gimp"), file, Platform::Linux);
        assert_eq!(run.program, Path::new("/usr/bin/gimp"));
        assert_eq!(args(&run), [handed]);
        let back = fallback(file);
        assert_eq!(back.program, Path::new("xdg-open"));
        assert_eq!(args(&back), [handed]);
    }

    /// Several files go to one launch, as many as the command line
    /// holds, then to another; the head of the command (`open -a App`,
    /// `gio launch entry`) begins each one.
    #[test]
    fn several_files_are_split_into_launches_that_fit() {
        let dir = std::path::absolute("/photos").unwrap();
        let names: Vec<PathBuf> = (0..2000)
            .map(|i| dir.join(format!("IMG_{i:04}.CR3")))
            .collect();
        let files: Vec<&Path> = names.iter().map(PathBuf::as_path).collect();
        for (app, platform, head) in [
            ("/usr/bin/pureraw", Platform::Linux, 0),
            (
                "/usr/share/applications/pureraw.desktop",
                Platform::Linux,
                2,
            ),
            ("/Applications/DxO PureRAW 6.app", Platform::Mac, 2),
            (r"C:\Program Files\DxO\PureRAW.exe", Platform::Windows, 0),
        ] {
            let runs = launches(Path::new(app), &files, platform);
            assert!(runs.len() > 1, "{app}: 2000 files split");
            let mut handed = Vec::new();
            for run in &runs {
                let bytes: usize = run.program.as_os_str().len()
                    + run.args.iter().map(|a| a.len() + 3).sum::<usize>();
                assert!(bytes <= LAUNCH_BYTES, "{app}: {bytes}");
                assert_eq!(run.program, runs[0].program);
                assert_eq!(run.args[..head], runs[0].args[..head]);
                handed.extend(run.args[head..].iter().cloned());
            }
            let all: Vec<OsString> = names.iter().map(|p| p.clone().into()).collect();
            assert_eq!(handed, all, "{app}: every file once, in order");
        }
        assert!(launches(Path::new("/usr/bin/x"), &[], Platform::Linux).is_empty());
        let one = launches(Path::new("/usr/bin/x"), &files[..3], Platform::Linux);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].args.len(), 3);
    }

    /// A TIFF app is written as its path, as every earlier build wrote
    /// it; a raw app as an object; both read back as they were, and a
    /// word this build does not know reads as a TIFF app.
    #[test]
    fn an_app_is_written_as_its_path_or_an_object() {
        let tiff = EditInApp::tiff("/usr/bin/gimp");
        let raw = EditInApp {
            path: "/opt/pureraw".into(),
            takes: Takes::Raw,
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_value(&tiff).unwrap(),
            serde_json::json!("/usr/bin/gimp")
        );
        let written = serde_json::to_value(&raw).unwrap();
        assert_eq!(
            written,
            serde_json::json!({"path": "/opt/pureraw", "takes": "raw"})
        );
        assert_eq!(EditInApp::from_value(written), Some(raw));
        assert_eq!(
            EditInApp::from_value(serde_json::json!("/usr/bin/gimp")),
            Some(tiff)
        );
        assert_eq!(
            EditInApp::from_value(serde_json::json!({"path": "/x"})),
            Some(EditInApp::tiff("/x"))
        );
        for nothing in [
            serde_json::json!(""),
            serde_json::json!(3),
            serde_json::json!({"takes": "raw"}),
            serde_json::json!({"path": "", "takes": "raw"}),
            serde_json::json!({"path": 3}),
        ] {
            assert_eq!(EditInApp::from_value(nothing.clone()), None, "{nothing}");
        }
    }

    /// A name or arguments make an app an object, with only what it
    /// has; blank ones are none, and a TIFF app with neither is its path.
    #[test]
    fn a_name_and_arguments_are_written_when_given() {
        let app = EditInApp {
            path: "/opt/pureraw".into(),
            name: Some("DxO PureRAW 6".into()),
            args: Some("--batch {file}".into()),
            ..EditInApp::default()
        };
        let written = serde_json::to_value(&app).unwrap();
        assert_eq!(
            written,
            serde_json::json!({"path": "/opt/pureraw", "name": "DxO PureRAW 6", "args": "--batch {file}"})
        );
        assert_eq!(EditInApp::from_value(written), Some(app));
        assert_eq!(
            EditInApp::from_value(serde_json::json!({"path": "/x", "name": "  "})),
            Some(EditInApp::tiff("/x"))
        );
        assert_eq!(filled("  a b "), Some("a b".into()));
        // A raw app that does not correct the lens says so; on is not
        // written. Kept for an app that is a TIFF one for now.
        let off = EditInApp {
            path: "/opt/pureraw".into(),
            takes: Takes::Raw,
            corrects_lens: false,
            ..EditInApp::default()
        };
        let written = serde_json::to_value(&off).unwrap();
        assert_eq!(
            written,
            serde_json::json!({"path": "/opt/pureraw", "takes": "raw", "corrects_lens": false})
        );
        assert_eq!(EditInApp::from_value(written), Some(off));
        let on = serde_json::json!({"path": "/x", "takes": "raw"});
        assert!(EditInApp::from_value(on).unwrap().corrects_lens);
        let odd = serde_json::json!({"path": "/x", "takes": "raw", "corrects_lens": "no"});
        assert!(EditInApp::from_value(odd).unwrap().corrects_lens);
        assert_eq!(filled(" \t"), None);
    }

    /// What a later build says of an app is written back as it was, a
    /// `takes` this build does not know among it, and never as a bare
    /// path; what the user sets here replaces it.
    #[test]
    fn what_a_later_build_says_of_an_app_is_written_back() {
        for later in [
            serde_json::json!({"path": "/x", "takes": "psd"}),
            serde_json::json!({"path": "/x", "takes": {"as": "layers"}}),
            serde_json::json!({"path": "/x", "corrects_lens": "by half"}),
            serde_json::json!({"path": "/x", "takes": "raw", "name": "X", "icon": [1, 2]}),
            serde_json::json!({"path": "/x", "name": 3, "args": ["a"]}),
        ] {
            let read = EditInApp::from_value(later.clone()).unwrap();
            assert_eq!(serde_json::to_value(&read).unwrap(), later);
        }
        let mut app =
            EditInApp::from_value(serde_json::json!({"path": "/x", "takes": "psd", "z": 1}))
                .unwrap();
        assert_eq!(app.takes, Takes::Tiff);
        app.takes = Takes::Raw;
        assert_eq!(
            serde_json::to_value(&app).unwrap(),
            serde_json::json!({"path": "/x", "takes": "raw", "z": 1})
        );
    }

    /// Words split at spaces, double quotes holding spaces in one, the
    /// quotes left out; nothing else is read.
    #[test]
    fn arguments_are_split_as_typed_and_nothing_more() {
        let words = |t: &str| split_args(t);
        assert_eq!(words(""), Vec::<String>::new());
        assert_eq!(words("  -a   b "), ["-a", "b"]);
        assert_eq!(
            words(r#"--preset "My Preset" {file}"#),
            ["--preset", "My Preset", "{file}"]
        );
        assert_eq!(
            words(r#"--out="C:\\Out Dir" x"#),
            [r"--out=C:\\Out Dir", "x"]
        );
        assert_eq!(words(r#"a "" b"#), ["a", "", "b"]);
        assert_eq!(
            words(r#"a "b c"#),
            ["a", "b c"],
            "an open quote runs to the end"
        );
        assert_eq!(
            words("$HOME %TEMP% `x` ; | > *"),
            ["$HOME", "%TEMP%", "`x`", ";", "|", ">", "*"]
        );
    }

    /// The user's arguments: before the files, or with the files where
    /// `{file}` stands, once per file; on a Mac bundle after `--args`;
    /// never for a desktop entry.
    #[test]
    fn arguments_place_the_files_as_typed() {
        let a = std::path::absolute("/p/a.CR3").unwrap();
        let b = std::path::absolute("/p/b.CR3").unwrap();
        let (sa, sb) = (a.to_str().unwrap(), b.to_str().unwrap());
        let files = [a.as_path(), b.as_path()];
        let run = |app: &str, args: &str, platform| {
            let l = launches_with(Path::new(app), &split_args(args), &files, platform);
            assert_eq!(l.len(), 1);
            (l[0].program.clone(), args_of(&l[0]))
        };
        let (p, got) = run("/opt/tool", "--batch -q", Platform::Linux);
        assert_eq!(p, Path::new("/opt/tool"));
        assert_eq!(got, ["--batch", "-q", sa, sb]);
        let (_, got) = run("/opt/tool", "-i {file} -o out", Platform::Windows);
        assert_eq!(got, ["-i", sa, sb, "-o", "out"]);
        let (_, got) = run("/opt/tool", "--in={file}:{file}", Platform::Linux);
        assert_eq!(got, [format!("--in={sa}:{sa}"), format!("--in={sb}:{sb}")]);
        let (p, got) = run("/Applications/Tool.app", "--fast", Platform::Mac);
        assert_eq!(p, Path::new("open"));
        assert_eq!(
            got,
            ["-a", "/Applications/Tool.app", sa, sb, "--args", "--fast"]
        );
        let (_, got) = run("/Applications/Tool.app", "--in {file}", Platform::Mac);
        assert_eq!(
            got,
            [
                "-a",
                "/Applications/Tool.app",
                sa,
                sb,
                "--args",
                "--in",
                sa,
                sb
            ],
            "to open as well: an app running already takes no arguments"
        );
        let (_, got) = run("/Applications/Tool.app", "", Platform::Mac);
        assert_eq!(got, ["-a", "/Applications/Tool.app", sa, sb]);
        let (p, got) = run(
            "/usr/share/applications/t.desktop",
            "--fast {file}",
            Platform::Linux,
        );
        assert_eq!(p, Path::new("gio"));
        assert_eq!(got, ["launch", "/usr/share/applications/t.desktop", sa, sb]);
        // A file never comes out as anything but its whole path.
        let odd = std::path::absolute("/p/-rf; $(x) \"q.CR3").unwrap();
        let l = launch_with(
            Path::new("/opt/tool"),
            &split_args("{file}"),
            &odd,
            Platform::Linux,
        );
        assert_eq!(l.args, [odd.into_os_string()]);
    }

    /// The arguments count in a launch's length: each launch fits.
    #[test]
    fn arguments_count_in_a_launch_s_length() {
        let dir = std::path::absolute("/photos").unwrap();
        let names: Vec<PathBuf> = (0..1000)
            .map(|i| dir.join(format!("IMG_{i:04}.CR3")))
            .collect();
        let files: Vec<&Path> = names.iter().map(PathBuf::as_path).collect();
        let args = split_args(&format!(
            "--long {} --in={{file}} --also={{file}}",
            "x".repeat(2000)
        ));
        let runs = launches_with(Path::new("/opt/tool"), &args, &files, Platform::Windows);
        assert!(runs.len() > 1);
        let mut seen = 0;
        for run in &runs {
            let bytes: usize =
                run.program.as_os_str().len() + run.args.iter().map(|a| a.len() + 3).sum::<usize>();
            assert!(bytes <= LAUNCH_BYTES, "{bytes}");
            assert_eq!(run.args[0], "--long");
            seen += run
                .args
                .iter()
                .filter(|a| a.to_string_lossy().starts_with("--in="))
                .count();
        }
        assert_eq!(seen, 1000);
    }

    fn args_of(l: &Launch) -> Vec<String> {
        args(l)
    }

    #[test]
    fn a_relative_file_is_handed_over_whole() {
        let l = launch(
            Path::new("/usr/bin/gimp"),
            Path::new("a.tif"),
            Platform::Linux,
        );
        let handed = PathBuf::from(&l.args[0]);
        assert!(handed.is_absolute(), "{}", handed.display());
        assert!(handed.ends_with("a.tif"));
    }

    /// A file's word on what wrote it, against the names an app goes by:
    /// case, spaces, and versions aside, and never by a short word alone.
    #[test]
    fn a_file_s_software_names_its_app() {
        let by = |software: &str, names: &[&str]| {
            let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
            software_names(software, &names)
        };
        for (software, name) in [
            ("DxO PureRAW 6", "PureRAWv6"),
            ("DxO PureRAW 6", "DXO Pureraw 6"),
            ("ART 1.26.5", "ART"),
            ("DxO PureRAW 6.9.0", "PureRAWv6"),
            ("DxO PureRAW 6.9.0", "DxO.PureRAWv6"),
            ("DxO PureRAW 6", "DxO PureRAW 6"),
            ("DxO PureRAW", "pureraw6"),
            ("Topaz Photo AI 3.1", "Topaz Photo AI"),
            ("Adobe Photoshop 26.0 (Windows)", "Photoshop"),
            ("Adobe Photoshop 26.0 (Windows)", "Adobe Photoshop 2025"),
            ("ON1 NoNoise AI 2024", "ON1 NoNoise AI"),
            ("GIMP 3.0", "gimp"),
        ] {
            assert!(by(software, &[name]), "{software} is {name}'s");
            assert!(by(software, &["another", name]), "{software}: one of them");
        }
        for (software, name) in [
            ("Adobe Photoshop 26.0 (Windows)", "DxO PureRAW 6"),
            ("DxO FilmPack 7", "DxO PureRAW 6"),
            ("Topaz Photo AI 3.1", "Photo"),
            ("Topaz Photo AI 3.1", "DxO"),
            ("ART 1.26.5", "DxO PureRAW 6"),
            ("Adobe Photoshop Lightroom Classic 16.0.1 (Windows)", "ART"),
            ("GIMP 3.0", "DxO PureRAW 6"),
            ("ON1 Photo RAW 2024", "ON1 NoNoise AI"),
            ("6.9", "PureRAWv6"),
            ("", "PureRAWv6"),
            ("DxO PureRAW 6", ""),
            ("DxO PureRAW 6", "6"),
        ] {
            assert!(!by(software, &[name]), "{software} is not {name}'s");
        }
        assert!(!by("DxO PureRAW 6", &[]));
    }

    /// What an app says it is called comes from the app: a desktop entry's
    /// name, an executable's version resource, its file's name.
    #[test]
    fn an_app_is_asked_what_it_is_called() {
        let dir = std::env::temp_dir().join(format!("greycard-own-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("Evoto Photo Editor.exe");
        std::fs::write(&exe, b"MZ, and no resource").unwrap();
        assert_eq!(own_names(&exe), ["Evoto Photo Editor"]);
        let gone = dir.join("gone.exe");
        assert_eq!(own_names(&gone), ["gone"]);
        #[cfg(not(windows))]
        {
            let entry = dir.join("pr6.desktop");
            std::fs::write(&entry, "[Desktop Entry]\nName=DxO PureRAW 6\n").unwrap();
            assert_eq!(own_names(&entry), ["DxO PureRAW 6", "pr6"]);
        }
        #[cfg(windows)]
        {
            let cmd = std::env::var_os("ComSpec").map(PathBuf::from).unwrap();
            let names = own_names(&cmd);
            assert!(names.len() >= 2, "{names:?}");
            assert!(names.iter().any(|n| n.contains("Windows")), "{names:?}");
            assert_eq!(names.last().map(String::as_str), Some("cmd"));
        }
        greycard_render::testing::remove_dir_retry(&dir);
    }

    /// A file whose `Software` says nothing of its app may be named for
    /// it: past its raw's stem, whole words, an app's whole name.
    #[test]
    fn a_silent_file_may_be_named_for_its_app() {
        assert!(software_is_silent(None));
        for silent in [
            "",
            "  ",
            "LIBTIFF, Version 4.6.0\nCopyright (c) 1988-1996 Sam Leffler",
            "libtiff",
        ] {
            assert!(software_is_silent(Some(silent)), "{silent:?}");
        }
        for says in [
            "DxO PureRAW 6",
            "Adobe Photoshop 26.0 (Windows)",
            "lib",
            "é",
        ] {
            assert!(!software_is_silent(Some(says)), "{says:?}");
        }
        let by = |rest: &str, names: &[&str]| {
            let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
            rest_names(rest, &names)
        };
        // Evoto's own name for a file of ARV05640's.
        let evoto = "_DxO_2026-09-29-09-52-04-266_aigc-1-Evoto";
        assert!(by(evoto, &["Evoto"]));
        assert!(by(
            &format!("{evoto}_(2)"),
            &["Evoto Photo Editor", "evoto"]
        ));
        assert!(by("-DxO_PureRAW6", &["DxO PureRAW 6"]));
        assert!(by("-DxO_PureRAW6", &["PureRAWv6"]));
        assert!(by("_art", &["ART"]));
        for name in ["Evoto AI", "Evoto Photo Editor"] {
            assert!(by(evoto, &[name]), "{name}");
        }
        for (rest, name) in [
            (evoto, "DxO PureRAW 6"),
            ("-DxO_DeepPRIME XD3", "DxO PureRAW 6"),
            ("-Edit", "Photoshop"),
            ("-Evotos", "Evoto"),
            ("-start", "ART"),
            ("-AI", "AI"),
            ("", "Evoto"),
            ("-1", ""),
        ] {
            assert!(!by(rest, &[name]), "{rest} is not {name}'s");
        }
    }

    #[test]
    fn the_app_is_named_as_the_desktop_names_it() {
        assert_eq!(
            app_name(Path::new("/Applications/Photoshop.app"), None),
            "Photoshop"
        );
        assert_eq!(app_name(Path::new("Topaz.EXE"), None), "Topaz");
        assert_eq!(app_name(Path::new("/usr/bin/gimp"), None), "gimp");
        let entry = "[Desktop Entry]\nType=Application\nName[de]=GIMP-Bildbearbeitung\n\
                     Name = GNU Image Manipulation Program\nExec=gimp %U\n\
                     [Desktop Action new]\nName=New Window\n";
        assert_eq!(
            app_name(
                Path::new("/usr/share/applications/gimp.desktop"),
                Some(entry)
            ),
            "GNU Image Manipulation Program"
        );
        assert_eq!(
            app_name(Path::new("/x/gimp.desktop"), Some("[Other]\nName=No\n")),
            "gimp"
        );
    }

    fn at(secs: u64, size: u64) -> Option<Stamp> {
        Some(Stamp {
            modified: Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(secs)),
            size,
        })
    }

    /// A writer at work moves the stamp at every look: nothing is taken
    /// until a stamp holds across two looks, and then once.
    #[test]
    fn a_save_is_taken_once_it_has_settled() {
        let mut s = Settle::from(at(0, 10));
        assert!(!s.look(at(0, 10)), "as handed over");
        assert!(!s.look(at(1, 20)), "written");
        assert!(!s.look(at(2, 30)), "still being written");
        assert!(s.look(at(2, 30)), "settled");
        assert!(!s.look(at(2, 30)), "taken once");
        assert!(!s.look(None), "gone");
        assert!(!s.look(at(3, 30)), "back, new");
        assert!(!s.look(at(2, 30)), "back as taken");
        assert!(!s.look(at(3, 30)), "new again, seen once");
        assert!(s.look(at(3, 30)), "settled again");
    }
}
