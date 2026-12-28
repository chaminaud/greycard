//! Command: each exported file handed to a program of the user's
//! choice, one run a file, so any uploader (`immich upload`, a Flickr
//! client, `rclone copy`, a script) takes what an export wrote.
//!
//! The command is typed as one line and split into words here, never
//! by a shell, so a file's name is one argument whatever it holds and
//! nothing in it is run. A word in single quotes is kept as it is; in
//! double quotes, `\"` is a quote and `\\` a backslash; elsewhere a
//! backslash is a backslash, so a Windows path reads as typed. In each
//! word, `{file}` becomes the file's full path, `{name}` its name and
//! `{folder}` the folder it is in. A command with none of the three is
//! given the path as its last word.
//!
//! The program runs with no input and no window, and nothing from it is
//! shown but its last line on the error stream when it fails. A run
//! that ends in anything but success counts its file as failed, and the
//! rest go on; a program that cannot be started at all stops the send.
//! A run that has not ended after the account's timeout (ten minutes
//! when none is typed) is ended, and its file counted as failed: a
//! program that hangs on one file holds up none of the others.
//! The command line is never logged, only the program's name, as a key
//! may be among its words.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{
    Config, Destination, Error, Field, FieldKind, Item, Plugin, Report, Result, Run, Step, Target,
    name_of,
};

/// The plugin.
pub struct Command;

static FIELDS: [Field; 2] = [
    Field {
        key: "command",
        label: "Command",
        kind: FieldKind::Text,
        placeholder: "immich upload --album Trip {file}",
    },
    Field {
        key: "timeout",
        label: "Timeout (min)",
        kind: FieldKind::Text,
        placeholder: "10",
    },
];

/// A run's longest, when the account names none.
pub const TIMEOUT: Duration = Duration::from_secs(10 * 60);

impl Plugin for Command {
    fn id(&self) -> &'static str {
        "command"
    }

    fn name(&self) -> &'static str {
        "Command"
    }

    fn fields(&self) -> &'static [Field] {
        &FIELDS
    }

    fn lists_targets(&self) -> bool {
        false
    }

    /// The command must be there; the timeout may be left empty, but
    /// typed it must be a number of minutes.
    fn missing(&self, config: &Config) -> Option<String> {
        if config.get("command").is_none_or(|v| v.trim().is_empty()) {
            return Some("Command is empty".into());
        }
        timeout_of(config).err().map(|e| e.to_string())
    }

    /// No places to list: the command is checked, that it splits and
    /// its program is found.
    fn targets(&self, config: &Config) -> Result<Vec<Target>> {
        let words = words_of(config)?;
        timeout_of(config)?;
        found(&words[0])?;
        Ok(Vec::new())
    }

    fn send(
        &self,
        config: &Config,
        _to: &Destination,
        files: &[Item],
        step: &mut dyn FnMut(Step),
        progress: &Arc<Run>,
    ) -> Result<Report> {
        let words = words_of(config)?;
        let limit = timeout_of(config)?;
        let mut report = Report::default();
        for (index, item) in files.iter().enumerate() {
            let file = item.path.as_path();
            if progress.stopped() {
                report.canceled = true;
                break;
            }
            let name = name_of(file);
            step(Step::Sending {
                index,
                total: files.len(),
                name: name.clone(),
            });
            progress.begin_file();
            match run(&words, file, progress, limit)? {
                Ran::Done => report.sent += 1,
                Ran::Failed(why) => report.failed.push((name, why)),
                Ran::Stopped => {
                    report.canceled = true;
                    break;
                }
            }
        }
        Ok(report)
    }
}

/// The longest a run may take under `config`: its timeout in minutes,
/// or [`TIMEOUT`] when none is typed.
pub fn timeout_of(config: &Config) -> Result<Duration> {
    let typed = config.get("timeout").map(|s| s.trim()).unwrap_or("");
    if typed.is_empty() {
        return Ok(TIMEOUT);
    }
    match typed.replace(',', ".").parse::<f64>() {
        Ok(min) if min.is_finite() && min > 0.0 => Ok(Duration::from_secs_f64(min * 60.0)),
        _ => Err(Error::Setup(format!(
            "Timeout is not a number of minutes: {typed}"
        ))),
    }
}

/// A timeout as the error says it: "10 min", "0.5 min", "45 s".
fn minutes(d: Duration) -> String {
    let s = d.as_secs_f64();
    if s < 60.0 {
        format!("{s:.0} s")
    } else {
        let m = s / 60.0;
        if (m - m.round()).abs() < 0.01 {
            format!("{m:.0} min")
        } else {
            format!("{m:.1} min")
        }
    }
}

