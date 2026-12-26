//! The command an export preset runs on the files it wrote: the line
//! as typed read into a program and its arguments, and one run of it
//! on one file. Nothing here needs a window; the window's side is
//! `panel::after_export`.
//!
//! No shell reads the line. It is split as an Edit in app's arguments
//! are ([`split_args`]), and in each argument `{file}`, `{name}`, and
//! `{folder}` stand for the exported file, put in in one pass, so a
//! path that holds `{name}` is given as it is. An argument is one
//! argument whatever the file is called.
//!
//! The line may hold a key and what the program says may name a server
//! or an account, and people attach the log to a report: neither is
//! ever logged. The log has the program's name, the file's, and how
//! the run ended; the program's last words go to the window alone.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::edit_in::{Launch, split_args};
use crate::sheet::Sheet;
use crate::tr;

/// The longest a run may take when no timeout is typed, in minutes.
pub const TIMEOUT: f64 = 10.0;

/// The longest that can be typed, in minutes: a day. More is taken as
/// this, so no number typed is past what a [`Duration`] holds.
pub const TIMEOUT_MOST: f64 = 24.0 * 60.0;

/// How often a run is looked at, for its end, a stop, and the timeout.
const LOOK: Duration = Duration::from_millis(50);

/// How much of the end of what a program says is kept.
const SAID_BYTES: usize = 4096;

/// How long a failed program's last words are waited for once it has
/// ended: something it started may hold its error stream open.
const SAID_WAIT: Duration = Duration::from_millis(500);

/// A command as a preset has it, read and ready to run.
#[derive(Clone, PartialEq)]
pub struct Command {
    program: String,
    args: Vec<String>,
    pub timeout: Duration,
}

/// Without the arguments, which may hold a key.
impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Command({}, {:?})", self.name(), self.timeout)
    }
}

impl Command {
    /// The command `sheet` asks for, none when its line is blank; the
    /// reason when its timeout is no number of minutes.
    pub fn of(sheet: &Sheet) -> Result<Option<Command>, String> {
        let mut words = split_args(&sheet.command).into_iter();
        let Some(program) = words.next() else {
            return Ok(None);
        };
        Ok(Some(Command {
            program,
            args: words.collect(),
            timeout: timeout_of(&sheet.command_timeout)?,
        }))
    }

    /// The program's name, without its folder.
    pub fn name(&self) -> String {
        Path::new(&self.program)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.program.clone())
    }

    /// The command for `file`: its marks filled in, or the file's path
    /// last when no argument has one.
    pub fn launch(&self, file: &Path) -> Launch {
        let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
        let mut marked = false;
        let mut args: Vec<OsString> = self
            .args
            .iter()
            .map(|a| {
                let (arg, any) = filled_in(a, &file);
                marked |= any;
                arg
            })
            .collect();
        if !marked {
            args.push(file.into());
        }
        Launch {
            program: PathBuf::from(&self.program),
            args,
        }
    }
}

/// A timeout as typed, in minutes: [`TIMEOUT`] for none, and never more
/// than [`TIMEOUT_MOST`] nor less than a second.
fn timeout_of(typed: &str) -> Result<Duration, String> {
    let typed = typed.trim();
    let minutes = if typed.is_empty() {
        TIMEOUT
    } else {
        typed
            .replace(',', ".")
            .parse::<f64>()
            .ok()
            .filter(|m| *m > 0.0)
            .ok_or_else(|| {
                // Export menu: the command's timeout field, refused
                tr!("the timeout \"{}\" is not a number of minutes", typed)
            })?
    };
    Ok(Duration::from_secs_f64(
        (minutes.min(TIMEOUT_MOST) * 60.0).max(1.0),
    ))
}

/// `word` with each mark replaced by its part of `file`, and whether it
/// had one. One pass from left to right: what is put in is never read
/// for marks again.
fn filled_in(word: &str, file: &Path) -> (OsString, bool) {
    let mut out = OsString::new();
    let mut any = false;
    let mut rest = word;
    while let Some(at) = rest.find('{') {
        out.push(&rest[..at]);
        rest = &rest[at..];
        let marks = [
            ("{file}", Some(file.as_os_str())),
            ("{name}", file.file_name()),
            ("{folder}", file.parent().map(Path::as_os_str)),
        ];
        match marks.iter().find(|(mark, _)| rest.starts_with(mark)) {
            Some((mark, part)) => {
                out.push(part.unwrap_or_default());
                rest = &rest[mark.len()..];
                any = true;
            }
            None => {
                out.push("{");
                rest = &rest[1..];
            }
        }
    }
    out.push(rest);
    (out, any)
}

