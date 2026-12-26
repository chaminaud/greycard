//! What the viewport shows past the picture's edge where the crop reaches
//! there and the edit fills it (`Geometry::fills_edge`): the strips the
//! worker made ([`greycard_render::edges::Edges`]), in one texture beside
//! the source, or the picture mirrored while there are none of this
//! develop and this reach.
//!
//! The shader reads both as `greycard_render::edges::Past::load` does
//! (`edge_load`), so the frame drawn is the frame the export cuts.

use std::sync::Arc;

use greycard_gpu::wgpu as gpu;
use greycard_render::edges::{Edges, Reach};
use half::f16;

use super::{Renderer, View, reduce};

/// What a view shows past the picture's edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PastEdge {
    /// Nothing: black, or the canvas while cropping.
    #[default]
    Empty,
    /// The picture mirrored, standing in for a fill still to be made.
    Mirrored,
    /// The strips of [`Renderer::set_edges`]; nothing where there are
    /// none.
    Filled,
}

/// What a draw reads past the edge: the parameters the shader takes and
/// the texture they are of.
pub(super) struct Drawn {
    pub size: [f32; 4],
    pub reach: [f32; 4],
    pub within: [f32; 4],
    pub strips: gpu::Texture,
}

impl Drawn {
    /// Whether anything is.
    pub fn shown(&self) -> bool {
        self.size[3] > 0.5
    }
}

/// Further than any frame reaches, in pixels, and few enough that a
/// float holds each.
const WITHOUT_END: f32 = 1e6;

pub(super) struct EdgeStrips {
    /// What the worker made, whole.
    made: Option<Arc<Edges>>,
    /// Its texture, and what it was made for.
    up: Option<Up>,
    /// The card had no room for them: not asked again until there are
    /// others.
    refused: bool,
    /// A texel of nothing, bound while there are none.
    pub none: gpu::Texture,
}

#[derive(Clone)]
struct Up {
    texture: gpu::Texture,
    /// The strips it holds, reduced to `by` texels of the source a texel.
    size: (usize, usize),
    reach: Reach,
    by: u32,
    /// The size of the source's texture.
    source: (u32, u32),
}

impl EdgeStrips {
    pub fn new(device: &gpu::Device) -> Self {
        Self {
            made: None,
            up: None,
            refused: false,
            none: texture(device, 1, 1),
        }
    }

    /// Whether nothing is held.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.made.is_none() && self.up.is_none()
    }

    /// What `other` was given and has up, by its handle.
    pub fn follow(&mut self, other: &Self) {
        self.made = other.made.clone();
        self.up = other.up.clone();
        self.refused = other.refused;
    }

    /// What a draw of `v` reads, of the renderer's `own` source or
    /// another, which has nothing past its edge.
    pub fn for_draw(&self, v: &View, own: bool) -> Drawn {
        let nothing = Drawn {
            size: [1.0, 1.0, 1.0, 0.0],
            reach: [0.0; 4],
            within: v
                .past_within
                .unwrap_or([-WITHOUT_END, -WITHOUT_END, WITHOUT_END, WITHOUT_END]),
            strips: self.none.clone(),
        };
        match (v.past, &self.up) {
            (PastEdge::Mirrored, _) if own => Drawn {
                size: [1.0, 1.0, 1.0, 2.0],
                reach: [WITHOUT_END; 4],
                ..nothing
            },
            (PastEdge::Filled, Some(up)) if own => Drawn {
                size: [up.size.0 as f32, up.size.1 as f32, up.by as f32, 1.0],
                reach: [
                    up.reach.left as f32,
                    up.reach.top as f32,
                    up.reach.right as f32,
                    up.reach.bottom as f32,
                ],
                strips: up.texture.clone(),
                ..nothing
            },
            _ => nothing,
        }
    }
}

