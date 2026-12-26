//! The Map module's tiles: pictures of the globe from OpenStreetMap's
//! server, asked for only while the user has the online map on, and kept
//! under the cache folder so a place looked at again asks nothing.
//!
//! The server's usage policy is what this keeps to: a User-Agent that
//! names the program, two requests at a time, only the tiles on screen
//! (never an area ahead of being looked at), a kept tile used for a week
//! before it is asked for again, and the credit, which the window draws.
//! The request carries the tile's name and the version, nothing of the
//! frames. A tile that will not come is served from the kept copy
//! however old, so a map looked at before works offline.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};

use crate::map::TileId;

/// How long a kept tile is used without asking again.
const FRESH: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// A kept tile not written for this long is dropped at the next start.
const KEPT: Duration = Duration::from_secs(90 * 24 * 60 * 60);

/// The most bytes a tile is read as: OpenStreetMap's are a few tens of
/// kilobytes.
const MOST: u64 = 2 << 20;

/// How many tiles are asked for at once.
const LANES: usize = 2;

/// A tile's picture: its width and height, and its pixels, RGBA.
#[derive(Debug, Clone)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The agent every request of the map goes through (the tiles here, the
/// places in [`crate::places`]): HTTPS only, and a User-Agent that names
/// the program, which both services ask for.
pub fn agent() -> &'static ureq::Agent {
    static AGENT: std::sync::LazyLock<ureq::Agent> = std::sync::LazyLock::new(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .https_only(true)
            .user_agent(format!(
                "greycard/{} (+{})",
                greycard_version::VERSION,
                env!("CARGO_PKG_REPOSITORY")
            ))
            .build()
            .into()
    });
    &AGENT
}

/// The user's tiles: `greycard/map` under the cache folder.
pub fn folder() -> Option<PathBuf> {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(dirs::cache_dir)
        .map(|c| c.join("greycard").join("map"))
}

fn path_of(root: &Path, t: TileId) -> PathBuf {
    root.join(t.z.to_string())
        .join(t.x.to_string())
        .join(format!("{}.png", t.y))
}

fn age(path: &Path) -> Option<Duration> {
    let written = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(
        SystemTime::now()
            .duration_since(written)
            .unwrap_or_default(),
    )
}

fn fetch(t: TileId) -> Result<Vec<u8>, ureq::Error> {
    let url = format!("https://tile.openstreetmap.org/{}/{}/{}.png", t.z, t.x, t.y);
    let mut response = agent().get(&url).call()?;
    response.body_mut().with_config().limit(MOST).read_to_vec()
}

fn picture(bytes: &[u8]) -> Option<Picture> {
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    Some(Picture {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

/// A tile from the kept copies, else the server, else a stale copy.
fn load(root: Option<&Path>, t: TileId) -> Option<Picture> {
    let kept = root.map(|r| path_of(r, t));
    let read = || kept.as_ref().and_then(|p| std::fs::read(p).ok());
    if kept
        .as_ref()
        .and_then(|p| age(p))
        .is_some_and(|a| a < FRESH)
        && let Some(p) = read().and_then(|b| picture(&b))
    {
        return Some(p);
    }
    match fetch(t) {
        Ok(bytes) => {
            let shown = picture(&bytes)?;
            if let Some(path) = &kept
                && let Err(e) = keep(path, &bytes)
            {
                tracing::warn!("map: a tile not kept at {}: {e}", path.display());
            }
            Some(shown)
        }
        Err(e) => {
            tracing::info!("map: tile {}/{}/{} did not come: {e}", t.z, t.x, t.y);
            read().and_then(|b| picture(&b))
        }
    }
}

/// Written beside its place and moved in, so no reader sees half a tile.
fn keep(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension(format!("{:?}.part", std::thread::current().id()));
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, path)
}

/// Drop the tiles not asked for in [`KEPT`]. Only `.png` files two
/// folders down are ever touched.
fn sweep(root: &Path) {
    let under = |dir: &Path| {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect::<Vec<_>>()
    };
    for tile in under(root)
        .iter()
        .flat_map(|z| under(z))
        .flat_map(|x| under(&x))
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
    {
        if age(&tile).is_some_and(|a| a > KEPT) {
            let _ = std::fs::remove_file(&tile);
        }
    }
}

#[derive(Default)]
struct Wanted {
    /// The tiles to load, the first wanted soonest.
    queue: Vec<TileId>,
    /// Those a thread is loading now.
    busy: Vec<TileId>,
    closed: bool,
}

/// The threads that load tiles, until this is dropped.
pub struct Tiles {
    wanted: Arc<(Mutex<Wanted>, Condvar)>,
}

impl std::fmt::Debug for Tiles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tiles")
    }
}

impl Tiles {
    /// Start loading, each tile handed to `deliver` on a thread of this:
    /// its picture, or none when it would not come.
    pub fn start(deliver: impl Fn(TileId, Option<Picture>) + Send + Sync + 'static) -> Tiles {
        let wanted = Arc::new((Mutex::new(Wanted::default()), Condvar::new()));
        let deliver = Arc::new(deliver);
        for lane in 0..LANES {
            let (wanted, deliver) = (wanted.clone(), deliver.clone());
            let spawned = std::thread::Builder::new()
                .name("greycard map tiles".into())
                .spawn(move || {
                    let root = folder();
                    if lane == 0
                        && let Some(root) = &root
                    {
                        sweep(root);
                    }
                    let (lock, bell) = &*wanted;
                    loop {
                        let tile = {
                            let Ok(mut w) = lock.lock() else { return };
                            loop {
                                if w.closed {
                                    return;
                                }
                                if !w.queue.is_empty() {
                                    let next = w.queue.remove(0);
                                    w.busy.push(next);
                                    break next;
                                }
                                w = match bell.wait(w) {
                                    Ok(w) => w,
                                    Err(_) => return,
                                };
                            }
                        };
                        deliver(tile, load(root.as_deref(), tile));
                        if let Ok(mut w) = lock.lock() {
                            w.busy.retain(|t| *t != tile);
                        }
                    }
                });
            if let Err(e) = spawned {
                tracing::warn!("map: no thread for the tiles: {e}");
            }
        }
        Tiles { wanted }
    }

    /// The tiles wanted now, in place of any still waiting, so a map
    /// dragged on never fetches what it has left.
    pub fn want(&self, mut tiles: Vec<TileId>) {
        let (lock, bell) = &*self.wanted;
        if let Ok(mut w) = lock.lock() {
            tiles.retain(|t| !w.busy.contains(t));
            w.queue = tiles;
            bell.notify_all();
        }
    }
}

impl Drop for Tiles {
    fn drop(&mut self) {
        let (lock, bell) = &*self.wanted;
        if let Ok(mut w) = lock.lock() {
            w.closed = true;
        }
        bell.notify_all();
    }
}
