//! The Map module's arithmetic: the globe on a flat square, the part of
//! it a view shows, the tiles that cover the view, and the frames near
//! each other gathered into one mark. No Slint type and no file: the
//! window's half is `panel::map`, and the tiles' is [`crate::map_tiles`].
//!
//! The square is Web Mercator's, the one every tile server cuts: x and
//! y from 0 to 1, the date line at both sides and x going round, the
//! poles past [`LATITUDE_MOST`] cut off. At zoom z it is 2^z tiles of
//! [`TILE`] pixels a side.

use std::collections::HashMap;

/// A tile's side, in logical pixels.
pub const TILE: f64 = 256.0;

/// The zooms a view takes: at the least the world is two tiles across,
/// and the most is the deepest OpenStreetMap serves.
pub const ZOOM_LEAST: u8 = 1;
pub const ZOOM_MOST: u8 = 19;

/// The closest a fit goes: frames all at one spot are shown with the
/// streets about them, not one roof.
const FIT_MOST: u8 = 15;

/// The latitude the square ends at.
pub const LATITUDE_MOST: f64 = 85.051_128_78;

/// How near two frames' marks may be, in pixels, before they are one.
pub const GATHER: f64 = 30.0;

/// A place on the square.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
}

impl Spot {
    /// The spot of a latitude and longitude in degrees.
    pub fn of(latitude: f64, longitude: f64) -> Spot {
        let s = latitude
            .clamp(-LATITUDE_MOST, LATITUDE_MOST)
            .to_radians()
            .sin();
        Spot {
            x: (longitude + 180.0) / 360.0,
            y: 0.5 - ((1.0 + s) / (1.0 - s)).ln() / (4.0 * std::f64::consts::PI),
        }
    }

    /// The latitude and longitude here, in degrees, x taken round.
    pub fn degrees(self) -> (f64, f64) {
        let latitude = (std::f64::consts::PI * (1.0 - 2.0 * self.y))
            .sinh()
            .atan()
            .to_degrees();
        (latitude, self.x.rem_euclid(1.0) * 360.0 - 180.0)
    }
}

/// A tile: its zoom, its column, and its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TileId {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl TileId {
    /// The tile `up` zooms out that holds this one, and where in it this
    /// one lies: its left and top, and its side, as shares of the tile's.
    pub fn above(self, up: u8) -> Option<(TileId, f64, f64, f64)> {
        let z = self.z.checked_sub(up)?;
        let n = 1u32 << up;
        let side = 1.0 / f64::from(n);
        Some((
            TileId {
                z,
                x: self.x / n,
                y: self.y / n,
            },
            f64::from(self.x % n) * side,
            f64::from(self.y % n) * side,
            side,
        ))
    }
}

/// A tile and where the view shows it: its left and top, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub tile: TileId,
    pub left: f64,
    pub top: f64,
}

/// What the map shows: the spot at its middle, its zoom, and its size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    middle: Spot,
    zoom: u8,
    width: f64,
    height: f64,
}

impl Default for View {
    fn default() -> View {
        View {
            middle: Spot { x: 0.5, y: 0.4 },
            zoom: ZOOM_LEAST + 1,
            width: 0.0,
            height: 0.0,
        }
    }
}

impl View {
    pub fn zoom(&self) -> u8 {
        self.zoom
    }

    pub fn middle(&self) -> Spot {
        self.middle
    }

    /// The square's side in pixels at this zoom.
    fn side(&self) -> f64 {
        TILE * f64::from(1u32 << self.zoom)
    }

    /// Whether the view has been given a size.
    pub fn laid_out(&self) -> bool {
        self.width > 0.0 && self.height > 0.0
    }

    pub fn resized(self, width: f64, height: f64) -> View {
        View {
            width: width.max(0.0),
            height: height.max(0.0),
            ..self
        }
        .held()
    }

    /// The middle taken round the date line, and kept from showing past
    /// the square's top or foot where the square is taller than the view.
    fn held(mut self) -> View {
        self.middle.x = self.middle.x.rem_euclid(1.0);
        let half = self.height / self.side() / 2.0;
        self.middle.y = if half >= 0.5 {
            0.5
        } else {
            self.middle.y.clamp(half, 1.0 - half)
        };
        self
    }

