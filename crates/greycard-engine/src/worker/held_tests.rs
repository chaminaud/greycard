//! The reduced develop of a held slider: what it is made of, that it is
//! made once a drag, what is developed in full instead, and that the
//! develop after it is the one it would have been.

use super::develop::{Round, develop_round};
use super::held::{Held, develop_held, print_up};
use super::seen::Seen;
use super::tests::{aberrated_frame, read_viewport, skipped};
use super::*;
use crate::stages::{
    Keep, Purpose, Stage, Step, held_factor, held_purpose, may_reduce_held, stages,
};
use crate::walk::{Hold, NoHold};
use greycard_core::develop::{dehaze, local_contrast};
use greycard_render::reduce::reduce_to_cover;

/// Sides no factor here divides.
const W: usize = 641;
const H: usize = 479;

/// The edit a drag starts from: the capture sharpen on, as a new raw's
/// is, so a picture without it is another one.
fn start() -> Edit {
    let mut edit = Edit::default();
    edit.light.exposure = 0.5;
    edit.sharpen.auto_radius = false;
    edit
}

fn detail(clarity: f32, dehaze: f32) -> Edit {
    let mut edit = start();
    edit.detail.clarity = clarity;
    edit.detail.dehaze = dehaze;
    edit
}

/// The open frame in the worker's hands, on a device.
struct Open {
    input: Input,
    base: Option<FrameKept>,
    held: Option<FrameKept>,
    ai: Ai,
    gpu: Option<greycard_gpu::Context>,
    generation: u64,
}

impl Open {
    fn new(what: &str) -> Option<Self> {
        let Ok(ctx) = greycard_gpu::Context::own() else {
            skipped(what);
            return None;
        };
        Some(Self {
            input: Input::Raw(Arc::new(aberrated_frame(W, H))),
            base: None,
            held: None,
            ai: Ai::new(),
            gpu: Some(ctx),
            generation: 0,
        })
    }

    /// A develop in full, as the engine's loop makes one: what the drag
    /// kept goes first.
    fn full(&mut self, edit: &Edit) -> WorkingImage {
        self.held = None;
        self.generation += 1;
        let (outcome, _) = develop_job(
            &self.input,
            edit,
            0,
            self.generation,
            &mut self.base,
            &mut self.ai,
            None,
            None,
            &mut self.gpu,
            &(Arc::new(|_| {}) as Deliver),
        );
        let Outcome::Developed {
            image,
            settles: false,
            ..
        } = outcome
        else {
            panic!("a whole develop");
        };
        match image {
            Developed::Texture(t) => read_viewport(self.gpu.as_ref().unwrap(), &t),
            // A film's print is back in memory.
            Developed::Halves(h) if edit.film.acts() => {
                let rgb = |p: &[half::f16; 4]| [p[0], p[1], p[2]].map(half::f16::to_f32);
                let data = h.pixels.as_chunks().0.iter().flat_map(rgb).collect();
                WorkingImage::from_data(h.width as usize, h.height as usize, data).unwrap()
            }
            _ => panic!("a whole develop on the device"),
        }
    }

    fn try_held(&mut self, edit: &Edit, factor: u32, hold: &dyn Hold) -> Held {
        self.generation += 1;
        develop_held(
            &self.input,
            edit,
            (0, self.generation, factor),
            self.base.as_mut(),
            &mut self.held,
            &mut self.ai,
            (None, None),
            &mut self.gpu,
            &(Arc::new(|_| {}) as Deliver),
            hold,
        )
    }

    /// A held move's picture, and the size it is drawn as.
    fn held(&mut self, edit: &Edit, factor: u32) -> (WorkingImage, (u32, u32)) {
        let outcome = match self.try_held(edit, factor, &NoHold) {
            Held::Made(outcome) => *outcome,
            Held::GaveWay => panic!("gave way"),
            Held::Cannot(why) => panic!("{why}"),
        };
        let Outcome::Developed {
            image,
            generation,
            settles,
            sharpen,
            ..
        } = outcome
        else {
            panic!("a picture");
        };
        assert_eq!(generation, self.generation);
        assert!(settles, "never the picture at rest");
        assert!(sharpen.is_none(), "no capture sharpen");
        let size = (image.width(), image.height());
        let Developed::Reduced { texture, full } = image else {
            panic!("a reduced picture");
        };
        assert_eq!(size, full, "its size is the develop's it stands for");
        (read_viewport(self.gpu.as_ref().unwrap(), &texture), full)
    }
}