/// How one run ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Ran {
    Done,
    /// It did not do its work: why, in words for the window alone.
    Failed(String),
    /// It was stopped, and the program ended with it.
    Stopped,
}

/// `command`, already made for `file` (named `file` in the log), run to
/// its end, to `timeout`, or to `stop`. An error is a program that does
/// not start, which no other file will change.
pub fn run(
    command: &mut std::process::Command,
    name: &str,
    file: &str,
    timeout: Duration,
    stop: &AtomicBool,
) -> std::io::Result<Ran> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console over the editor.
        command.creation_flags(0x0800_0000);
    }
    let started = Instant::now();
    let mut child = command.spawn()?;
    let said = Said::of(&mut child);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let stopped = stop.load(Ordering::Relaxed);
        if stopped || started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            if stopped {
                tracing::info!("after export: {name} stopped on {file}");
                return Ok(Ran::Stopped);
            }
            tracing::warn!("after export: {name} ran past its timeout on {file}");
            // Export's command: why it failed on a file
            return Ok(Ran::Failed(tr!("it ran past its timeout")));
        }
        std::thread::sleep(LOOK);
    };
    let seconds = started.elapsed().as_secs_f64();
    if status.success() {
        tracing::info!("after export: {name} done with {file} in {seconds:.1} s");
        return Ok(Ran::Done);
    }
    tracing::warn!("after export: {name} failed on {file} in {seconds:.1} s ({status})");
    Ok(Ran::Failed(why(status, said.last_line())))
}

/// The program's own last words, else how it ended.
fn why(status: ExitStatus, said: Option<String>) -> String {
    said.unwrap_or_else(|| status.to_string())
}

/// The end of what a program says on its error stream, read on a
/// thread of its own so that the program never waits on a full pipe.
struct Said {
    tail: Arc<Mutex<Vec<u8>>>,
    over: Receiver<()>,
}

