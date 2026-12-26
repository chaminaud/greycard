//! The memory gate on the background's whole-frame decodes: the
//! thumbnails' and the local previews' develops of a raw with no
//! picture in it, their decodes of a picture file at its full size, and
//! the edit's pictures (`reduced`). Each states what it will hold before
//! it decodes ([`raw_cost`], [`picture_cost`]), and the gate lets in as
//! many as the budget holds ([`budget_for`]), first come first served.
//!
//! Nothing else bounded them by size. The thumbnails' pool runs half the
//! cores, and the edit's pictures one or two beside it; a folder of
//! 64 MP three-channel scans with no previews in them had every thread
//! decode and develop one at full size, over 2 GB each, and the machine
//! killed the editor for memory. The buffers' gate in the decoder
//! (`greycard_core::decode::buffers`) counts the file's bytes alone,
//! while they are read, and not a share's.
//!
//! - **Background alone.** The gate is asked only on a thread marked
//!   [`background`], which the thumbnails' pool does around each job.
//!   Anything else (the open frame, an export, the loupe and its reads
//!   ahead, the worker's own jobs) never waits and is not counted: the
//!   same calls made there pass straight through.
//! - **Thumbnails first, then first come first served.** A thumbnail,
//!   which the window shows, goes ahead of a local preview or an edit's
//!   pictures ([`Class`]); within each line a job waits until those that
//!   came before it are in, and then until its cost fits beside what is
//!   in. A large job at the head holds back a small one behind it rather
//!   than be passed over for good, and a job behind the thumbnails that
//!   has waited [`PROMOTE`] takes its turn among them.
//! - **Oversize alone.** A job larger than the whole budget goes in
//!   when nothing else is in, and nothing goes in beside it: never
//!   refused, never deadlocked.
//! - **Canceled as the job is.** A waiting job asks its mark's
//!   `canceled` (the pool's folder change and stop, the window at work
//!   for the edit's pictures) every [`LOOK`], and leaves the line when
//!   it says so.
//! - **Released on drop.** What a job holds is a [`Permit`]; a panic or
//!   an early return gives it back as the stack unwinds.
//! - **Nested never waits.** A thread already holding a permit goes in
//!   at once, counted: it would wait on itself.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How often a waiting job asks whether it is canceled.
const LOOK: Duration = Duration::from_millis(100);

/// The share of physical memory the background may hold at once: a
/// quarter. The rest is the open frame's (40 to 90 bytes a pixel at rest
/// and in the making, `memory::COST`), the shelf of frames left (4 GB at
/// most), the models', the window's, and the system's.
const SHARE: u64 = 4;

/// The least budget, so a small machine still runs one ordinary job:
/// 2 GiB, a 61 MP Bayer frame's develop (1.3 GB, [`raw_cost`]) with
/// room, though never more than half the machine.
const FLOOR: u64 = 2 << 30;

/// The budget when the machine will not say its memory: a 16 GB
/// machine's.
const UNKNOWN: u64 = 16 << 30;

/// The budget's override, in MiB, for measuring.
const ENV: &str = "GREYCARD_BACKGROUND_MB";

/// The budget on a machine of `physical` bytes.
pub fn budget_for(physical: u64) -> u64 {
    (physical / SHARE).max(FLOOR.min(physical / 2)).max(1)
}

