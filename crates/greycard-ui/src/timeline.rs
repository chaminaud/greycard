//! The Map module's timeline worked out: the stretch of time it shows
//! over its width, and where its axis is marked. Moments are
//! milliseconds since the epoch in UTC, as `gpx::Point::at` is.

/// The least and the most time shown: a minute, and forty years.
const LEAST: f64 = 60_000.0;
const MOST: f64 = 40.0 * 365.25 * DAY;

const MINUTE: f64 = 60_000.0;
const DAY: f64 = 1440.0 * MINUTE;

/// The steps the axis is marked at, in minutes.
const STEPS: [i64; 18] = [
    1, 2, 5, 10, 15, 30, 60, 120, 180, 360, 720, 1440, 2880, 10_080, 43_200, 129_600, 525_600,
    2_628_000,
];

/// A stretch of time over a width in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Span {
    from: f64,
    to: f64,
    width: f64,
}

impl Span {
    pub fn laid_out(&self) -> bool {
        self.width > 0.0 && self.to > self.from
    }

    pub fn resized(self, width: f64) -> Span {
        Span { width, ..self }
    }

    /// From `first` to `last`, with room at each end for what is there.
    pub fn over(self, first: i64, last: i64) -> Span {
        let (first, last) = (first as f64, last as f64);
        let room = ((last - first) * 0.04).max(LEAST / 2.0);
        Span {
            from: first - room,
            to: last + room,
            ..self
        }
    }

    pub fn x(&self, at: i64) -> f64 {
        (at as f64 - self.from) / (self.to - self.from) * self.width
    }

    pub fn at(&self, x: f64) -> i64 {
        (self.from + x / self.width * (self.to - self.from)).round() as i64
    }

    pub fn shows(&self, at: i64) -> bool {
        (self.from..=self.to).contains(&(at as f64))
    }

    pub fn dragged(self, dx: f64) -> Span {
        let by = dx / self.width * (self.to - self.from);
        Span {
            from: self.from - by,
            to: self.to - by,
            ..self
        }
    }

    /// `steps` in or, below zero, out, the moment at `x` staying there.
    pub fn zoomed(self, steps: f64, x: f64) -> Span {
        let long = self.to - self.from;
        let next = (long * 0.8_f64.powf(steps)).clamp(LEAST, MOST);
        let from = self.from + x / self.width * (long - next);
        Span {
            from,
            to: from + next,
            ..self
        }
    }

    /// Where the axis is marked, at least `apart` pixels from one mark
    /// to the next and on whole steps of the wall clock `offset` seconds
    /// east of UTC; and whether the steps are days or more.
    pub fn marks(&self, apart: f64, offset: i64) -> (Vec<i64>, bool) {
        if !self.laid_out() {
            return (Vec::new(), false);
        }
        let per_pixel = (self.to - self.from) / self.width;
        let minutes = STEPS
            .into_iter()
            .find(|&s| s as f64 * MINUTE / per_pixel >= apart)
            .unwrap_or(STEPS[STEPS.len() - 1]);
        let step = minutes * MINUTE as i64;
        let offset = offset * 1000;
        let first = (self.from as i64 + offset).div_euclid(step) + 1;
        let marks = (first..)
            .map(|n| n * step - offset)
            .take_while(|&t| (t as f64) < self.to)
            .collect();
        (marks, minutes >= 1440)
    }
}

/// The stretch to show for a track over `track` and frames taken at
/// `frames`, in order: both, but the track alone when the frames would
/// squeeze it to under a quarter of the width, as a folder of another
/// month's would.
pub fn stretch(track: Option<(i64, i64)>, frames: &[i64]) -> Option<(i64, i64)> {
    let taken = frames.first().copied().zip(frames.last().copied());
    match (track, taken) {
        (Some(t), Some(f)) => {
            let both = (t.0.min(f.0), t.1.max(f.1));
            let long = (t.1 - t.0).max(MINUTE as i64);
            Some(if both.1 - both.0 <= 4 * long { both } else { t })
        }
        (t, f) => t.or(f),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_keeps_its_place_and_the_axis_its_clock() {
        let hour = 3_600_000;
        let s = Span::default().resized(1000.0).over(0, 10 * hour);
        assert!((s.x(s.at(300.0)) - 300.0).abs() < 1e-3);
        let near = s.zoomed(3.0, 300.0);
        assert!((near.at(300.0) - s.at(300.0)).abs() <= 1);
        // 90 pixels are 58 minutes: an hour a mark, on a half-hour zone's own.
        let (marks, days) = s.marks(90.0, 1800);
        assert!(!days);
        assert!(marks.windows(2).all(|m| m[1] - m[0] == hour));
        assert!(marks.iter().all(|m| (m + hour / 2) % hour == 0));
        // A frame a year off does not squeeze the track away.
        assert_eq!(stretch(Some((0, hour)), &[8000 * hour]), Some((0, hour)));
        assert_eq!(
            stretch(Some((0, hour)), &[-hour, 2 * hour]),
            Some((-hour, 2 * hour))
        );
    }
}
