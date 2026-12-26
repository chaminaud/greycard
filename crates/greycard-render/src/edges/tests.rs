use super::*;
use crate::geometry::{apply, apply_at, apply_at_past, apply_past};

fn picture(w: usize, h: usize) -> WorkingImage {
    let mut image = WorkingImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let k = (y * w + x) * 3;
            image.data[k] = 0.1 + 0.5 * x as f32 / w as f32;
            image.data[k + 1] = 0.1 + 0.5 * y as f32 / h as f32;
            image.data[k + 2] = 0.05 + 0.3 * ((x / 3 + y / 5) % 2) as f32;
        }
    }
    image
}

/// A frame at the picture's size, turned `angle` degrees, filled past
/// the edge.
fn turned(angle: f32) -> Geometry {
    Geometry {
        angle,
        crop: Some(Crop::of([0.0, 0.0, 1.0, 1.0])),
        past_edge: true,
        fill_edge: true,
        ..Geometry::default()
    }
}

/// Strips each pixel of which says where it is.
fn told(size: (usize, usize), reach: Reach) -> Edges {
    let data = reach.strips(size.0, size.1).map(|r| {
        r.map(|r| {
            (0..r.width * r.height)
                .flat_map(|i| {
                    let (x, y) = (r.x + (i % r.width) as i64, r.y + (i / r.width) as i64);
                    [x as f32, y as f32, 1.0].map(f16::from_f32)
                })
                .collect::<Vec<_>>()
                .into()
        })
    });
    Edges::new(size, reach, data).unwrap()
}

/// Nothing is asked of a frame on the picture, of one past it with the
/// fill off, or of one whose fill is on while its crop is held.
#[test]
fn a_frame_on_the_picture_reaches_nowhere() {
    let ask = |g: &Geometry| Reach::of(g, 600, 400, None);
    assert_eq!(ask(&Geometry::default()), Ok(None));
    let mut g = turned(5.0);
    assert!(ask(&g).unwrap().is_some());
    g.fill_edge = false;
    assert_eq!(ask(&g), Ok(None));
    g.fill_edge = true;
    g.past_edge = false;
    assert_eq!(ask(&g), Ok(None));
    let inside = Geometry {
        crop: Some(Crop::of([0.3, 0.3, 0.4, 0.4])),
        ..turned(5.0)
    };
    assert_eq!(ask(&inside), Ok(None));
}

/// Every pixel the frame's taps read is in the strips, under turns, a
/// mirror, and a keystone; and each side is no deeper than its need
/// brought up to the step.
#[test]
fn the_strips_hold_every_tap_of_the_frame() {
    let (w, h) = (600usize, 400usize);
    let (wf, hf) = (w as f32, h as f32);
    let mut asked = 0;
    for angle in [-20.0, -3.0, 0.0, 1.5, 9.0] {
        for (vertical, turns, flip) in [(0.0, 0, false), (8.0, 1, true), (-12.0, 3, false)] {
            let g = Geometry {
                vertical,
                turns,
                flip,
                ..turned(angle)
            };
            let Some(r) = Reach::of(&g, w, h, None).unwrap() else {
                continue;
            };
            asked += 1;
            let d = g.decided_at(wf, hf, None);
            let f = d.frame(wf, hf, None);
            let (mut lo, mut hi) = ((0.0f32, 0.0f32), (wf, hf));
            for i in 0..=100 {
                for j in 0..=100 {
                    let p = (
                        f.origin.0 + f.size.0 * i as f32 / 100.0,
                        f.origin.1 + f.size.1 * j as f32 / 100.0,
                    );
                    let s = d.to_source(p, wf, hf);
                    lo = (lo.0.min(s.0), lo.1.min(s.1));
                    hi = (hi.0.max(s.0), hi.1.max(s.1));
                }
            }
            for (deep, need) in [
                (r.left, -lo.0),
                (r.top, -lo.1),
                (r.right, hi.0 - wf),
                (r.bottom, hi.1 - hf),
            ] {
                if need > 0.11 {
                    assert!(deep as f32 >= need + 2.0, "{g:?} {r:?} {need}");
                    assert!((deep as f32) < need + 70.0, "{g:?} {r:?} {need}");
                }
            }
        }
    }
    assert!(asked > 8, "{asked}");
}

/// A corner past a keystone's horizon, or a canvas past the limit, is
/// too far.
#[test]
fn a_frame_out_of_bounds_is_too_far() {
    let g = Geometry {
        vertical: 40.0,
        horizontal: 40.0,
        crop: Some(Crop::of([-3.0, -3.0, 7.0, 7.0])),
        decided: true,
        ..turned(0.0)
    };
    assert_eq!(Reach::of(&g, 6000, 4000, None), Err(TooFar));
    // A small one too: a point held to the horizon lies further off than
    // any canvas holds.
    assert_eq!(Reach::of(&g, 60, 40, None), Err(TooFar));
    // And turned with no horizon at all, the canvas alone does.
    let diagonal = turned(45.0);
    assert!(matches!(
        Reach::of(&diagonal, 6000, 4000, None),
        Ok(Some(_))
    ));
    assert_eq!(Reach::of(&diagonal, 12000, 8000, None), Err(TooFar));
}

