//! What a JPEG XL's first picture is made of, read from its frames'
//! headers before any is decoded: how much the decoder will keep for it,
//! and that it is no more than a file needs.
//!
//! The headers are walked by jxl-oxide, which decodes nothing until it is
//! asked to, and no further than the first frame shown.

use std::io::{Read, Seek, SeekFrom};

use jxl_oxide::{AllocTracker, InitializeResult, JxlImage, JxlThreadPool};

use super::{CONTAINER, MOST_METADATA, patches};

/// The most frames before the first one shown.
const MOST_FRAMES: usize = 256;

/// The most boxes a codestream may be in. The encoders write one, or one
/// a part of the picture.
const MOST_PARTS: usize = 1 << 16;

/// The first of the codestream read, and the most read at once: a frame's
/// header, and its first section, are at its start.
const PIECE: usize = 1 << 16;
const LARGEST_PIECE: usize = 1 << 20;

/// What the decoder will have in hand for a file's first picture.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Frames {
    /// The samples of the largest frame.
    pub(super) largest: u64,
    /// The samples of the frames kept for a later one to build on.
    pub(super) kept: u64,
    /// The patches of the frame with the most, times its channels past
    /// the colors and one.
    pub(super) patches: u64,
}

/// The most patches a frame of `pixels` may have.
fn most_patches(pixels: u64) -> u64 {
    1024 + pixels / 8
}

/// The frames of the JPEG XL in `file`, `len` bytes long, in a picture of
/// `extra` channels beside its colors. An error for a file whose frames
/// cannot be walked, or that has more of them, or of patches, than we
/// take.
pub(super) fn walk<R: Read + Seek>(file: &mut R, len: u64, extra: usize) -> Result<Frames, String> {
    let limit = usize::try_from(len + MOST_METADATA).unwrap_or(usize::MAX);
    let mut stream = Codestream::of(file, len).ok_or("its boxes cannot be read")?;
    let mut start = Some(
        JxlImage::builder()
            .pool(JxlThreadPool::none())
            .alloc_tracker(AllocTracker::with_limit(limit))
            .build_uninit(),
    );
    let mut image: Option<JxlImage> = None;
    let mut walked = Walk {
        extra,
        ..Walk::default()
    };
    let mut piece = Vec::new();
    let mut size = PIECE;
    // Read with no new frame to show for it: a header is never so long.
    let mut idle = 0;
    loop {
        stream.next(size, &mut piece).map_err(|e| e.to_string())?;
        if piece.is_empty() {
            return Err("the file ends before its picture does".into());
        }
        idle += piece.len() as u64;
        size = (size * 2).min(LARGEST_PIECE);
        if let Some(image) = &mut image {
            image.feed_bytes(&piece).map_err(|e| e.to_string())?;
        } else if let Some(mut head) = start.take() {
            head.feed_bytes(&piece).map_err(|e| e.to_string())?;
            match head.try_init().map_err(|e| e.to_string())? {
                InitializeResult::NeedMoreData(head) => start = Some(head),
                InitializeResult::Initialized(ready) => image = Some(ready),
            }
        }
        if let Some(image) = &image {
            if walked.on(image)? {
                return Ok(walked.frames);
            }
            if image.frame(image.num_loaded_frames()).is_some() {
                idle = 0;
            }
        }
        if idle > MOST_METADATA {
            return Err("a header without an end".into());
        }
    }
}

/// A walk as far as it has come.
#[derive(Default)]
struct Walk {
    extra: usize,
    frames: Frames,
    /// The next frame to look at.
    at: usize,
    /// The samples kept in each of the decoder's places: four for frames,
    /// and four for the small pictures a frame may be built up from.
    places: [u64; 8],
}

impl Walk {
    /// On over the frames `image` has the start of; whether the first one
    /// shown was among them.
    fn on(&mut self, image: &JxlImage) -> Result<bool, String> {
        while let Some(frame) = image.frame(self.at) {
            let header = frame.header();
            if header.flags.patches() {
                // The first section, whole or the first of many.
                let first = frame.toc().iter_bitstream_order().min_by_key(|g| g.kind);
                let Some((bytes, size)) =
                    first.and_then(|g| Some((frame.data(g.kind)?, g.size as usize)))
                else {
                    return Ok(false);
                };
                if bytes.len() < size {
                    return Ok(false);
                }
                let most = most_patches(u64::from(header.width) * u64::from(header.height));
                let patches =
                    patches::count(bytes, self.extra, most).ok_or("more patches than we take")?;
                self.frames.patches = self.frames.patches.max(patches * (1 + self.extra as u64));
            }
            let samples = u64::from(header.sample_width(1))
                * u64::from(header.sample_height(1))
                * (3 + self.extra as u64);
            self.frames.largest = self.frames.largest.max(samples);
            if header.is_keyframe() {
                return Ok(true);
            }
            let place = if header.can_reference() {
                Some(header.save_as_reference as usize)
            } else {
                (header.lf_level > 0).then(|| 3 + header.lf_level as usize)
            };
            if let Some(kept) = place.and_then(|p| self.places.get_mut(p)) {
                *kept = samples.max(*kept);
            }
            self.frames.kept = self.places.iter().sum();
            self.at += 1;
            if self.at > MOST_FRAMES {
                return Err("more frames than we take".into());
            }
        }
        Ok(false)
    }
}

