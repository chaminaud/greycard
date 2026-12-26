//! The export's command: what a set wrote handed to the program its
//! sheet names, one file a run, once the set is done. The runs of one
//! set are a job on the jobs list, with its Stop; sets run one after
//! another, on one thread. Whatever comes of a run, the files stay.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::after_export::{Command, Ran, run};
use crate::jobs::Kind;
use crate::panel::browser::file_name;
use crate::{App, State, queue, tr};

/// A set with a command, while it is written.
pub(crate) struct Waiting {
    set: Arc<queue::Set>,
    command: Command,
    /// The files written so far.
    files: Vec<PathBuf>,
}

/// The runs of one set, with the thread that makes them.
struct Runs {
    command: Command,
    files: Vec<PathBuf>,
    stop: Arc<AtomicBool>,
}

/// What the thread says as it goes.
#[derive(Debug)]
enum Said {
    /// File `at`, of that name, is being run on.
    On {
        at: usize,
        name: String,
    },
    Over(Over),
}

/// What came of a set's runs.
#[derive(Debug, Default)]
struct Over {
    done: usize,
    failed: usize,
    /// The first file that failed, and why.
    first: Option<(String, String)>,
    /// Why the program did not start, which left the rest.
    not_started: Option<String>,
    stopped: bool,
}

/// `set` begins, and its files go to `command` once it is done.
pub(crate) fn begin(st: &mut State, set: &Arc<queue::Set>, command: Command) {
    // A run with no window to come back to ends with its files.
    if st.window.batch {
        tracing::warn!("after export: a batch run does not run the preset's command");
        return;
    }
    st.work.export_commands.push(Waiting {
        set: set.clone(),
        command,
        files: Vec::new(),
    });
}

/// A frame of `set` was written to `path`.
pub(crate) fn written(st: &mut State, set: &Arc<queue::Set>, path: &std::path::Path) {
    if let Some(w) = st
        .work
        .export_commands
        .iter_mut()
        .find(|w| Arc::ptr_eq(&w.set, set))
    {
        w.files.push(path.to_path_buf());
    }
}

