//! A sibling renderer: a second picture on the same device, drawn with
//! its own source, or the first one's by its handles, and the first
//! renderer's left as it was.

use super::*;
use crate::testing::{device, flat};
use greycard_core::image::WorkingImage;

const SIZE: (u32, u32) = (32, 16);

/// A picture of one grey, `level` in each channel.
fn picture(level: f32) -> Halves {
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    let data = flat(w, h, [level; 3]).into_iter().flatten().collect();
    Halves::from_image(
        &WorkingImage::from_data(w, h, data).expect("its size"),
        None,
    )
}

/// All of the picture, one to one.
fn whole() -> View {
    let (w, h) = (SIZE.0 as f32, SIZE.1 as f32);
    View {
        center: (w / 2.0, h / 2.0),
        plane: (w, h),
        frame_size: (w, h),
        zoom: 1.0,
        ..View::blank()
    }
}

fn drawn(renderer: &mut Renderer) -> image::RgbaImage {
    renderer.redraw = true;
    let (target, _) = renderer.render(SIZE.0, SIZE.1, &whole());
    renderer.read_back(&target).expect("read back")
}

/// The sibling draws the picture it was given, and the first renderer
/// draws its own after, to the byte as before.
#[test]
fn a_sibling_draws_its_own_picture_and_leaves_the_first_alone() {
    let Some((device, queue)) = device("a sibling renderer") else {
        return;
    };
    let mut first = Renderer::new(&device, &queue);
    first.upload(&picture(0.02));
    let before = drawn(&mut first);
    let mut sibling = first.sibling();
    sibling.upload(&picture(0.4));
    let theirs = drawn(&mut sibling);
    let after = drawn(&mut first);
    assert_eq!(before, after, "the first renderer's picture");
    let (x, y) = (SIZE.0 / 2, SIZE.1 / 2);
    assert!(
        theirs.get_pixel(x, y)[1] > before.get_pixel(x, y)[1] + 40,
        "the sibling's own: {:?} against {:?}",
        theirs.get_pixel(x, y),
        before.get_pixel(x, y)
    );
}

/// A picture that differs from pixel to pixel.
fn varied() -> Halves {
    let (w, h) = (SIZE.0 as usize, SIZE.1 as usize);
    let data = crate::testing::colors(w, h).into_iter().flatten().collect();
    Halves::from_image(
        &WorkingImage::from_data(w, h, data).expect("its size"),
        None,
    )
}

/// Part of the picture at twice its size: another view than [`whole`].
fn close() -> View {
    View {
        zoom: 2.0,
        center: (10.0, 6.0),
        ..whole()
    }
}

fn read(renderer: &mut Renderer, view: &View) -> image::RgbaImage {
    let (target, _) = renderer.render(40, 24, view);
    renderer.read_back(&target).expect("read back")
}

/// A renderer that follows the first draws the first's picture at its
/// own zoom, to the byte as one with the picture uploaded to it, from
/// the first's own texture; at rest it draws nothing anew; a change of
/// the first's reaches it; and the first's own view is untouched.
#[test]
fn one_that_follows_draws_the_same_texture_at_its_own_zoom() {
    let Some((device, queue)) = device("a second view") else {
        return;
    };
    let mut first = Renderer::new(&device, &queue);
    first.upload(&varied());
    let before = drawn(&mut first);
    let mut second = first.sibling();
    second.follow(&first);
    assert!(second.source.is_some() && second.source == first.source);
    let mut alone = first.sibling();
    alone.upload(&varied());
    assert_eq!(read(&mut second, &close()), read(&mut alone, &close()));

    second.follow(&first);
    assert!(!second.render(40, 24, &close()).1, "at rest");
    assert!(!first.render(SIZE.0, SIZE.1, &whole()).1, "the first too");
    assert_eq!(before, drawn(&mut first), "the first's own view");

    first.upload(&picture(0.4));
    second.follow(&first);
    alone.upload(&picture(0.4));
    assert_eq!(read(&mut second, &close()), read(&mut alone, &close()));

    second.follow_nothing();
    assert!(!second.has_image());
    assert!(first.has_image());
}

/// The table and the matrix the first shows through reach the one that
/// follows, and so does a renderer made anew in the first's place.
#[test]
fn one_that_follows_shows_through_the_firsts_tables() {
    let Some((device, queue)) = device("a second view's tables") else {
        return;
    };
    let mut first = Renderer::new(&device, &queue);
    first.upload(&varied());
    let mut second = first.sibling();
    second.follow(&first);
    let plain = read(&mut second, &whole());
    let mut dark = Lut3d::identity();
    for px in &mut dark.rgb {
        *px = px.map(|v| v * 0.5);
    }
    first.set_display_lut(&dark);
    second.follow(&first);
    let through = read(&mut second, &whole());
    assert_ne!(plain, through);
    assert_eq!(through, read(&mut first, &whole()));

    let mut anew = Renderer::new(&device, &queue);
    anew.upload(&picture(0.1));
    second.follow(&anew);
    assert_eq!(read(&mut second, &whole()), read(&mut anew, &whole()));
}

/// The black and white's mean is read by its handle while the first
/// holds it, and drawn by the one that follows into a texture of its
/// own where its white is another, the first's left as it was.
#[test]
fn one_that_follows_borrows_the_wide_mean_and_never_draws_into_it() {
    let Some((device, queue)) = device("a second view's mean") else {
        return;
    };
    let mut first = Renderer::new(&device, &queue);
    first.wide_mean.quiet = std::time::Duration::ZERO;
    first.upload(&varied());
    let mut grey = whole();
    grey.bw.enabled = true;
    for _ in 0..3 {
        first.render(SIZE.0, SIZE.1, &grey);
    }
    assert_eq!(first.wide_mean.draws, 1);
    let mut second = first.sibling();
    second.wide_mean.quiet = std::time::Duration::ZERO;
    second.follow(&first);
    let mut near = close();
    near.bw.enabled = true;
    second.render(40, 24, &near);
    assert_eq!(second.wide_mean.draws, 0, "read, not drawn");

    let before = drawn_as(&mut first, &grey);
    near.white[0][0] = 1.2;
    for _ in 0..3 {
        second.render(40, 24, &near);
    }
    assert_eq!(second.wide_mean.draws, 1, "its own, for its own white");
    assert_eq!(before, drawn_as(&mut first, &grey));
}

fn drawn_as(renderer: &mut Renderer, view: &View) -> image::RgbaImage {
    renderer.redraw = true;
    let (target, _) = renderer.render(SIZE.0, SIZE.1, view);
    renderer.read_back(&target).expect("read back")
}
