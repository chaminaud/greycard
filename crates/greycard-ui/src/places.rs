//! Places by name for the Map module: a search, the address of a spot,
//! and its height above the sea, asked only while the user has the
//! online map on.
//!
//! The first two are Nominatim's, OpenStreetMap's own geocoder, and the
//! height is Open Topo Data's. Both serve everyone for free and allow a
//! request a second, which [`turn`] keeps to; a search goes out when it
//! is entered, never as it is typed. A request carries the words typed
//! or the spot's coordinates, and nothing of the frames.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use greycard_edit::meta::Position;
use serde_json::Value;

use crate::map_tiles::agent;

const NOMINATIM: &str = "https://nominatim.openstreetmap.org";
const TOPO: &str = "https://api.opentopodata.org/v1/mapzen";

/// The most a search gives back.
const FOUND: usize = 6;

/// The gap between two requests to one service.
const GAP: Duration = Duration::from_millis(1100);

/// A place a search found.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub name: String,
    /// The rest of its address, to tell two of one name apart.
    pub detail: String,
    pub position: Position,
}

/// A spot's address, as the frames' location fields have it; a part
/// not known is empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Address {
    pub sublocation: String,
    pub city: String,
    pub state: String,
    pub country: String,
}

impl Address {
    /// The parts known, the nearest first.
    pub fn words(&self) -> String {
        [&self.sublocation, &self.city, &self.state, &self.country]
            .into_iter()
            .filter(|p| !p.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Wait for a request's turn at the service `last` is of.
fn turn(last: &Mutex<Option<Instant>>) {
    let Ok(mut last) = last.lock() else { return };
    if let Some(wait) = last.and_then(|l| GAP.checked_sub(l.elapsed())) {
        std::thread::sleep(wait);
    }
    *last = Some(Instant::now());
}

fn ask(url: &str, last: &Mutex<Option<Instant>>, params: &[(&str, &str)]) -> Result<Value, String> {
    turn(last);
    let mut request = agent().get(url);
    for (k, v) in params {
        request = request.query(k, v);
    }
    let body = request
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .with_config()
        .limit(1 << 20)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    serde_json::from_str(&body).map_err(|e| e.to_string())
}

static NOMINATIM_LAST: Mutex<Option<Instant>> = Mutex::new(None);
static TOPO_LAST: Mutex<Option<Instant>> = Mutex::new(None);

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// The places `words` name, in the language `tag`. Blocks: never on the
/// window's thread.
pub fn search(words: &str, tag: &str) -> Result<Vec<Found>, String> {
    let limit = FOUND.to_string();
    let answer = ask(
        &format!("{NOMINATIM}/search"),
        &NOMINATIM_LAST,
        &[
            ("format", "jsonv2"),
            ("limit", &limit),
            ("accept-language", tag),
            ("q", words),
        ],
    )?;
    Ok(found(&answer))
}

fn found(answer: &Value) -> Vec<Found> {
    let degrees = |v: &Value, key| text(v, key)?.parse::<f64>().ok();
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let whole = text(p, "display_name")?;
            let name = text(p, "name")
                .unwrap_or_else(|| whole.split(',').next().unwrap_or_default().to_string());
            let detail = whole
                .strip_prefix(&name)
                .unwrap_or(&whole)
                .trim_start_matches([',', ' '])
                .to_string();
            Some(Found {
                name,
                detail,
                position: Position::new(degrees(p, "lat")?, degrees(p, "lon")?, None)?,
            })
        })
        .collect()
}

/// The address at `at`, in the language `tag`. Blocks.
pub fn address(at: Position, tag: &str) -> Result<Address, String> {
    let (lat, lon) = (at.lat().to_string(), at.lon().to_string());
    let answer = ask(
        &format!("{NOMINATIM}/reverse"),
        &NOMINATIM_LAST,
        &[
            ("format", "jsonv2"),
            ("zoom", "16"),
            ("accept-language", tag),
            ("lat", &lat),
            ("lon", &lon),
        ],
    )?;
    Ok(address_in(&answer))
}

fn address_in(answer: &Value) -> Address {
    let Some(parts) = answer.get("address") else {
        return Address::default();
    };
    let first = |keys: &[&str]| keys.iter().find_map(|k| text(parts, k)).unwrap_or_default();
    Address {
        sublocation: first(&[
            "tourism",
            "natural",
            "leisure",
            "hamlet",
            "neighbourhood",
            "suburb",
        ]),
        city: first(&["city", "town", "village", "municipality"]),
        state: first(&["state", "region", "province"]),
        country: first(&["country"]),
    }
}

/// The ground's height at `at`, in meters. Blocks.
pub fn altitude(at: Position) -> Result<f64, String> {
    let spot = format!("{},{}", at.lat(), at.lon());
    let answer = ask(TOPO, &TOPO_LAST, &[("locations", &spot)])?;
    answer["results"][0]["elevation"]
        .as_f64()
        .ok_or_else(|| "no height there".to_string())
}

/// `words` as a latitude and a longitude in degrees, as a map or a
/// phone copies them ("45.9268, 6.8723"): what a search answers with no
/// network at all.
pub fn typed_position(words: &str) -> Option<Position> {
    let mut parts = words
        .split([',', ' ', ';'])
        .filter(|p| !p.is_empty())
        .map(str::parse::<f64>);
    let (lat, lon) = (parts.next()?.ok()?, parts.next()?.ok()?);
    parts
        .next()
        .is_none()
        .then(|| Position::new(lat, lon, None))?
}
