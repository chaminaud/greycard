//! What a frame let past the picture's edge shows there when its
//! corners are filled (`Geometry::fill_edge`): a strip of made pixels
//! along each side of the developed picture that the frame reaches past,
//! in the picture's own pixels, which the geometry reads as it reads the
//! picture ([`crate::geometry::apply_past`]). Until they are made the
//! picture's mirror stands in ([`mirrored`]).
//!
//! The strips are made on the developed picture, after everything that
//! reads a pixel's neighbors and before the geometry, so no stage has
//! to accept a border. Who makes them is the engine's business; here is
//! how far they reach, how they are read, and how they are reduced. The
//! viewport's shader reads the same strips by the same rules
//! (`src_load` in `viewport.wgsl`), and is held to these.

use std::sync::Arc;

use greycard_core::image::WorkingImage;
use greycard_edit::geometry::{Crop, Geometry};
use half::f16;

/// The strips' depths go up by this many pixels, so a crop nudged along
/// a side mostly asks for the strips it had.
pub const REACH_STEP: usize = 64;

/// How far past the frame the strips go, pixels: the cubic's taps.
const TAPS: f32 = 3.0;

/// How far past the picture a frame's corner is still on it, pixels:
/// under what [`crate::geometry::covered`]'s outermost points see.
const SLACK: f32 = 0.1;

/// The most pixels the picture and its strips may have together:
/// [`crate::geometry::MAX_FRAME_PIXELS`], or twice the picture's own
/// when more.
pub fn limit_for(width: usize, height: usize) -> usize {
    crate::geometry::MAX_FRAME_PIXELS.max(width.saturating_mul(height).saturating_mul(2))
}

/// How deep the strip along each side of the picture is, pixels; none
/// deep on a side the frame does not pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Reach {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

/// A frame that reaches farther past the picture than strips can be
/// held for: a corner past a keystone's horizon, or a canvas past
/// [`limit_for`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooFar;

impl std::fmt::Display for TooFar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the crop reaches too far past the picture to be filled")
    }
}

impl std::error::Error for TooFar {}

impl Reach {
    /// What `geometry` asks of a picture `width` by `height`, the
    /// camera's frame `camera` as the finish takes it: none where the
    /// fill is off ([`Geometry::fills_edge`]) or the frame stays on the
    /// picture.
    pub fn of(
        geometry: &Geometry,
        width: usize,
        height: usize,
        camera: Option<Crop>,
    ) -> Result<Option<Reach>, TooFar> {
        let (w, h) = (width as f32, height as f32);
        if width == 0
            || height == 0
            || !geometry.fills_edge()
            || geometry.is_identity_on(w, h, camera)
        {
            return Ok(None);
        }
        let g = geometry.decided_at(w, h, camera);
        let f = g.frame(w, h, None);
        let (x0, y0) = f.origin;
        let (x1, y1) = (x0 + f.size.0, y0 + f.size.1);
        let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        if corners.iter().any(|&p| !g.in_front(p, w, h)) {
            return Err(TooFar);
        }
        // The frame on the picture is convex, so its corners bound it.
        let on = corners.map(|p| g.to_source(p, w, h));
        let past = |v: f32| -> Result<usize, TooFar> {
            if v <= SLACK {
                return Ok(0);
            }
            if !v.is_finite() || v > limit_for(width, height) as f32 {
                return Err(TooFar);
            }
            Ok(((v + TAPS).ceil() as usize).next_multiple_of(REACH_STEP))
        };
        let most = |of: fn(&(f32, f32)) -> f32| on.iter().map(of).fold(f32::MIN, f32::max);
        let reach = Reach {
            left: past(most(|s| -s.0))?,
            top: past(most(|s| -s.1))?,
            right: past(most(|s| s.0) - w)?,
            bottom: past(most(|s| s.1) - h)?,
        };
        let (cw, ch) = reach.canvas(width, height);
        if cw.saturating_mul(ch) > limit_for(width, height) {
            return Err(TooFar);
        }
        Ok((reach != Reach::default()).then_some(reach))
    }