fn same(a: &WorkingImage, b: &WorkingImage) -> bool {
    (a.width, a.height) == (b.width, b.height)
        && a.data
            .iter()
            .zip(&b.data)
            .all(|(a, b)| a.to_bits() == b.to_bits())
}

/// The line the maintainer cares about: the develop after a drag is, to
/// the bit, the one of a session that had no drag, and what the frame
/// keeps for an export and the next develop is the very pictures it
/// kept before.
#[test]
fn the_develop_after_a_drag_is_the_one_without_it() {
    let what = "the develop after a held drag";
    let Some(mut dragged) = Open::new(what) else {
        return;
    };
    let mut plain = Open::new(what).expect("as the first");
    for open in [&mut dragged, &mut plain] {
        open.full(&detail(0.2, 0.0));
    }
    let kept = |o: &Open| {
        let k = &o.base.as_ref().unwrap().kept;
        [Keep::Base, Keep::Patched].map(|at| k.picture(at).expect("kept").clone())
    };
    let stamp = dragged.base.as_ref().unwrap().stamp;
    let before = kept(&dragged);
    for (clarity, dehaze) in [(0.3, 0.0), (0.6, 0.0), (0.0, 0.0), (0.6, 0.4)] {
        dragged.held(&detail(clarity, dehaze), 2);
    }
    for (was, is) in before.iter().zip(kept(&dragged)) {
        assert!(Arc::ptr_eq(was, &is), "the frame's own point");
    }
    let base = dragged.base.as_ref().unwrap();
    assert_eq!(base.stamp, stamp, "no new base for the masks");
    let last = detail(0.7, 0.3);
    let after = dragged.full(&last);
    assert!(dragged.held.is_none(), "let go");
    assert!(same(&after, &plain.full(&last)));
    // And the frame keeps the same points for the next one.
    for keep in [Keep::Base, Keep::Patched, Keep::PreSharpen] {
        let holds = |o: &Open| o.base.as_ref().unwrap().kept.holds(keep);
        assert!(holds(&dragged) && holds(&plain), "{keep:?}");
    }
}

/// The same with a curved linear mask in the edit, its curvature moved
/// between the drags: the mask is the finish's alone, so the drag is
/// still drawn reduced, and the develop after it is to the bit the one
/// of a session without a drag, and the one of the edit without a mask.
#[test]
fn a_curved_mask_leaves_the_develop_after_a_drag_as_it_was() {
    use greycard_edit::mask::{Component, Shape};
    let curved = |clarity: f32, curvature: f32| {
        let mut edit = detail(clarity, 0.0);
        let mut a = greycard_edit::Adjustment::default();
        a.look.light.exposure = -0.7;
        a.mask.components.push(Component {
            shape: Shape::Linear {
                from: [0.5, 0.1],
                to: [0.5, 0.4],
                curvature,
            },
            ..Default::default()
        });
        edit.adjustments.push(a);
        edit
    };
    assert!(may_reduce_held(&curved(0.3, 1.2)));
    let Some(mut dragged) = Open::new("a drag with a curved mask") else {
        return;
    };
    let mut plain = Open::new("as the first").expect("as the first");
    for open in [&mut dragged, &mut plain] {
        open.full(&curved(0.2, 0.0));
    }
    for (clarity, curvature) in [(0.3, 0.0), (0.5, 1.2), (0.6, -2.0)] {
        dragged.held(&curved(clarity, curvature), 2);
    }
    let last = curved(0.7, -2.0);
    let after = dragged.full(&last);
    assert!(same(&after, &plain.full(&last)), "with no drag");
    assert!(same(&after, &plain.full(&detail(0.7, 0.0))), "with no mask");
}