/// The command typed in `config`, split into words.
fn words_of(config: &Config) -> Result<Vec<String>> {
    let line = config.get("command").map(String::as_str).unwrap_or("");
    let words = split(line)?;
    if words.is_empty() {
        return Err(Error::Setup("Command is empty".into()));
    }
    Ok(words)
}

/// `line` split into words, as the module says.
pub fn split(line: &str) -> Result<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    // A word has begun: `''` is an empty word, where nothing is none.
    let mut begun = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                begun = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => {
                            return Err(Error::Setup("a ' in the command is not closed".into()));
                        }
                    }
                }
            }
            '"' => {
                begun = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\')) => word.push(c),
                            Some(c) => {
                                word.push('\\');
                                word.push(c);
                            }
                            None => {
                                return Err(Error::Setup(
                                    "a \" in the command is not closed".into(),
                                ));
                            }
                        },
                        Some(c) => word.push(c),
                        None => {
                            return Err(Error::Setup("a \" in the command is not closed".into()));
                        }
                    }
                }
            }
            c if c.is_whitespace() => {
                if begun {
                    words.push(std::mem::take(&mut word));
                    begun = false;
                }
            }
            c => {
                begun = true;
                word.push(c);
            }
        }
    }
    if begun {
        words.push(word);
    }
    Ok(words)
}

/// The words for `file`: `{file}`, `{name}` and `{folder}` put in, or
/// the path after the last word when none of them is there.
pub fn arguments(words: &[String], file: &Path) -> Vec<String> {
    const MARKS: [&str; 3] = ["{file}", "{name}", "{folder}"];
    let path = file.display().to_string();
    let name = name_of(file);
    let folder = file
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let mut out: Vec<String> = words
        .iter()
        .map(|w| {
            w.replace("{file}", &path)
                .replace("{name}", &name)
                .replace("{folder}", &folder)
        })
        .collect();
    if !words.iter().any(|w| MARKS.iter().any(|m| w.contains(m))) {
        out.push(path);
    }
    out
}

/// Whether `program` can be started: a path to a file, or a name found
/// on the `PATH` (with Windows' extensions).
fn found(program: &str) -> Result<PathBuf> {
    let missing = || Error::Setup(format!("{program} is not found"));
    let p = Path::new(program);
    if p.components().count() > 1 || p.is_absolute() {
        return p.is_file().then(|| p.to_path_buf()).ok_or_else(missing);
    }
    let path = std::env::var_os("PATH").ok_or_else(missing)?;
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".into())
            .split(';')
            .map(str::to_string)
            .chain([String::new()])
            .collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&path)
        .flat_map(|dir| {
            extensions
                .iter()
                .map(move |ext| dir.join(format!("{program}{ext}")))
        })
        .find(|c| c.is_file())
        .ok_or_else(missing)
}

/// What one run came to.
#[derive(Debug, PartialEq)]
enum Ran {
    Done,
    /// It ended otherwise than in success: why, from what it said last.
    Failed(String),
    /// The send was stopped while it ran, and it was ended.
    Stopped,
}

/// How a wait ended.
enum Waited {
    Exited(std::process::ExitStatus),
    Stopped,
    TimedOut,
}

/// The command run for `file`, waited for, and ended should the send
/// be stopped or `limit` pass. An error is a program that cannot be
/// started.
fn run(words: &[String], file: &Path, progress: &Run, limit: Duration) -> Result<Ran> {
    let args = arguments(words, file);
    let mut process = Process::new(&args[0]);
    process
        .args(&args[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes up over the editor.
        process.creation_flags(0x0800_0000);
    }
    let mut child = process
        .spawn()
        .map_err(|e| Error::Setup(format!("{} cannot be started: {e}", words[0])))?;
    log::info!("command: {} for {}", words[0], name_of(file));
    let started = Instant::now();
    // Read on a thread of its own, so a program that says much is
    // never stuck on a full pipe while it is waited for.
    let said = child.stderr.take().map(|mut err| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = err.read_to_string(&mut text);
            text
        })
    });
    // Ended early, its error stream is not waited for: a program it
    // started may hold it open long after.
    let status = match wait(&mut child, progress, limit) {
        Waited::Exited(status) => status,
        Waited::Stopped => {
            let _ = child.kill();
            let _ = child.wait();
            log::info!(
                "command: {} stopped on {} after {:.1} s",
                words[0],
                name_of(file),
                started.elapsed().as_secs_f64()
            );
            return Ok(Ran::Stopped);
        }
        Waited::TimedOut => {
            let _ = child.kill();
            let _ = child.wait();
            log::warn!("command: {} timed out on {}", words[0], name_of(file));
            return Ok(Ran::Failed(format!(
                "command timed out after {}",
                minutes(limit)
            )));
        }
    };
    let said = said.and_then(|t| t.join().ok()).unwrap_or_default();
    let seconds = started.elapsed().as_secs_f64();
    if status.success() {
        log::info!(
            "command: {} done on {} in {seconds:.1} s",
            words[0],
            name_of(file)
        );
        return Ok(Ran::Done);
    }
    // What it said is its own, and may name a server or a user: only
    // its exit goes to the log, the reason to the report.
    log::warn!(
        "command: {} failed on {} in {seconds:.1} s ({status})",
        words[0],
        name_of(file)
    );
    let last = said.lines().rev().map(str::trim).find(|l| !l.is_empty());
    let code = match status.code() {
        Some(code) => format!("exit status {code}"),
        None => "ended by a signal".to_string(),
    };
    Ok(Ran::Failed(match last {
        Some(line) => format!("{code}: {line}"),
        None => code,
    }))
}

