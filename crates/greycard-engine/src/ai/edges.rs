//! The fill of what a frame let past the picture's edge leaves empty
//! (`Geometry::fill_edge`): LaMa's, a strip a side of the developed
//! picture ([`Edges`]), each made by the Fill's own machinery
//! ([`Ai::fill_or_run`]) as a patch no edit holds, on a canvas of the
//! picture with its strips round it. So it has the Fill's margin, its
//! level matched across the edge, its grain and its borrowed detail,
//! its place on the disk and its version there, its mark of a making
//! cut short, and its refusal where the system's memory is short.
//!
//! One strip is made after another, each with those before it as
//! picture and those after it as unknown ([`Ai::set_unmade`]), so the
//! corners go on from both their sides. What the crop hides of the
//! picture is given as it is, unlike to a Fill: it is what lies beside
//! the corner, and holding it back would have every move of the crop
//! make the corners again.

use greycard_edit::retouch::Method;
use greycard_render::edges::{Edges, Past, Reach, Rect};
use rayon::prelude::*;

use super::*;

/// The strips' patches' ids: the last four, which no edit's patch has,
/// an edit counting its own up from one.
const IDS: [u64; 4] = [u64::MAX - 3, u64::MAX - 2, u64::MAX - 1, u64::MAX];

/// The sides, as the log names them, in [`Reach::strips`]' order.
const SIDES: [&str; 4] = ["left", "right", "top", "bottom"];

/// Bytes a pixel of the canvas: three floats. And a pixel of a strip
/// besides, its values as kept and as read, and its cover and ring:
/// measured on a panorama of 79 megapixels turned 8 degrees
/// (`the_corners_peak_memory_measured`), and rounded up.
const CANVAS_BYTES: u64 = 12;
const STRIP_BYTES: u64 = 28;

/// The bytes of the system's memory the strips of `reach` round a picture
/// of `size` take beside what a Fill asks for as each is made
/// ([`super::fill::fill_ram`]).
fn corners_ram(size: (usize, usize), reach: Reach) -> u64 {
    let area = |(w, h): (usize, usize)| w as u64 * h as u64;
    let canvas = area(reach.canvas(size.0, size.1));
    canvas * CANVAS_BYTES + (canvas - area(size)) * STRIP_BYTES
}

/// The patch the strip `side` at `rect` of a picture of `size` is made
/// as: its points say where it is, so another reach is another patch to
/// everything a fill is kept by.
fn patch_of(side: usize, rect: Rect, size: (usize, usize)) -> Patch {
    Patch {
        id: IDS[side],
        method: Method::Fill,
        points: vec![
            [rect.x as f32, rect.y as f32],
            [rect.width as f32, rect.height as f32],
            [size.0 as f32, size.1 as f32],
        ],
        ..Patch::default()
    }
}

/// The strip `rect` on the canvas of `reach`, as the Fill takes a
/// region: covered whole, with a line of the picture beside it, which
/// says which side it is known from.
fn region_of(side: usize, rect: Rect, reach: Reach) -> Region {
    let (x, y) = (
        (rect.x + reach.left as i64) as usize,
        (rect.y + reach.top as i64) as usize,
    );
    let (w, h) = (rect.width, rect.height);
    type Known = fn(usize, usize, usize, usize) -> bool;
    let (x, y, width, height, known): (_, _, _, _, Known) = match side {
        0 => (x, y, w + 1, h, |x, _, w, _| x + 1 == w),
        1 => (x - 1, y, w + 1, h, |x, _, _, _| x == 0),
        2 => (x, y, w, h + 1, |_, y, _, h| y + 1 == h),
        _ => (x, y - 1, w, h + 1, |_, y, _, _| y == 0),
    };
    let cover = (0..width * height)
        .map(|i| {
            let known = known(i % width, i / width, width, height);
            f32::from(u8::from(!known))
        })
        .collect::<Vec<f32>>();
    Region {
        x,
        y,
        width,
        height,
        ring: vec![0.0; cover.len()],
        cover,
    }
}

/// `image` with its strips round it, mirrored into them.
fn canvas_of(image: &WorkingImage, reach: Reach) -> WorkingImage {
    let (width, height) = reach.canvas(image.width, image.height);
    let mut data = vec![0.0f32; width * height * 3];
    data.par_chunks_mut(width * 3)
        .enumerate()
        .for_each(|(y, row)| {
            let y = y as i64 - reach.top as i64;
            for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                *px = Past::Mirrored.load(image, x as i64 - reach.left as i64, y);
            }
        });
    WorkingImage {
        width,
        height,
        data,
    }
}

/// Why the corners were not filled, for a log line.
pub fn no_edges_words(why: &NoFill) -> String {
    match why {
        NoFill::Missing(model) => format!("{} is not downloaded", model.name),
        NoFill::Memory => NoFill::MEMORY.to_string(),
        NoFill::CutShort(_) => NoFill::CUT_SHORT.to_string(),
        NoFill::Failed(why) => format!("the fill model failed ({why})"),
        NoFill::GivenUp | NoFill::Later => "not made yet".to_string(),
        NoFill::NoGpu | NoFill::Card { .. } | NoFill::TooLarge { .. } => {
            "the machine cannot make them".to_string()
        }
    }
}

