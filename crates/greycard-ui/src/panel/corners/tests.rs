use super::*;
use crate::testing::{click_switch_by_id, retouch_state, state_for, window};
use greycard_edit::Geometry;
use greycard_edit::geometry::Crop;

const SWITCH: &str = "CropSection::fill-edge-toggle";

/// A geometry with a crop past the turned picture's corners.
fn past(angle: f32, fill_edge: bool) -> Geometry {
    Geometry {
        angle,
        crop: Some(Crop::of([0.0, 0.0, 1.0, 1.0])),
        past_edge: true,
        fill_edge,
        ..Geometry::default()
    }
}

fn edit(angle: f32) -> Edit {
    Edit {
        geometry: past(angle, true),
        ..Edit::default()
    }
}

/// A frame open and its develop on screen, whole.
fn developed() -> (
    App,
    std::rc::Rc<crate::Shared>,
    std::rc::Rc<crate::worker::Worker>,
) {
    let app = window(1);
    let (state, worker) = state_for(&app, crate::testing::folder(1));
    app.invoke_select(0);
    app.set_placeholder(false);
    {
        let mut st = state.borrow_mut();
        st.develop.held = None;
        st.develop.peek = None;
        st.develop.live = None;
        st.develop.debounce.stop();
        st.develop.shown_size = (600, 400);
        st.develop.source_size = (600, 400);
        st.develop.image_size = (600, 400);
        st.develop.shown_turn = Some((0, crate::panel::edit::current_turn(&st)));
        st.develop.drawn_generation = st.develop.generation;
    }
    (app, state, worker)
}

fn made(reach: Reach) -> Arc<Edges> {
    let grey = half::f16::from_f32(0.5);
    let strips = reach
        .strips(600, 400)
        .map(|r| r.map(|r| vec![grey; r.width * r.height * 3].into()));
    Arc::new(Edges::new((600, 400), reach, strips).expect("its sizes"))
}

/// How many of the switch are built.
fn built(app: &App) -> usize {
    i_slint_backend_testing::ElementHandle::find_by_element_id(app, SWITCH).count()
}

/// The switch shows under a crop let past the edge and nowhere else,
/// writes the edit's `fill_edge`, and goes off with a reset.
#[test]
fn the_switch_writes_the_edit_and_a_reset_turns_it_off() {
    let app = window(1);
    let (state, _worker) = retouch_state(&app);
    state.borrow_mut().develop.source_size = (6000, 4000);
    app.set_panel_tab("Crop".into());
    app.set_crop_mode(true);
    crate::panel::crop::show_geometry(&Geometry::default(), &app);
    crate::testing::settle(&app);
    crate::testing::by_id(&app, "CropSection::past-edge-toggle");
    assert_eq!(built(&app), 0, "nothing to fill");
    crate::panel::crop::show_geometry(&past(10.0, false), &app);
    crate::testing::settle(&app);
    assert!(!crate::panel::crop::read_geometry(&app).fill_edge, "off");
    // Turned on, a refusal kept is let go of.
    state.borrow_mut().develop.corners.got = Some(((1, Reach::default()), None));
    click_switch_by_id(&app, SWITCH);
    {
        let corners = &state.borrow().develop.corners;
        assert!(corners.got.is_none() && corners.again);
    }
    assert_eq!(crate::panel::crop::read_geometry(&app), past(10.0, true));
    click_switch_by_id(&app, SWITCH);
    assert_eq!(crate::panel::crop::read_geometry(&app), past(10.0, false));
    crate::panel::crop::show_geometry(&past(10.0, true), &app);
    app.invoke_geometry_reset();
    assert_eq!(crate::panel::crop::read_geometry(&app), Geometry::default());
}

