//! `--time-drag`: sliders dragged as a hand drags them, and what the
//! window made of it on the log and the terminal.
//!
//! The other timing runs send a move to the worker as the last one's
//! frame comes, which times a develop. This one goes through the
//! slider's own callback, held, a move every 16 ms whether or not the
//! window keeps up, then lets go and waits for the picture at rest: how
//! many pictures a drag shows, how far apart its frames are, and how
//! long the last picture takes after it. The edit is the frame's own,
//! so a drag under a film is timed on a raw whose sidecar has one; and
//! it stays the frame's own, since the run writes no sidecar once its
//! first drag begins ([`perform`]).

use std::cell::RefCell;
use std::time::{Duration, Instant};

use slint::ComponentHandle;

use crate::{App, STATE};

/// Between a drag's moves.
const EVERY: Duration = Duration::from_millis(16);

/// The moves of a drag, up the track and down it twice.
const MOVES: u32 = 120;

/// How long the window must be at rest before a drag starts or is over.
const QUIET: Duration = Duration::from_millis(2500);

/// A slider the run can drag.
#[derive(Debug, Clone, Copy, PartialEq, clap::ValueEnum)]
pub(crate) enum Slider {
    Exposure,
    Contrast,
    WhiteBalance,
    Clarity,
    Texture,
    Dehaze,
    Sharpen,
    Bloom,
    FilmExposure,
}

impl Slider {
    /// Put it `x` along the part of its track the run uses, through the
    /// callback a hand's move makes.
    fn put(self, app: &App, x: f32) {
        match self {
            Slider::Exposure => app.set_exposure(1.5 * x),
            Slider::Contrast => app.set_contrast(1.0 + 0.6 * x),
            Slider::WhiteBalance => {
                app.set_as_shot(false);
                app.set_temperature(5000.0 + 2000.0 * x);
            }
            Slider::Clarity => app.set_detail_clarity(0.8 * x),
            Slider::Texture => app.set_detail_texture(0.8 * x),
            Slider::Dehaze => app.set_detail_dehaze(0.8 * x),
            Slider::Sharpen => {
                app.set_sharpen_auto_radius(false);
                app.set_sharpen_radius(0.6 + 0.6 * x);
            }
            Slider::Bloom => {
                app.set_bloom_enabled(true);
                app.set_bloom_amount(0.8 * x);
            }
            Slider::FilmExposure => app.set_film_exposure(1.5 * x),
        }
        match self {
            Slider::Exposure | Slider::Contrast => app.invoke_view_changed(),
            _ => app.invoke_develop_changed(),
        }
    }
}

/// What a tick has the window do.
#[derive(Debug, PartialEq)]
enum Act {
    Nothing,
    /// The first move presses, and the one that lets go ends the hold.
    Move {
        slider: Slider,
        x: f32,
        press: bool,
        release: bool,
    },
    /// A drag is over: its line.
    Say(String),
    Quit,
}

/// The run: the sliders still to drag, the one in hand, and the frames
/// drawn since its press.
struct Run {
    left: std::collections::VecDeque<Slider>,
    /// None between two drags.
    drag: Option<Drag>,
    /// When the window last did something of its own: a new picture, or
    /// a develop still out.
    stirred: Instant,
}

struct Drag {
    slider: Slider,
    pressed: Instant,
    moves: u32,
    released: Option<Instant>,
    /// Each frame, and whether it brought a new picture.
    frames: Vec<(Instant, bool)>,
}

impl Run {
    fn new(sliders: &[Slider], now: Instant) -> Self {
        Self {
            left: sliders.iter().copied().collect(),
            drag: None,
            stirred: now,
        }
    }

    /// A frame drawn, with a new picture or not.
    fn frame(&mut self, now: Instant, landed: bool) {
        if landed {
            self.stirred = now;
        }
        if let Some(drag) = &mut self.drag {
            drag.frames.push((now, landed));
        }
    }

    /// The next of the run; `busy` while a develop or a settle is out.
    fn tick(&mut self, now: Instant, busy: bool) -> Act {
        if busy {
            self.stirred = now;
        }
        let rests = now - self.stirred > QUIET;
        let Some(drag) = &mut self.drag else {
            if !rests {
                return Act::Nothing;
            }
            let Some(slider) = self.left.pop_front() else {
                return Act::Quit;
            };
            self.drag = Some(Drag {
                slider,
                pressed: now,
                moves: 1,
                released: None,
                frames: Vec::new(),
            });
            return Act::Move {
                slider,
                x: along(1),
                press: true,
                release: false,
            };
        };
        if drag.released.is_none() {
            drag.moves += 1;
            let release = drag.moves > MOVES;
            if release {
                drag.released = Some(now);
                self.stirred = now;
            }
            return Act::Move {
                slider: drag.slider,
                x: along(drag.moves),
                press: false,
                release,
            };
        }
        if !rests {
            return Act::Nothing;
        }
        let line = drag.line();
        self.drag = None;
        self.stirred = now;
        Act::Say(line)
    }
}