/// `child` waited for, looking at the stop and the clock between looks.
fn wait(child: &mut Child, progress: &Run, limit: Duration) -> Waited {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Waited::Exited(status),
            Ok(None) => {}
            Err(e) => {
                log::warn!("command: {e}");
                return match child.wait() {
                    Ok(status) => Waited::Exited(status),
                    Err(_) => Waited::Stopped,
                };
            }
        }
        if progress.stopped() {
            return Waited::Stopped;
        }
        if started.elapsed() >= limit {
            return Waited::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(line: &str) -> Config {
        Config::from([("command".to_string(), line.to_string())])
    }

    #[test]
    fn a_line_splits_into_words_as_typed() {
        assert_eq!(
            split(r#"immich upload --album 'Trip 2026' {file}"#).unwrap(),
            ["immich", "upload", "--album", "Trip 2026", "{file}"]
        );
        assert_eq!(
            split(r#"up "a \"b\" c\\d" '' x"#).unwrap(),
            ["up", r#"a "b" c\d"#, "", "x"]
        );
        // A Windows path reads as typed.
        assert_eq!(
            split(r#"C:\Tools\up.exe "C:\Program Files\x" {file}"#).unwrap(),
            [r"C:\Tools\up.exe", r"C:\Program Files\x", "{file}"]
        );
        assert_eq!(split("  ").unwrap(), Vec::<String>::new());
        assert!(split("up 'open").is_err());
        assert!(split("up \"open").is_err());
    }

    #[test]
    fn the_file_goes_where_it_is_marked_or_last() {
        let file = Path::new("/out/My trip; rm -rf ~.jpg");
        let words = split("up --title {name} --into {folder} {file}").unwrap();
        assert_eq!(
            arguments(&words, file),
            [
                "up",
                "--title",
                "My trip; rm -rf ~.jpg",
                "--into",
                "/out",
                "/out/My trip; rm -rf ~.jpg"
            ]
        );
        let words = split("up --album Trip").unwrap();
        assert_eq!(
            arguments(&words, file),
            ["up", "--album", "Trip", "/out/My trip; rm -rf ~.jpg"]
        );
        // A mark inside a word.
        let words = split("up --file={file}").unwrap();
        assert_eq!(
            arguments(&words, file),
            ["up", "--file=/out/My trip; rm -rf ~.jpg"]
        );
    }

    #[test]
    fn an_empty_or_unknown_command_is_a_setup_problem() {
        assert!(matches!(
            Command.targets(&config(" ")),
            Err(Error::Setup(s)) if s == "Command is empty"
        ));
        assert!(matches!(
            Command.targets(&Config::new()),
            Err(Error::Setup(_))
        ));
        assert!(matches!(
            Command.targets(&config("no-such-program-greycard {file}")),
            Err(Error::Setup(s)) if s.contains("not found")
        ));
    }

    #[cfg(unix)]
    mod unix {
        use super::*;

        /// A script in a scratch folder, and three files beside it.
        fn scratch(name: &str, script: &str) -> (PathBuf, PathBuf, Vec<Item>) {
            let dir = std::env::temp_dir().join(format!(
                "greycard-publish-command-{name}-{}",
                std::process::id()
            ));
            if dir.exists() {
                greycard_core::testing::remove_dir_retry(&dir);
            }
            std::fs::create_dir_all(&dir).unwrap();
            let sh = dir.join("up.sh");
            std::fs::write(&sh, script).unwrap();
            let files = ["a b.jpg", "c.jpg", "d.jpg"]
                .iter()
                .map(|n| {
                    let p = dir.join(n);
                    std::fs::write(&p, n).unwrap();
                    p.into()
                })
                .collect();
            (dir, sh, files)
        }

        #[test]
        fn each_file_runs_the_command_once() {
            let (dir, sh, files) = scratch("each", "printf '%s\\n' \"$1\" >> \"$2\"\n");
            let log = dir.join("log");
            let line = format!("sh '{}' {{file}} '{}'", sh.display(), log.display());
            assert!(Command.targets(&config(&line)).unwrap().is_empty());
            let mut steps = Vec::new();
            let report = Command
                .send(
                    &config(&line),
                    &Destination::Nowhere,
                    &files,
                    &mut |s| steps.push(s),
                    &Run::new(),
                )
                .unwrap();
            assert_eq!(report.sent, 3);
            assert!(report.failed.is_empty());
            assert_eq!(steps.len(), 3);
            let ran = std::fs::read_to_string(&log).unwrap();
            let want: Vec<String> = files.iter().map(|f| f.path.display().to_string()).collect();
            assert_eq!(ran.lines().collect::<Vec<_>>(), want);
            greycard_core::testing::remove_dir_retry(&dir);
        }

        #[test]
        fn a_failing_run_is_counted_and_the_rest_go() {
            let (dir, sh, files) = scratch(
                "fail",
                "case \"$1\" in *c.jpg) echo 'quota reached' >&2; exit 3;; esac\n",
            );
            let line = format!("sh '{}'", sh.display());
            let report = Command
                .send(
                    &config(&line),
                    &Destination::Nowhere,
                    &files,
                    &mut |_| {},
                    &Run::new(),
                )
                .unwrap();
            assert_eq!(report.sent, 2);
            assert_eq!(
                report.failed,
                [(
                    "c.jpg".to_string(),
                    "exit status 3: quota reached".to_string()
                )]
            );
            greycard_core::testing::remove_dir_retry(&dir);
        }

        #[test]
        fn a_program_that_will_not_start_stops_the_send() {
            let (dir, _, files) = scratch("start", "");
            let line = format!("{}/nothing-here {{file}}", dir.display());
            let sent = Command.send(
                &config(&line),
                &Destination::Nowhere,
                &files,
                &mut |_| {},
                &Run::new(),
            );
            assert!(matches!(sent, Err(Error::Setup(_))));
            greycard_core::testing::remove_dir_retry(&dir);
        }

        #[test]
        fn a_stop_ends_a_slow_run() {
            let (dir, sh, files) = scratch("slow", "sleep 30\n");
            let progress = Run::new();
            let up = progress.clone();
            let raise = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                up.stop();
            });
            let started = std::time::Instant::now();
            let report = Command
                .send(
                    &config(&format!("sh '{}'", sh.display())),
                    &Destination::Nowhere,
                    &files,
                    &mut |_| {},
                    &progress,
                )
                .unwrap();
            raise.join().unwrap();
            assert!(report.canceled);
            assert_eq!(report.sent, 0);
            assert!(started.elapsed() < Duration::from_secs(10));
            greycard_core::testing::remove_dir_retry(&dir);
        }

        #[test]
        fn a_run_past_its_timeout_is_ended_and_failed() {
            let (dir, sh, files) = scratch("timeout", "sleep 30\n");
            let mut c = config(&format!("sh '{}'", sh.display()));
            // 1.2 s.
            c.insert("timeout".into(), "0.02".into());
            let started = std::time::Instant::now();
            let report = Command
                .send(
                    &c,
                    &Destination::Nowhere,
                    &files[..1],
                    &mut |_| {},
                    &Run::new(),
                )
                .unwrap();
            assert_eq!(report.sent, 0);
            assert_eq!(
                report.failed,
                [(
                    "a b.jpg".to_string(),
                    "command timed out after 1 s".to_string()
                )]
            );
            assert!(!report.canceled);
            assert!(started.elapsed() < Duration::from_secs(10));
            greycard_core::testing::remove_dir_retry(&dir);
        }
    }

    #[test]
    fn a_timeout_is_minutes_or_ten_when_empty() {
        let mut c = config("up {file}");
        assert_eq!(timeout_of(&c).unwrap(), TIMEOUT);
        assert_eq!(Command.missing(&c), None);
        c.insert("timeout".into(), " 2,5 ".into());
        assert_eq!(timeout_of(&c).unwrap(), Duration::from_secs(150));
        assert_eq!(minutes(Duration::from_secs(150)), "2.5 min");
        assert_eq!(minutes(TIMEOUT), "10 min");
        for bad in ["0", "-1", "soon"] {
            c.insert("timeout".into(), bad.into());
            assert!(timeout_of(&c).is_err(), "{bad}");
            assert_eq!(
                Command.missing(&c).as_deref(),
                Some(format!("Timeout is not a number of minutes: {bad}").as_str())
            );
        }
    }
}