fn texture(device: &gpu::Device, width: u32, height: u32) -> gpu::Texture {
    device.create_texture(&gpu::TextureDescriptor {
        label: Some("past the edge"),
        size: gpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format: gpu::TextureFormat::Rgba16Float,
        usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

/// The size of the texture that holds the strips of `reach` round a
/// picture of `size`: the left and the right side by side, the top under
/// them, the bottom under that.
fn atlas_size(size: (usize, usize), reach: Reach) -> (usize, usize) {
    let sides = reach.left + reach.right;
    let across = if reach.top + reach.bottom > 0 {
        sides + size.0
    } else {
        sides
    };
    (across.max(1), size.1 + reach.top + reach.bottom)
}

/// The strips of `edges` as that texture's texels.
fn atlas(edges: &Edges) -> Vec<f16> {
    let (size, reach) = (edges.size(), edges.reach());
    let (width, height) = atlas_size(size, reach);
    let mut out = vec![f16::ZERO; width * height * 4];
    let at = [
        (0, 0),
        (reach.left, 0),
        (0, size.1),
        (0, size.1 + reach.top),
    ];
    for (strip, (x, y)) in edges.strips().iter().zip(at) {
        let Some(strip) = strip else {
            continue;
        };
        let across = strip.at.width;
        for (j, row) in strip.data.chunks_exact(across * 3).enumerate() {
            let from = ((y + j) * width + x) * 4;
            let to = out[from..from + across * 4].as_chunks_mut::<4>().0;
            for (to, px) in to.iter_mut().zip(row.as_chunks::<3>().0) {
                to[..3].copy_from_slice(px);
            }
        }
    }
    out
}

impl Renderer {
    /// What the worker made past the edge of the picture up, for a view
    /// that is [`PastEdge::Filled`]; none lets go of it.
    pub fn set_edges(&mut self, edges: Option<Arc<Edges>>) {
        let same = match (&self.edges.made, &edges) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.edges.made = edges;
        self.edges.up = None;
        self.edges.refused = false;
        self.scopes.image_changed();
        self.changed();
    }

    /// Whether the card has no room for the strips it was given.
    pub fn edges_refused(&self) -> bool {
        self.edges.refused
    }

    /// The strips up while `v` shows them, reduced as the source's
    /// texture is and further where they would be past the device's
    /// textures.
    pub(super) fn sync_edges(&mut self, v: &View) {
        let source = self.source.as_ref().filter(|_| !self.encoded);
        let (Some(made), Some(source), PastEdge::Filled) = (&self.edges.made, source, v.past)
        else {
            return;
        };
        let source_size = (source.width(), source.height());
        let ours = made.size() == (self.full.0 as usize, self.full.1 as usize);
        let up = self
            .edges
            .up
            .as_ref()
            .is_some_and(|up| up.source == source_size);
        if up || self.edges.refused || !ours {
            return;
        }
        let k = self.factor_of(source, self.full);
        let mut by = 1;
        let edges = loop {
            let (w, h) = reduce::reduced_size(self.full.0, self.full.1, k * by);
            let edges = made.reduced((k * by) as usize, (w as usize, h as usize));
            let (aw, ah) = atlas_size(edges.size(), edges.reach());
            if aw.max(ah) <= self.most_side as usize {
                break edges;
            }
            by += 1;
        };
        let (width, height) = atlas_size(edges.size(), edges.reach());
        let (width, height) = (width as u32, height as u32);
        // A test's card refuses it, as it does an upload.
        #[cfg(any(test, feature = "testing"))]
        let height = if self.refuse_upload_from > 0
            && u64::from(width) * u64::from(height) >= self.refuse_upload_from
        {
            self.most_side + 1
        } else {
            height
        };
        self.edges.up = None;
        // Under scopes that take what the card has no room for, rather
        // than the device's handler, which ends the program.
        let validation = self.device.push_error_scope(gpu::ErrorFilter::Validation);
        let memory = self.device.push_error_scope(gpu::ErrorFilter::OutOfMemory);
        let texture = texture(&self.device, width, height);
        self.queue.write_texture(
            texture.as_image_copy(),
            bytemuck::cast_slice(&atlas(&edges)),
            gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 8),
                rows_per_image: None,
            },
            texture.size(),
        );
        // Scopes pop in the reverse of their pushes.
        let refused = [
            pollster::block_on(memory.pop()),
            pollster::block_on(validation.pop()),
        ]
        .into_iter()
        .flatten()
        .next();
        if let Some(error) = refused {
            tracing::warn!(
                "viewport: the corners filled past the picture's edge, {width}x{height}, could \
                 not go up ({error}); drawn empty"
            );
            self.edges.refused = true;
            return;
        }
        self.edges.up = Some(Up {
            texture,
            size: edges.size(),
            reach: edges.reach(),
            by,
            source: source_size,
        });
        self.changed();
    }
}