impl Said {
    fn of(child: &mut Child) -> Said {
        let tail = Arc::new(Mutex::new(Vec::new()));
        let (tx, over) = channel();
        if let Some(mut stream) = child.stderr.take() {
            let tail = tail.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 1024];
                while let Ok(n @ 1..) = stream.read(&mut buf) {
                    let mut tail = tail.lock().unwrap_or_else(|e| e.into_inner());
                    tail.extend_from_slice(&buf[..n]);
                    let past = tail.len().saturating_sub(SAID_BYTES);
                    tail.drain(..past);
                }
                let _ = tx.send(());
            });
        }
        Said { tail, over }
    }

    /// The last line with something in it, short enough for a line of
    /// the window.
    fn last_line(&self) -> Option<String> {
        let _ = self.over.recv_timeout(SAID_WAIT);
        let tail = self.tail.lock().unwrap_or_else(|e| e.into_inner());
        String::from_utf8_lossy(&tail)
            .lines()
            .rev()
            .map(|l| {
                let plain: String = l.chars().filter(|c| !c.is_control()).collect();
                plain.trim().chars().take(200).collect::<String>()
            })
            .find(|l| !l.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(command: &str, timeout: &str) -> Sheet {
        Sheet {
            command: command.into(),
            command_timeout: timeout.into(),
            ..Sheet::default()
        }
    }

    fn args(command: &str, file: &Path) -> Vec<String> {
        let command = Command::of(&sheet(command, "")).unwrap().unwrap();
        let launch = command.launch(file);
        launch
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    /// An absolute path on every platform.
    fn at(path: &str) -> PathBuf {
        std::path::absolute(path).unwrap()
    }

    #[test]
    fn a_blank_line_is_no_command() {
        assert_eq!(Command::of(&sheet("  ", "")), Ok(None));
        // Nor is its timeout read.
        assert_eq!(Command::of(&sheet("", "soon")), Ok(None));
    }

    #[test]
    fn the_marks_are_the_file_its_name_and_its_folder() {
        let file = at("/out/My trip; rm -rf ~.jpg");
        let shown = file.display().to_string();
        let folder = file.parent().unwrap().display().to_string();
        assert_eq!(
            args("up --in={file} \"{folder}\" {name} {other}", &file),
            [
                format!("--in={shown}"),
                folder,
                "My trip; rm -rf ~.jpg".into(),
                "{other}".into()
            ]
        );
        // With none of them, the path comes last.
        assert_eq!(args("up --album Trip", &file), ["--album", "Trip", &shown]);
    }

    /// A path that itself holds a mark is given as it is.
    #[test]
    fn a_mark_in_the_path_is_not_filled_in_again() {
        let file = at("/out/{name}/{folder} {file}.jpg");
        let shown = file.display().to_string();
        let folder = file.parent().unwrap().display().to_string();
        assert_eq!(args("up {file}", &file), [shown]);
        assert_eq!(
            args("up {folder}+{name}", &file),
            [format!("{folder}+{{folder}} {{file}}.jpg")]
        );
    }

    /// No number typed is past what a duration holds, which panicked.
    #[test]
    fn the_timeout_is_capped_at_a_day() {
        let of = |typed: &str| {
            Command::of(&sheet("up", typed)).map(|c| c.expect("a command").timeout.as_secs())
        };
        assert_eq!(of(""), Ok(600));
        assert_eq!(of(" 2,5 "), Ok(150));
        for huge in ["1441", "1e300", "1e999", "inf"] {
            assert_eq!(of(huge), Ok(24 * 60 * 60), "{huge}");
        }
        assert_eq!(of("1e-300"), Ok(1));
        for bad in ["0", "-1", "soon", "NaN"] {
            assert!(of(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_command_is_not_shown_with_its_arguments() {
        let c = Command::of(&sheet("/opt/bin/up --key s3cret", "")).unwrap();
        let shown = format!("{c:?}");
        assert!(shown.contains("up") && !shown.contains("s3cret"), "{shown}");
    }

    #[cfg(unix)]
    fn sh(script: &str, timeout: Duration, stop: bool) -> Ran {
        let mut c = std::process::Command::new("sh");
        c.args(["-c", script]);
        run(&mut c, "sh", "a.jpg", timeout, &AtomicBool::new(stop)).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn a_run_ends_done_or_with_its_last_words() {
        let long = Duration::from_secs(60);
        assert_eq!(sh("exit 0", long, false), Ran::Done);
        assert_eq!(
            sh(
                "echo one >&2; echo 'no such album' >&2; exit 3",
                long,
                false
            ),
            Ran::Failed("no such album".into())
        );
        let Ran::Failed(why) = sh("exit 3", long, false) else {
            panic!("it failed");
        };
        assert!(why.contains('3'), "{why}");
        // More than a pipe holds, and not text: read all the same.
        assert_eq!(
            sh(
                "head -c 300000 /dev/zero >&2; printf '\\377\\nend\\n' >&2; exit 1",
                long,
                false
            ),
            Ran::Failed("end".into())
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_run_is_ended_by_its_timeout_and_by_a_stop() {
        let started = Instant::now();
        let short = Duration::from_millis(100);
        assert!(matches!(sh("exec sleep 30", short, false), Ran::Failed(_)));
        let long = Duration::from_secs(60);
        assert_eq!(sh("exec sleep 30", long, true), Ran::Stopped);
        assert!(started.elapsed() < Duration::from_secs(20));
    }

    /// What the program says and what it was given stay out of the log,
    /// which people attach to a report.
    #[cfg(unix)]
    #[test]
    fn the_log_has_neither_the_line_nor_the_programs_words() {
        let kept = Arc::new(Mutex::new(Vec::<u8>::new()));
        struct To(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for To {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let to = kept.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(move || To(to.clone()))
            .finish();
        let ran = tracing::subscriber::with_default(subscriber, || {
            sh(
                "echo 'bad key s3cret' >&2; exit 3",
                Duration::from_secs(60),
                false,
            )
        });
        assert_eq!(ran, Ran::Failed("bad key s3cret".into()));
        let log = String::from_utf8(kept.lock().unwrap().clone()).unwrap();
        assert!(log.contains("sh failed on a.jpg"), "{log}");
        assert!(!log.contains("s3cret") && !log.contains("echo"), "{log}");
    }

    #[test]
    fn a_program_that_is_not_there_is_an_error() {
        let mut c = std::process::Command::new("no-such-program-greycard");
        let stop = AtomicBool::new(false);
        assert!(run(&mut c, "no", "a.jpg", Duration::from_secs(1), &stop).is_err());
    }
}