    /// The map dragged `dx`, `dy` pixels under the pointer.
    pub fn dragged(mut self, dx: f64, dy: f64) -> View {
        self.middle.x -= dx / self.side();
        self.middle.y -= dy / self.side();
        self.held()
    }

    /// `spot` brought to the middle.
    pub fn centered(mut self, spot: Spot) -> View {
        self.middle = spot;
        self.held()
    }

    /// `steps` zooms in, or out when below nought, the spot at `at` (in
    /// pixels from the view's left and top) staying under it.
    pub fn zoomed(self, steps: i32, at: (f64, f64)) -> View {
        let zoom =
            (i32::from(self.zoom) + steps).clamp(i32::from(ZOOM_LEAST), i32::from(ZOOM_MOST)) as u8;
        let under = self.spot_at(at.0, at.1);
        let mut next = View { zoom, ..self };
        next.middle = Spot {
            x: under.x - (at.0 - self.width / 2.0) / next.side(),
            y: under.y - (at.1 - self.height / 2.0) / next.side(),
        };
        next.held()
    }

    /// The spot `x`, `y` pixels from the view's left and top.
    pub fn spot_at(&self, x: f64, y: f64) -> Spot {
        Spot {
            x: self.middle.x + (x - self.width / 2.0) / self.side(),
            y: (self.middle.y + (y - self.height / 2.0) / self.side()).clamp(0.0, 1.0),
        }
    }

    /// Where the view shows `spot`, in pixels from its left and top: the
    /// copy nearest its middle, the square going round.
    pub fn place(&self, spot: Spot) -> (f64, f64) {
        let mut x = spot.x - self.middle.x;
        x -= x.round();
        (
            self.width / 2.0 + x * self.side(),
            self.height / 2.0 + (spot.y - self.middle.y) * self.side(),
        )
    }

    /// Whether `spot` shows, `margin` pixels in from every edge.
    pub fn shows(&self, spot: Spot, margin: f64) -> bool {
        let (x, y) = self.place(spot);
        (margin..=self.width - margin).contains(&x) && (margin..=self.height - margin).contains(&y)
    }

    /// The closest view that shows every spot, `margin` pixels in; the
    /// view as it is for none. Spots on both sides of the date line are
    /// fitted across it, not round the world.
    pub fn fitted(self, spots: impl IntoIterator<Item = Spot>, margin: f64) -> View {
        let mut xs = Vec::new();
        let (mut top, mut foot) = (f64::MAX, f64::MIN);
        for s in spots {
            xs.push(s.x.rem_euclid(1.0));
            top = top.min(s.y);
            foot = foot.max(s.y);
        }
        if xs.is_empty() {
            return self;
        }
        xs.sort_by(f64::total_cmp);
        // The widest gap round the globe is what the view leaves out:
        // the spots run from its far side to its near one.
        let round = xs[0] + 1.0 - xs[xs.len() - 1];
        let (mut left, mut across, mut widest) = (xs[0], 1.0 - round, round);
        for pair in xs.windows(2) {
            let gap = pair[1] - pair[0];
            if gap > widest {
                (left, across, widest) = (pair[1], 1.0 - gap, gap);
            }
        }
        let room = |size: f64| (size - 2.0 * margin).max(1.0);
        let (wide, high) = (room(self.width), room(self.height));
        let zoom = (ZOOM_LEAST..=FIT_MOST)
            .rev()
            .find(|&z| {
                let side = TILE * f64::from(1u32 << z);
                across * side <= wide && (foot - top) * side <= high
            })
            .unwrap_or(ZOOM_LEAST);
        View {
            zoom,
            middle: Spot {
                x: left + across / 2.0,
                y: (top + foot) / 2.0,
            },
            ..self
        }
        .held()
    }