/// A held move's picture is the ops run by hand on the CPU, the
/// reference: the picture the Detail section starts from, reduced, then
/// the local contrast and the dehaze at that size, and nothing after.
#[test]
fn a_held_picture_is_the_reduced_picture_through_the_detail_section() {
    let Some(mut open) = Open::new("a held picture against the CPU") else {
        return;
    };
    open.full(&start());
    let mut edit = detail(0.5, 0.4);
    edit.detail.texture = 0.3;
    edit.detail.structure = 0.6;
    for factor in [2, 3] {
        let base = open.base.as_ref().unwrap();
        let mut want = reduce_to_cover(&base.patched_picture(), factor as usize);
        let clip = base.meta.clip_level;
        local_contrast::local_contrast(&mut want, &edit.detail.options().unwrap(), clip);
        dehaze::dehaze(&mut want, &edit.detail.dehaze_options().unwrap());
        let (got, full) = open.held(&edit, factor);
        assert_eq!(full, (W as u32, H as u32));
        let k = factor as usize;
        assert_eq!((got.width, got.height), (W.div_ceil(k), H.div_ceil(k)));
        let worst = (got.data.iter().zip(&want.data))
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(worst < 4e-3, "by {factor}: {worst} off the reference");
    }
}

/// With every Detail slider at zero, where a drag passes, nothing runs
/// on the device: the picture is the reduced one, and reduced still.
#[test]
fn a_held_picture_at_zero_is_the_reduced_picture() {
    let Some(mut open) = Open::new("a held picture at zero") else {
        return;
    };
    open.full(&detail(0.3, 0.0));
    let want = reduce_to_cover(&open.base.as_ref().unwrap().patched_picture(), 2);
    let (got, _) = open.held(&start(), 2);
    let worst = (got.data.iter().zip(&want.data))
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(worst < 1e-3, "half floats of it: {worst}");
}

/// The picture is reduced by a drag's first develop and read by the
/// rest; the next drag, after a develop in full, reduces its own.
#[test]
fn a_drag_reduces_its_picture_once() {
    let Some(mut open) = Open::new("a drag's one reduce") else {
        return;
    };
    open.full(&detail(0.05, 0.0));
    let kept = &open.base.as_ref().unwrap().kept;
    assert!(kept.holds(Keep::PreSharpen), "on the card");
    let reduced = |o: &Open| {
        let held = o.held.as_ref().expect("kept between the moves");
        held.kept.picture(Keep::Held).expect("reduced").clone()
    };
    open.held(&detail(0.1, 0.0), 2);
    let first = reduced(&open);
    open.held(&detail(0.2, 0.0), 2);
    open.held(&detail(0.2, 0.5), 2);
    assert!(Arc::ptr_eq(&first, &reduced(&open)), "made once");
    let kept = &open.base.as_ref().unwrap().kept;
    assert!(
        !kept.holds(Keep::PreSharpen),
        "the last develop's picture before the sharpen is off the card"
    );
    open.full(&detail(0.2, 0.5));
    open.held(&detail(0.3, 0.5), 2);
    assert!(!Arc::ptr_eq(&first, &reduced(&open)), "the next drag's own");
}

/// [`start`] under a film, on greycard-film's made pack.
fn printed(exposure: f32) -> Edit {
    let pack = crate::film::use_made_pack();
    let mut edit = start();
    edit.light.exposure = exposure;
    edit.film.enabled = true;
    edit.film.negative = crate::film::default_negative(&pack).unwrap();
    edit.film.paper = crate::film::default_paper(&pack, &edit.film.negative).unwrap();
    edit.film.base = Some(-0.5);
    edit
}

/// Under a film too the develop after a drag, of the Exposure, a Bloom,
/// a film's own slider, or Clarity, is to the bit the one of a session
/// without it.
#[test]
fn the_print_after_a_drag_is_the_one_without_it() {
    let Some(mut dragged) = Open::new("the print after a held drag") else {
        return;
    };
    let mut plain = Open::new("as the first").expect("as the first");
    type Move = fn(&mut Edit, f32);
    let drags: [(&str, Move); 4] = [
        ("Exposure", |e, v| e.light.exposure = v),
        ("the film's Exposure", |e, v| e.film.exposure = v),
        ("Bloom", |e, v| {
            e.effects.bloom.enabled = true;
            e.effects.bloom.amount = v;
        }),
        ("Clarity", |e, v| e.detail.clarity = v),
    ];
    for (what, set) in drags {
        let mut from = printed(0.2);
        from.detail.clarity = 0.05;
        let at = |v: f32| {
            let mut edit = from.clone();
            set(&mut edit, v);
            edit
        };
        for open in [&mut dragged, &mut plain] {
            open.full(&from);
        }
        let mut last = None;
        for v in [0.3, 0.9, 0.6] {
            let (held, _) = dragged.held(&at(v), 2);
            assert!(last.is_none_or(|l| !same(&l, &held)), "{what}: moves");
            last = Some(held);
        }
        let after = dragged.full(&at(0.7));
        assert!(same(&after, &plain.full(&at(0.7))), "{what}");
    }
}