impl Ai {
    /// The strips of the canvas the fills asked for from now are not to
    /// see, not made yet: taken as unknown, as what a crop hides is.
    fn set_unmade(&mut self, unmade: Vec<Window>) {
        if unmade != self.unmade {
            self.hidden_keys_kept().clear();
        }
        self.unmade = unmade;
    }

    /// Whether the system can give what the strips `reach` asks for round a
    /// picture of `size` take ([`corners_ram`]), a copy of the picture
    /// itself with them where `copied`; refused where not.
    pub fn corners_held(
        &mut self,
        size: (usize, usize),
        reach: Reach,
        copied: bool,
    ) -> Result<(), NoFill> {
        let copy = if copied {
            size.0 as u64 * size.1 as u64 * CANVAS_BYTES
        } else {
            0
        };
        let needs = corners_ram(size, reach) + copy;
        let Some(have) = self.ram_short("the corners", needs) else {
            return Ok(());
        };
        let canvas = reach.canvas(size.0, size.1);
        tracing::info!(
            "the corners: not filled: a picture of {}x{} with them takes {} GiB of memory, and the system can give {}",
            canvas.0,
            canvas.1,
            gib_said(needs),
            gib_said(have)
        );
        Err(NoFill::Memory)
    }

    /// The strips `reach` asks for round the developed picture `image`,
    /// read from where fills are kept or made, or why not: the model not
    /// here, the system's memory short, a run failed, or `wanted` no
    /// longer so between the parts of the making.
    pub fn edges(
        &mut self,
        image: &WorkingImage,
        reach: Reach,
        wanted: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Edges, NoFill> {
        let started = Instant::now();
        let size = (image.width, image.height);
        let rects = reach.strips(size.0, size.1);
        self.corners_held(size, reach, false)?;
        let shown = self.shown;
        self.set_shown(None);
        let was_wanted = self.fill_wanted.take();
        self.fill_wanted = Some(Arc::new(move |_| wanted()));
        // A panic in the making goes on to the worker, which outlives it:
        // nothing of the making is left behind for the next Fill.
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.strips(image, reach, rects)
        }));
        self.fill_wanted = was_wanted;
        self.set_unmade(Vec::new());
        self.set_shown(shown);
        // Kept by who asked, and on the disk: not here a second time.
        for id in IDS {
            self.fills.retain(|(patch, _), _| *patch != id);
        }
        let made = made.unwrap_or_else(|payload| std::panic::resume_unwind(payload));
        let edges = Edges::new(size, reach, made?).expect("strips at the reach's own sizes");
        tracing::info!(
            "the corners: filled {} px past the left, {} the top, {} the right, and {} the bottom of {}x{}, {:.2}s",
            reach.left,
            reach.top,
            reach.right,
            reach.bottom,
            size.0,
            size.1,
            started.elapsed().as_secs_f64()
        );
        Ok(edges)
    }

    /// Each strip's values, in order.
    fn strips(
        &mut self,
        image: &WorkingImage,
        reach: Reach,
        rects: [Option<Rect>; 4],
    ) -> Result<[Option<FillData>; 4], NoFill> {
        let mut canvas = canvas_of(image, reach);
        let on_canvas = |r: Rect| Window {
            x: (r.x + reach.left as i64) as usize,
            y: (r.y + reach.top as i64) as usize,
            width: r.width,
            height: r.height,
        };
        let mut made = [None, None, None, None];
        for (side, rect) in rects.into_iter().enumerate() {
            let Some(rect) = rect else {
                continue;
            };
            let later = rects[side + 1..].iter().flatten();
            self.set_unmade(later.copied().map(on_canvas).collect());
            let patch = patch_of(side, rect, (image.width, image.height));
            let region = region_of(side, rect, reach);
            tracing::debug!(
                "the corners: the {} strip, {}x{}, is {}",
                SIDES[side],
                rect.width,
                rect.height,
                patch.name()
            );
            let (values, _) =
                self.fill_or_run(&patch, &region, &canvas, |_| true, &mut |_, _| {})?;
            let at = on_canvas(rect);
            let mut own = Vec::with_capacity(rect.width * rect.height * 3);
            for y in at.y..at.y + at.height {
                let from = ((y - region.y) * region.width + at.x - region.x) * 3;
                let row = &values[from..from + at.width * 3];
                own.extend_from_slice(row);
                let to = (y * canvas.width + at.x) * 3;
                for (c, v) in canvas.data[to..to + at.width * 3].iter_mut().zip(row) {
                    *c = v.to_f32();
                }
            }
            made[side] = Some(own.into());
        }
        Ok(made)
    }

    /// The corners are asked for again: a failure kept of them, and the
    /// mark of a making cut short, let go.
    pub fn try_edges_again(&mut self) {
        for id in IDS {
            self.try_fill_again(id);
        }
    }
}

#[cfg(test)]
mod tests;