    /// The tiles that cover the view, the nearest its middle first, which
    /// is the order they are asked for in.
    pub fn tiles(&self) -> Vec<Placed> {
        if !self.laid_out() {
            return Vec::new();
        }
        let n = i64::from(1u32 << self.zoom);
        let left = self.middle.x * self.side() - self.width / 2.0;
        let top = self.middle.y * self.side() - self.height / 2.0;
        let of = |at: f64| (at / TILE).floor() as i64;
        let mut out = Vec::new();
        for row in of(top).max(0)..=of(top + self.height - 1.0).min(n - 1) {
            for column in of(left)..=of(left + self.width - 1.0) {
                out.push(Placed {
                    tile: TileId {
                        z: self.zoom,
                        x: column.rem_euclid(n) as u32,
                        y: row as u32,
                    },
                    left: column as f64 * TILE - left,
                    top: row as f64 * TILE - top,
                });
            }
        }
        let far = |p: &Placed| {
            let (x, y) = (p.left + TILE / 2.0, p.top + TILE / 2.0);
            (x - self.width / 2.0).powi(2) + (y - self.height / 2.0).powi(2)
        };
        out.sort_by(|a, b| far(a).total_cmp(&far(b)));
        out
    }
}

/// Frames gathered into one mark: where it is, and which they are, by
/// their place among the spots given.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub spot: Spot,
    pub members: Vec<usize>,
}