/// The box at `at`: its kind, and where its contents are and how long.
/// None where no box is whole.
fn boxed(
    read: &mut impl FnMut(u64, &mut [u8]) -> Option<()>,
    at: u64,
    len: u64,
) -> Option<([u8; 4], u64, u64)> {
    let (mut size, mut kind, mut long) = ([0; 4], [0; 4], [0; 8]);
    read(at, &mut size)?;
    read(at + 4, &mut kind)?;
    let (size, head) = match u32::from_be_bytes(size) {
        0 => (len - at, 8),
        1 => {
            read(at + 8, &mut long)?;
            (u64::from_be_bytes(long), 16)
        }
        n => (u64::from(n), 8),
    };
    let end = at.checked_add(size).filter(|&end| end <= len)?;
    Some((kind, at + head, end.checked_sub(at + head)?))
}

/// A file's codestream, out of the boxes it may be in.
struct Codestream<'a, R> {
    file: &'a mut R,
    /// Where each part of it is and how long, the next one last.
    parts: Vec<(u64, u64)>,
}

impl<'a, R: Read + Seek> Codestream<'a, R> {
    /// None for boxes whose codestream is not one whole or a run of parts
    /// from the first to the last.
    fn of(file: &'a mut R, len: u64) -> Option<Self> {
        let mut read = |at: u64, buf: &mut [u8]| {
            file.seek(SeekFrom::Start(at)).ok()?;
            file.read_exact(buf).ok()
        };
        let mut head = [0; CONTAINER.len()];
        // A bare one may be shorter than the boxes' signature.
        if read(0, &mut head).is_none() || head != *CONTAINER {
            return Some(Self {
                file,
                parts: vec![(0, len)],
            });
        }
        let mut whole = Vec::new();
        let mut parts = Vec::new();
        let mut at = CONTAINER.len() as u64;
        // What follows the codestream is not ours to judge, so a box that
        // cannot be read ends the walk, and what it found must be whole.
        while let Some((kind, body, n)) = boxed(&mut read, at, len) {
            match &kind {
                b"jxlc" => whole.push((body, n)),
                b"jxlp" => {
                    let mut place = [0; 4];
                    read(body, &mut place)?;
                    let place = u32::from_be_bytes(place);
                    let last = place >> 31 == 1;
                    parts.push((place & 0x7FFF_FFFF, last, body + 4, n.checked_sub(4)?));
                }
                _ => {}
            }
            if whole.len() + parts.len() > MOST_PARTS {
                return None;
            }
            at = body + n;
        }
        parts.sort_unstable();
        let run = parts
            .iter()
            .enumerate()
            .all(|(i, p)| p.0 as usize == i && p.1 == (i + 1 == parts.len()));
        let mut parts: Vec<_> = parts.into_iter().map(|p| (p.2, p.3)).collect();
        if !run || whole.len() + usize::from(!parts.is_empty()) != 1 {
            return None;
        }
        parts.append(&mut whole);
        parts.reverse();
        Some(Self { file, parts })
    }

    /// The next bytes of it into `piece`, `size` at the most; none at its
    /// end.
    fn next(&mut self, size: usize, piece: &mut Vec<u8>) -> std::io::Result<()> {
        piece.clear();
        while piece.len() < size {
            let Some((at, left)) = self.parts.last_mut() else {
                break;
            };
            let n = (*left).min((size - piece.len()) as u64);
            let from = piece.len();
            piece.resize(from + n as usize, 0);
            self.file.seek(SeekFrom::Start(*at))?;
            self.file.read_exact(&mut piece[from..])?;
            *at += n;
            *left -= n;
            if *left == 0 {
                self.parts.pop();
            }
        }
        Ok(())
    }
}
