//! What a reader starts a line nobody developed at.

use std::ops::{Deref, DerefMut};

use crate::Edit;

/// What a sidecar's reader gives it as the frame's start: the start, and
/// the one the frame has with no default preset, which an old file's one
/// state is judged by (`Line::set_start`). An [`Edit`] is both.
pub trait Starting {
    /// What a line nobody developed is at.
    fn start(&self) -> &Edit;

    /// The frame's start with no default preset.
    fn plain(&self) -> &Edit;
}

impl Starting for Edit {
    fn start(&self) -> &Edit {
        self
    }

    fn plain(&self) -> &Edit {
        self
    }
}

/// A start with a default preset in it, and the plain one under it. It
/// derefs to the start.
#[derive(Debug, Clone, Default)]
pub struct Start {
    plain: Edit,
    start: Edit,
}

impl Start {
    /// `start`, made over `plain`.
    pub fn over(plain: Edit, start: Edit) -> Self {
        Self { plain, start }
    }
}

/// A start with no default preset in it.
impl From<Edit> for Start {
    fn from(start: Edit) -> Self {
        Self::over(start.clone(), start)
    }
}

impl Starting for Start {
    fn start(&self) -> &Edit {
        &self.start
    }

    fn plain(&self) -> &Edit {
        &self.plain
    }
}

impl Deref for Start {
    type Target = Edit;

    fn deref(&self) -> &Edit {
        &self.start
    }
}

impl DerefMut for Start {
    fn deref_mut(&mut self) -> &mut Edit {
        &mut self.start
    }
}
