//! The Map module: the frames Library lists, on a map in its grid's
//! place, and the ways to give them a position there.
//!
//! What a frame's position is, is `panel::position`'s: this draws it
//! and writes it. A click on a mark selects its frames; a click on the
//! ground drops a pin, and Place puts the selection there, as frames
//! dropped on the map go where they are let go. A GPX track is drawn
//! with where it would put the frames that have no position yet; the
//! Geotag from GPX menu, opened from here over them, is what writes it.
//!
//! Nothing goes over the network until the online map is turned on
//! (`Settings::map_online`): without it there are no tiles, no names,
//! and no altitudes, and the rest works.
//!
//! The module follows taggpx, by Hervé Chaminaud (LGPL-3.0-or-later):
//! the pin, and the services asked.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use greycard_edit::meta::{Change, Position, Text};
use greycard_edit_io::geotag::{self, Outcome, Settings, WITHIN};
use greycard_edit_io::gpx::{self, Track};
use greycard_ui::map::{self, Mark, Spot, TileId, View};
use greycard_ui::map_tiles::{Picture, Tiles};
use greycard_ui::places::{self, Address, Found};
use greycard_ui::timeline::{self, Span};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::panel::browser::{chosen_frames, file_name, row_of};
use crate::panel::position::{self, Look};
use crate::panel::visited;
use crate::versions::Key;
use crate::worker::Worker;
use crate::{
    App, MapDot, MapFound, MapMark, MapState, MapTile, STATE, Shared, State, TimeBar, TimeMark,
    TimeTick, chooser, tr,
};

/// How far from a mark's middle a click still takes it, in pixels.
const REACH: f64 = 15.0;

/// The most tiles' pictures held: a large window shows about sixty.
const PICTURES: usize = 256;

/// How long before a tile that did not come is asked for again.
const AGAIN: Duration = Duration::from_secs(30);

/// How near a spot looked for by name is shown.
const NEAR_ZOOM: u8 = 14;

/// How much wheel is one zoom step, in pixels.
const WHEEL_STEP: f64 = 60.0;

/// How many files' XMPs are read before what they say is shown.
const BATCH: usize = 200;

/// How near two frames may be on the timeline before they are one mark,
/// and how far apart its axis is marked, in pixels.
const TIME_GATHER: f64 = 18.0;
const TIME_APART: f64 = 100.0;

/// How high the altitudes are drawn on the timeline, in pixels.
const PROFILE: f64 = 34.0;

/// Keys waiting for the pin's address, placed once it is known.
type Waiting = Vec<Key>;

#[derive(Debug)]
struct Pin {
    position: Position,
    /// Its name when a search found it.
    name: Option<String>,
    address: Address,
    altitude: Option<f64>,
    looking: bool,
    waiting: Waiting,
}

/// The module's state, in `Positions`.
#[derive(Debug, Default)]
pub(crate) struct Map(RefCell<Inner>);

#[derive(Debug, Default)]
struct Inner {
    view: View,
    /// The list the map was last brought to, and whether the view still
    /// follows its frames: until the user moves the map.
    place: Option<visited::Place>,
    following: bool,
    /// The cells that have a position, and where.
    frames: Vec<(usize, Spot)>,
    marks: Vec<Mark>,
    chosen: BTreeSet<usize>,
    current: Option<usize>,
    pin: Option<Pin>,
    track: Option<(Track, String)>,
    /// Where the track would put the cells with no position.
    landings: Vec<(usize, Spot)>,
    found: Vec<Found>,
    wheel: f64,
    tiles: Option<Tiles>,
    pictures: HashMap<TileId, slint::Image>,
    failed: HashMap<TileId, Instant>,
    reading: bool,
    /// When each frame listed was taken, in order, the frames with no
    /// time left out; the stretch of the timeline shown, and whether it
    /// still follows them; its marks, a run of `times` each.
    times: Vec<(i64, usize)>,
    span: Span,
    time_moved: bool,
    time_marks: Vec<std::ops::Range<usize>>,
    /// The moment under the timeline's pointer.
    cursor: Option<i64>,
    /// What the times and the landings were worked out for ([`listed`]).
    planned: u64,
}

/// Which lookup is the latest: one that lands or starts after another
/// was asked is let go.
static ASKED: std::sync::LazyLock<Arc<AtomicU64>> = std::sync::LazyLock::new(Default::default);

fn spot(p: Position) -> Spot {
    Spot::of(p.lat(), p.lon())
}

fn position_of(s: Spot) -> Option<Position> {
    let (lat, lon) = s.degrees();
    Position::new(lat, lon, None)
}

/// The language the services answer in.
fn tongue() -> String {
    match crate::i18n::selected() {
        "" => "en".into(),
        tag => tag.replace('_', "-"),
    }
}

/// Runs `land` on the window's thread, with its state.
fn on_window(app: &slint::Weak<App>, land: impl FnOnce(&Rc<Shared>, &App) + Send + 'static) {
    let app = app.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let (Some(app), Some(state)) = (app.upgrade(), STATE.with(|s| s.borrow().clone())) {
            land(&state, &app);
        }
    });
}

/// The positions, the selection, or the list have changed: the map again
/// from the frames listed. Nothing while another module is up.
pub(crate) fn refresh(st: &State, app: &App) {
    if !app.get_map_on() {
        return;
    }
    position::fill_cameras(st);
    let chosen: BTreeSet<usize> = chosen_frames(st).into_iter().collect();
    let mut unread = Vec::new();
    let mut frames = Vec::new();
    for &cell in &st.views.shown {
        let Some(file) = st.file_at(cell) else {
            continue;
        };
        if let Some(p) = position::shown(st, file, Look::Kept) {
            frames.push((cell, spot(p)));
        }
        if st.sidecars[file].meta.position.is_none() {
            let path = &st.files[file];
            if !position::beside_kept(st, path)
                && !st.views.library.offline.iter().any(|r| path.starts_with(r))
            {
                unread.push(path.clone());
            }
        }
    }
    let mut m = st.sheets.position.map.0.borrow_mut();
    let place = visited::place_of(st);
    if m.place != place {
        m.place = place;
        m.following = true;
        m.time_moved = false;
    }
    // Another list, or the index knowing more of this one: the times and
    // the landings again, out of whatever borrowed the state for this.
    if m.planned != listed(st) && !cfg!(test) {
        m.planned = listed(st);
        let app_weak = app.as_weak();
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let (Some(app), Some(state)) =
                (app_weak.upgrade(), STATE.with(|s| s.borrow().clone()))
            {
                replan(&mut state.borrow_mut(), &app);
            }
        });
    }
    // A frame selected elsewhere is brought into sight.
    if m.current != st.current && !m.following {
        let at = frames.iter().find(|(c, _)| Some(*c) == st.current);
        if let Some(&(_, s)) = at
            && !m.view.shows(s, 0.0)
        {
            m.view = m.view.centered(s);
        }
    }
    m.current = st.current;
    m.frames = frames;
    m.chosen = chosen;
    if m.following && m.view.laid_out() && !m.frames.is_empty() {
        m.fit();
    }
    m.gather();
    let store = app.global::<MapState>();
    store.set_placed(m.frames.len() as i32);
    store.set_total(st.views.shown.len() as i32);
    if !m.reading && !unread.is_empty() {
        m.reading = read_beside(app, unread);
    }
    store.set_reading(m.reading);
    m.draw(app, |cell| {
        st.file_at(cell).map(|f| file_name(&st.files[f]))
    });
}