/// What a raw's decode and develop hold at their peak, for a frame of
/// `width` by `height` with `channels` samples a pixel (one for a
/// mosaic or a monochrome sensor, three for a linear DNG) and a file of
/// `file` bytes. Bytes a pixel, by what is alive at once at the peak of
/// a full develop (`develop::develop_with`, the thumbnails' path and the
/// larger of the two), counted by the allocator:
///
/// | alive                                          | bytes a pixel |
/// |------------------------------------------------|---------------|
/// | the decoded samples, f32 at most               | 4 x channels  |
/// | the prepared samples (f32)                     | 4 x channels  |
/// | the demosaiced or finished picture (three f32) | 12            |
///
/// 20 a pixel for a mosaic and 36 for a linear DNG. Measured over the
/// decoded frame: 16 a pixel on a mosaic and 24 on a linear DNG, whose
/// demosaic is the prepared samples themselves; the edit's pictures
/// (`reduced`) 12 and 24, binned before the demosaic. A camera's
/// samples are u16, 2 a sample, so the decoded samples' other 2 are
/// its margin (18 held of 20 counted on a mosaic, 30 of 36 on a linear
/// DNG); a merge's are f32 (an HDR merge's linear DNG), which the 4
/// counts as they are: 4 + 16 = 20, 12 + 24 = 36. The size the header
/// gives does not say which, so every frame is counted as f32. With
/// the file's bytes beside them, read whole before the decode and
/// possibly pooled through the develop (`decode::buffers`). The
/// decode's own peak, rawler's image and ours (4 a sample of a
/// camera's), is under the develop's. Checked at 64 MP and 24 MP, and
/// on a float linear frame, by `tests/decode_gate_cost.rs`.
pub fn raw_cost(width: u64, height: u64, channels: u64, file: u64) -> u64 {
    let per_pixel = 8 * channels.max(1) + 12;
    width
        .saturating_mul(height)
        .saturating_mul(per_pixel)
        .saturating_add(file)
}

/// [`raw_cost`] for a raw whose header will not say its size: a pixel
/// a byte of the file (a lossless Bayer raw is a byte and a little over
/// a sample, an uncompressed linear one two bytes a sample, three
/// samples a pixel, so this over-counts the latter sixfold), at the
/// linear DNG's figure.
pub fn raw_cost_of_length(file: u64) -> u64 {
    raw_cost(file, 1, 3, file)
}

/// What the raw at `path` will hold, never decoding it to learn so and
/// never reading it whole before the decode does (which on a share is
/// seconds). A DNG's size and samples a pixel from its raw IFD's tags
/// (`decode::dng_shape_path`: its directories and their values, held
/// to a cap, a DNG with an embedded original counted by its length;
/// rawler's description of a DNG's image is not asked, a decode in
/// older rawlers whatever its dummy flag), a DNG under another name
/// known by its first IFD's `DNGVersion`; any other raw's from its pieces
/// and its ends (`decode::stance_without_whole_read`, rawler's dummy
/// read, which reads no sample of those formats), a picture's from its
/// header. A file none of those say is counted by its length.
pub fn raw_cost_of(path: &Path) -> u64 {
    let file = std::fs::metadata(path).map_or(0, |m| m.len());
    let shape = if greycard_core::decode::may_be_dng(path) || says_dng(path) {
        greycard_core::decode::dng_shape_path(path)
            .map(|d| (Some((d.width, d.height)), u64::from(d.samples.max(1))))
    } else {
        greycard_core::decode::stance_without_whole_read(path)
            .map(|s| (s.size, if s.mosaic.is_some() { 1 } else { 3 }))
    };
    match shape {
        // A mosaic says so; a stance with none may be a linear DNG,
        // counted as one.
        Ok((Some((w, h)), channels)) => raw_cost(u64::from(w), u64::from(h), channels, file),
        other => {
            tracing::debug!(
                "background decodes: no size from the head of {} ({}); counted by its length",
                path.display(),
                other.err().map_or("none given".into(), |e| e.to_string()),
            );
            raw_cost_of_length(file)
        }
    }
}

/// Whether a raw not named a DNG says it is one, a `DNGVersion` in its
/// first IFD: its header and that directory read, a few kilobytes,
/// through the core's guarded TIFF reader.
fn says_dng(path: &Path) -> bool {
    std::fs::File::open(path)
        .ok()
        .and_then(|f| greycard_core::decode::style::tiff_identity_stream(f).ok())
        .is_some_and(|t| t.dng)
}