/// `set` is done: its command run on what it wrote, unless the set was
/// stopped or wrote nothing.
pub(crate) fn set_done(st: &mut State, app: &App, set: &Arc<queue::Set>) {
    let list = &mut st.work.export_commands;
    let Some(at) = list.iter().position(|w| Arc::ptr_eq(&w.set, set)) else {
        return;
    };
    let Waiting { command, files, .. } = list.remove(at);
    if files.is_empty() {
        return;
    }
    if set.is_canceled() {
        tracing::info!("after export: the export was stopped; the command is not run");
        app.set_status(tr!("the command was not run: the export was stopped").into());
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let id = st.work.jobs.start_work(
        // Jobs list: the program run on the exported files; {} is its name
        tr!("Command after export: {}", command.name()),
        files.len(),
        Kind::Command,
        true,
    );
    // Behind another set's until its own first run.
    st.work.jobs.hold(id, true);
    st.work.jobs.show(app);
    st.work.command_stops.push((id, stop.clone()));
    let runs = Runs {
        command,
        files,
        stop,
    };
    start(st, app, id, runs);
}

/// The jobs row's Stop: the program in hand is ended, and the files
/// left are not run on.
pub(crate) fn stop(st: &mut State, app: &App, id: i32) {
    if let Some((_, stop)) = st.work.command_stops.iter().find(|(of, _)| *of == id) {
        stop.store(true, Ordering::Relaxed);
        st.work.jobs.stopping(id);
        st.work.jobs.show(app);
    }
}

/// The runs handed to the thread that makes them, one set's at a time.
#[cfg(not(test))]
fn start(st: &mut State, app: &App, id: i32, runs: Runs) {
    use slint::ComponentHandle;
    use std::sync::mpsc::{Sender, channel};
    type Turn = Box<dyn FnOnce() + Send>;
    thread_local! {
        static TURNS: std::cell::RefCell<Option<Sender<Turn>>> =
            const { std::cell::RefCell::new(None) };
    }
    let weak = app.as_weak();
    let turn: Turn = Box::new(move || {
        run_all(&runs, &mut |said| {
            let _ = weak.upgrade_in_event_loop(move |app| {
                if let Some(state) = crate::STATE.with(|s| s.borrow().clone()) {
                    take(&mut state.borrow_mut(), &app, id, said);
                }
            });
        });
    });
    let sent = TURNS.with(|turns| {
        let mut turns = turns.borrow_mut();
        if turns.is_none() {
            let (tx, rx) = channel::<Turn>();
            std::thread::Builder::new()
                .name("greycard after export".into())
                .spawn(move || rx.into_iter().for_each(|turn| turn()))?;
            *turns = Some(tx);
        }
        let tx = turns.as_ref().expect("made above");
        tx.send(turn)
            .map_err(|_| std::io::Error::other("its thread has ended"))
    });
    if let Err(e) = sent {
        tracing::warn!("after export: no thread to run the command on: {e}");
        let over = Over {
            not_started: Some(e.to_string()),
            ..Over::default()
        };
        take(st, app, id, Said::Over(over));
    }
}

/// In a test the runs are made here and now.
#[cfg(test)]
fn start(st: &mut State, app: &App, id: i32, runs: Runs) {
    let mut said = Vec::new();
    run_all(&runs, &mut |s| said.push(s));
    for s in said {
        take(st, app, id, s);
    }
}

/// The command run on each file in turn. A file it fails on is counted
/// and the rest go on; a program that does not start ends it.
fn run_all(runs: &Runs, say: &mut dyn FnMut(Said)) {
    let program = runs.command.name();
    let mut over = Over::default();
    for (at, file) in runs.files.iter().enumerate() {
        if runs.stop.load(Ordering::Relaxed) {
            over.stopped = true;
            break;
        }
        let name = file_name(file);
        say(Said::On {
            at,
            name: name.clone(),
        });
        let mut command = runs.command.launch(file).command();
        let command = crate::adapter::scrub(&mut command);
        match run(command, &program, &name, runs.command.timeout, &runs.stop) {
            Ok(Ran::Done) => over.done += 1,
            Ok(Ran::Failed(why)) => {
                over.failed += 1;
                over.first.get_or_insert((name, why));
            }
            Ok(Ran::Stopped) => {
                over.stopped = true;
                break;
            }
            Err(e) => {
                tracing::warn!("after export: {program} did not start: {e}");
                over.not_started = Some(e.to_string());
                break;
            }
        }
    }
    say(Said::Over(over));
}

/// What the thread said, shown on the job's row; an end that is not a
/// plain success on the status line too.
fn take(st: &mut State, app: &App, id: i32, said: Said) {
    match said {
        Said::On { at, name } => {
            st.work.jobs.hold(id, false);
            st.work.jobs.progress(id, at, name);
        }
        Said::Over(over) => {
            st.work.command_stops.retain(|(of, _)| *of != id);
            st.work.jobs.hold(id, false);
            let line = over_line(&over);
            if over.failed > 0 || over.not_started.is_some() {
                st.work.jobs.mark_failed(id);
                app.set_status(line.as_str().into());
            }
            st.work.jobs.finish(id, over.stopped, line);
        }
    }
    st.work.jobs.show(app);
}

/// How a set's runs ended, for the window alone: it may hold the
/// program's own words, which are not for the log.
fn over_line(over: &Over) -> String {
    if let Some(why) = &over.not_started {
        return tr!(
            "the command did not start: {why}; the exported files are kept",
            why = why
        );
    }
    if let Some((name, why)) = &over.first {
        return tr!(
            "the command failed on {n} file, which is kept: {name}: {why}"
                | "the command failed on {n} files, which are kept: {name}: {why}" % over.failed,
            name = name,
            why = why
        );
    }
    if over.stopped {
        return tr!("the command was stopped after {n} file"
            | "the command was stopped after {n} files" % over.done);
    }
    tr!("the command ran on {n} file" | "the command ran on {n} files" % over.done)
}

#[cfg(all(test, unix))]
mod tests;