/// The frames listed, their clocks' shifts, and how much the index knows
/// of them, as one number to tell when any has changed.
fn listed(st: &State) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    st.views.shown.hash(&mut h);
    for &c in &st.views.shown {
        if let Some(f) = st.file_at(c) {
            st.files[f].hash(&mut h);
            st.sidecars[f].meta.time_shift.hash(&mut h);
            st.views.index_ids.get(f).copied().flatten().hash(&mut h);
        }
    }
    h.finish()
}

/// The XMPs beside `paths` read for another tool's position, off the
/// window's thread, each batch shown as it lands.
fn read_beside(app: &App, paths: Vec<PathBuf>) -> bool {
    if cfg!(test) {
        return false;
    }
    let app_weak = app.as_weak();
    std::thread::Builder::new()
        .name("greycard map reads".into())
        .spawn(move || {
            let batches = paths.len().div_ceil(BATCH);
            for (i, batch) in paths.chunks(BATCH).enumerate() {
                let read: Vec<_> = batch
                    .iter()
                    .map(|p| (p.clone(), greycard_edit_io::xmp::gps_beside(p)))
                    .collect();
                let last = i + 1 == batches;
                on_window(&app_weak, move |state, app| {
                    let filtered = {
                        let st = state.borrow();
                        for (path, p) in read {
                            position::keep_beside(&st, path, p);
                        }
                        if last {
                            st.sheets.position.map.0.borrow_mut().reading = false;
                            app.global::<MapState>().set_reading(false);
                        }
                        refresh(&st, app);
                        last && st.views.filter.placed.is_some()
                    };
                    if filtered {
                        crate::panel::cull::refilter(state, app, false);
                    }
                });
            }
        })
        .inspect_err(|e| tracing::warn!("map: no thread to read positions: {e}"))
        .is_ok()
}

/// `rows` put in the list `model` holds, row by row, so an element on
/// screen is moved rather than made again.
fn put<T: Clone + PartialEq + 'static>(
    model: ModelRc<T>,
    set: impl FnOnce(ModelRc<T>),
    rows: Vec<T>,
) {
    let Some(held) = model.as_any().downcast_ref::<VecModel<T>>() else {
        set(ModelRc::new(VecModel::from(rows)));
        return;
    };
    while held.row_count() > rows.len() {
        held.remove(held.row_count() - 1);
    }
    for (i, row) in rows.into_iter().enumerate() {
        match held.row_data(i) {
            Some(now) if now == row => {}
            Some(_) => held.set_row_data(i, row),
            None => held.push(row),
        }
    }
}

impl Inner {
    fn fit(&mut self) {
        let spots: Vec<Spot> = self.frames.iter().map(|f| f.1).collect();
        self.view = self.view.fitted(spots, 60.0);
    }

    fn gather(&mut self) {
        let spots: Vec<Spot> = self.frames.iter().map(|f| f.1).collect();
        self.marks = map::gather(&spots, self.view.zoom());
    }

    fn cells_of(&self, mark: usize) -> Vec<usize> {
        self.marks.get(mark).map_or(Vec::new(), |m| {
            m.members.iter().map(|&i| self.frames[i].0).collect()
        })
    }