/// What a picture file's decode at full size holds, by what is alive at
/// once, for a decoded `bytes_per_pixel` in samples of
/// `bytes_per_channel` (the decoder's color type). A picture in sRGB
/// and not float (`profiled` false) is copied to 8-bit RGB and nothing
/// more; any other is copied to RGB at its own depth and, for a
/// preview (`camera`), written to sRGB bytes from that:
///
/// | alive                                          | bytes a pixel           |
/// |------------------------------------------------|-------------------------|
/// | the picture as decoded                         | `bytes_per_pixel`       |
/// | sRGB: its `to_rgb8` copy                       | 3                       |
/// | profiled: its RGB copy at its own depth        | 3 x `bytes_per_channel` |
/// | profiled: the sRGB bytes `ToSrgb::rgb8` writes | 3                       |
///
/// sRGB: grey 8-bit 1 + 3 = 4, grey 16-bit 2 + 3 = 5, RGB 16-bit
/// 6 + 3 = 9. Profiled: grey 8-bit 1 + 3 + 3 = 7, grey 16-bit
/// 2 + 6 + 3 = 11, RGB 16-bit 6 + 6 + 3 = 15, RGB float 12 + 12 + 3 =
/// 27. A thumbnail's holds the same less the last row; both hold the
/// decoder's own buffers beside ([`DECODER`]). Checked against the allocator by
/// `tests/decode_gate_cost.rs`.
pub fn picture_cost(
    width: u64,
    height: u64,
    bytes_per_pixel: u64,
    bytes_per_channel: u64,
    profiled: bool,
) -> u64 {
    let copies = if profiled {
        3 * bytes_per_channel.max(1) + 3
    } else {
        3
    };
    width
        .saturating_mul(height)
        .saturating_mul(bytes_per_pixel.max(1) + copies)
        .saturating_add(DECODER)
}

/// What a picture's decoder holds beside its picture (its reader's and
/// its inflater's buffers) and the thumbnail's small picture: 300 KB
/// measured on a 3 MP PNG, counted at a MiB.
const DECODER: u64 = 1 << 20;

/// [`picture_cost`] of the picture `decoder` is about to decode, from
/// what it read of the header, taken to sRGB by `to_srgb`, with what the
/// decode holds by the pixel beside it.
pub fn picture_cost_of(
    decoder: &greycard_core::picture::PictureDecoder<'_>,
    to_srgb: &greycard_core::picture::ToSrgb,
) -> u64 {
    use image::ImageDecoder;
    let (w, h) = decoder.dimensions();
    let color = decoder.color_type();
    let bytes = u64::from(color.bytes_per_pixel());
    let float = matches!(color, image::ColorType::Rgb32F | image::ColorType::Rgba32F);
    picture_cost(
        u64::from(w),
        u64::from(h),
        bytes,
        bytes / u64::from(color.channel_count().max(1)),
        float || !to_srgb.is_srgb(),
    )
    .saturating_add(decoder.working())
}

/// The gate every background job shares.
pub fn global() -> &'static Gate {
    static GLOBAL: std::sync::LazyLock<Gate> = std::sync::LazyLock::new(|| {
        let fixed = std::env::var(ENV)
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&mb| mb > 0)
            .map(|mb| mb << 20);
        let budget =
            fixed.unwrap_or_else(|| budget_for(greycard_ai::ram::physical().unwrap_or(UNKNOWN)));
        tracing::info!(
            "background decodes: a budget of {} MiB{}",
            budget >> 20,
            if fixed.is_some() { " (set)" } else { "" }
        );
        Gate::new(budget)
    });
    &GLOBAL
}

/// Why a job did not go in: its mark said it is canceled while it
/// waited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Canceled;

impl std::fmt::Display for Canceled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "canceled while it waited for memory")
    }
}

impl std::error::Error for Canceled {}

/// Which line a job waits in: a thumbnail, which the window shows as
/// soon as it is made, goes ahead of the work behind the thumbnails (a
/// local preview, the edit's pictures), first come first served within
/// each. A job behind that has waited [`PROMOTE`] is served by its time
/// of coming alongside the thumbnails, so a stream of them never holds
/// it back for good.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Thumbnail,
    Behind,
}

/// How long a job behind the thumbnails waits before it takes its turn
/// by its time of coming among them. Long enough that a scroll's or a
/// folder's thumbnails go first; short enough that a preview or an
/// edit's pictures is never stalled behind them for long.
const PROMOTE: Duration = Duration::from_secs(30);

