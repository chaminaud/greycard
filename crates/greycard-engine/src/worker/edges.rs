//! The open frame's corners past the picture's edge (`Job::Edges`): made
//! of the developed picture the worker has in hand, and kept beside it for
//! the pictures of a save.

use greycard_render::edges::{Edges, Reach};

use super::*;
use crate::ai::NoFill;

/// The strips of `reach` round the last develop's picture, kept on `base`
/// with what came of them: that picture is in memory for a develop on the
/// CPU, and read back from `shown` for one on the device.
pub(super) fn make(
    base: &mut FrameKept,
    shown: Option<&ShownTexture>,
    gpu: Option<&greycard_gpu::Context>,
    ai: &mut Ai,
    reach: Reach,
    wanted: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<Arc<Edges>, NoFill> {
    let made = held(base, shown, ai, reach)
        .and_then(|()| picture(base, shown, gpu).map_err(NoFill::Failed))
        .and_then(|image| ai.edges(&image, reach, wanted))
        .map(Arc::new);
    if let Err(why) = &made {
        tracing::info!("the corners: {}", crate::ai::no_edges_words(why));
    }
    if !matches!(made, Err(NoFill::GivenUp)) {
        base.edges = Some((reach, made.clone()));
    }
    made
}

/// Whether the system can give the corners their memory, asked before the
/// picture is copied out of halves or off the card for them.
fn held(
    base: &FrameKept,
    shown: Option<&ShownTexture>,
    ai: &mut Ai,
    reach: Reach,
) -> Result<(), NoFill> {
    use crate::edited_pictures::Developed;
    let size = match (
        &super::keep::developed_picture(base),
        &base.for_edges,
        shown,
    ) {
        (Some(Developed::Halves(h)), ..) | (None, Some(h), _) => (h.width, h.height),
        (None, None, Some(s)) => (s.texture.width(), s.texture.height()),
        // In memory as the strips are made of it, asked there.
        _ => return Ok(()),
    };
    ai.corners_held((size.0 as usize, size.1 as usize), reach, true)
}

/// The last develop's picture, in memory.
fn picture(
    base: &FrameKept,
    shown: Option<&ShownTexture>,
    gpu: Option<&greycard_gpu::Context>,
) -> Result<Arc<WorkingImage>, String> {
    if let Some(picture) = super::keep::developed_picture(base) {
        return Ok(match picture {
            crate::edited_pictures::Developed::Full(image) => image,
            crate::edited_pictures::Developed::Halves(h) => Arc::new(of_halves(&h)),
            crate::edited_pictures::Developed::Reduced(_) => {
                return Err("only a reduced picture in hand".into());
            }
        });
    }
    if let Some(halves) = &base.for_edges {
        return Ok(Arc::new(of_halves(halves)));
    }
    let (Some(shown), Some(ctx)) = (shown.filter(|s| !s.quick), gpu) else {
        return Err("no developed picture in hand".into());
    };
    let texture = &shown.texture;
    let (w, h) = (texture.width(), texture.height());
    let mut image = WorkingImage::new(w as usize, h as usize);
    // About 64 MB a band.
    let rows = ((64u32 << 20) / (w * 8)).max(1);
    for (i, band) in image
        .data
        .chunks_mut(rows as usize * w as usize * 3)
        .enumerate()
    {
        let y = i as u32 * rows;
        let bytes = ctx
            .read_viewport_rows(texture, y, rows.min(h - y))
            .map_err(|e| format!("the read back failed: {e}"))?;
        rgb_of(bytemuck::cast_slice(&bytes), band);
    }
    Ok(Arc::new(image))
}

fn of_halves(halves: &greycard_render::halves::Halves) -> WorkingImage {
    let mut image = WorkingImage::new(halves.width as usize, halves.height as usize);
    rgb_of(&halves.pixels, &mut image.data);
    image
}

/// The color of the RGBA half floats `from`.
fn rgb_of(from: &[half::f16], to: &mut [f32]) {
    use rayon::prelude::*;
    let (to, from) = (to.as_chunks_mut::<3>().0, from.as_chunks::<4>().0);
    to.par_iter_mut().zip(from).for_each(|(to, from)| {
        *to = [from[0].to_f32(), from[1].to_f32(), from[2].to_f32()];
    });
}
