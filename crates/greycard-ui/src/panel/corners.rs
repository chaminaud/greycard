//! What the window shows of the crop's corners past the picture's edge
//! (`Geometry::fills_edge`): asked of the worker once the picture and its
//! geometry rest (`Job::Edges`), the picture mirrored until they land,
//! and black where they cannot be made, as with the fill off.
//!
//! What was made is shown for the develop and the reach it was made for
//! and no other: a develop landed or a crop reaching further is mirrored
//! until its own are here.

use std::sync::Arc;

use greycard_edit::Edit;
use greycard_engine::ai::NoFill;
use greycard_render::edges::{Edges, Reach};
use slint::ComponentHandle;

use crate::render::PastEdge;
use crate::worker::Job;
use crate::{App, State, WORKER};

/// The develop and the reach an ask is of.
type Of = (u64, Reach);

/// How often one ask is made again that the worker had other work ahead
/// of: a develop on its way brings an ask of its own, so once or twice
/// is all it takes.
const TRIES: u8 = 3;

#[derive(Default)]
pub(crate) struct Corners {
    /// The last ask, and how often it was made.
    asked: Option<(Of, u8)>,
    /// What the last ask answered came to: none where it was refused.
    got: Option<(Of, Option<Arc<Edges>>)>,
    /// The develop of the edit's a picture put up again after the Original
    /// is, by the generation it went up under (`original::Shown::put_up`).
    stands_for: Option<(u64, u64)>,
    /// The last ask is still to be answered.
    waits: bool,
    /// The switch was just turned on: a failure kept is let go.
    again: bool,
}

/// The worker's develop that is on screen.
pub(crate) fn generation(st: &State) -> u64 {
    let drawn = st.develop.drawn_generation;
    match st.develop.corners.stands_for {
        Some((up, of)) if up == drawn => of,
        _ => drawn,
    }
}

/// The picture of develop `of` goes up again as `generation`.
pub(crate) fn stands_for(st: &mut State, generation: u64, of: u64) {
    st.develop.corners.stands_for = Some((generation, of));
}

/// How far the picture on screen reaches past its edge under `edit`,
/// where the edit fills that and the picture is the open frame's own.
fn reach(st: &State, edit: &Edit) -> Option<Reach> {
    if !edit.geometry.fills_edge() {
        return None;
    }
    crate::panel::viewport::own_develop(st)?;
    let ((w, h), _) = crate::panel::viewport::drawn_picture(st);
    let camera = crate::panel::viewport::camera_crop(st);
    Reach::of(&edit.geometry, w as usize, h as usize, camera)
        .ok()
        .flatten()
}

/// What the view of `edit` shows past the picture's edge, what was made
/// for it put up on the card and let go of when it no longer is.
fn shown(st: &mut State, edit: &Edit) -> PastEdge {
    let of = reach(st, edit).map(|r| (generation(st), r));
    let lag = crate::panel::viewport::own_develop(st).unwrap_or(0);
    // Black, too, where the card has no room for what was made.
    let no_room = st
        .develop
        .renderer
        .as_ref()
        .is_some_and(|r| r.edges_refused());
    let past = match (&of, &st.develop.corners.got) {
        (None, _) => PastEdge::Empty,
        (Some(of), Some((made, Some(_)))) if of == made && lag == 0 && !no_room => PastEdge::Filled,
        // One refused is likely refused again: black until one is made.
        (Some(_), Some((_, None))) => PastEdge::Empty,
        (Some(of), Some((made, Some(_)))) if of == made && no_room => PastEdge::Empty,
        _ => PastEdge::Mirrored,
    };
    // Kept while the reach alone moves, so a crop moved out and back
    // shows it again; not past its develop or the switch.
    let keep = of.is_some_and(
        |(g, _)| matches!(&st.develop.corners.got, Some(((made, _), _)) if *made == g),
    );
    let made = match &st.develop.corners.got {
        Some((_, Some(edges))) if keep => Some(edges.clone()),
        _ => None,
    };
    if let Some(renderer) = st.develop.renderer.as_mut() {
        renderer.set_edges(made);
    }
    past
}

/// What a view shows past the picture's edge, and where: a crop being
/// drawn is filled within itself alone.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Past {
    pub(crate) shows: PastEdge,
    pub(crate) within: Option<[f32; 4]>,
}

/// A frame of the window's draw under `edit`, of `frame` of the turned
/// picture: the corners asked for where they are due, and what is shown
/// of them, for the view and for the red marks along the edge.
pub(crate) fn frame(
    st: &mut State,
    app: &App,
    edit: &Edit,
    frame: greycard_edit::geometry::Frame,
) -> Past {
    ask(st, app, edit);
    let shows = shown(st, edit);
    let filled = shows == PastEdge::Filled;
    if app.get_corners_filled() != filled {
        app.set_corners_filled(filled);
    }
    let within = (shows != PastEdge::Empty && app.get_crop_mode()).then(|| {
        let (w, h) = st.develop.source_size;
        let (w, h) = (w as f32, h as f32);
        let camera = crate::panel::viewport::camera_crop(st);
        let c = edit.geometry.effective_crop(w, h, camera);
        within(c, edit.geometry.plane_size(w, h), frame.origin)
    });
    Past { shows, within }
}

