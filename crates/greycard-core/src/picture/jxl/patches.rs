//! How many patches a JPEG XL's frame has: the pieces of earlier frames
//! drawn over it, listed at the head of its first section. This counts
//! the list and keeps none of it, so what a picture will hold is known
//! before its decode.
//!
//! The list is under the format's entropy coding, read here as jxl-rs
//! reads it (`entropy_coding/` and `features/patches.rs` of the `jxl`
//! crate, the JPEG XL Project Authors, BSD-3-Clause), ported in its
//! plainest form. A list that runs past its section is refused.

/// The longest code of a prefix code, in bits.
const LONGEST: usize = 15;

/// What an ANS distribution adds up to, as a power of two.
const LOG_SUM: u32 = 12;

/// How far back a copy reaches, in values.
const WINDOW: usize = 1 << 20;

/// The patches of the frame whose first section is `section`, in a
/// picture of `extra` channels beside its colors. None when they are
/// more than `most`, or cannot be read.
pub(super) fn count(section: &[u8], extra: usize, most: u64) -> Option<u64> {
    let mut bits = Bits {
        bytes: section,
        at: 0,
    };
    let codes = Codes::read(&mut bits, 10, true)?;
    let mut values = Values::new(&codes, &mut bits)?;
    let mut next = |context| values.next(&mut bits, context);
    let sources = u64::from(next(0)?);
    if sources > most {
        return None;
    }
    let mut total = 0u64;
    for _ in 0..sources {
        // The frame it is of, its place there, and its size.
        for context in [1, 3, 3, 2, 2] {
            next(context)?;
        }
        let uses = u64::from(next(7)?) + 1;
        total += uses;
        if total > most {
            return None;
        }
        for i in 0..uses {
            // The first by its place, the rest by the step from the last.
            let place = if i == 0 { 4 } else { 6 };
            next(place)?;
            next(place)?;
            for _ in 0..=extra {
                let mode = next(5)?;
                if mode > 7 {
                    return None;
                }
                // From 4 on by an alpha: which one, where there may be
                // several. From 3 on, whether it is clamped.
                if mode >= 4 && extra >= 2 {
                    next(8)?;
                }
                if mode >= 3 {
                    next(9)?;
                }
            }
        }
    }
    Some(total)
}

/// Bits from the least of each byte up; none past the end.
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn read(&mut self, n: u32) -> Option<u32> {
        let end = self.at.checked_add(n as usize)?;
        if end > self.bytes.len() * 8 {
            return None;
        }
        let from = self.at / 8;
        let word = self.bytes[from..]
            .iter()
            .take(5)
            .enumerate()
            .fold(0u64, |w, (i, &b)| w | u64::from(b) << (8 * i));
        self.at = end;
        Some((word >> (end - n as usize - from * 8) & ((1 << n) - 1)) as u32)
    }

    fn flag(&mut self) -> Option<bool> {
        Some(self.read(1)? == 1)
    }

    /// 0, or a value under 256 by its length first.
    fn byte(&mut self) -> Option<usize> {
        if !self.flag()? {
            return Some(0);
        }
        let n = self.read(3)?;
        Some((1 << n) + self.read(n)? as usize)
    }
}

/// How many bits hold any of `n` values.
fn width(n: u32) -> u32 {
    n.next_power_of_two().trailing_zeros()
}

/// How a token stands for a value: itself while it is small, and past
/// that the value's length and some of its bits, the rest plain.
struct Uint {
    split: u32,
    high: u32,
    low: u32,
}

impl Uint {
    fn read(bits: &mut Bits, log_alphabet: u32) -> Option<Self> {
        let split = bits.read(width(log_alphabet + 1))?;
        let (mut high, mut low) = (0, 0);
        if split != log_alphabet {
            high = bits.read(width(split + 1))?;
            low = bits.read(width(split.checked_sub(high)? + 1))?;
        }
        (high + low <= split).then_some(Self { split, high, low })
    }