    /// The size of the picture `width` by `height` with its strips.
    pub fn canvas(&self, width: usize, height: usize) -> (usize, usize) {
        (
            self.left + width + self.right,
            self.top + height + self.bottom,
        )
    }

    /// The strips of a picture `width` by `height`, in the order they
    /// are made and in the picture's pixels: the left and the right
    /// beside the picture, then the top and the bottom over the whole
    /// width of the three, corners and all.
    pub fn strips(&self, width: usize, height: usize) -> [Option<Rect>; 4] {
        let (l, t) = (self.left as i64, self.top as i64);
        let (w, h) = (width as i64, height as i64);
        let across = self.canvas(width, height).0;
        let rect = |x, y, width, height| {
            (width > 0 && height > 0).then_some(Rect {
                x,
                y,
                width,
                height,
            })
        };
        [
            rect(-l, 0, self.left, height),
            rect(w, 0, self.right, height),
            rect(-l, -t, across, self.top),
            rect(-l, h, across, self.bottom),
        ]
    }
}

/// A strip's place, in the picture's pixels: outside it, so `x` and `y`
/// may be under zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i64,
    pub y: i64,
    pub width: usize,
    pub height: usize,
}

impl Rect {
    pub fn holds(&self, x: i64, y: i64) -> bool {
        (self.x..self.x + self.width as i64).contains(&x)
            && (self.y..self.y + self.height as i64).contains(&y)
    }
}

/// One side's made pixels, three half floats each.
#[derive(Clone)]
pub struct Strip {
    pub at: Rect,
    pub data: Arc<[f16]>,
}

impl Strip {
    fn texel(&self, x: i64, y: i64) -> [f32; 3] {
        let i = ((y - self.at.y) as usize * self.at.width + (x - self.at.x) as usize) * 3;
        std::array::from_fn(|c| self.data[i + c].to_f32())
    }
}

/// The strips made for a picture of `size`, reaching `reach` past it.
#[derive(Clone)]
pub struct Edges {
    size: (usize, usize),
    reach: Reach,
    /// In [`Reach::strips`]' order.
    strips: [Option<Strip>; 4],
}

impl std::fmt::Debug for Edges {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Edges")
            .field("size", &self.size)
            .field("reach", &self.reach)
            .finish_non_exhaustive()
    }
}

impl Edges {
    /// The strips `data` holds, in [`Reach::strips`]' order and at its
    /// sizes, for a picture of `size`; none where they are not those.
    pub fn new(size: (usize, usize), reach: Reach, data: [Option<Arc<[f16]>>; 4]) -> Option<Edges> {
        let rects = reach.strips(size.0, size.1);
        let mut strips = [None, None, None, None];
        for ((out, rect), data) in strips.iter_mut().zip(rects).zip(data) {
            *out = match (rect, data) {
                (Some(at), Some(data)) if data.len() == at.width * at.height * 3 => {
                    Some(Strip { at, data })
                }
                (None, None) => None,
                _ => return None,
            };
        }
        Some(Edges {
            size,
            reach,
            strips,
        })
    }

    pub fn size(&self) -> (usize, usize) {
        self.size
    }

    pub fn reach(&self) -> Reach {
        self.reach
    }

    pub fn strips(&self) -> &[Option<Strip>; 4] {
        &self.strips
    }

    /// The bytes the strips hold.
    pub fn bytes(&self) -> u64 {
        self.strips
            .iter()
            .flatten()
            .map(|s| s.data.len() as u64 * 2)
            .sum()
    }

    /// The pixel at (`x`, `y`), held to the strips' reach: a strip's, or
    /// where on the picture it falls.
    #[inline]
    pub fn texel(&self, x: i64, y: i64) -> Result<[f32; 3], (usize, usize)> {
        let (w, h) = (self.size.0 as i64, self.size.1 as i64);
        let r = &self.reach;
        let x = x.clamp(-(r.left as i64), w + r.right as i64 - 1);
        let y = y.clamp(-(r.top as i64), h + r.bottom as i64 - 1);
        let side = if y < 0 {
            2
        } else if y >= h {
            3
        } else if x < 0 {
            0
        } else if x >= w {
            1
        } else {
            return Err((x as usize, y as usize));
        };
        // A side reached has its strip (`Edges::new`).
        match &self.strips[side] {
            Some(s) => Ok(s.texel(x, y)),
            None => Err((x.clamp(0, w - 1) as usize, y.clamp(0, h - 1) as usize)),
        }
    }