/// The strips' places tile what is round the picture: every pixel within
/// the reach is one strip's or the picture's, and reads its own place;
/// one past the reach reads the nearest.
#[test]
fn the_strips_tile_the_border() {
    let reach = Reach {
        left: 5,
        top: 3,
        right: 2,
        bottom: 4,
    };
    let edges = told((20, 10), reach);
    for y in -6..16i64 {
        for x in -9..26i64 {
            let (cx, cy) = (x.clamp(-5, 21), y.clamp(-3, 13));
            let on = (0..20).contains(&cx) && (0..10).contains(&cy);
            match edges.texel(x, y) {
                Ok([a, b, _]) => assert!(!on && (a, b) == (cx as f32, cy as f32), "{x} {y}"),
                Err(at) => assert!(on && at == (cx as usize, cy as usize), "{x} {y}"),
            }
        }
    }
    let one = told(
        (20, 10),
        Reach {
            right: 4,
            ..Reach::default()
        },
    );
    assert_eq!(one.texel(-3, -3), Err((0, 0)));
    assert_eq!(one.texel(22, 12), Ok([22.0, 9.0, 1.0]));
}

/// Reduced strips read at a pixel the mean of the pixels it stands for.
#[test]
fn reduced_strips_are_means() {
    let reach = Reach {
        left: 64,
        top: 64,
        right: 64,
        bottom: 0,
    };
    let edges = told((90, 60), reach);
    let half = edges.reduced(3, (30, 20));
    assert_eq!(half.reach().left, 21);
    for (x, y) in [(-1, 4), (-20, 0), (12, -1), (30, 7), (-3, -9), (33, -20)] {
        let Ok([a, b, c]) = half.texel(x, y) else {
            panic!("{x} {y}")
        };
        let mean = |i: i64| (i * 3 + 1) as f32;
        assert!(
            (a - mean(x)).abs() < 0.1 && (b - mean(y)).abs() < 0.1,
            "{x} {y}: {a} {b}"
        );
        assert_eq!(c, 1.0);
    }
    // A picture that lost its last column to the factor: the pixel over
    // the seam is the strip's nearest.
    let odd = told((91, 60), reach).reduced(3, (30, 20));
    assert_eq!(
        odd.texel(30, 5).unwrap()[0],
        f16::from_f32(274.0 / 3.0).to_f32()
    );
}

#[test]
fn a_mirror_turns_at_each_edge() {
    let got: Vec<usize> = (-7..8).map(|i| mirrored(i, 3)).collect();
    assert_eq!(got, [0, 0, 1, 2, 2, 1, 0, 0, 1, 2, 2, 1, 0, 0, 1]);
    assert_eq!(mirrored(-1, 1), 0);
}

/// The frame cut with strips is the frame cut from the picture with the
/// strips laid round it, to the bit, at its own size and at another;
/// and where the frame is on the picture it is as it was.
#[test]
fn a_frame_reads_the_strips_as_picture() {
    let (w, h) = (300usize, 200usize);
    let image = picture(w, h);
    for angle in [4.0, -11.0] {
        let g = turned(angle).decided_at(w as f32, h as f32, None);
        let reach = Reach::of(&g, w, h, None).unwrap().unwrap();
        let data = reach.strips(w, h).map(|r| {
            r.map(|r| {
                (0..r.width * r.height)
                    .flat_map(|i| {
                        let (x, y) = (r.x + (i % r.width) as i64, r.y + (i / r.width) as i64);
                        Past::Mirrored
                            .load(&image, x, y)
                            .map(|v| f16::from_f32(v * 1.5))
                    })
                    .collect::<Vec<_>>()
                    .into()
            })
        });
        let edges = Edges::new((w, h), reach, data).unwrap();
        let got = apply_past(&image, &g, Past::Made(&edges)).unwrap();
        let held = apply(&image, &g).unwrap();
        assert_eq!((got.width, got.height), (held.width, held.height));
        // By hand: the canvas laid out whole, sampled at each position.
        let (cw, ch) = reach.canvas(w, h);
        let mut canvas = WorkingImage::new(cw, ch);
        for y in 0..ch {
            for x in 0..cw {
                let (px, py) = (x as i64 - reach.left as i64, y as i64 - reach.top as i64);
                let v = Past::Made(&edges).load(&image, px, py);
                canvas.data[(y * cw + x) * 3..][..3].copy_from_slice(&v);
            }
        }
        let f = g.frame(w as f32, h as f32, None);
        let (mut off, mut on) = (0, 0);
        for y in 0..got.height {
            for x in 0..got.width {
                let r = (f.origin.0 + x as f32 + 0.5, f.origin.1 + y as f32 + 0.5);
                let s = g.to_source(r, w as f32, h as f32);
                let want = crate::geometry::sample_cubic(
                    &canvas,
                    s.0 + reach.left as f32,
                    s.1 + reach.top as f32,
                );
                let px = got.pixel(x, y);
                for c in 0..3 {
                    assert!((px[c] - want[c]).abs() < 2e-3, "{x} {y} {px:?} {want:?}");
                }
                if s.0 > 3.0 && s.1 > 3.0 && s.0 < w as f32 - 3.0 && s.1 < h as f32 - 3.0 {
                    assert_eq!(px, held.pixel(x, y));
                    on += 1;
                } else if s.0 < -3.0 || s.1 < -3.0 {
                    assert_ne!(px, held.pixel(x, y));
                    off += 1;
                }
            }
        }
        assert!(on > 1000 && off > 50, "{on} {off}");
        // At half its size: a mean of the same samples.
        let at = (got.width / 2, got.height / 2);
        let small = apply_at_past(&image, &g, at, Past::Made(&edges)).unwrap();
        assert_ne!(small.data, apply_at(&image, &g, at).unwrap().data);
        assert_eq!((small.width, small.height), at);
    }
}