    fn value(&self, bits: &mut Bits, token: u32) -> Option<u32> {
        if token < 1 << self.split {
            return Some(token);
        }
        let held = self.high + self.low;
        let n = (self.split - held + ((token - (1 << self.split)) >> held)) & 31;
        let low = token & ((1 << self.low) - 1);
        let high = (token >> self.low) & ((1 << self.high) - 1) | 1 << self.high;
        // Past 32 bits what is over falls off, as in the decoder.
        let value = u64::from(high) << n | u64::from(bits.read(n)?);
        Some((value << self.low) as u32 | low)
    }
}

/// A prefix code: how many codes there are of each length, and the
/// symbols by length and then by value.
struct Prefix {
    counts: [u16; LONGEST + 1],
    symbols: Vec<u16>,
}

impl Prefix {
    fn of(lengths: &[u8]) -> Self {
        let mut counts = [0; LONGEST + 1];
        let mut symbols: Vec<u16> = Vec::new();
        for (length, count) in counts.iter_mut().enumerate().skip(1) {
            let before = symbols.len();
            let of = lengths.iter().enumerate();
            symbols.extend(
                of.filter(|&(_, &l)| usize::from(l) == length)
                    .map(|(i, _)| i as u16),
            );
            *count = (symbols.len() - before) as u16;
        }
        Self { counts, symbols }
    }

    /// The code of an alphabet of `size` symbols.
    fn read(bits: &mut Bits, size: usize) -> Option<Self> {
        let mut lengths = vec![0u8; size];
        if size == 1 {
            lengths[0] = 1;
            return Some(Self::of(&lengths));
        }
        let skip = bits.read(2)? as usize;
        if skip == 1 {
            let n = bits.read(2)? as usize + 1;
            let mut symbols = [0; 4];
            for i in 0..n {
                symbols[i] = bits.read(width(size as u32))? as usize;
                if symbols[i] >= size || symbols[..i].contains(&symbols[i]) {
                    return None;
                }
            }
            let by: &[u8] = match n {
                1 => &[1],
                2 => &[1, 1],
                3 => &[1, 2, 2],
                _ if bits.flag()? => &[1, 2, 3, 3],
                _ => &[2, 2, 2, 2],
            };
            for (&symbol, &length) in symbols.iter().zip(by) {
                lengths[symbol] = length;
            }
            return Some(Self::of(&lengths));
        }
        // The lengths, under a prefix code of their own.
        const ORDER: [usize; 18] = [1, 2, 3, 4, 0, 5, 17, 6, 16, 7, 8, 9, 10, 11, 12, 13, 14, 15];
        let mut own = [0u8; 18];
        let mut room = 32i32;
        for &i in &ORDER[skip..] {
            if room <= 0 {
                break;
            }
            own[i] = match bits.read(2)? {
                0 => 0,
                1 => 4,
                2 => 3,
                _ if !bits.flag()? => 2,
                _ if !bits.flag()? => 1,
                _ => 5,
            };
            if own[i] != 0 {
                room -= 32 >> own[i];
            }
        }
        if room != 0 && own.iter().filter(|&&l| l != 0).count() != 1 {
            return None;
        }
        let own = Self::of(&own);
        let mut room = 1usize << LONGEST;
        let (mut at, mut last) = (0, 8u8);
        let (mut run, mut of) = (0usize, 0u8);
        while at < size && room > 0 {
            let symbol = own.symbol(bits)? as u8;
            let (length, n) = if symbol < 16 {
                run = 0;
                if symbol != 0 {
                    last = symbol;
                }
                (symbol, 1)
            } else {
                let length = if symbol == 16 { last } else { 0 };
                if of != length {
                    (run, of) = (0, length);
                }
                let more = u32::from(symbol) - 14;
                let before = run;
                run = (run.saturating_sub(2) << more) + bits.read(more)? as usize + 3;
                (length, run - before)
            };
            lengths.get_mut(at..at + n)?.fill(length);
            at += n;
            if length != 0 {
                room = room.checked_sub(n << (LONGEST - usize::from(length)))?;
            }
        }
        (room == 0).then(|| Self::of(&lengths))
    }