    /// The mark under a click, the nearest when two are.
    fn mark_at(&self, x: f64, y: f64) -> Option<usize> {
        self.marks
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let (mx, my) = self.view.place(m.spot);
                (i, (mx - x).hypot(my - y))
            })
            .filter(|&(_, d)| d <= REACH)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// The whole map on the window.
    fn draw(&mut self, app: &App, name: impl Fn(usize) -> Option<String>) {
        let store = app.global::<MapState>();
        let marks = (0..self.marks.len())
            .map(|i| {
                let cells = self.cells_of(i);
                let picked = cells.iter().filter(|c| self.chosen.contains(c)).count();
                let (x, y) = self.view.place(self.marks[i].spot);
                MapMark {
                    x: x as f32,
                    y: y as f32,
                    count: cells.len() as i32,
                    chosen: match picked {
                        0 => 0,
                        n if n == cells.len() => 2,
                        _ => 1,
                    },
                    name: match cells[..] {
                        [one] => name(one).unwrap_or_default(),
                        // Map: a mark over several frames, to a screen reader
                        _ => tr!("{n} frame" | "{n} frames" % cells.len()),
                    }
                    .into(),
                }
            })
            .collect();
        put(store.get_marks(), |m| store.set_marks(m), marks);
        self.draw_time(app, name);
        self.move_over(app);
    }

    /// What moves with the view: everything but what the marks are.
    fn move_over(&mut self, app: &App) {
        let store = app.global::<MapState>();
        let held = store.get_marks();
        for (i, m) in self.marks.iter().enumerate() {
            let (x, y) = self.view.place(m.spot);
            if let Some(mut row) = held.row_data(i)
                && (row.x != x as f32 || row.y != y as f32)
            {
                (row.x, row.y) = (x as f32, y as f32);
                held.set_row_data(i, row);
            }
        }
        let landings = self
            .landings
            .iter()
            .filter(|l| self.view.shows(l.1, -20.0))
            .map(|l| {
                let (x, y) = self.view.place(l.1);
                MapDot {
                    x: x as f32,
                    y: y as f32,
                }
            })
            .collect();
        put(store.get_landings(), |m| store.set_landings(m), landings);
        let line = self
            .track
            .as_ref()
            .map(|(t, _)| commands(t, &self.view))
            .unwrap_or_default();
        store.set_track(line.into());
        if let Some(p) = self.cursor.and_then(|at| self.track_at(at)) {
            let (x, y) = self.view.place(spot(p));
            store.set_spot_x(x as f32);
            store.set_spot_y(y as f32);
        }
        store.set_pin_on(self.pin.is_some());
        if let Some(pin) = &self.pin {
            let (x, y) = self.view.place(spot(pin.position));
            store.set_pin_x(x as f32);
            store.set_pin_y(y as f32);
            let (words, detail) = pin_words(pin);
            store.set_pin_words(words.into());
            store.set_pin_detail(detail.into());
        }
        self.draw_tiles(app);
    }

    /// The whole timeline on the window.
    fn draw_time(&mut self, app: &App, name: impl Fn(usize) -> Option<String>) {
        let store = app.global::<MapState>();
        let track = self.track.as_ref().map(|t| &t.0);
        let on = track.is_some() || !self.times.is_empty();
        store.set_time_on(on);
        if !self.time_moved || !self.span.laid_out() {
            let taken: Vec<i64> = self.times.iter().map(|t| t.0).collect();
            if let Some((from, to)) = timeline::stretch(track.and_then(Track::span), &taken) {
                self.span = self.span.over(from, to);
            }
        }
        if !on || !self.span.laid_out() {
            return;
        }
        let span = self.span;
        // The frames in sight, gathered from left to right.
        self.time_marks.clear();
        for (i, &(at, _)) in self.times.iter().enumerate() {
            if !span.shows(at) {
                continue;
            }
            match self.time_marks.last_mut() {
                Some(m) if span.x(at) - span.x(self.times[m.start].0) < TIME_GATHER => {
                    m.end = i + 1;
                }
                _ => self.time_marks.push(i..i + 1),
            }
        }
        let placed: BTreeSet<usize> = self.frames.iter().map(|f| f.0).collect();
        let landing: BTreeSet<usize> = self.landings.iter().map(|l| l.0).collect();
        let marks = self
            .time_marks
            .iter()
            .map(|run| {
                let run = &self.times[run.clone()];
                let picked = run.iter().filter(|t| self.chosen.contains(&t.1)).count();
                let x = run.iter().map(|t| span.x(t.0)).sum::<f64>() / run.len() as f64;
                TimeMark {
                    x: x as f32,
                    count: run.len() as i32,
                    chosen: match picked {
                        0 => 0,
                        n if n == run.len() => 2,
                        _ => 1,
                    },
                    // A run is said by what is left to do in it.
                    kind: if run.iter().any(|t| landing.contains(&t.1)) {
                        1
                    } else if run.iter().all(|t| placed.contains(&t.1)) {
                        2
                    } else {
                        0
                    },
                    name: match run {
                        [(_, one)] => name(*one).unwrap_or_default(),
                        _ => tr!("{n} frame" | "{n} frames" % run.len()),
                    }
                    .into(),
                }
            })
            .collect();
        put(store.get_time_marks(), |m| store.set_time_marks(m), marks);
        let offset = clock(span.at(0.0)).map_or(0, |c| {
            use chrono::Offset;
            i64::from(c.offset().fix().local_minus_utc())
        });
        let (axis, days) = span.marks(TIME_APART, offset);
        let ticks = axis
            .into_iter()
            .enumerate()
            .map(|(i, at)| {
                // The day once, at the axis's start.
                let form = match (days, i) {
                    (true, _) => "%Y-%m-%d",
                    (false, 0) => "%Y-%m-%d %H:%M",
                    (false, _) => "%H:%M",
                };
                TimeTick {
                    x: span.x(at) as f32,
                    text: clock(at)
                        .map(|c| c.format(form).to_string())
                        .unwrap_or_default()
                        .into(),
                }
            })
            .collect();
        put(store.get_time_ticks(), |m| store.set_time_ticks(m), ticks);
        let bars = track
            .into_iter()
            .flat_map(Track::segments)
            .filter_map(|s| Some((span.x(s.first()?.at), span.x(s.last()?.at))))
            .map(|(from, to)| TimeBar {
                x: from as f32,
                width: (to - from) as f32,
            })
            .collect();
        put(store.get_time_bars(), |m| store.set_time_bars(m), bars);
        let line = track.map(|t| profile(t, &span)).unwrap_or_default();
        store.set_time_profile(line.into());
        self.draw_cursor(app, name);
    }

    /// The frames of the mark at `x` on the timeline.
    fn time_cells_at(&self, x: f64) -> Vec<usize> {
        self.time_marks
            .iter()
            .map(|run| &self.times[run.clone()])
            .map(|run| {
                let mid = run.iter().map(|t| self.span.x(t.0)).sum::<f64>() / run.len() as f64;
                ((mid - x).abs(), run)
            })
            .filter(|(d, _)| *d <= TIME_GATHER / 2.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(Vec::new(), |(_, run)| run.iter().map(|t| t.1).collect())
    }

    /// The moment under the timeline's pointer, there and on the map.
    fn draw_cursor(&self, app: &App, name: impl Fn(usize) -> Option<String>) {
        let store = app.global::<MapState>();
        store.set_cursor_on(self.cursor.is_some());
        let Some(at) = self.cursor else {
            store.set_spot_on(false);
            return;
        };
        let x = self.span.x(at);
        store.set_cursor_x(x as f32);
        let found = self.track_at(at);
        store.set_spot_on(found.is_some());
        let mut words = vec![
            clock(at)
                .map(|c| c.format("%H:%M:%S").to_string())
                .unwrap_or_default(),
        ];
        if let Some(p) = found {
            let (sx, sy) = self.view.place(spot(p));
            store.set_spot_x(sx as f32);
            store.set_spot_y(sy as f32);
            words.extend(p.alt().map(|a| format!("{a:.0} m")));
        }
        match self.time_cells_at(x)[..] {
            [] => {}
            [one] => words.extend(name(one)),
            ref several => words.push(tr!("{n} frame" | "{n} frames" % several.len())),
        }
        store.set_cursor_words(words.join(" · ").into());
    }

    fn track_at(&self, at: i64) -> Option<Position> {
        let (track, _) = self.track.as_ref()?;
        geotag::locate(track, at, WITHIN * 1000).map(|m| m.position)
    }

    fn draw_tiles(&mut self, app: &App) {
        let store = app.global::<MapState>();
        let mut wanted = Vec::new();
        let rows = self
            .view
            .tiles()
            .into_iter()
            .map(|t| {
                let mut row = MapTile {
                    x: t.left.round() as f32,
                    y: t.top.round() as f32,
                    ..Default::default()
                };
                if !self.pictures.contains_key(&t.tile)
                    && self
                        .failed
                        .get(&t.tile)
                        .is_none_or(|at| at.elapsed() > AGAIN)
                {
                    wanted.push(t.tile);
                }
                // The tile, else the nearest one above it there is.
                let picture = (0..=6).find_map(|up| {
                    let (tile, left, top, side) = t.tile.above(up)?;
                    Some((self.pictures.get(&tile)?, left, top, side))
                });
                if let Some((picture, left, top, side)) = picture {
                    let across = f64::from(picture.size().width);
                    row.shown = true;
                    row.picture = picture.clone();
                    row.clip_x = (left * across) as i32;
                    row.clip_y = (top * across) as i32;
                    row.clip_size = ((side * across) as i32).max(1);
                }
                row
            })
            .collect();
        put(store.get_tiles(), |m| store.set_tiles(m), rows);
        if !store.get_online() || cfg!(test) {
            return;
        }
        let app_weak = app.as_weak();
        self.tiles
            .get_or_insert_with(|| {
                Tiles::start(move |tile, picture| {
                    on_window(&app_weak, move |state, app| {
                        let st = state.borrow();
                        let mut m = st.sheets.position.map.0.borrow_mut();
                        m.landed(app, tile, picture);
                    });
                })
            })
            .want(wanted);
    }

    fn landed(&mut self, app: &App, tile: TileId, picture: Option<Picture>) {
        if !app.global::<MapState>().get_online() {
            return;
        }
        match picture {
            None => {
                self.failed.insert(tile, Instant::now());
            }
            Some(p) => {
                let pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &p.rgba, p.width, p.height,
                );
                self.failed.remove(&tile);
                if self.pictures.len() >= PICTURES {
                    let seen: Vec<TileId> = self.view.tiles().iter().map(|t| t.tile).collect();
                    // Those far out are what a new spot shows first.
                    self.pictures.retain(|t, _| seen.contains(t) || t.z <= 4);
                }
                self.pictures.insert(tile, slint::Image::from_rgba8(pixels));
            }
        }
        if app.get_map_on() {
            self.draw_tiles(app);
        }
    }
}