/// `spots` gathered at `zoom`: one within [`GATHER`] pixels of a mark's
/// first joins it, any other starts a mark of its own. The mark is at
/// its members' middle. It does not depend on what the view shows, so a
/// drag of the map never regathers.
pub fn gather(spots: &[Spot], zoom: u8) -> Vec<Mark> {
    let side = TILE * f64::from(1u32 << zoom);
    // Marks by the cell of GATHER pixels their first spot is in: one
    // near enough to join is in the spot's own cell or beside it.
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut marks: Vec<(Spot, Mark)> = Vec::new();
    for (i, &spot) in spots.iter().enumerate() {
        let cell = |v: f64| (v * side / GATHER).floor() as i64;
        let (cx, cy) = (cell(spot.x), cell(spot.y));
        let near = (cx - 1..=cx + 1)
            .flat_map(|x| (cy - 1..=cy + 1).map(move |y| (x, y)))
            .filter_map(|at| cells.get(&at))
            .flatten()
            .copied()
            .map(|m| {
                let first = marks[m].0;
                let (dx, dy) = (first.x - spot.x, first.y - spot.y);
                (m, dx.hypot(dy) * side)
            })
            .filter(|&(_, d)| d <= GATHER)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        match near {
            Some((m, _)) => {
                let mark = &mut marks[m].1;
                mark.members.push(i);
                let n = mark.members.len() as f64;
                mark.spot.x += (spot.x - mark.spot.x) / n;
                mark.spot.y += (spot.y - mark.spot.y) / n;
            }
            None => {
                cells.entry((cx, cy)).or_default().push(marks.len());
                marks.push((
                    spot,
                    Mark {
                        spot,
                        members: vec![i],
                    },
                ));
            }
        }
    }
    marks.into_iter().map(|(_, m)| m).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(zoom: u8) -> View {
        View {
            zoom,
            ..View::default()
        }
        .resized(800.0, 600.0)
    }

    fn near(a: f64, b: f64, by: f64) {
        assert!((a - b).abs() <= by, "{a} is not {b}");
    }

    /// The tile OpenStreetMap's formula (asinh of the tangent) names, worked
    /// out apart from this code, and the way back.
    #[test]
    fn a_place_is_on_the_tile_its_servers_say() {
        let spot = Spot::of(45.9268, 6.8723);
        let n = f64::from(1u32 << 12);
        assert_eq!(((spot.x * n) as u32, (spot.y * n) as u32), (2126, 1458));
        for (lat, lon) in [(0.0, 0.0), (51.5, -0.12), (-33.86, 151.2), (85.0, -179.9)] {
            let (a, b) = Spot::of(lat, lon).degrees();
            near(a, lat, 1e-9);
            near(b, lon, 1e-9);
        }
        assert!(Spot::of(90.0, 0.0).y >= -1e-9, "the pole is the edge");
        assert!(Spot::of(-90.0, 0.0).y <= 1.0 + 1e-9);
    }

    #[test]
    fn a_zoom_keeps_what_is_under_the_pointer_and_stops_at_its_ends() {
        let v = view(6).centered(Spot::of(45.0, 6.0));
        let at = (120.0, 470.0);
        let was = v.spot_at(at.0, at.1);
        let z = v.zoomed(3, at);
        assert_eq!(z.zoom(), 9);
        let (x, y) = z.place(was);
        near(x, at.0, 1e-6);
        near(y, at.1, 1e-6);
        assert_eq!(v.zoomed(99, at).zoom(), ZOOM_MOST);
        assert_eq!(v.zoomed(-99, at).zoom(), ZOOM_LEAST);
    }

    #[test]
    fn a_drag_goes_round_the_date_line_and_stops_at_the_poles() {
        let v = view(3).centered(Spot::of(0.0, 179.0));
        let (_, lon) = v.dragged(-200.0, 0.0).spot_at(400.0, 300.0).degrees();
        assert!(lon < 0.0, "past the date line is west: {lon}");
        let up = v.dragged(0.0, 1e6);
        near(up.spot_at(0.0, 0.0).y, 0.0, 1e-9);
        // A place just across the line shows just beside it.
        let (x, _) = v.place(Spot::of(0.0, -179.0));
        assert!((400.0..500.0).contains(&x), "{x}");
    }

    #[test]
    fn a_fit_shows_every_spot_and_crosses_the_date_line() {
        let alps = [Spot::of(45.9, 6.8), Spot::of(46.5, 8.0)];
        let v = view(2).fitted(alps, 40.0);
        assert!(alps.iter().all(|&s| v.shows(s, 39.0)));
        assert!(
            !alps
                .iter()
                .all(|&s| v.zoomed(1, (400.0, 300.0)).shows(s, 39.0)),
            "and is the closest that does"
        );
        // Fiji's two sides are a little way apart, not a world.
        let fiji = [Spot::of(-17.0, 179.5), Spot::of(-17.5, -179.5)];
        let v = view(2).fitted(fiji, 40.0);
        assert!(v.zoom() >= 8, "{}", v.zoom());
        assert!(fiji.iter().all(|&s| v.shows(s, 39.0)));
        // One spot is shown among its streets; none leaves the view.
        assert_eq!(view(2).fitted([alps[0]], 40.0).zoom(), FIT_MOST);
        assert_eq!(view(2).fitted([], 40.0), view(2));
    }

    #[test]
    fn the_tiles_cover_the_view_nearest_the_middle_first() {
        let v = view(12).centered(Spot::of(45.9268, 6.8723));
        let tiles = v.tiles();
        assert_eq!(
            tiles[0].tile,
            TileId {
                z: 12,
                x: 2126,
                y: 1458
            }
        );
        for (x, y) in [(0.0, 0.0), (799.0, 0.0), (0.0, 599.0), (799.0, 599.0)] {
            assert!(
                tiles
                    .iter()
                    .any(|t| (t.left..t.left + TILE).contains(&x)
                        && (t.top..t.top + TILE).contains(&y)),
                "{x}, {y} is covered"
            );
        }
        // Wider than the world, a tile shows more than once and none is
        // past the poles.
        assert!(view(1).tiles().iter().all(|t| t.tile.x < 2 && t.tile.y < 2));
        assert!(View::default().tiles().is_empty(), "no size, no tiles");
    }

    #[test]
    fn a_tile_lies_in_the_one_above_it() {
        let t = TileId { z: 5, x: 21, y: 14 };
        let (up, x, y, side) = t.above(2).unwrap();
        assert_eq!(up, TileId { z: 3, x: 5, y: 3 });
        assert_eq!((x, y, side), (0.25, 0.5, 0.25));
        assert_eq!(t.above(6), None);
    }

    #[test]
    fn frames_near_each_other_are_one_mark_until_the_zoom_parts_them() {
        let spots = [
            Spot::of(45.9268, 6.8723),
            Spot::of(45.9268, 6.8723),
            Spot::of(45.9300, 6.8800),
            Spot::of(48.85, 2.35),
        ];
        let sizes = |zoom| {
            gather(&spots, zoom)
                .iter()
                .map(|m| m.members.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(sizes(1), [vec![0, 1, 2, 3]]);
        assert_eq!(sizes(8), [vec![0, 1, 2], vec![3]]);
        assert_eq!(
            sizes(17),
            [vec![0, 1], vec![2], vec![3]],
            "at one spot they never part"
        );
    }
}