    fn symbol(&self, bits: &mut Bits) -> Option<u32> {
        if let [only] = self.symbols[..] {
            return Some(u32::from(only));
        }
        let (mut code, mut first, mut at) = (0usize, 0usize, 0usize);
        for &n in &self.counts[1..] {
            let n = usize::from(n);
            code |= bits.read(1)? as usize;
            if code < first + n {
                return Some(u32::from(self.symbols[at + code - first]));
            }
            at += n;
            first = (first + n) << 1;
            code <<= 1;
        }
        None
    }
}

/// A place of an ANS code's alias table: the symbol of the place itself
/// up to `cutoff`, and another's past it.
#[derive(Clone, Copy, Default)]
struct Place {
    cutoff: u32,
    other: usize,
    offset: u32,
}

/// An ANS code: its distribution and the alias table made of it.
struct Ans {
    dist: Vec<u32>,
    places: Vec<Place>,
}

impl Ans {
    fn read(bits: &mut Bits, log_alphabet: u32) -> Option<Self> {
        const SUM: u32 = 1 << LOG_SUM;
        let mut dist = vec![0u32; 1 << log_alphabet];
        if bits.flag()? {
            let two = bits.flag()?;
            let a = bits.byte()?;
            if two {
                let b = bits.byte()?;
                let share = bits.read(LOG_SUM)?;
                if a == b {
                    return None;
                }
                *dist.get_mut(a)? = share;
                *dist.get_mut(b)? = SUM - share;
            } else {
                *dist.get_mut(a)? = SUM;
            }
        } else if bits.flag()? {
            let n = bits.byte()? + 1;
            for (i, d) in dist.get_mut(..n)?.iter_mut().enumerate() {
                *d = SUM / n as u32 + u32::from(i < SUM as usize % n);
            }
        } else {
            Self::by_lengths(bits, &mut dist)?;
        }
        let places = Self::places(&dist, SUM >> log_alphabet)?;
        Some(Self { dist, places })
    }

    /// A distribution whose every share is given by its length, some of
    /// its bits, and runs of the one before; the longest is what is left.
    fn by_lengths(bits: &mut Bits, dist: &mut [u32]) -> Option<()> {
        const RUN: u32 = LOG_SUM + 1;
        let mut n = 0;
        while n < 3 && bits.flag()? {
            n += 1;
        }
        let shift = bits.read(n)? + (1 << n) - 1;
        if shift > 13 {
            return None;
        }
        let size = bits.byte()? + 3;
        let dist = dist.get_mut(..size)?;
        let mut runs = Vec::new();
        let mut longest: Option<(u32, usize)> = None;
        let mut i = 0;
        while i < size {
            let length = Self::length(bits)?;
            dist[i] = length;
            if length == RUN {
                let end = i + bits.byte()? + 4;
                if end > size {
                    return None;
                }
                runs.push(i..end);
                i = end;
                continue;
            }
            if longest.is_none_or(|(l, _)| length > l) {
                longest = Some((length, i));
            }
            i += 1;
        }
        let (_, longest) = longest?;
        if dist.get(longest + 1) == Some(&RUN) {
            return None;
        }
        let mut runs = runs.into_iter().peekable();
        let (mut sum, mut last) = (0, 0);
        for (i, share) in dist.iter_mut().enumerate() {
            runs.next_if(|r| r.end == i);
            if runs.peek().is_some_and(|r| r.contains(&i)) {
                *share = last;
            } else if i == longest {
                last = 0;
                continue;
            } else {
                if *share > 1 {
                    let zeros = *share - 1;
                    let given = shift.saturating_sub((LOG_SUM - zeros) >> 1).min(zeros);
                    *share = (1 << zeros) + (bits.read(given)? << (zeros - given));
                }
                last = *share;
            }
            sum += *share;
            if sum >= 1 << LOG_SUM {
                return None;
            }
        }
        dist[longest] = (1 << LOG_SUM) - sum;
        Some(())
    }