/// A moment on this machine's clock, as the frames are matched.
fn clock(at: i64) -> Option<chrono::DateTime<chrono::Local>> {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(at).single()
}

/// The track's altitudes as a path's commands over `span`, the lowest at
/// the foot of [`PROFILE`] and each segment an area of its own; empty
/// when it has none.
fn profile(track: &Track, span: &Span) -> String {
    use std::fmt::Write;
    let heights = || {
        track
            .segments()
            .iter()
            .flatten()
            .filter_map(|p| p.position.alt())
    };
    let low = heights().fold(f64::INFINITY, f64::min);
    let high = heights().fold(f64::NEG_INFINITY, f64::max);
    if low > high {
        return String::new();
    }
    // A flat walk is drawn low, not as a mountain of its noise.
    let tall = (high - low).max(50.0);
    let mut out = String::new();
    for segment in track.segments() {
        let mut points: Vec<(f64, f64)> = Vec::new();
        for p in segment {
            let Some(alt) = p.position.alt() else {
                continue;
            };
            let x = span.x(p.at).clamp(-1e5, 1e5);
            if points.last().is_none_or(|l| x - l.0 >= 1.0) {
                let y = PROFILE - 2.0 - (alt - low) / tall * (PROFILE - 4.0);
                points.push((x, y));
            }
        }
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            continue;
        };
        let _ = write!(out, "M {:.1} {PROFILE} ", first.0);
        for (x, y) in &points {
            let _ = write!(out, "L {x:.1} {y:.1} ");
        }
        let _ = write!(out, "L {:.1} {PROFILE} Z ", last.0);
    }
    out
}

/// The track as a path's commands over `view`: what is in sight, with
/// points too near to tell apart left out.
fn commands(track: &Track, view: &View) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for segment in track.segments() {
        let mut pen: Option<(f64, f64)> = None;
        let mut before: Option<((f64, f64), bool)> = None;
        for (i, p) in segment.iter().enumerate() {
            let s = spot(p.position);
            let at = view.place(s);
            // A margin below zero is room around the view.
            let seen = view.shows(s, -200.0);
            if let Some((last, last_seen)) = before
                && (seen || last_seen)
            {
                let far = |a: (f64, f64)| (a.0.clamp(-1e5, 1e5), a.1.clamp(-1e5, 1e5));
                if pen.is_none() {
                    let (x, y) = far(last);
                    let _ = write!(out, "M {x:.1} {y:.1} ");
                    pen = Some(last);
                }
                let moved = pen.is_none_or(|q| (q.0 - at.0).hypot(q.1 - at.1) >= 2.0);
                if moved || i + 1 == segment.len() {
                    let (x, y) = far(at);
                    let _ = write!(out, "L {x:.1} {y:.1} ");
                    pen = Some(at);
                }
            } else {
                pen = None;
            }
            before = Some((at, seen));
        }
    }
    out
}

fn pin_words(pin: &Pin) -> (String, String) {
    let spot = Position::new(pin.position.lat(), pin.position.lon(), pin.altitude)
        .unwrap_or(pin.position)
        .to_string();
    let named = pin.name.clone().unwrap_or_else(|| pin.address.words());
    if pin.looking && named.is_empty() {
        // Map: the pin's card, while its place's name is asked for
        (spot, tr!("Looking up the place..."))
    } else if named.is_empty() {
        (spot, String::new())
    } else {
        (named, spot)
    }
}

/// The map after its view moved: `turn` moves it, and says whether the
/// marks are to be gathered again (another zoom).
fn moved(state: &Rc<Shared>, app: &App, by_hand: bool, turn: impl FnOnce(&View) -> View) {
    let st = state.borrow();
    let mut m = st.sheets.position.map.0.borrow_mut();
    let zoom = m.view.zoom();
    m.view = turn(&m.view);
    if by_hand {
        m.following = false;
    }
    if m.view.zoom() == zoom {
        m.move_over(app);
    } else {
        m.gather();
        m.draw(app, |c| st.file_at(c).map(|f| file_name(&st.files[f])));
    }
}

/// `cells` selected; with `adding`, put in or taken out of the
/// selection as Ctrl+click does in the grid.
fn select(state: &Rc<Shared>, app: &App, cells: Vec<usize>, adding: bool) {
    let set = {
        let st = state.borrow();
        let now = chosen_frames(&st);
        if !adding || now.is_empty() {
            cells.clone()
        } else if cells.iter().all(|c| now.contains(c)) {
            now.into_iter().filter(|c| !cells.contains(c)).collect()
        } else {
            greycard_ui::selection::union(&now, &cells)
        }
    };
    let (row, moves) = {
        let st = state.borrow();
        let keeps = st.current.is_some_and(|c| set.contains(&c));
        let row = set.first().and_then(|&c| row_of(&st, c));
        (row, !keeps)
    };
    if moves && let Some(row) = row {
        app.invoke_select(row as i32);
    }
    let mut st = state.borrow_mut();
    st.views.picked = if set.len() > 1 { set } else { Vec::new() };
    crate::panel::browser::show_set(&mut st, app);
}

/// Put the pin at `at`, any frames waiting on the one before placed
/// first, and ask what is there while the online map is on.
fn drop_pin(
    state: &Rc<Shared>,
    app: &App,
    worker: &Rc<Worker>,
    at: Position,
    name: Option<String>,
) {
    settle(state, app, worker);
    let online = app.global::<MapState>().get_online() && !cfg!(test);
    {
        let st = state.borrow();
        let mut m = st.sheets.position.map.0.borrow_mut();
        m.pin = Some(Pin {
            position: at,
            name,
            address: Address::default(),
            altitude: at.alt(),
            looking: online,
            waiting: Vec::new(),
        });
        m.move_over(app);
    }
    let ask = ASKED.fetch_add(1, Ordering::Relaxed) + 1;
    if online {
        look_up(app, ask, at);
    }
}

