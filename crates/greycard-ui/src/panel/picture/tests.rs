use std::rc::Rc;

use greycard_core::image::WorkingImage;
use slint::ComponentHandle;

use super::*;
use crate::Shared;
use crate::panel::edit::{current_turn, read_edit};
use crate::panel::startup::{Drawn, Shown, view_of};
use crate::render::{Renderer, View};
use crate::testing::{folder, state_for, window};

const SIZE: (u32, u32) = (96, 64);

/// A window with a developed frame open. Its renderer goes with it, on
/// the test's own way out: the window outlives the test's thread, whose
/// end is too late for wgpu to drop anything.
pub(crate) struct Developed {
    pub(crate) app: App,
    pub(crate) state: Rc<Shared>,
    _worker: Rc<crate::worker::Worker>,
}

impl Drop for Developed {
    fn drop(&mut self) {
        if let Ok(mut st) = self.state.try_borrow_mut() {
            st.develop.renderer = None;
        }
    }
}

/// A frame open and its develop, a ramp of [`SIZE`], on a renderer of
/// the window's, with nothing drawn yet.
pub(crate) fn developed(what: &str) -> Option<Developed> {
    let (device, queue) = greycard_viewport::testing::device(what)?;
    let app = window(1);
    app.window()
        .set_size(slint::LogicalSize::new(1500.0, 950.0));
    let (state, worker) = state_for(&app, folder(1));
    app.invoke_select(0);
    app.set_placeholder(false);
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    let data = greycard_viewport::testing::ramp(w, h)
        .into_iter()
        .flatten()
        .collect();
    let picture = WorkingImage::from_data(w, h, data).expect("its size");
    let mut renderer = Renderer::new(&device, &queue);
    renderer.upload(&greycard_render::halves::Halves::from_image(&picture, None));
    {
        let mut st = state.borrow_mut();
        st.develop.renderer = Some(renderer);
        st.develop.held = None;
        st.develop.shown_size = SIZE;
        st.develop.source_size = SIZE;
        st.develop.image_size = SIZE;
        st.develop.center = (48.0, 32.0);
        st.develop.zoom = 0.0;
        st.develop.shown_turn = Some((0, current_turn(&st)));
    }
    Some(Developed {
        app,
        state,
        _worker: worker,
    })
}

/// The picture is worked out and drawn at another zoom with no frame of
/// the window's drawn: from the very texture the window holds, the
/// panel's light on it, and none of the window's own view moved.
#[test]
fn the_picture_is_drawn_for_another_view_with_no_frame_of_the_windows() {
    let Some(open) = developed("a view of its own") else {
        return;
    };
    let app = &open.app;
    let mut st = open.state.borrow_mut();
    let st = &mut *st;
    let mut other = st.develop.renderer.as_ref().expect("made").sibling();
    let mut shot = |st: &mut State, zoom: f32| {
        let edit = read_edit(app, &st.develop.edit, st.develop.target);
        let (key, white) = white_shown(st, app);
        let (sw, sh) = (SIZE.0 as f32, SIZE.1 as f32);
        let locals = masks_shown(st, app, &edit, sh / sw, key);
        let kind = st.develop.drawn_kind;
        let (tone, look) = finish_shown(st, app, &edit, kind);
        assert!(look.is_none());
        let drawn = Drawn {
            zoom,
            center: (sw / 2.0, sh / 2.0),
            target: None,
            source: (sw, sh),
            frame: edit.geometry.frame(sw, sh, None),
            white,
            locals,
            kind,
            tone,
            lag: 0,
            past: Default::default(),
        };
        let view: View = view_of(&edit, drawn, Shown::of(app, None));
        let main = st.develop.renderer.as_ref().expect("made");
        other.follow(main);
        assert!(main.developed().is_some());
        let (target, _) = other.render(80, 40, &view);
        other.read_back(&target).expect("read back")
    };
    let before = (st.develop.zoom, st.develop.center, st.develop.image_size);
    let (fit, close) = (shot(st, 0.5), shot(st, 2.0));
    assert_ne!(fit, close, "two views of it");
    app.set_exposure(app.get_exposure() + 1.0);
    let brighter = shot(st, 2.0);
    let sum = |i: &image::RgbaImage| i.pixels().map(|p| u64::from(p[1])).sum::<u64>();
    assert!(sum(&brighter) > sum(&close), "the panel's light is on it");
    assert_eq!(
        before,
        (st.develop.zoom, st.develop.center, st.develop.image_size)
    );
    assert!(st.develop.laid.is_none(), "nothing laid out for the window");
}