/// Where move `n` puts the slider: up and down once every 60, never at
/// rest, the last not where the first was.
fn along(n: u32) -> f32 {
    let t = (n % 60) as f32 / 60.0;
    0.05 + 0.9 * (1.0 - (2.0 * t - 1.0).abs())
}

impl Drag {
    fn line(&self) -> String {
        let released = self.released.unwrap_or(self.pressed);
        let ms = |from: Instant, to: Instant| (to - from).as_secs_f64() * 1e3;
        let held = self.frames.iter().filter(|(at, _)| *at <= released);
        let mut gaps: Vec<f64> = held
            .clone()
            .map(|(at, _)| at)
            .zip(held.clone().skip(1).map(|(at, _)| at))
            .map(|(a, b)| ms(*a, *b))
            .collect();
        gaps.sort_by(f64::total_cmp);
        let gap = |part: f64| {
            let at = (gaps.len().saturating_sub(1) as f64 * part).round() as usize;
            gaps.get(at).map_or("none".into(), |g| format!("{g:.0}"))
        };
        let after = |landed: Option<&(Instant, bool)>| {
            landed.map_or("none".into(), |(at, _)| {
                format!("{:.0} ms", ms(released, *at))
            })
        };
        let pictures = self.frames.iter().filter(|(_, landed)| *landed);
        let mut since = pictures.clone().filter(|(at, _)| *at > released);
        let first = since.next();
        format!(
            "drag of {:?}: {MOVES} moves in {:.1} s, {} pictures; {} frames, gap {} ms, the \
             longest {}; after the release the first picture {}, the last {}",
            self.slider,
            ms(self.pressed, released) / 1e3,
            pictures.filter(|(at, _)| *at <= released).count(),
            held.count(),
            gap(0.5),
            gap(1.0),
            after(first),
            after(since.next_back().or(first)),
        )
    }
}

thread_local! {
    static RUN: RefCell<Option<Run>> = const { RefCell::new(None) };
    static TICKS: slint::Timer = slint::Timer::default();
}

/// Start the run, where `--time-drag` names sliders: once the first
/// develop is at rest, each dragged in its turn, then the editor quits.
pub(crate) fn start(app: &App, sliders: &[Slider]) {
    if sliders.is_empty() {
        return;
    }
    RUN.set(Some(Run::new(sliders, Instant::now())));
    let app = app.as_weak();
    TICKS.with(|t| {
        t.start(slint::TimerMode::Repeated, EVERY, move || {
            if let Some(app) = app.upgrade() {
                tick(&app);
            }
        });
    });
}

/// A frame of the viewport drawn, with a new picture or not.
pub(crate) fn frame(landed: bool) {
    RUN.with_borrow_mut(|run| {
        if let Some(run) = run {
            run.frame(Instant::now(), landed);
        }
    });
}

fn tick(app: &App) {
    // Out: a develop, the settle of one, and an open not yet drawn.
    let busy = app.get_busy()
        || STATE.with_borrow(|state| {
            state.as_ref().is_none_or(|state| {
                let st = state.borrow();
                crate::panel::viewport::settling(&st) || st.develop.base_white.is_none()
            })
        });
    let act = RUN.with_borrow_mut(|run| {
        run.as_mut()
            .map_or(Act::Nothing, |run| run.tick(Instant::now(), busy))
    });
    perform(app, act);
}