/// The corners are mirrored until the fill lands, and what was made is
/// shown for its own develop and reach only.
#[test]
fn a_fill_is_shown_for_its_own_geometry_and_develop_only() {
    let (app, state, _worker) = developed();
    let st = &mut *state.borrow_mut();
    let near = edit(5.0);
    assert_eq!(shown(st, &near), PastEdge::Mirrored);
    ask(st, &app, &near);
    let ((generation, reach), tries) = st.develop.corners.asked.expect("asked for");
    assert_eq!((generation, tries), (st.develop.drawn_generation, 1));
    // Asked for once.
    ask(st, &app, &near);
    assert_eq!(st.develop.corners.asked, Some(((generation, reach), 1)));
    assert!(coming(st));
    landed(st, &app, generation, reach, Ok(made(reach)));
    assert!(!coming(st));
    assert_eq!(shown(st, &near), PastEdge::Filled);

    // A turn that reaches further: not the last one's fill.
    let far = edit(35.0);
    assert_eq!(shown(st, &far), PastEdge::Mirrored);
    ask(st, &app, &far);
    let ((_, further), _) = st.develop.corners.asked.unwrap();
    assert_ne!(further, reach);
    // The first reach's answer again, late: it is not this one's.
    landed(st, &app, generation, reach, Ok(made(reach)));
    assert!(coming(st));
    assert_eq!(shown(st, &far), PastEdge::Mirrored);
    landed(st, &app, generation, further, Ok(made(further)));
    assert_eq!(shown(st, &far), PastEdge::Filled);

    // A newer develop on screen is another picture.
    st.develop.generation += 1;
    st.develop.drawn_generation = st.develop.generation;
    assert_eq!(shown(st, &far), PastEdge::Mirrored);
    ask(st, &app, &far);
    assert_eq!(
        st.develop.corners.asked,
        Some(((generation + 1, further), 1))
    );

    // The switch off, or the crop held on the picture: as before.
    let mut off = far.clone();
    off.geometry.fill_edge = false;
    assert_eq!(shown(st, &off), PastEdge::Empty);
    ask(st, &app, &off);
    assert!(st.develop.corners.asked.is_none() && st.develop.corners.got.is_none());
    let mut held = far.clone();
    held.geometry.past_edge = false;
    assert_eq!(shown(st, &held), PastEdge::Empty);
}

/// No ask while cropping, nor of a develop another follows: each step
/// of a drag would be one.
#[test]
fn nothing_is_asked_for_until_the_edit_rests() {
    let (app, state, _worker) = developed();
    let st = &mut *state.borrow_mut();
    let e = edit(5.0);
    app.set_crop_mode(true);
    ask(st, &app, &e);
    assert!(st.develop.corners.asked.is_none(), "cropping");
    assert_eq!(shown(st, &e), PastEdge::Mirrored);
    app.set_crop_mode(false);
    app.set_angle_moving(true);
    ask(st, &app, &e);
    assert!(st.develop.corners.asked.is_none(), "the angle in hand");
    app.set_angle_moving(false);
    st.develop.generation += 1;
    ask(st, &app, &e);
    assert!(st.develop.corners.asked.is_none(), "a develop on its way");
    st.develop.drawn_generation = st.develop.generation;
    ask(st, &app, &e);
    assert!(st.develop.corners.asked.is_some());
}

/// Refused, the corners are black as with the fill off, and are not
/// asked for again until the switch is turned on again; given up for
/// other work, they are asked for again a few times.
#[test]
fn a_refusal_leaves_the_corners_black() {
    let (app, state, _worker) = developed();
    let st = &mut *state.borrow_mut();
    let e = edit(5.0);
    for tries in 1..=TRIES {
        assert_eq!(shown(st, &e), PastEdge::Mirrored);
        ask(st, &app, &e);
        let ((g, r), asked) = st.develop.corners.asked.unwrap();
        assert_eq!(asked, tries);
        landed(st, &app, g, r, Err(NoFill::GivenUp));
    }
    assert_eq!(shown(st, &e), PastEdge::Empty);
    let last = st.develop.corners.asked;
    ask(st, &app, &e);
    assert_eq!(st.develop.corners.asked, last, "not asked again");
    assert!(!coming(st));

    turned_on(st, &app);
    ask(st, &app, &e);
    let ((g, r), asked) = st.develop.corners.asked.unwrap();
    assert_eq!(asked, 1);
    landed(st, &app, g, r, Ok(made(r)));
    assert_eq!(shown(st, &e), PastEdge::Filled);
}

/// While cropping, the crop alone is filled: its corners in the pixels
/// of the turned picture's frame.
#[test]
fn the_crop_is_what_is_filled_while_cropping() {
    let c = Crop::of([0.25, 0.1, 0.5, 0.6]);
    let on = within(c, (800.0, 1000.0), (-20.0, 40.0)).map(|v| v.round());
    assert_eq!(on, [220.0, 60.0, 620.0, 660.0]);
}

/// The edit's picture put up again after the Original is the develop it
/// was: its fill is shown without another ask.
#[test]
fn a_picture_put_up_again_keeps_its_fill() {
    let (app, state, _worker) = developed();
    let st = &mut *state.borrow_mut();
    let e = edit(5.0);
    ask(st, &app, &e);
    let ((g, r), _) = st.develop.corners.asked.unwrap();
    landed(st, &app, g, r, Ok(made(r)));
    st.develop.generation += 2;
    st.develop.drawn_generation = st.develop.generation;
    stands_for(st, st.develop.generation, g);
    assert_eq!(generation(st), g);
    assert_eq!(shown(st, &e), PastEdge::Filled);
    let at = st.develop.generation;
    ask(st, &app, &e);
    assert_eq!(st.develop.generation, at, "nothing to make");
    // At another reach there is, and the worker's last develop is the
    // Original's: the edit develops again first.
    ask(st, &app, &edit(35.0));
    assert_eq!(st.develop.generation, at + 1);
    assert_eq!(
        st.develop.corners.asked,
        Some(((g, r), 1)),
        "not of that one"
    );
}