fn look_up(app: &App, ask: u64, at: Position) {
    let (app_weak, tag) = (app.as_weak(), tongue());
    let spawned = std::thread::Builder::new()
        .name("greycard map place".into())
        .spawn(move || {
            // A run of clicks asks about the last alone.
            std::thread::sleep(Duration::from_millis(300));
            if ASKED.load(Ordering::Relaxed) != ask {
                return;
            }
            let height = std::thread::spawn(move || places::altitude(at));
            let address = places::address(at, &tag);
            let altitude = height
                .join()
                .unwrap_or_else(|_| Err("the thread stopped".into()));
            on_window(&app_weak, move |state, app| {
                if ASKED.load(Ordering::Relaxed) != ask {
                    return;
                }
                let Some(worker) = WORKER.with(|w| w.borrow().clone()) else {
                    return;
                };
                {
                    let st = state.borrow();
                    let mut m = st.sheets.position.map.0.borrow_mut();
                    if let Some(pin) = &mut m.pin {
                        pin.looking = false;
                        match address {
                            Ok(a) => pin.address = a,
                            Err(e) => tracing::info!("map: no address: {e}"),
                        }
                        match altitude {
                            Ok(a) => pin.altitude = Some(a),
                            Err(e) => tracing::info!("map: no altitude: {e}"),
                        }
                    }
                    m.move_over(app);
                }
                settle(state, app, &worker);
            });
        });
    if let Err(e) = spawned {
        tracing::warn!("map: no thread to look a place up: {e}");
    }
}

thread_local! {
    /// The worker, for a lookup landing on the window's thread.
    static WORKER: RefCell<Option<Rc<Worker>>> = const { RefCell::new(None) };
}

/// Place the frames waiting on the pin with what is known of it.
fn settle(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>) {
    let ready = {
        let st = state.borrow();
        let mut m = st.sheets.position.map.0.borrow_mut();
        m.pin.as_mut().and_then(|pin| {
            pin.looking = false;
            let keys = std::mem::take(&mut pin.waiting);
            let at = Position::new(pin.position.lat(), pin.position.lon(), pin.altitude)?;
            (!keys.is_empty()).then(|| (keys, at, pin.address.clone()))
        })
    };
    if let Some((keys, at, address)) = ready {
        write(state, app, worker, keys, at, address);
    }
}

/// Frames `keys` placed at the pin: now, or once its place is known when
/// that is still being asked, so it is all one step to undo.
fn place(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>, keys: Vec<Key>) {
    let waits = {
        let st = state.borrow();
        let mut m = st.sheets.position.map.0.borrow_mut();
        let Some(pin) = &mut m.pin else { return };
        pin.waiting = keys;
        pin.looking
    };
    if !waits {
        settle(state, app, worker);
    }
}

fn write(
    state: &Rc<Shared>,
    app: &App,
    worker: &Rc<Worker>,
    keys: Vec<Key>,
    at: Position,
    address: Address,
) {
    let fills = app.global::<MapState>().get_fill_place() && !address.country.is_empty();
    crate::rows::request(
        state,
        app,
        worker,
        keys,
        crate::rows::Scope::File,
        crate::rows::Request::Position,
        Box::new(move |state, app, _, cells| {
            let cells: Vec<usize> = cells.into_iter().flatten().collect();
            let mut each = vec![Change::Position(Some(at))];
            if fills {
                // All three, so no part of another place stays behind.
                each.push(Change::Text(Text::City, address.city));
                each.push(Change::Text(Text::State, address.state));
                each.push(Change::Text(Text::Country, address.country));
            }
            let changes: Vec<(usize, Change)> = cells
                .iter()
                .flat_map(|&c| each.iter().map(move |change| (c, change.clone())))
                .collect();
            let next = {
                let mut st = state.borrow_mut();
                let next = crate::panel::browser::set_meta_each(&mut st, app, &changes);
                // After frames are placed on the map
                let said = tr!("placed {n} frame" | "placed {n} frames" % cells.len());
                crate::panel::plate::say_done(&mut st, app, said);
                next
            };
            if let Some(row) = next {
                app.invoke_select(row as i32);
            }
            replan(&mut state.borrow_mut(), app);
        }),
    );
}

/// Where the track would put the frames listed that have no position,
/// as the Geotag from GPX menu would as it opens, then the map again.
fn replan(st: &mut State, app: &App) {
    let track = st.sheets.position.map.0.borrow().track.clone();
    let mut times: Vec<(i64, usize)> = Vec::new();
    for cell in st.views.shown.clone() {
        let taken = st
            .file_at(cell)
            .and_then(|f| crate::panel::geotag::taken(st, f));
        if let Some(taken) = taken {
            let at = geotag::utc_of(taken, 0, crate::panel::geotag::local_offset);
            times.push((at, cell));
        }
    }
    times.sort_unstable();
    let mut landings = Vec::new();
    let mut without = 0;
    if let Some((track, _)) = &track {
        let cells: Vec<usize> = unplaced(st);
        without = cells.len();
        let frames: Vec<geotag::Frame> = cells
            .iter()
            .map(|&c| geotag::Frame {
                taken: st
                    .file_at(c)
                    .and_then(|f| crate::panel::geotag::taken(st, f)),
                has_position: false,
            })
            .collect();
        let settings = Settings {
            correction: 0,
            within: WITHIN,
            replace: false,
        };
        let plan = geotag::plan(
            &frames,
            track,
            crate::panel::geotag::local_offset,
            &settings,
        );
        landings = cells
            .into_iter()
            .zip(plan)
            .filter_map(|(c, o)| match o {
                Outcome::Placed { found, .. } => Some((c, spot(found.position))),
                _ => None,
            })
            .collect();
    }
    let store = app.global::<MapState>();
    store.set_track_on(track.is_some());
    store.set_landing_count(without as i32);
    store.set_track_words(
        track
            .map(|(_, names)| {
                tr!(
                    // Map: the GPX track's card; {placed} of the {n} frames
                    // with no position would land on the track
                    "{names}: {placed} of {n} frame not placed lands on it"
                        | "{names}: {placed} of {n} frames not placed land on it" % without,
                    names = names,
                    placed = landings.len()
                )
            })
            .unwrap_or_default()
            .into(),
    );
    let planned = listed(st);
    {
        let mut m = st.sheets.position.map.0.borrow_mut();
        m.landings = landings;
        m.times = times;
        m.planned = planned;
    }
    refresh(st, app);
}

fn unplaced(st: &State) -> Vec<usize> {
    st.views
        .shown
        .iter()
        .copied()
        .filter(|&c| {
            st.file_at(c)
                .is_some_and(|f| position::shown(st, f, Look::Kept).is_none())
        })
        .collect()
}

/// The track on the map, for the Geotag from GPX menu to open with.
pub(crate) fn track(st: &State, app: &App) -> Option<(Track, String)> {
    app.get_map_on()
        .then(|| st.sheets.position.map.0.borrow().track.clone())?
}