/// Do what the run asks. The sliders are the window's own and a rest
/// after one records the edit it left, so from the first press on no
/// sidecar is written, and the photo's edit stays as it was found. Not
/// before: a session that writes none reads none either.
fn perform(app: &App, act: Act) {
    match act {
        Act::Nothing => {}
        Act::Move {
            slider,
            x,
            press,
            release,
        } => {
            let hold = app.global::<crate::SliderHold>();
            if press {
                STATE.with_borrow(|state| {
                    if let Some(state) = state {
                        state.borrow_mut().window.write_sidecars = false;
                    }
                });
                hold.set_held(true);
            }
            slider.put(app, x);
            if release {
                hold.set_held(false);
                hold.invoke_released();
            }
        }
        Act::Say(line) => {
            tracing::info!("{line}");
            eprintln!("{line}");
        }
        Act::Quit => {
            TICKS.with(slint::Timer::stop);
            let _ = slint::quit_event_loop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run of two sliders on a clock of its own: nothing until the
    /// open has rested, a press and 119 moves and a release, a wait as
    /// long as a develop is out, the line, and the next, then the quit.
    #[test]
    fn a_run_drags_each_slider_and_waits_for_its_picture() {
        let start = Instant::now();
        let mut at = start;
        let mut run = Run::new(&[Slider::Exposure, Slider::Clarity], at);
        let mut step = |run: &mut Run, busy: bool| {
            at += EVERY;
            (at, run.tick(at, busy))
        };
        for _ in 0..500 {
            assert_eq!(step(&mut run, true).1, Act::Nothing, "the open");
        }
        for slider in [Slider::Exposure, Slider::Clarity] {
            let mut moves = Vec::new();
            for _ in 0..1000 {
                let (now, act) = step(&mut run, false);
                match act {
                    Act::Nothing => assert!(moves.is_empty()),
                    Act::Move {
                        slider: moved,
                        x,
                        press,
                        release,
                    } => {
                        assert_eq!(moved, slider);
                        assert!((0.0..=1.0).contains(&x));
                        assert_eq!(press, moves.is_empty());
                        // A frame each move, a new picture every tenth.
                        run.frame(now, moves.len() % 10 == 5);
                        moves.push(x);
                        if release {
                            break;
                        }
                    }
                    other => panic!("{other:?}"),
                }
            }
            assert_eq!(moves.len() as u32, MOVES + 1);
            assert!(moves.windows(2).all(|w| w[0] != w[1]), "each one moves");
            // The first picture after it, and the last a while on.
            for _ in 0..400 {
                assert_eq!(step(&mut run, true).1, Act::Nothing);
            }
            let (now, _) = step(&mut run, false);
            run.frame(now, true);
            for _ in 0..99 {
                step(&mut run, true);
            }
            let (now, _) = step(&mut run, false);
            run.frame(now, true);
            let line = loop {
                match step(&mut run, false) {
                    (_, Act::Nothing) => {}
                    (_, Act::Say(line)) => break line,
                    (_, other) => panic!("{other:?}"),
                }
            };
            assert_eq!(
                line,
                format!(
                    "drag of {slider:?}: 120 moves in 1.9 s, 12 pictures; 121 frames, gap 16 \
                     ms, the longest 16; after the release the first picture 6416 ms, the last \
                     8016 ms"
                )
            );
        }
        while let (_, act) = step(&mut run, false)
            && act != Act::Quit
        {
            assert_eq!(act, Act::Nothing);
        }
    }

    /// A run's drag of a frame whose sidecar has a film moves its edit
    /// and is recorded at the rest after it, as a hand's is, and the
    /// sidecar on disk stays as it was, byte for byte.
    #[test]
    fn a_run_leaves_the_sidecar_as_it_was() {
        let dir = std::env::temp_dir().join(format!("greycard-time-drag-{}", std::process::id()));
        crate::testing::remove_dir_retry(&dir);
        std::fs::create_dir_all(&dir).expect("a temp dir");
        let file = dir.join("IMG_0001.CR3");
        let app = crate::testing::window(1);
        let (state, _worker) = crate::testing::state_for(&app, vec![file.clone()]);
        let mut edit = greycard_edit::Edit::default();
        edit.film.enabled = true;
        {
            let mut st = state.borrow_mut();
            st.window.write_sidecars = true;
            st.window.placement = greycard_edit::Placement::Beside;
            st.sidecars[0].record(edit);
            crate::sidecars::save_sidecar(&mut st, 0);
            assert!(crate::panel::saves::finish(&mut st, None));
        }
        app.invoke_select(0);
        let files = || {
            let mut all: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().path())
                .map(|p| (p.clone(), std::fs::read(p).unwrap()))
                .collect();
            all.sort();
            all
        };
        let was = files();
        assert_eq!(was.len(), 1, "the sidecar");
        let states = || state.borrow().sidecars[0].states();
        let before = states();
        for n in 1..=MOVES + 1 {
            perform(
                &app,
                Act::Move {
                    slider: Slider::Exposure,
                    x: along(n),
                    press: n == 1,
                    release: n > MOVES,
                },
            );
        }
        i_slint_backend_testing::mock_elapsed_time(QUIET);
        slint::platform::update_timers_and_animations();
        assert_eq!(states(), before + 1, "the drag's step");
        assert!(state.borrow().sidecars[0].current().film.enabled);
        // What the writer thread was given, if anything, is written.
        crate::panel::saves::finish(&mut state.borrow_mut(), None);
        assert!(files() == was, "the sidecar changed");
        crate::testing::remove_scratch(state, &dir);
    }

    /// Each slider the run names moves the panel's edit, held.
    #[test]
    fn every_slider_moves_the_edit() {
        use clap::ValueEnum;
        for slider in Slider::value_variants() {
            let app = crate::testing::window(1);
            let (state, _worker) = crate::testing::state_for(&app, crate::testing::folder(1));
            app.invoke_select(0);
            let panel = || {
                let st = state.borrow();
                crate::panel::edit::read_edit(&app, &st.develop.edit, st.develop.target)
            };
            let was = panel();
            app.global::<crate::SliderHold>().set_held(true);
            slider.put(&app, 0.5);
            assert!(panel() != was, "{slider:?}");
        }
    }
}