/// A held picture under a film is, against the CPU's reference, the
/// picture the Detail section starts from, reduced, and printed as the
/// whole print is seen that small; it is drawn as a print, its regions
/// placed among the print's own cells on the whole picture's plane; and
/// neither the whole print's rate nor its room is judged by it.
#[test]
fn a_held_print_is_the_reduced_picture_s() {
    use crate::film::{Applied, apply};
    let Some(mut open) = Open::new("a held print against the CPU") else {
        return;
    };
    open.full(&printed(0.2));
    let edit = printed(0.8);
    for factor in [2u32, 3] {
        let facts = open.input.walked().facts(0);
        let stage = |purpose: &Purpose| {
            let steps = stages(&edit, purpose, &facts, None);
            let film = steps.ops().find_map(|s| match s {
                Stage::Film(f) => Some(f.clone()),
                _ => None,
            });
            film.expect("printed")
        };
        let held = stage(&Purpose::Held(factor));
        assert_eq!(held.reduced_by, factor);
        let whole = stage(&Purpose::Viewport);
        assert_eq!(whole.reduced_by, 1);
        assert_eq!(
            crate::film::FilmStage {
                reduced_by: 1,
                ..held.clone()
            },
            whole
        );
        let small = reduce_to_cover(
            &open.base.as_ref().unwrap().patched_picture(),
            factor as usize,
        );
        let Ok(Applied::Printed(want, _)) = apply(small, &held, &|| false) else {
            panic!("printed on the CPU");
        };
        let ctx = open.gpu.as_ref().unwrap();
        ctx.note_film_seconds_per_megapixel(7.0);
        let Held::Made(outcome) = open.try_held(&edit, factor, &NoHold) else {
            panic!("made reduced");
        };
        let Outcome::Developed {
            image: Developed::Reduced { texture, .. },
            kind,
            guide,
            ..
        } = *outcome
        else {
            panic!("a reduced picture");
        };
        assert!(kind.is_film());
        let ctx = open.gpu.as_ref().unwrap();
        assert_eq!(ctx.film_seconds_per_megapixel(), Some(7.0), "not noted");
        let got = read_viewport(ctx, &texture);
        assert_eq!((got.width, got.height), (want.width, want.height));
        // A grain's count tipped by one here and there, as the device's
        // print of the whole frame has it: the mean, not the worst.
        let off = (got.data.iter().zip(&want.data))
            .map(|(a, b)| f64::from((a - b).abs()))
            .sum::<f64>()
            / got.data.len() as f64;
        assert!(off < 1e-3, "by {factor}: {off} off the reference");
        let scene = &open.base.as_ref().unwrap().guide;
        assert_eq!((guide.width, guide.height), (scene.width, scene.height));
        assert_eq!(guide.scale, scene.scale);
        assert_eq!(guide.data, scene.data, "the scene's regions");
        assert_ne!(guide.cells, scene.cells, "the print's cells");
    }
}

/// A picture of a frame `full` as the viewport draws it at `zoom`, its
/// green: `im` whole or reduced by a whole factor, read by bilinear taps,
/// as many a side as a view pixel covers of the whole frame's, four at
/// most (the shader's `footprint_mean`).
fn viewed(im: &WorkingImage, full: (usize, usize), zoom: f32) -> Vec<f32> {
    let k = full.0.div_ceil(im.width) as f32;
    let taps = (1.0 / zoom).ceil().clamp(1.0, 4.0) as usize;
    let size = |v: usize| (v as f32 * zoom) as usize;
    let place = |v: usize, t: usize, view: usize, whole: usize| {
        let at = v as f32 + (t as f32 + 0.5) / taps as f32 - view as f32 / 2.0;
        (at / zoom + whole as f32 / 2.0) / k - 0.5
    };
    let read = |x: f32, y: f32| {
        let at = |x: f32, y: f32| {
            let side = |v: f32, n: usize| (v.max(0.0) as usize).min(n - 1);
            im.pixel(side(x, im.width), side(y, im.height))[1]
        };
        let (l, t) = (x.floor(), y.floor());
        let (fx, fy) = (x - l, y - t);
        (at(l, t) * (1.0 - fx) + at(l + 1.0, t) * fx) * (1.0 - fy)
            + (at(l, t + 1.0) * (1.0 - fx) + at(l + 1.0, t + 1.0) * fx) * fy
    };
    let (w, h) = (size(full.0), size(full.1));
    (0..w * h)
        .map(|i| {
            let sum: f32 = (0..taps * taps)
                .map(|t| {
                    read(
                        place(i % w, t % taps, w, full.0),
                        place(i / w, t / taps, h, full.1),
                    )
                })
                .sum();
            sum / (taps * taps) as f32
        })
        .collect()
}

