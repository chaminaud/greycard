//! A second view of one picture: a renderer that draws what another
//! has up, by the handles of its textures. Nothing the size of the
//! picture is uploaded or held twice; what a view has of its own is its
//! target and what is drawn for its size.

use std::sync::atomic::{AtomicU64, Ordering};

use super::*;

/// A number no other change of any renderer has, so a renderer made
/// again is never taken for the one followed before.
pub(super) fn next_change() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

impl Renderer {
    /// What the pictures are drawn from has changed: this renderer's
    /// next frame is drawn anew, and so is one that follows it.
    pub(super) fn changed(&mut self) {
        self.redraw = true;
        self.change = next_change();
    }

    /// Draw `other`'s picture from now on, on the same device: its
    /// source (a lend's stand-in while it is lent), guide, planes, look,
    /// output, and display table, by their handles. To be called before
    /// each [`Self::render`]: where nothing of `other`'s has changed it
    /// costs a comparison. A source handed to this renderer itself is
    /// replaced.
    pub fn follow(&mut self, other: &Renderer) {
        if self.followed != Some(other.change) {
            self.take_up(other);
        }
        // Drawn in a frame of `other`'s at rest, with no change of the
        // picture: the mean is one number, read or worked out.
        self.wide_mean.borrow_from(&other.wide_mean);
    }

    fn take_up(&mut self, other: &Renderer) {
        self.followed = Some(other.change);
        let source = other.source.clone().filter(|_| !other.encoded);
        if self.source != source || self.full != other.full {
            self.wide_mean.forget();
            self.scopes.pixels = None;
            self.scopes.new_source();
        }
        self.full = other.full;
        // What goes up here beside the source is reduced as it is.
        let k = source
            .as_ref()
            .map_or(1, |s| other.factor_of(s, other.full));
        self.stepped = (k > 1).then_some((other.full, k));
        self.source = source;
        self.encoded = false;
        self.lent = None;
        self.guide = other.guide.clone();
        self.guide_cover = other.guide_cover;
        self.frame_range = other.frame_range;
        self.detail = other.detail.clone();
        self.sharpen = other.sharpen.clone();
        self.detail_of = other.detail_of.clone();
        self.detail_meta = other.detail_meta;
        self.detail_clip = other.detail_clip;
        // The range masks' picture goes up when a view reads it: this
        // one's own stays where `other`'s is not up and it is the same.
        let same = match (&self.sample_held, &other.sample_held) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if other.sample_of.is_some() || !same {
            self.sample = other.sample.clone();
            self.sample_of = other.sample_of.clone();
        }
        self.sample_held = other.sample_held.clone();
        self.look = other.look.clone();
        self.output = other.output;
        self.lut = other.lut.clone();
        self.lut_encoded = other.lut_encoded.clone();
        self.gamut_marks = other.gamut_marks;
        self.edges.follow(&other.edges);
        self.changed();
    }

    /// Let go of the picture followed, and of all it holds of it.
    pub fn follow_nothing(&mut self) {
        self.followed = None;
        self.show_developed(None, (1, 1));
        self.set_edges(None);
        self.wide_mean.release();
        self.grain_field.release();
    }
}