    /// A share's length, under a fixed prefix code.
    fn length(bits: &mut Bits) -> Option<u32> {
        Some(match bits.read(3)? {
            0 => 10,
            2 => 7,
            4 => 6,
            5 => 8,
            6 => 9,
            3 => [3, 1][bits.read(1)? as usize],
            7 => [5, 2][bits.read(1)? as usize],
            _ if bits.flag()? => 4,
            _ if bits.flag()? => 0,
            _ if bits.flag()? => 11,
            _ => 12 + bits.read(1)?,
        })
    }

    fn places(dist: &[u32], size: u32) -> Option<Vec<Place>> {
        let mut places: Vec<Place> = dist
            .iter()
            .map(|&cutoff| Place {
                cutoff,
                ..Place::default()
            })
            .collect();
        if let Some(only) = dist.iter().position(|&d| d == 1 << LOG_SUM) {
            for (i, place) in places.iter_mut().enumerate() {
                *place = Place {
                    cutoff: 0,
                    other: only,
                    offset: size * i as u32,
                };
            }
            return Some(places);
        }
        let short = |p: &Place| p.cutoff < size;
        let mut under: Vec<usize> = (0..dist.len()).filter(|&i| short(&places[i])).collect();
        let mut over: Vec<usize> = (0..dist.len()).filter(|&i| dist[i] > size).collect();
        while let Some(from) = over.pop() {
            let to = under.pop()?;
            places[from].cutoff -= size - places[to].cutoff;
            places[to].other = from;
            places[to].offset = places[from].cutoff;
            match places[from].cutoff.cmp(&size) {
                std::cmp::Ordering::Less => under.push(from),
                std::cmp::Ordering::Equal => {}
                std::cmp::Ordering::Greater => over.push(from),
            }
        }
        for place in &mut places {
            // From the place's start to the other symbol's share of it.
            place.offset = place.offset.wrapping_sub(place.cutoff);
        }
        under.is_empty().then_some(places)
    }

    fn symbol(&self, bits: &mut Bits, state: &mut u32) -> Option<u32> {
        let size = (1 << LOG_SUM) / self.places.len() as u32;
        let at = *state & ((1 << LOG_SUM) - 1);
        let (i, within) = ((at / size) as usize, at % size);
        let place = self.places[i];
        let (symbol, offset) = if within < place.cutoff {
            (i, within)
        } else {
            (place.other, place.offset.wrapping_add(within))
        };
        *state = (*state >> LOG_SUM) * self.dist[symbol] + offset;
        if *state < 1 << 16 {
            *state = *state << 16 | bits.read(16)?;
        }
        Some(symbol as u32)
    }
}

enum Code {
    Prefix(Prefix),
    Ans(Ans),
}

impl Code {
    fn token(&self, bits: &mut Bits, state: &mut u32) -> Option<u32> {
        match self {
            Self::Prefix(code) => code.symbol(bits),
            Self::Ans(code) => code.symbol(bits, state),
        }
    }
}

/// How copies of earlier values are written: the token they start at,
/// the shortest, and how their lengths are.
struct Copies {
    token: u32,
    shortest: u32,
    length: Uint,
}

/// The codes of a stream, and which each context's values are under.
struct Codes {
    copies: Option<Copies>,
    contexts: Vec<u8>,
    codes: Vec<(Uint, Code)>,
}

