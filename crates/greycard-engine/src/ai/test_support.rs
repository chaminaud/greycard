//! Test helpers more than one of `ai`'s files' tests use.

use super::*;

pub(super) fn patch_at(id: u64, x: f32, seed: u32) -> Patch {
    Patch {
        id,
        method: greycard_edit::retouch::Method::Fill,
        points: vec![[x, 0.25]],
        radius: 0.05,
        seed,
        ..Default::default()
    }
}

/// A Fill patch the remove makes.
pub(super) fn remove_patch(id: u64) -> Patch {
    Patch {
        id,
        method: greycard_edit::retouch::Method::Fill,
        points: vec![[0.5, 0.5]],
        radius: 0.05,
        remove: true,
        ..Default::default()
    }
}

pub(crate) const GIB: u64 = 1 << 30;

/// `model`'s files in a store at `dir`, at their sizes, nothing in them.
pub(crate) fn store_with(dir: &std::path::Path, model: &greycard_ai::Model) -> Store {
    let store = Store::at(dir);
    for f in model.files {
        let path = store.path(model, f);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(f.bytes).unwrap();
    }
    store
}