/// A picture taken of the window waits for the corners asked for.
#[test]
fn a_capture_waits_for_the_corners() {
    use crate::panel::startup::nothing_to_come;
    let (app, state, _worker) = developed();
    let st = &mut *state.borrow_mut();
    let e = edit(5.0);
    assert!(nothing_to_come(st));
    ask(st, &app, &e);
    assert!(!nothing_to_come(st));
    let ((g, r), _) = st.develop.corners.asked.unwrap();
    landed(st, &app, g, r, Ok(made(r)));
    assert!(nothing_to_come(st));
}

/// A frame of the window's asks for the corners, has the red marks along
/// the edge know them filled, and hands the view what is past the edge;
/// while cropping, within the crop alone.
#[test]
fn a_frame_hands_the_view_its_corners() {
    use crate::panel::startup::{Drawn, Shown, view_of};
    let (app, state, _worker) = developed();
    let st = &mut *state.borrow_mut();
    let mut e = edit(5.0);
    e.geometry.crop = Some(Crop::of([0.0, 0.0, 1.0, 0.5]));
    let bounds = e.geometry.frame(600.0, 400.0, None);
    let first = frame(st, &app, &e, bounds);
    assert_eq!(first.shows, PastEdge::Mirrored);
    assert!(first.within.is_none() && !app.get_corners_filled());
    let ((g, r), _) = st.develop.corners.asked.expect("asked for");
    landed(st, &app, g, r, Ok(made(r)));
    let filled = frame(st, &app, &e, bounds);
    assert_eq!(filled.shows, PastEdge::Filled);
    assert!(app.get_corners_filled());
    app.set_crop_mode(true);
    let cropping = frame(st, &app, &e, bounds);
    let [l, t, right, bottom] = cropping.within.expect("within the crop");
    assert!(right > l && bottom > t);
    let view = view_of(
        &e,
        Drawn {
            zoom: 1.0,
            center: (300.0, 200.0),
            target: None,
            source: (600.0, 400.0),
            frame: bounds,
            white: crate::worker::WhiteBase::IDENTITY.matrix,
            locals: Vec::new(),
            kind: st.develop.drawn_kind,
            tone: None,
            lag: 0,
            past: cropping,
        },
        Shown::of(&app, None),
    );
    assert_eq!(view.past, PastEdge::Filled);
    assert_eq!(view.past_within, cropping.within);
}

/// Turning the fill on offers LaMa where the store has none, or says why
/// it cannot run here, and offers nothing where it is there; landed, the
/// corners refused for want of it are asked for again.
#[test]
fn the_model_is_offered_and_its_landing_asks_again() {
    let dir = crate::testing::scratch_dir("corners-model");
    let store = greycard_ai::Store::at(dir.join("models"));
    let (app, state, _worker) = developed();
    let offered = |st: &State, app: &App| {
        app.get_fetch_open()
            || st.sheets.fetch.is_some()
            || st.sheets.declined.contains(&greycard_ai::FILL.id)
    };
    let e = edit(5.0);
    {
        let st = &mut *state.borrow_mut();
        st.develop.store = Some(store.clone());
        ask(st, &app, &e);
        let ((g, r), _) = st.develop.corners.asked.unwrap();
        let missing = NoFill::Missing(&greycard_ai::FILL);
        landed(st, &app, g, r, Err(missing));
        assert_eq!(shown(st, &e), PastEdge::Empty);
        assert!(!offered(st, &app));
        model_landed(st, &app);
        assert_eq!(shown(st, &e), PastEdge::Mirrored);
        ask(st, &app, &e);
        assert!(coming(st), "asked again");
        assert!(!st.develop.corners.again);
    }
    for f in greycard_ai::FILL.files {
        let path = store.path(&greycard_ai::FILL, f);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::File::create(&path)
            .unwrap()
            .set_len(f.bytes)
            .unwrap();
    }
    turned_on(&mut state.borrow_mut(), &app);
    assert!(!offered(&state.borrow(), &app), "there already");
    state.borrow_mut().develop.store = Some(greycard_ai::Store::at(dir.join("none")));
    turned_on(&mut state.borrow_mut(), &app);
    assert!(offered(&state.borrow(), &app));
    crate::testing::remove_dir_retry(&dir);
}