/// From a held print to the whole one the grain is as strong all along:
/// the window shows the held one until the whole one lands, and never
/// the quick print between them, whose grain is weaker. That one is
/// still what a round makes where the held print is not the edit's.
#[test]
fn the_grain_is_as_strong_from_the_held_print_to_the_whole() {
    const FULL: (usize, usize) = (1200, 800);
    let seen = Seen {
        rect: [0.0, 0.0, 1.0, 1.0],
        zoom: 0.45,
    };
    let factor = held_factor(seen.zoom).unwrap();
    /// What a round made, by name, and how it shows at the view.
    type Shown = (&'static str, Vec<f32>);
    // Each round's, with the grain and without.
    let shown = |grain: bool, last: f32| -> Option<Vec<Shown>> {
        let mut open = Open::new("the grain past a held print")?;
        open.input = Input::Raw(Arc::new(aberrated_frame(FULL.0, FULL.1)));
        let at = |v: f32| {
            let mut edit = printed(v);
            edit.film.grain = grain;
            edit
        };
        open.full(&at(0.2));
        // Too slow for a whole print in a drag, as this device may not be.
        (open.gpu.as_ref().unwrap()).note_film_seconds_per_megapixel(10.0);
        let mut all = vec![("held", open.held(&at(last), factor).0)];
        let up = print_up(open.held.as_ref(), &at(0.8), 0, Some(seen));
        assert_eq!(up, last == 0.8, "of the edit's own value alone");
        let mut round = Round::first_seen((!up).then_some(seen));
        loop {
            open.generation += 1;
            let (outcome, _) = develop_round(
                &open.input,
                &at(0.8),
                0,
                open.generation,
                &mut open.base,
                &mut open.ai,
                (None, None),
                &mut open.gpu,
                &(Arc::new(|_| {}) as Deliver),
                &mut round,
                &NoHold,
            );
            let Outcome::Developed {
                image: Developed::Halves(h),
                ..
            } = outcome
            else {
                panic!("a print in memory");
            };
            let rgb = |p: &[half::f16; 4]| [p[0], p[1], p[2]].map(half::f16::to_f32);
            let data = h.pixels.as_chunks().0.iter().flat_map(rgb).collect();
            let image = WorkingImage::from_data(h.width as usize, h.height as usize, data).unwrap();
            if round.quick.is_none() {
                all.push(("whole", image));
                break;
            }
            all.push(("quick", image));
            round = Round::settle();
        }
        let view =
            |(what, image): &(&'static str, WorkingImage)| (*what, viewed(image, FULL, seen.zoom));
        Some(all.iter().map(view).collect())
    };
    let strengths = |last: f32| -> Option<Vec<(&'static str, f64)>> {
        let (with, without) = (shown(true, last)?, shown(false, last)?);
        let rms = |(a, b): (&Shown, &Shown)| {
            assert_eq!(a.0, b.0);
            let off: Vec<f64> = (a.1.iter().zip(&b.1))
                .map(|(a, b)| f64::from(a - b))
                .collect();
            let n = off.len() as f64;
            let mean = off.iter().sum::<f64>() / n;
            let square = off.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
            (a.0, square.sqrt())
        };
        let all: Vec<_> = with.iter().zip(&without).map(rms).collect();
        let whole = all.last()?.1;
        assert!(whole > 1e-4, "a grain to measure: {whole}");
        Some(all.into_iter().map(|(what, s)| (what, s / whole)).collect())
    };
    let Some(after) = strengths(0.8) else {
        return;
    };
    let order: Vec<_> = after.iter().map(|(what, _)| *what).collect();
    assert_eq!(order, ["held", "whole"], "nothing between them");
    assert!((0.88..1.12).contains(&after[0].1), "{after:?}");
    // A drag whose last move was never printed.
    let older = strengths(0.7).expect("as the first");
    let order: Vec<_> = older.iter().map(|(what, _)| *what).collect();
    assert_eq!(order, ["held", "quick", "whole"]);
    assert!(older[1].1 < 0.8, "{older:?}");
}

/// The held print stands for the whole one only of its own edit, at its
/// own turn, under a film, and on a view that shows it no larger than it
/// is.
#[test]
fn a_held_print_is_up_for_its_own_edit_and_view() {
    let Some(mut open) = Open::new("a held print left up") else {
        return;
    };
    let seen = |zoom: f32| {
        Some(Seen {
            rect: [0.0, 0.0, 1.0, 1.0],
            zoom,
        })
    };
    let edit = printed(0.8);
    open.full(&printed(0.2));
    assert!(!print_up(None, &edit, 0, seen(0.4)));
    open.held(&edit, 2);
    let held = open.held.as_ref();
    assert!(print_up(held, &edit, 0, seen(0.4)));
    assert!(print_up(held, &edit, 0, seen(0.5)));
    assert!(!print_up(held, &edit, 0, seen(1.0)), "magnified");
    assert!(!print_up(held, &edit, 0, None), "no view told of");
    assert!(!print_up(held, &edit, 1, seen(0.4)), "another turn");
    assert!(!print_up(held, &printed(0.7), 0, seen(0.4)));
    let clarity = detail(0.4, 0.0);
    open.full(&start());
    open.held(&clarity, 2);
    assert!(!print_up(open.held.as_ref(), &clarity, 0, seen(0.4)));
}

/// What has no picture kept to start from, or reads the whole one, is
/// developed in full, and nothing of a drag is kept for it.
#[test]
fn what_cannot_be_reduced_is_developed_in_full() {
    let Some(mut open) = Open::new("what is not reduced") else {
        return;
    };
    let cannot = |open: &mut Open, edit: &Edit, what: &str| {
        let came = open.try_held(edit, 2, &NoHold);
        assert!(matches!(came, Held::Cannot(_)), "{what}");
        assert!(open.held.is_none(), "{what}: nothing kept");
    };
    cannot(&mut open, &detail(0.3, 0.0), "no develop yet");
    open.full(&start());
    let base = open.base.as_ref().unwrap().kept.picture(Keep::Base);
    let base = base.expect("kept").clone();

    let mut warmer = detail(0.3, 0.0);
    warmer.white_balance = greycard_edit::WhiteBalance::Custom {
        temperature: 3200.0,
        tint: 0.0,
    };
    cannot(&mut open, &warmer, "another base to make");
    let mut masked = detail(0.3, 0.0);
    masked.adjustments.push(range_mask());
    assert!(!may_reduce_held(&masked));
    cannot(&mut open, &masked, "a range mask's picture");
    let mut quiet = start();
    quiet.adjustments.push(range_mask());
    assert!(!quiet.samples_before_detail(), "it reads the developed one");
    cannot(
        &mut open,
        &quiet,
        "a range mask with the Detail section idle",
    );
    quiet.adjustments[0].enabled = false;
    cannot(&mut open, &quiet, "switched off, which can still be shown");
    let mut banded = detail(0.3, 0.0);
    banded.adjustments.push(range_mask());
    banded.adjustments[0].mask.components[0].shape = greycard_edit::mask::Shape::Radial {
        center: Default::default(),
        radius: Default::default(),
        angle: 0.0,
        feather: 0.5,
    };
    banded.adjustments[0].look.detail.structure = 0.5;
    assert!(banded.detail_wants().structure && !banded.detail_wants().sample);
    cannot(&mut open, &banded, "a mask's own Structure, its band");
    assert!(may_reduce_held(&detail(0.3, 0.0)));

    let now = open.base.as_ref().unwrap().kept.picture(Keep::Base);
    assert!(Arc::ptr_eq(&base, now.unwrap()), "no base made by any");
    open.base.as_mut().unwrap().filling = true;
    cannot(&mut open, &detail(0.3, 0.0), "fills still to make");
    open.base.as_mut().unwrap().filling = false;
    open.held(&detail(0.3, 0.0), 2);
    open.gpu = None;
    cannot(&mut open, &detail(0.3, 0.0), "no device");
}

/// An adjustment whose mask reads the picture.
fn range_mask() -> greycard_edit::Adjustment {
    use greycard_edit::mask::{Component, Shape};
    greycard_edit::Adjustment {
        mask: greycard_edit::Mask {
            components: vec![Component {
                shape: Shape::Luminance {
                    low: 0.2,
                    high: 0.8,
                    low_feather: 0.05,
                    high_feather: 0.05,
                },
                ..Default::default()
            }],
            ..Default::default()
        },
        ..Default::default()
    }
}

/// The release's develop in the slot: the reduced one gives way, and
/// says nothing.
#[test]
fn a_held_develop_gives_way_to_a_newer_one() {
    struct Asked;
    impl Hold for Asked {
        fn give_way(&self, _: &Stage) -> bool {
            true
        }
        fn give_way_inside(&self, _: &Stage) -> bool {
            true
        }
    }
    let Some(mut open) = Open::new("a held develop giving way") else {
        return;
    };
    open.full(&start());
    let came = open.try_held(&detail(0.3, 0.0), 2, &Asked);
    assert!(matches!(came, Held::GaveWay));
}

/// The held list is the viewport's to the picture the Detail section
/// starts from, so it starts from what the viewport's walk kept; past
/// it, that picture reduced, and no sharpen.
#[test]
fn the_held_list_is_the_viewport_s_to_the_detail_section() {
    let mut edit = detail(0.5, 0.5);
    edit.lens_blur.enabled = true;
    edit.lens_blur.amount = 50.0;
    let facts = Input::Raw(Arc::new(aberrated_frame(64, 48)))
        .walked()
        .facts(0);
    let whole = stages(&edit, &Purpose::Viewport, &facts, None);
    let held = stages(&edit, &Purpose::Held(2), &facts, None);
    let at = held
        .steps
        .iter()
        .position(|s| *s == Step::Op(Stage::ReduceHeld(2)));
    let at = at.expect("reduced");
    assert_eq!(held.steps[..at], whole.steps[..at]);
    assert_eq!(held.steps[at + 1], Step::Keep(Keep::Held));
    assert!(matches!(
        whole.steps[at..].iter().find(|s| matches!(s, Step::Op(_))),
        Some(Step::Op(Stage::LocalContrast(_)))
    ));
    assert!(whole.ops().any(|s| matches!(s, Stage::Sharpen(..))));
    assert!(!held.ops().any(|s| matches!(s, Stage::Sharpen(..))));
}

/// A device that computes the reduced picture wrongly is given, at fit,
/// the list a view at 1:1 is, with nothing reduced; every other device
/// is given the reduced one at fit, as `held_factor` and
/// `may_reduce_held` have it, and the viewport's anywhere else.
#[test]
fn a_device_not_trusted_with_the_reduce_walks_the_list_of_one_to_one() {
    let facts = Input::Raw(Arc::new(aberrated_frame(64, 48)))
        .walked()
        .facts(0);
    let list = |edit: &Edit, fit: Option<f32>, reduces: bool| {
        stages(edit, &held_purpose(edit, fit, reduces), &facts, None).steps
    };
    let reduced =
        |steps: &[Step]| (steps.iter()).any(|s| matches!(s, Step::Op(Stage::ReduceHeld(_))));
    let mut all = detail(0.5, 0.4);
    all.detail.texture = 0.3;
    all.detail.structure = 0.6;
    for edit in [detail(0.5, 0.0), detail(0.0, 0.5), all] {
        let whole = stages(&edit, &Purpose::Viewport, &facts, None).steps;
        assert_eq!(list(&edit, None, true), whole, "at 1:1");
        for (zoom, factor) in [(0.5, 2), (0.378, 2), (0.3, 3), (0.196, 5)] {
            let off = list(&edit, Some(zoom), false);
            assert!(!reduced(&off));
            assert_eq!(off, whole, "in full at {zoom}");
            let on = list(&edit, Some(zoom), true);
            assert!(reduced(&on));
            let held = stages(&edit, &Purpose::Held(factor), &facts, None).steps;
            assert_eq!(on, held, "reduced at {zoom}");
        }
        assert_eq!(list(&edit, Some(0.6), true), whole, "too large a view");
    }
    let mut masked = detail(0.3, 0.0);
    masked.adjustments.push(range_mask());
    assert_eq!(held_purpose(&masked, Some(0.3), true), Purpose::Viewport);
}

/// The factor never takes the picture under the size it is shown at: a
/// 24 MP frame at fit, landscape and portrait, and a 102 MP one, in a
/// window 1813 by 962 points at 2x with the panels open; a view at half
/// size, and one just over.
#[test]
fn the_factor_is_the_largest_the_view_does_not_magnify() {
    for (zoom, factor) in [
        (2286.0 / 6048.0, Some(2)),
        (1492.0 / 4032.0, Some(2)),
        (1492.0 / 6048.0, Some(4)),
        (1492.0 / 8736.0, Some(5)),
        (0.5, Some(2)),
        (0.51, None),
        (1.0, None),
        (0.0, None),
        (f32::NAN, None),
    ] {
        assert_eq!(held_factor(zoom), factor, "at {zoom}");
        if let Some(k) = factor {
            assert!(zoom * k as f32 <= 1.001, "magnified at {zoom}");
        }
    }
}

/// On the raws of `GREYCARD_SAMPLES`, at the fit of a window 1920 by
/// 1080 points at 2x, the side panels open: how long a held move takes
/// against the develop in full at the same view (its first round, the
/// capture sharpen seen at fit), each to the card having run it. Built
/// optimized for the times, and run on a machine at rest.
#[test]
#[ignore = "needs GREYCARD_SAMPLES; a measurement"]
fn a_held_picture_measured() {
    let dir = std::env::var_os("GREYCARD_SAMPLES").expect("GREYCARD_SAMPLES names a folder");
    let mut raws: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| greycard_core::decode::is_raw_path(p))
        .collect();
    raws.sort();
    for path in raws {
        let mut open = Open::new("a held picture measured").expect("a GPU to measure on");
        open.input = timed_open(&path).unwrap().0;
        let (w, h) = open.input.walked().facts(0).full();
        let zoom = (2444.0 / w as f32).min(2052.0 / h as f32);
        let factor = held_factor(zoom).expect("reduced at fit");
        println!("{}: {w}x{h}, k {factor}", path.display());
        open.full(&start());
        type Move = fn(&mut Edit, f32);
        let sliders: [(&str, Move); 4] = [
            ("Texture", |e, v| e.detail.texture = v),
            ("Clarity", |e, v| e.detail.clarity = v),
            ("Structure", |e, v| e.detail.structure = v),
            ("Dehaze", |e, v| e.detail.dehaze = v),
        ];
        for (name, set) in sliders {
            let at = |v: f32| {
                let mut edit = start();
                set(&mut edit, v);
                edit
            };
            let run = |open: &Open| {
                let device = open.gpu.as_ref().unwrap().device();
                let _ = device.poll(greycard_gpu::wgpu::PollType::wait_indefinitely());
            };
            let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
            let median = |mut v: Vec<f64>| {
                v.sort_by(f64::total_cmp);
                v[v.len() / 2]
            };
            let mut full = Vec::new();
            for i in 0..7 {
                open.generation += 1;
                let t = Instant::now();
                let mut round = Round::first_seen(Some(Seen {
                    rect: [0.0, 0.0, 1.0, 1.0],
                    zoom,
                }));
                let (outcome, _) = develop_round(
                    &open.input,
                    &at(0.2 + 0.05 * i as f32),
                    0,
                    open.generation,
                    &mut open.base,
                    &mut open.ai,
                    (None, None),
                    &mut open.gpu,
                    &(Arc::new(|_| {}) as Deliver),
                    &mut round,
                    &NoHold,
                );
                run(&open);
                assert!(matches!(outcome, Outcome::Developed { .. }));
                full.push(ms(t));
            }
            // As the engine's loop lets go of it: each drag reduces its own.
            open.held = None;
            let mut held = Vec::new();
            for i in 0..8 {
                let t = Instant::now();
                let came = open.try_held(&at(0.2 + 0.05 * i as f32), factor, &NoHold);
                run(&open);
                assert!(matches!(came, Held::Made(_)));
                held.push(ms(t));
            }
            let first = held.remove(0);
            println!(
                "  {name}: full {:.0} ms, held {:.0} ms, the drag's first {first:.0} ms",
                median(full),
                median(held)
            );
        }
    }
}