fn choose_track(state: &Rc<Shared>, app: &App) {
    let start = {
        let st = state.borrow();
        st.views
            .shown
            .first()
            .and_then(|&c| st.file_at(c))
            .and_then(|f| st.files[f].parent().map(PathBuf::from))
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("/"))
    };
    crate::panel::geotag::read_tracks(app, start, took);
}

fn took(
    st: &mut State,
    app: &App,
    read: anyhow::Result<Vec<(PathBuf, Result<Track, gpx::Error>)>>,
) {
    let read = match read {
        Ok(read) => read,
        Err(e) => {
            tracing::warn!("file chooser: {e:#}");
            crate::panel::plate::say_done(st, app, chooser::chooser_failed(&e));
            return;
        }
    };
    let (mut names, mut tracks) = (Vec::new(), Vec::new());
    for (path, track) in read {
        match track {
            Ok(track) => {
                names.push(file_name(&path));
                tracks.push(track);
            }
            Err(e) => {
                tracing::warn!("{}: {e}", path.display());
                let said = tr!(
                    // Map: a GPX file that could not be read
                    "{name} could not be read; see the log",
                    name = file_name(&path)
                );
                crate::panel::plate::say_done(st, app, said);
            }
        }
    }
    if tracks.is_empty() {
        return;
    }
    let track = Track::joined(tracks);
    {
        let mut m = st.sheets.position.map.0.borrow_mut();
        let spots: Vec<Spot> = track
            .segments()
            .iter()
            .flatten()
            .map(|p| spot(p.position))
            .collect();
        m.view = m.view.fitted(spots, 40.0);
        m.following = false;
        m.time_moved = false;
        m.track = Some((track, names.join(", ")));
    }
    replan(st, app);
}

/// The timeline after `turn` changed what it shows or points at.
fn time_moved(state: &Rc<Shared>, app: &App, turn: impl FnOnce(&mut Inner)) {
    let st = state.borrow();
    let mut m = st.sheets.position.map.0.borrow_mut();
    turn(&mut m);
    m.draw_time(app, |c| st.file_at(c).map(|f| file_name(&st.files[f])));
}

fn show_found(app: &App, m: &mut Inner, found: Vec<Found>) {
    let store = app.global::<MapState>();
    let rows: Vec<MapFound> = found
        .iter()
        .map(|f| MapFound {
            name: SharedString::from(&f.name),
            detail: SharedString::from(&f.detail),
        })
        .collect();
    m.found = found;
    store.set_searching(false);
    store.set_found(ModelRc::new(VecModel::from(rows)));
}

/// Go to a place and put the pin there.
fn go_to(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>, at: Position, name: Option<String>) {
    moved(state, app, true, |v| {
        v.centered(spot(at)).zoomed(
            i32::from(NEAR_ZOOM.max(v.zoom())) - i32::from(v.zoom()),
            v.centered(spot(at)).place(spot(at)),
        )
    });
    drop_pin(state, app, worker, at, name);
}

fn search(state: &Rc<Shared>, app: &App, worker: &Rc<Worker>, words: &str) {
    let words = words.trim().to_string();
    let store = app.global::<MapState>();
    {
        let st = state.borrow();
        show_found(app, &mut st.sheets.position.map.0.borrow_mut(), Vec::new());
    }
    if words.is_empty() {
        return;
    }
    if let Some(at) = places::typed_position(&words) {
        go_to(state, app, worker, at, None);
        return;
    }
    if !store.get_online() {
        // Map: a place searched for by name while the online map is off
        let said = tr!("turn on the online map to search by name");
        crate::panel::plate::say_done(&mut state.borrow_mut(), app, said);
        return;
    }
    store.set_searching(true);
    let (app_weak, tag) = (app.as_weak(), tongue());
    let spawned = std::thread::Builder::new()
        .name("greycard map search".into())
        .spawn(move || {
            let found = places::search(&words, &tag);
            on_window(&app_weak, move |state, app| {
                let said = match &found {
                    Ok(f) if f.is_empty() => {
                        // Map: a search that found nothing
                        Some(tr!("no place found for {words}", words = words))
                    }
                    Ok(_) => None,
                    Err(e) => {
                        tracing::warn!("map: search: {e}");
                        // Map: a search the network failed
                        Some(tr!("the place search did not answer; see the log"))
                    }
                };
                let mut st = state.borrow_mut();
                show_found(
                    app,
                    &mut st.sheets.position.map.0.borrow_mut(),
                    found.unwrap_or_default(),
                );
                if let Some(said) = said {
                    crate::panel::plate::say_done(&mut st, app, said);
                }
            });
        });
    if let Err(e) = spawned {
        tracing::warn!("map: no thread to search: {e}");
        store.set_searching(false);
    }
}