    /// The strips for the picture reduced by the whole factor `by` to
    /// `size`: each pixel the mean of the `by` by `by` it stands for, as
    /// the picture's own are. One standing partly on the picture, or
    /// past the strips, takes the nearest of the strip it is in.
    pub fn reduced(&self, by: usize, size: (usize, usize)) -> Edges {
        use rayon::prelude::*;
        let by = by.max(1);
        if by == 1 && size == self.size {
            return self.clone();
        }
        let less = |v: usize| if v == 0 { 0 } else { (v / by).max(1) };
        let reach = Reach {
            left: less(self.reach.left),
            top: less(self.reach.top),
            right: less(self.reach.right),
            bottom: less(self.reach.bottom),
        };
        let k = by as i64;
        let mut data = [None, None, None, None];
        for (i, rect) in reach.strips(size.0, size.1).into_iter().enumerate() {
            let (Some(rect), Some(full)) = (rect, &self.strips[i]) else {
                continue;
            };
            let (fx, fy) = (full.at.x, full.at.y);
            let (lx, ly) = (
                fx + full.at.width as i64 - 1,
                fy + full.at.height as i64 - 1,
            );
            let mut out = vec![f16::ZERO; rect.width * rect.height * 3];
            out.par_chunks_mut(rect.width * 3)
                .enumerate()
                .for_each(|(j, row)| {
                    let y = (rect.y + j as i64) * k;
                    for (i, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                        let x = (rect.x + i as i64) * k;
                        let mut sum = [0.0f32; 3];
                        for v in y..y + k {
                            for u in x..x + k {
                                let t = full.texel(u.clamp(fx, lx), v.clamp(fy, ly));
                                for (s, t) in sum.iter_mut().zip(t) {
                                    *s += t;
                                }
                            }
                        }
                        *px = sum.map(|s| f16::from_f32(s / (by * by) as f32));
                    }
                });
            data[i] = Some(out.into());
        }
        Edges::new(size, reach, data).expect("strips at the reach's own sizes")
    }
}

/// The picture's pixel standing in at `i` along a side of `n`, the
/// picture mirrored at its edges as often as it takes.
#[inline]
pub fn mirrored(i: i64, n: usize) -> usize {
    let n = n as i64;
    let m = i.rem_euclid(2 * n);
    (if m < n { m } else { 2 * n - 1 - m }) as usize
}

/// What is read past the picture's edge by a frame let past it.
#[derive(Debug, Clone, Copy, Default)]
pub enum Past<'a> {
    /// The picture's edge, run on.
    #[default]
    Held,
    /// The picture mirrored, standing in for strips not made yet.
    Mirrored,
    /// The strips made.
    Made(&'a Edges),
}

impl Past<'_> {
    /// The pixel of `image` at (`x`, `y`), wherever that is.
    #[inline]
    pub fn load(&self, image: &WorkingImage, x: i64, y: i64) -> [f32; 3] {
        let (w, h) = (image.width as i64, image.height as i64);
        let (x, y) = if x >= 0 && y >= 0 && x < w && y < h {
            (x as usize, y as usize)
        } else {
            match self {
                Past::Held => (x.clamp(0, w - 1) as usize, y.clamp(0, h - 1) as usize),
                Past::Mirrored => (mirrored(x, image.width), mirrored(y, image.height)),
                Past::Made(edges) => match edges.texel(x, y) {
                    Ok(made) => return made,
                    Err((x, y)) => (x.min(image.width - 1), y.min(image.height - 1)),
                },
            }
        };
        let k = (y * image.width + x) * 3;
        [image.data[k], image.data[k + 1], image.data[k + 2]]
    }
}

#[cfg(test)]
mod tests;