impl Codes {
    fn read(bits: &mut Bits, contexts: usize, may_copy: bool) -> Option<Self> {
        let copies = if bits.flag()? {
            if !may_copy {
                return None;
            }
            Some(Copies {
                token: match bits.read(2)? {
                    0 => 224,
                    1 => 512,
                    2 => 4096,
                    _ => bits.read(15)? + 8,
                },
                shortest: match bits.read(2)? {
                    0 => 3,
                    1 => 4,
                    2 => bits.read(2)? + 5,
                    _ => bits.read(8)? + 9,
                },
                length: Uint::read(bits, 8)?,
            })
        } else {
            None
        };
        // A copy's distances have a context of their own, the last.
        let contexts = Self::map(bits, contexts + usize::from(copies.is_some()))?;
        let n = usize::from(*contexts.iter().max()?) + 1;
        let prefix = bits.flag()?;
        let log_alphabet = if prefix { 15 } else { bits.read(2)? + 5 };
        let uints = (0..n)
            .map(|_| Uint::read(bits, log_alphabet))
            .collect::<Option<Vec<_>>>()?;
        let codes: Vec<Code> = if prefix {
            let sizes = (0..n)
                .map(|_| {
                    if !bits.flag()? {
                        return Some(1);
                    }
                    let n = bits.read(4)?;
                    Some((1usize << n) + bits.read(n)? as usize + 1)
                })
                .collect::<Option<Vec<_>>>()?;
            if sizes.iter().any(|&size| size >= 1 << LONGEST) {
                return None;
            }
            sizes
                .into_iter()
                .map(|size| Prefix::read(bits, size).map(Code::Prefix))
                .collect::<Option<_>>()?
        } else {
            (0..n)
                .map(|_| Ans::read(bits, log_alphabet).map(Code::Ans))
                .collect::<Option<_>>()?
        };
        Some(Self {
            copies,
            contexts,
            codes: uints.into_iter().zip(codes).collect(),
        })
    }

    /// Which code each context's values are under.
    fn map(bits: &mut Bits, contexts: usize) -> Option<Vec<u8>> {
        if contexts == 1 {
            return Some(vec![0]);
        }
        if bits.flag()? {
            let n = bits.read(2)?;
            return (0..contexts)
                .map(|_| bits.read(n).map(|v| v as u8))
                .collect();
        }
        let moved = bits.flag()?;
        let codes = Self::read(bits, 1, contexts > 2)?;
        let mut values = Values::new(&codes, bits)?;
        let mut map = (0..contexts)
            .map(|_| u8::try_from(values.next(bits, 0)?).ok())
            .collect::<Option<Vec<_>>>()?;
        if moved {
            // Each is a place in a list whose last one named goes first.
            let mut list: Vec<u8> = (0..=255).collect();
            for v in &mut map {
                let named = list.remove(usize::from(*v));
                list.insert(0, named);
                *v = named;
            }
        }
        Some(map)
    }
}

/// The values of a stream, one after another.
struct Values<'a> {
    codes: &'a Codes,
    state: u32,
    window: Vec<u32>,
    read: usize,
    copying: u32,
    from: usize,
}

impl<'a> Values<'a> {
    fn new(codes: &'a Codes, bits: &mut Bits) -> Option<Self> {
        let state = match codes.codes[0].1 {
            Code::Ans(_) => bits.read(32)?,
            Code::Prefix(_) => 0,
        };
        Some(Self {
            codes,
            state,
            window: Vec::new(),
            read: 0,
            copying: 0,
            from: 0,
        })
    }

    fn next(&mut self, bits: &mut Bits, context: usize) -> Option<u32> {
        let codes = self.codes;
        let Some(copies) = &codes.copies else {
            let (uint, code) = &codes.codes[usize::from(codes.contexts[context])];
            let token = code.token(bits, &mut self.state)?;
            return uint.value(bits, token);
        };
        if self.copying == 0 {
            let (uint, code) = &codes.codes[usize::from(codes.contexts[context])];
            let token = code.token(bits, &mut self.state)?;
            let Some(token) = token.checked_sub(copies.token) else {
                let value = uint.value(bits, token)?;
                return Some(self.keep(value));
            };
            let length = copies.length.value(bits, token)?;
            self.copying = length.checked_add(copies.shortest)?;
            let (uint, code) = &codes.codes[usize::from(*codes.contexts.last()?)];
            let token = code.token(bits, &mut self.state)?;
            let back = uint.value(bits, token)? as usize;
            // None yet to copy: broken.
            self.from = self
                .read
                .checked_sub(1)?
                .saturating_sub(back.min(WINDOW - 1));
        }
        let value = self.window[self.from % WINDOW];
        self.copying -= 1;
        self.from += 1;
        Some(self.keep(value))
    }

    fn keep(&mut self, value: u32) -> u32 {
        let at = self.read % WINDOW;
        if at < self.window.len() {
            self.window[at] = value;
        } else {
            self.window.push(value);
        }
        self.read += 1;
        value
    }
}