pub(crate) fn install(app: &App, state: &Rc<Shared>, worker: &Rc<Worker>) {
    WORKER.with(|w| *w.borrow_mut() = Some(worker.clone()));
    let store = app.global::<MapState>();
    // Each callback with the window, the state, and the worker in hand.
    macro_rules! on {
        ($hook:ident, |$app:ident, $state:ident, $worker:ident $(, $arg:ident)*| $body:expr) => {{
            let ($state, $worker, app_weak) = (state.clone(), worker.clone(), app.as_weak());
            store.$hook(move |$($arg),*| {
                let _ = &$worker;
                if let Some($app) = app_weak.upgrade() {
                    $body
                }
            });
        }};
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_map_shown(move || {
            if let Some(app) = app_weak.upgrade() {
                replan(&mut state.borrow_mut(), &app);
            }
        });
    }
    on!(on_resized, |app, state, _worker, w, h| {
        moved(&state, &app, false, |v| {
            v.resized(f64::from(w), f64::from(h))
        });
        let st = state.borrow();
        if st.sheets.position.map.0.borrow().following {
            refresh(&st, &app);
        }
    });
    on!(on_dragged, |app, state, _worker, dx, dy| moved(
        &state,
        &app,
        true,
        |v| v.dragged(f64::from(dx), f64::from(dy))
    ));
    on!(on_wheeled, |app, state, _worker, by, x, y| {
        let steps = {
            let st = state.borrow();
            let mut m = st.sheets.position.map.0.borrow_mut();
            m.wheel += f64::from(by) / WHEEL_STEP;
            let steps = m.wheel.trunc();
            m.wheel -= steps;
            steps as i32
        };
        if steps != 0 {
            moved(&state, &app, true, |v| {
                v.zoomed(steps, (f64::from(x), f64::from(y)))
            });
        }
    });
    on!(on_zoomed_at, |app, state, _worker, by, x, y| moved(
        &state,
        &app,
        true,
        |v| v.zoomed(by, (f64::from(x), f64::from(y)))
    ));
    on!(on_zoomed, |app, state, _worker, by| moved(
        &state,
        &app,
        true,
        |v| {
            // About the middle, which stays where it is.
            let middle = v.middle();
            v.zoomed(by, v.place(middle))
        }
    ));
    on!(on_time_resized, |app, state, _worker, w| {
        time_moved(&state, &app, |m| m.span = m.span.resized(f64::from(w)));
    });
    on!(on_time_hovered, |app, state, _worker, x| {
        let st = state.borrow();
        let mut m = st.sheets.position.map.0.borrow_mut();
        if m.span.laid_out() {
            m.cursor = Some(m.span.at(f64::from(x)));
            m.draw_cursor(&app, |c| st.file_at(c).map(|f| file_name(&st.files[f])));
        }
    });
    on!(on_time_left, |app, state, _worker| {
        let st = state.borrow();
        let mut m = st.sheets.position.map.0.borrow_mut();
        m.cursor = None;
        m.draw_cursor(&app, |_| None);
    });
    on!(on_time_dragged, |app, state, _worker, dx| {
        time_moved(&state, &app, |m| {
            m.span = m.span.dragged(f64::from(dx));
            m.time_moved = true;
        });
    });
    on!(on_time_wheeled, |app, state, _worker, by, x| {
        time_moved(&state, &app, |m| {
            m.span = m.span.zoomed(f64::from(by) / WHEEL_STEP, f64::from(x));
            m.time_moved = true;
        });
    });
    on!(on_time_fit, |app, state, _worker| {
        time_moved(&state, &app, |m| m.time_moved = false);
    });
    on!(on_time_clicked, |app, state, _worker, x, adding| {
        let (cells, at) = {
            let st = state.borrow();
            let m = st.sheets.position.map.0.borrow();
            let x = f64::from(x);
            (m.time_cells_at(x), m.track_at(m.span.at(x)))
        };
        if !cells.is_empty() {
            select(&state, &app, cells, adding);
        } else if let Some(at) = at {
            moved(&state, &app, true, |v| v.centered(spot(at)));
        }
    });
    on!(on_time_pressed, |app, state, _worker, i| {
        let cells: Vec<usize> = {
            let st = state.borrow();
            let m = st.sheets.position.map.0.borrow();
            usize::try_from(i)
                .ok()
                .and_then(|i| m.time_marks.get(i))
                .map(|run| m.times[run.clone()].iter().map(|t| t.1).collect())
                .unwrap_or_default()
        };
        if !cells.is_empty() {
            select(&state, &app, cells, false);
        }
    });
    on!(on_fit, |app, state, _worker| {
        let st = state.borrow();
        st.sheets.position.map.0.borrow_mut().following = true;
        refresh(&st, &app);
    });
    on!(on_clicked, |app, state, worker, x, y, adding| {
        let (x, y) = (f64::from(x), f64::from(y));
        let (cells, at) = {
            let st = state.borrow();
            let m = st.sheets.position.map.0.borrow();
            let cells = m.mark_at(x, y).map(|i| m.cells_of(i));
            (cells, position_of(m.view.spot_at(x, y)))
        };
        match (cells, at) {
            (Some(cells), _) => select(&state, &app, cells, adding),
            (None, Some(at)) if !adding => drop_pin(&state, &app, &worker, at, None),
            _ => {}
        }
    });
    on!(on_mark_pressed, |app, state, _worker, i| {
        let cells = {
            let st = state.borrow();
            let m = st.sheets.position.map.0.borrow();
            m.cells_of(usize::try_from(i).unwrap_or(usize::MAX))
        };
        if !cells.is_empty() {
            select(&state, &app, cells, false);
        }
    });
    on!(on_pin_cleared, |app, state, worker| {
        settle(&state, &app, &worker);
        ASKED.fetch_add(1, Ordering::Relaxed);
        let st = state.borrow();
        let mut m = st.sheets.position.map.0.borrow_mut();
        m.pin = None;
        m.move_over(&app);
    });
    on!(on_place, |app, state, worker| {
        let keys = crate::panel::browser::chosen_keys(&state.borrow());
        if !keys.is_empty() {
            place(&state, &app, &worker, keys);
        }
    });
    on!(on_dropped, |app, state, worker, row, x, y| {
        let (keys, at) = {
            let st = state.borrow();
            let Some(&cell) = usize::try_from(row)
                .ok()
                .and_then(|r| st.views.shown.get(r))
            else {
                return;
            };
            // The selection when the frame dragged is in it, as onto a
            // folder.
            let mut cells = chosen_frames(&st);
            if !cells.contains(&cell) {
                cells = vec![cell];
            }
            let keys: Vec<Key> = cells.into_iter().filter_map(|c| st.key_of(c)).collect();
            let m = st.sheets.position.map.0.borrow();
            (keys, position_of(m.view.spot_at(x.into(), y.into())))
        };
        if let Some(at) = at {
            drop_pin(&state, &app, &worker, at, None);
            place(&state, &app, &worker, keys);
        }
    });
    on!(on_searched, |app, state, worker, words| search(
        &state, &app, &worker, &words
    ));
    on!(on_found_picked, |app, state, worker, i| {
        let found = {
            let st = state.borrow();
            let m = st.sheets.position.map.0.borrow();
            usize::try_from(i)
                .ok()
                .and_then(|i| m.found.get(i).cloned())
        };
        if let Some(found) = found {
            {
                let st = state.borrow();
                show_found(&app, &mut st.sheets.position.map.0.borrow_mut(), Vec::new());
            }
            go_to(&state, &app, &worker, found.position, Some(found.name));
        }
    });
    on!(on_found_closed, |app, state, _worker| {
        let st = state.borrow();
        show_found(&app, &mut st.sheets.position.map.0.borrow_mut(), Vec::new());
    });
    on!(on_filter_picked, |app, state, _worker, which| {
        state.borrow_mut().views.filter.placed = match which.as_str() {
            "with" => Some(true),
            "without" => Some(false),
            _ => None,
        };
        crate::panel::cull::apply_filter(&state, &app);
        replan(&mut state.borrow_mut(), &app);
    });
    on!(on_track_asked, |app, state, _worker| choose_track(
        &state, &app
    ));
    on!(on_track_cleared, |app, state, _worker| {
        let mut st = state.borrow_mut();
        st.sheets.position.map.0.borrow_mut().track = None;
        replan(&mut st, &app);
    });
    on!(on_track_geotag, |app, state, _worker| {
        let cells = unplaced(&state.borrow());
        if !cells.is_empty() {
            select(&state, &app, cells, false);
            crate::panel::geotag::ask(&state, &app);
        }
    });
    on!(on_online_changed, |app, state, _worker| {
        let on = app.global::<MapState>().get_online();
        let st = state.borrow();
        crate::panel::prefs::keep(&st, |s| s.map_online = on);
        let mut m = st.sheets.position.map.0.borrow_mut();
        if !on {
            // Nothing asked for from here on, nor drawn.
            ASKED.fetch_add(1, Ordering::Relaxed);
            m.tiles = None;
            m.pictures.clear();
            m.failed.clear();
        }
        m.move_over(&app);
    });
    on!(on_credit, |_app, _state, _worker| {
        if let Err(e) = crate::web::open_url("https://www.openstreetmap.org/copyright") {
            tracing::warn!("map: no browser opened: {e}");
        }
    });
}

