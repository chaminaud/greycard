//! What the passes after a fill hold on a panorama: a stroke round its
//! edge has the whole picture for its box, and the work must not grow
//! with it past the pictures themselves. Counted by the allocator
//! rather than read off the process's resident set, in a binary of its
//! own, since the count is the whole process's.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use greycard_ai::Rgbf;
use greycard_ai::remove::evened;

/// Every byte the process has live, and the most it has had since the
/// mark was last reset.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract, passed on.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            let now = LIVE.fetch_add(layout.size(), Ordering::SeqCst) + layout.size();
            PEAK.fetch_max(now, Ordering::SeqCst);
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract, passed on.
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

/// The most bytes `evened` has live over its inputs for a ring of
/// `rim` pixels round a sky of `w` × `h`, the fill 2 percent light.
fn peak(w: usize, h: usize, rim: usize) -> usize {
    let hole: Vec<f32> = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let inside = (rim..w - rim).contains(&x) && (rim..h - rim).contains(&y);
            f32::from(u8::from(!inside))
        })
        .collect();
    let sky = |light: f32| {
        let mut data = Vec::with_capacity(w * h * 3);
        for (i, &m) in hole.iter().enumerate() {
            let v = 0.5 + 0.1 * (i / w) as f32 / h as f32;
            let v = if m > 0.0 { v * light } else { v };
            data.extend([v * 0.8, v * 0.9, v]);
        }
        Rgbf::new(w, h, data)
    };
    let (image, fill) = (sky(1.0), sky(1.01));
    let before = LIVE.load(Ordering::SeqCst);
    PEAK.store(before, Ordering::SeqCst);
    let (_, middle) = evened(&image, &hole, &fill);
    assert!(middle.is_some(), "a smooth sky, its fill light: evened");
    PEAK.load(Ordering::SeqCst) - before
}

#[test]
fn a_fills_evening_does_not_grow_with_the_panorama() {
    // Over what one tile of the work holds, a larger picture may add
    // its own answer, 12 bytes a pixel, and the band's points.
    let (small, large) = (peak(2048, 2048, 20), peak(6144, 3072, 20));
    let more = 6144 * 3072 - 2048 * 2048;
    let grown = large.saturating_sub(small) as f64 / more as f64;
    assert!(
        grown < 40.0,
        "{small} bytes at 2048x2048, {large} at 6144x3072: {grown:.0} a pixel more"
    );
}