/// The crop `c` on the turned picture's `plane`, in the pixels of the
/// frame drawn from `origin`: what is filled while cropping, where the
/// frame is all of the turned picture. Left, top, right, and bottom.
fn within(c: greycard_edit::geometry::Crop, plane: (f32, f32), origin: (f32, f32)) -> [f32; 4] {
    [
        c.x * plane.0 - origin.0,
        c.y * plane.1 - origin.1,
        (c.x + c.w) * plane.0 - origin.0,
        (c.y + c.h) * plane.1 - origin.1,
    ]
}

/// Ask the worker for the corners of `edit` once the picture on screen is
/// its own whole develop and nothing of the geometry is in hand: not
/// while cropping, where every drag is another reach.
fn ask(st: &mut State, app: &App, edit: &Edit) {
    let Some(reach) = reach(st, edit) else {
        // Another frame, or the fill off: a refusal is not held against
        // the next.
        let gone = !edit.geometry.fills_edge() || st.develop.held.is_some();
        if gone && (st.develop.corners.asked.is_some() || st.develop.corners.got.is_some()) {
            st.develop.corners.asked = None;
            st.develop.corners.got = None;
            st.develop.corners.waits = false;
        }
        return;
    };
    let rests = crate::panel::original::edit_picture_whole(st)
        && !st.develop.original.on
        && st.develop.peek.is_none()
        && st.develop.live.is_none()
        && !st.develop.debounce.running()
        && !app.get_crop_mode()
        && !crate::panel::crop::geometry_held(app)
        && crate::panel::viewport::own_develop(st) == Some(0);
    if !rests {
        return;
    }
    let of = (generation(st), reach);
    // The worker's last develop is the Original's, not the picture put
    // back: what is not made yet is made from the edit's next.
    let put_back = of.0 != st.develop.drawn_generation;
    if put_back
        && !st
            .develop
            .corners
            .got
            .as_ref()
            .is_some_and(|(g, _)| *g == of)
    {
        crate::panel::original::develop_put_back(st, app);
        return;
    }
    let corners = &mut st.develop.corners;
    let answered = corners.got.as_ref().is_some_and(|(g, _)| *g == of);
    let tries = match corners.asked {
        Some((asked, tries)) if asked == of => tries,
        _ => 0,
    };
    // Asked and not answered yet, or answered.
    if (answered || corners.waiting(of)) && !corners.again {
        return;
    }
    corners.asked = Some((of, tries + 1));
    corners.waits = true;
    let again = std::mem::take(&mut corners.again);
    WORKER.with(|w| {
        if let Some(w) = &*w.borrow() {
            w.send(Job::Edges {
                reach,
                generation: of.0,
                again,
            });
        }
    });
}

/// Whether the corners of the picture on screen are asked for and still
/// to come: a picture taken of the window waits for them.
pub(crate) fn coming(st: &State) -> bool {
    let asked = st.develop.corners.asked;
    st.develop.corners.waits && asked.is_some_and(|((g, _), _)| g == generation(st))
}

/// The worker's answer to an ask.
pub(crate) fn landed(
    st: &mut State,
    app: &App,
    generation: u64,
    reach: Reach,
    edges: Result<Arc<Edges>, NoFill>,
) {
    let corners = &mut st.develop.corners;
    if !corners
        .asked
        .is_some_and(|(of, _)| of == (generation, reach))
    {
        return;
    }
    corners.waits = false;
    // Given up for other work: asked for again on the next frame, until
    // that has happened too often to go on with.
    let given_up = matches!(edges, Err(NoFill::GivenUp));
    if !given_up || corners.asked.is_some_and(|(_, tries)| tries >= TRIES) {
        corners.got = Some(((generation, reach), edges.ok()));
    }
    app.window().request_redraw();
}

/// The fill turned on: what failed before is asked for again, and its
/// model offered where it is not downloaded, as choosing a Fill does.
pub(crate) fn turned_on(st: &mut State, app: &App) {
    let corners = &mut st.develop.corners;
    corners.got = None;
    corners.asked = None;
    corners.again = true;
    let missing = st
        .develop
        .store
        .as_ref()
        .is_some_and(|s| !s.have(&greycard_ai::FILL));
    if missing && !st.sheets.fetching {
        st.sheets.declined.retain(|d| *d != greycard_ai::FILL.id);
        crate::panel::assets::offer_model(st, app, &greycard_ai::FILL, false);
    }
}

/// A model landed: corners refused for want of it are asked for again.
pub(crate) fn model_landed(st: &mut State, app: &App) {
    let corners = &mut st.develop.corners;
    if matches!(corners.got, Some((_, None))) {
        corners.got = None;
        corners.asked = None;
        corners.again = true;
        app.window().request_redraw();
    }
}

impl Corners {
    fn waiting(&self, of: Of) -> bool {
        self.waits && self.asked.is_some_and(|(asked, _)| asked == of)
    }
}

#[cfg(test)]
mod tests;