type Cancel = Rc<dyn Fn() -> bool>;

thread_local! {
    /// The mark [`background`] set: the job's line, and what says it is
    /// canceled.
    static BACKGROUND: RefCell<Option<(Class, Cancel)>> = const { RefCell::new(None) };
    /// How many permits this thread holds.
    static HELD: Cell<usize> = const { Cell::new(0) };
}

/// `f` as a background job of `class`: a whole-frame decode in it waits
/// at the gate, and gives up its place when `canceled` says so.
pub fn background<T>(
    class: Class,
    canceled: impl Fn() -> bool + 'static,
    f: impl FnOnce() -> T,
) -> T {
    let _mark = mark(class, canceled);
    f()
}

/// [`background`] until the guard drops: for a loop whose body leaves
/// by `continue`.
pub fn mark(class: Class, canceled: impl Fn() -> bool + 'static) -> Mark {
    let was = BACKGROUND.with(|b| b.borrow_mut().replace((class, Rc::new(canceled))));
    Mark(was)
}

/// The thread's mark before [`mark`], put back on drop.
pub struct Mark(Option<(Class, Cancel)>);

impl Drop for Mark {
    fn drop(&mut self) {
        let was = self.0.take();
        BACKGROUND.with(|b| *b.borrow_mut() = was);
    }
}

/// This thread's background job's line, none off the background.
pub fn in_background() -> Option<Class> {
    BACKGROUND.with(|b| b.borrow().as_ref().map(|(c, _)| *c))
}

/// Whether this thread's background job is canceled, as its mark says:
/// never off the background.
pub fn canceled() -> bool {
    let cancel = BACKGROUND.with(|b| b.borrow().as_ref().map(|(_, c)| c.clone()));
    cancel.is_some_and(|c| c())
}

/// Room for `bytes` at the global gate, on a background thread; none
/// needed anywhere else. `what` names the job for the log (a kind, or
/// a frame as the pool's own lines name it); `also` is asked with the
/// mark's own cancellation (a job's reason of its own to give up its
/// place).
pub fn enter(
    bytes: impl FnOnce() -> u64,
    what: &str,
    also: &dyn Fn() -> bool,
) -> Result<Option<Permit<'static>>, Canceled> {
    let Some((class, cancel)) = BACKGROUND.with(|b| b.borrow().clone()) else {
        return Ok(None);
    };
    global()
        .admit(bytes(), class, what, &|| cancel() || also())
        .map(Some)
}

/// The gate: a budget, what is in, and the line.
pub struct Gate {
    budget: AtomicU64,
    /// [`PROMOTE`], or a test's.
    promote: Duration,
    state: Mutex<State>,
    turn: Condvar,
}

#[derive(Default)]
struct State {
    /// Bytes and jobs in.
    live: u64,
    live_n: usize,
    /// The jobs waiting: each one's ticket (in order of coming), line,
    /// and time of coming.
    line: Vec<(u64, Class, Instant)>,
    next: u64,
}

impl State {
    /// The ticket served next: the first thumbnail, or a job behind
    /// that has waited `promote`, by time of coming; else the first job
    /// behind.
    fn head(&self, promote: Duration) -> Option<u64> {
        self.line
            .iter()
            .min_by_key(|(ticket, class, came)| {
                let ahead = *class == Class::Thumbnail || came.elapsed() >= promote;
                (!ahead, *ticket)
            })
            .map(|(ticket, ..)| *ticket)
    }

    fn fits(&self, bytes: u64, budget: u64) -> bool {
        self.live_n == 0 || self.live.saturating_add(bytes) <= budget
    }

    fn leave(&mut self, ticket: u64) -> bool {
        let at = self.line.iter().position(|(t, ..)| *t == ticket);
        at.map(|at| self.line.remove(at)).is_some()
    }
}

/// A job's place in the gate, its bytes given back on drop. Kept on
/// the thread that took it, which counts what it holds.
pub struct Permit<'a> {
    gate: &'a Gate,
    bytes: u64,
    _here: std::marker::PhantomData<*const ()>,
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        HELD.with(|h| h.set(h.get().saturating_sub(1)));
        let mut s = self.gate.lock();
        s.live -= self.bytes;
        s.live_n -= 1;
        self.gate.turn.notify_all();
    }
}