#[cfg(test)]
mod tests {
    use greycard_edit::meta::Place;

    use super::*;
    use crate::testing::{folder, state_for, window};

    /// The module over a folder: a click drops the pin, Place puts the
    /// selection there as one step that undo takes back, a click on the
    /// mark selects it again, and the position filter lists the rest.
    #[test]
    fn a_pin_places_the_selection_and_its_mark_selects_it() {
        let app = window(3);
        let (state, _worker) = state_for(&app, folder(3));
        app.invoke_workspace_asked("map".into());
        assert_eq!(app.get_module(), "map");
        app.invoke_select(0);
        let map = app.global::<MapState>();
        map.invoke_resized(600.0, 400.0);
        map.invoke_clicked(200.0, 150.0, false);
        assert!(map.get_pin_on());
        map.invoke_place();
        let here = state.borrow().sidecars[0].meta.position;
        assert!(matches!(here, Some(Place::At(_))), "{here:?}");
        assert_eq!((map.get_placed(), map.get_total()), (1, 3));

        app.invoke_select(2);
        let mark = map.get_marks().row_data(0).expect("a mark");
        map.invoke_clicked(mark.x, mark.y, false);
        assert_eq!(state.borrow().current, Some(0));

        map.invoke_filter_picked("without".into());
        assert_eq!(state.borrow().views.shown.len(), 2);
        map.invoke_filter_picked("".into());

        app.invoke_undo();
        assert_eq!(state.borrow().sidecars[0].meta.position, None);
        assert_eq!(map.get_placed(), 0);
        app.invoke_workspace_asked("library".into());
        assert_eq!(app.get_module(), "library");
    }

    /// The timeline by the pointer alone: a rest on it says where the
    /// track was, a frame's mark selects it, the track centers the map,
    /// the wheel and a drag change the time shown, and the button brings
    /// it all back.
    #[test]
    fn the_timeline_follows_the_pointer() {
        use i_slint_backend_testing::ElementHandle;
        use slint::platform::WindowEvent;

        let app = window(3);
        let (state, _worker) = state_for(&app, folder(3));
        let start = geotag::utc_of(1_784_023_200, 0, crate::panel::geotag::local_offset);
        {
            let mut st = state.borrow_mut();
            for (i, minute) in ["10", "30", "50"].into_iter().enumerate() {
                let taken = format!("2026-07-14T10:{minute}:00");
                crate::panel::time_shift::seed(&mut st, i, taken);
            }
            // An hour's walk north, and up.
            let points = (0..=60).map(|m| gpx::Point {
                at: start + m * 60_000,
                position: Position::new(45.0 + m as f64 / 600.0, 6.0, Some(1000.0 + m as f64))
                    .unwrap(),
            });
            let mut m = st.sheets.position.map.0.borrow_mut();
            m.track = Some((Track::new([points.collect()]), "walk.gpx".into()));
        }
        let settle = || {
            for _ in 0..4 {
                slint::platform::update_timers_and_animations();
                let _ = app.window().take_snapshot();
            }
        };
        app.invoke_workspace_asked("map".into());
        settle();
        let map = app.global::<MapState>();
        assert!(map.get_time_on());
        let lane = ElementHandle::find_by_element_id(&app, "Timeline::ta")
            .next()
            .expect("the timeline");
        // Its marks come once it is laid out.
        settle();
        assert_eq!(map.get_time_marks().row_count(), 3);
        let (at, size) = (lane.absolute_position(), lane.size());
        let (left, high) = (at.x, at.y + 5.0);
        let point = |x: f32| slint::LogicalPosition::new(left + x, high);
        let rest = |x: f32| {
            app.window()
                .dispatch_event(WindowEvent::PointerMoved { position: point(x) });
            settle();
        };

        // Halfway is half past ten, 1030 meters up.
        rest(size.width / 2.0);
        assert!(map.get_cursor_on() && map.get_spot_on());
        let words = map.get_cursor_words();
        assert!(
            words.contains("10:30") || words.contains("10:29"),
            "{words}"
        );
        assert!(words.contains("1030 m"), "{words}");

        // A frame's mark selects it.
        let mark = map.get_time_marks().row_data(2).unwrap();
        crate::testing::click(&app, left + mark.x, high);
        settle();
        assert_eq!(state.borrow().current, Some(2));

        // The track elsewhere centers the map on where it was.
        let quarter = size.width / 4.0;
        crate::testing::click(&app, left + quarter, high);
        settle();
        rest(quarter);
        let middle = {
            let st = state.borrow();
            let view = st.sheets.position.map.0.borrow().view;
            view.place(view.middle())
        };
        assert!((f64::from(map.get_spot_x()) - middle.0).abs() < 2.0);
        assert!((f64::from(map.get_spot_y()) - middle.1).abs() < 2.0);
        assert_eq!(state.borrow().current, Some(2), "no other frame selected");

        // The wheel up zooms in: the marks move apart.
        let apart = || {
            let marks = map.get_time_marks();
            marks.row_data(1).unwrap().x - marks.row_data(0).unwrap().x
        };
        let whole = apart();
        app.window().dispatch_event(WindowEvent::PointerScrolled {
            position: point(size.width / 3.0),
            delta_x: 0.0,
            delta_y: 120.0,
        });
        settle();
        assert!(apart() > whole * 1.2, "{} from {whole}", apart());

        // A drag moves the time with the pointer, and selects nothing.
        let before = map.get_time_marks().row_data(1).unwrap().x;
        let from = size.width * 0.6;
        crate::testing::drag(
            &app,
            &[
                (left + from, high),
                (left + from - 20.0, high),
                (left + from - 40.0, high),
            ],
        );
        settle();
        let after = map.get_time_marks().row_data(1).unwrap().x;
        assert!((before - after - 40.0).abs() < 1.0, "{before} to {after}");
        assert_eq!(state.borrow().current, Some(2));

        // The button shows all of it again.
        let fit = ElementHandle::find_by_element_id(&app, "Timeline::whole")
            .next()
            .expect("the button");
        let (at, size) = (fit.absolute_position(), fit.size());
        crate::testing::click(&app, at.x + size.width / 2.0, at.y + size.height / 2.0);
        settle();
        assert!((apart() - whole).abs() < 1.0);

        // The pointer gone, so is the moment.
        app.window().dispatch_event(WindowEvent::PointerExited);
        settle();
        assert!(!map.get_cursor_on() && !map.get_spot_on());
    }
}