impl Gate {
    pub fn new(budget: u64) -> Self {
        Self::promoting(budget, PROMOTE)
    }

    /// A gate whose jobs behind the thumbnails take their turn among
    /// them after `promote`: for a test.
    pub fn promoting(budget: u64, promote: Duration) -> Self {
        Gate {
            budget: AtomicU64::new(budget.max(1)),
            promote,
            state: Mutex::new(State::default()),
            turn: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn budget(&self) -> u64 {
        self.budget.load(Ordering::Relaxed)
    }

    /// Bytes and jobs in now.
    pub fn live(&self) -> (u64, usize) {
        let s = self.lock();
        (s.live, s.live_n)
    }

    /// How many wait.
    pub fn waiting(&self) -> usize {
        self.lock().line.len()
    }

    /// Room for `bytes` in `class`'s line, once those served before it
    /// are in and it fits beside what is in; at once for a thread
    /// holding a permit already. `what` names the job for the log.
    pub fn admit(
        &self,
        bytes: u64,
        class: Class,
        what: &str,
        canceled: &dyn Fn() -> bool,
    ) -> Result<Permit<'_>, Canceled> {
        let budget = self.budget();
        let ticket = {
            let mut s = self.lock();
            if HELD.with(Cell::get) > 0 {
                return Ok(self.let_in(s, bytes));
            }
            let ticket = s.next;
            s.next += 1;
            s.line.push((ticket, class, Instant::now()));
            ticket
        };
        // Out of the line however the wait ends, a panic in `canceled`
        // included, so the one behind is never stuck behind a ghost.
        // Made with the lock let go, and so dropped after any guard of
        // it taken below: it never locks the gate while it is held.
        struct Leave<'g>(&'g Gate, u64);
        impl Drop for Leave<'_> {
            fn drop(&mut self) {
                let mut s = self.0.lock();
                if s.leave(self.1) {
                    self.0.turn.notify_all();
                }
            }
        }
        let leave = Leave(self, ticket);
        let started = Instant::now();
        let mut said = false;
        let mut s = self.lock();
        loop {
            if s.head(self.promote) == Some(ticket) && s.fits(bytes, budget) {
                break;
            }
            if !said {
                said = true;
                let ahead = s.line.iter().filter(|(t, ..)| *t < ticket).count();
                tracing::info!(
                    "background decodes: {what} waits for {} MiB ({} in hold {} MiB of {} MiB, \
                     {ahead} came before it)",
                    bytes >> 20,
                    s.live_n,
                    s.live >> 20,
                    budget >> 20,
                );
            }
            drop(s);
            if canceled() {
                tracing::info!(
                    "background decodes: {what} canceled after {:.1} s in line",
                    started.elapsed().as_secs_f64()
                );
                return Err(Canceled);
            }
            s = self.lock();
            // Looked at again unless what it waits on has moved meanwhile.
            if !(s.head(self.promote) == Some(ticket) && s.fits(bytes, budget)) {
                s = self
                    .turn
                    .wait_timeout(s, LOOK)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
        }
        s.leave(ticket);
        // The next in line may fit beside this one.
        self.turn.notify_all();
        if said {
            tracing::info!(
                "background decodes: {what} in after {:.1} s",
                started.elapsed().as_secs_f64()
            );
        }
        if bytes > budget {
            tracing::info!(
                "background decodes: {what} runs alone, {} MiB over the budget of {} MiB",
                bytes >> 20,
                budget >> 20
            );
        }
        let permit = self.let_in(s, bytes);
        std::mem::forget(leave);
        Ok(permit)
    }

    fn let_in(&self, mut s: MutexGuard<'_, State>, bytes: u64) -> Permit<'_> {
        s.live = s.live.saturating_add(bytes);
        s.live_n += 1;
        drop(s);
        HELD.with(|h| h.set(h.get() + 1));
        Permit {
            gate: self,
            bytes,
            _here: std::marker::PhantomData,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::sync::mpsc;

    const MB: u64 = 1 << 20;

    fn leaked(budget: u64) -> &'static Gate {
        Box::leak(Box::new(Gate::new(budget)))
    }

    fn never() -> bool {
        false
    }

    /// Until `f` says so, or a few seconds.
    fn until(f: impl Fn() -> bool) {
        let started = Instant::now();
        while !f() {
            assert!(started.elapsed() < Duration::from_secs(10), "never came");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The jobs in, in the order they went in.
    type Order = Arc<Mutex<Vec<usize>>>;

    fn went_in(order: &Order) -> Vec<usize> {
        order.lock().unwrap().clone()
    }

    fn sorted(mut v: Vec<usize>) -> Vec<usize> {
        v.sort_unstable();
        v
    }

    /// A job of `bytes` in `class`'s line on a thread of its own,
    /// admitted and then held until the returned sender is dropped; it
    /// says it is in on `order`. The handle says whether it went in.
    fn job(
        gate: &'static Gate,
        bytes: u64,
        class: Class,
        name: usize,
        order: &Order,
        canceled: &Arc<AtomicBool>,
    ) -> (mpsc::Sender<()>, std::thread::JoinHandle<bool>) {
        let (order, canceled) = (order.clone(), canceled.clone());
        let (hold_tx, hold_rx) = mpsc::channel::<()>();
        let handle = std::thread::spawn(move || {
            let admitted = gate.admit(bytes, class, "a test's job", &|| {
                canceled.load(Ordering::SeqCst)
            });
            match admitted {
                Ok(permit) => {
                    order.lock().unwrap().push(name);
                    let _ = hold_rx.recv();
                    drop(permit);
                    true
                }
                Err(Canceled) => false,
            }
        });
        (hold_tx, handle)
    }

    /// Nothing more goes in for a while: `went` have gone in in all,
    /// and `live` are in now.
    fn settles(gate: &Gate, order: &Order, went: usize, live: usize) {
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(went_in(order).len(), went, "{:?}", went_in(order));
        assert_eq!(gate.live().1, live);
    }

    use Class::{Behind, Thumbnail};

    #[test]
    fn jobs_go_in_while_they_fit_and_the_next_waits_for_room() {
        let gate = leaked(100 * MB);
        let order = Order::default();
        let no = Arc::new(AtomicBool::new(false));
        let (a, ja) = job(gate, 40 * MB, Thumbnail, 1, &order, &no);
        let (b, jb) = job(gate, 40 * MB, Thumbnail, 2, &order, &no);
        until(|| went_in(&order).len() == 2);
        let (c, jc) = job(gate, 40 * MB, Thumbnail, 3, &order, &no);
        until(|| gate.waiting() == 1);
        settles(gate, &order, 2, 2);
        assert_eq!(gate.live(), (80 * MB, 2), "the third waits");
        drop(a);
        assert!(ja.join().unwrap());
        until(|| went_in(&order).len() == 3);
        assert_eq!(sorted(went_in(&order)), vec![1, 2, 3]);
        assert_eq!(went_in(&order)[2], 3, "the third went in last");
        drop((b, c));
        assert!(jb.join().unwrap() && jc.join().unwrap());
        assert_eq!(gate.live(), (0, 0), "every permit given back");
    }

    #[test]
    fn a_job_over_the_budget_runs_alone() {
        let gate = leaked(100 * MB);
        let order = Order::default();
        let no = Arc::new(AtomicBool::new(false));
        let (small, js) = job(gate, 10 * MB, Thumbnail, 1, &order, &no);
        until(|| went_in(&order).len() == 1);
        let (big, jb) = job(gate, 300 * MB, Thumbnail, 2, &order, &no);
        until(|| gate.waiting() == 1);
        let (after, ja) = job(gate, 10 * MB, Thumbnail, 3, &order, &no);
        until(|| gate.waiting() == 2);
        settles(gate, &order, 1, 1);
        drop(small);
        assert!(js.join().unwrap());
        until(|| went_in(&order).len() == 2);
        settles(gate, &order, 2, 1);
        assert_eq!(gate.live(), (300 * MB, 1), "nothing beside the big one");
        drop(big);
        assert!(jb.join().unwrap());
        until(|| went_in(&order).len() == 3);
        drop(after);
        assert!(ja.join().unwrap());
        assert_eq!(went_in(&order), vec![1, 2, 3]);
    }

    #[test]
    fn first_come_first_served_a_small_job_does_not_pass_a_large_one() {
        let gate = leaked(100 * MB);
        let order = Order::default();
        let no = Arc::new(AtomicBool::new(false));
        let (first, j1) = job(gate, 60 * MB, Thumbnail, 1, &order, &no);
        until(|| went_in(&order).len() == 1);
        // The large one leaves no room beside it, so the two go in one
        // at a time and the order they say it in is the gate's.
        let (large, j2) = job(gate, 95 * MB, Thumbnail, 2, &order, &no);
        until(|| gate.waiting() == 1);
        // It would fit beside the first, but the large one came before.
        let (small, j3) = job(gate, 10 * MB, Thumbnail, 3, &order, &no);
        until(|| gate.waiting() == 2);
        settles(gate, &order, 1, 1);
        drop(first);
        until(|| went_in(&order).len() == 2);
        settles(gate, &order, 2, 1);
        assert_eq!(
            went_in(&order),
            vec![1, 2],
            "the large one before the small"
        );
        drop(large);
        until(|| went_in(&order).len() == 3);
        drop(small);
        assert!(j1.join().unwrap() && j2.join().unwrap() && j3.join().unwrap());
    }

    #[test]
    fn a_thumbnail_goes_ahead_of_the_work_behind_it() {
        let gate = leaked(100 * MB);
        let order = Order::default();
        let no = Arc::new(AtomicBool::new(false));
        let (first, j1) = job(gate, 90 * MB, Behind, 1, &order, &no);
        until(|| went_in(&order).len() == 1);
        let (preview, j2) = job(gate, 60 * MB, Behind, 2, &order, &no);
        until(|| gate.waiting() == 1);
        let (edit, j3) = job(gate, 60 * MB, Behind, 3, &order, &no);
        until(|| gate.waiting() == 2);
        // Came last, served first.
        let (thumb, j4) = job(gate, 60 * MB, Thumbnail, 4, &order, &no);
        until(|| gate.waiting() == 3);
        settles(gate, &order, 1, 1);
        drop(first);
        until(|| went_in(&order).len() == 2);
        settles(gate, &order, 2, 1);
        assert_eq!(went_in(&order), vec![1, 4]);
        drop(thumb);
        until(|| went_in(&order).len() == 3);
        settles(gate, &order, 3, 1);
        // Behind: first come first served among themselves.
        assert_eq!(went_in(&order), vec![1, 4, 2]);
        drop(preview);
        until(|| went_in(&order).len() == 4);
        assert_eq!(went_in(&order), vec![1, 4, 2, 3]);
        drop(edit);
        assert!([j1, j2, j3, j4].into_iter().all(|j| j.join().unwrap()));
    }

    #[test]
    fn work_behind_that_has_waited_long_takes_its_turn_among_the_thumbnails() {
        let gate: &'static Gate = Box::leak(Box::new(Gate::promoting(
            100 * MB,
            Duration::from_millis(100),
        )));
        let order = Order::default();
        let no = Arc::new(AtomicBool::new(false));
        let (first, j1) = job(gate, 90 * MB, Thumbnail, 1, &order, &no);
        until(|| went_in(&order).len() == 1);
        let (preview, j2) = job(gate, 60 * MB, Behind, 2, &order, &no);
        until(|| gate.waiting() == 1);
        std::thread::sleep(Duration::from_millis(200));
        let (thumb, j3) = job(gate, 60 * MB, Thumbnail, 3, &order, &no);
        until(|| gate.waiting() == 2);
        drop(first);
        until(|| went_in(&order).len() == 2);
        settles(gate, &order, 2, 1);
        assert_eq!(went_in(&order), vec![1, 2], "the preview came first");
        drop(preview);
        until(|| went_in(&order).len() == 3);
        drop(thumb);
        assert!([j1, j2, j3].into_iter().all(|j| j.join().unwrap()));
    }

    #[test]
    fn a_canceled_wait_leaves_the_line_and_the_one_behind_goes_in() {
        let gate = leaked(100 * MB);
        let order = Order::default();
        let no = Arc::new(AtomicBool::new(false));
        let yes = Arc::new(AtomicBool::new(false));
        let (held, jh) = job(gate, 90 * MB, Thumbnail, 1, &order, &no);
        until(|| went_in(&order).len() == 1);
        let (_c, jc) = job(gate, 50 * MB, Thumbnail, 2, &order, &yes);
        until(|| gate.waiting() == 1);
        let (behind, jb) = job(gate, 5 * MB, Thumbnail, 3, &order, &no);
        until(|| gate.waiting() == 2);
        yes.store(true, Ordering::SeqCst);
        assert!(!jc.join().unwrap(), "the canceled one never went in");
        // The one behind fits beside the first once the canceled one
        // has left the head of the line.
        until(|| went_in(&order).len() == 2);
        assert_eq!(went_in(&order), vec![1, 3]);
        drop((held, behind));
        assert!(jh.join().unwrap() && jb.join().unwrap());
        assert_eq!(gate.live(), (0, 0));
    }

    #[test]
    fn a_panic_gives_the_permit_back() {
        let gate = leaked(100 * MB);
        let r = std::thread::spawn(move || {
            let _p = gate
                .admit(80 * MB, Thumbnail, "a test's job", &never)
                .unwrap();
            panic!("the develop panicked");
        })
        .join();
        assert!(r.is_err());
        assert_eq!(gate.live(), (0, 0));
        // And a panic in the cancellation itself leaves the line.
        let _held = gate
            .admit(80 * MB, Thumbnail, "a test's job", &never)
            .unwrap();
        let r = std::thread::spawn(move || {
            let _ = gate.admit(80 * MB, Thumbnail, "a test's job", &|| panic!("asked"));
        })
        .join();
        assert!(r.is_err());
        assert_eq!(gate.waiting(), 0);
    }

    #[test]
    fn a_thread_holding_a_permit_goes_in_again_at_once() {
        let gate = leaked(100 * MB);
        let outer = gate.admit(90 * MB, Behind, "a test's job", &never).unwrap();
        let inner = gate.admit(90 * MB, Behind, "a test's job", &never).unwrap();
        assert_eq!(gate.live(), (180 * MB, 2));
        drop(inner);
        drop(outer);
        assert_eq!(gate.live(), (0, 0));
    }

    #[test]
    fn only_a_background_thread_is_gated() {
        // Off the pool: nothing asked, nothing counted.
        let asked = AtomicUsize::new(0);
        let none = enter(
            || {
                asked.fetch_add(1, Ordering::SeqCst);
                u64::MAX
            },
            "the open frame",
            &never,
        )
        .unwrap();
        assert!(none.is_none());
        assert_eq!(asked.load(Ordering::SeqCst), 0, "not even costed");
        // On it: counted at the global gate, in its own line.
        background(Behind, never, || {
            assert_eq!(in_background(), Some(Behind));
            let permit = enter(|| 1, "a background job", &never).unwrap();
            assert!(permit.is_some());
        });
        assert_eq!(in_background(), None);
        // Canceled by its mark, on a gate whose budget another holds.
        let gate = leaked(10);
        let held = gate.admit(10, Thumbnail, "a hold", &never).unwrap();
        let r = std::thread::spawn(move || {
            background(
                Thumbnail,
                || true,
                || gate.admit(5, Thumbnail, "a job", &canceled).err(),
            )
        })
        .join()
        .unwrap();
        drop(held);
        assert_eq!(r, Some(Canceled));
    }

    #[test]
    fn the_budget_is_a_quarter_with_a_floor() {
        const GB: u64 = 1 << 30;
        assert_eq!(budget_for(16 * GB), 4 * GB);
        assert_eq!(budget_for(48 * GB), 12 * GB);
        assert_eq!(budget_for(6 * GB), 2 * GB);
        assert_eq!(budget_for(2 * GB), GB);
    }
}
