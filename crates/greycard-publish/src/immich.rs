//! Immich: exports sent to a self-hosted Immich server, into an album
//! chosen from the server's, or one made by name.
//!
//! Through Immich's REST API with an API key (`x-api-key`), made under
//! Account Settings > API Keys. The key needs `asset.upload`,
//! `album.read`, `album.create` and `albumAsset.create`, and to replace
//! a version sent before `asset.copy` and `asset.delete`, or all.
//!
//! - `GET /api/albums` lists the albums, and checks the key.
//! - `POST /api/assets/bulk-upload-check` says by their SHA-1 which
//!   files the server has, so those are not sent.
//! - `POST /api/assets`, a multipart form, sends one file. The answer's
//!   `status` is `created` or `duplicate`; a duplicate (the server has
//!   a file of that content already) still has an id, and is filed.
//! - `PUT /api/albums/{id}/assets` files the ids sent into an album;
//!   `POST /api/albums` makes one, with them in it.
//! - `PUT /api/assets/copy` gives a new file the albums, shared links,
//!   stack and favorite of the version it replaces, and
//!   `DELETE /api/assets` puts that version in the server's trash.
//!
//! The files go one at a time and are filed once all have gone, so a
//! set stopped or failing halfway still files what went.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use crate::multipart::{Form, mime_of};
use crate::transport::{Answer, Body, Http, Method, Transport};
use crate::{
    Config, Destination, Earlier, Error, Field, FieldKind, Item, Plugin, Report, Result, Run, Step,
    Target, Went, name_of,
};

/// The plugin.
pub struct Immich;

/// What the server's device list calls us.
const DEVICE: &str = "greycard";

static FIELDS: [Field; 2] = [
    Field {
        key: "server",
        label: "Server",
        kind: FieldKind::Url,
        placeholder: "http://immich.local:2283",
    },
    Field {
        key: "api_key",
        label: "API key",
        kind: FieldKind::Secret,
        placeholder: "",
    },
];

impl Plugin for Immich {
    fn id(&self) -> &'static str {
        "immich"
    }

    fn name(&self) -> &'static str {
        "Immich"
    }

    fn fields(&self) -> &'static [Field] {
        &FIELDS
    }

    fn replaces(&self) -> bool {
        true
    }

    fn targets(&self, config: &Config) -> Result<Vec<Target>> {
        Client::new(self, config, &Http::default())?.albums()
    }

    fn send(
        &self,
        config: &Config,
        to: &Destination,
        files: &[Item],
        step: &mut dyn FnMut(Step),
        run: &Arc<Run>,
    ) -> Result<Report> {
        Client::new(self, config, &Http::default())?.send(to, files, step, run)
    }
}

/// The server's address as the API's root: what was typed, with no
/// slash at its end and `/api` after it once. An address with no
/// scheme is taken as HTTP, as an Immich on the home network mostly is.
pub fn api_root(server: &str) -> Result<String> {
    let s = server.trim().trim_end_matches('/');
    if s.is_empty() {
        return Err(Error::Setup("Server is empty".into()));
    }
    let s = if s.contains("://") {
        if !(s.starts_with("http://") || s.starts_with("https://")) {
            return Err(Error::Setup(format!(
                "{s} is not an http:// or https:// address"
            )));
        }
        s.to_string()
    } else {
        format!("http://{s}")
    };
    let s = s.strip_suffix("/api").unwrap_or(&s);
    Ok(format!("{s}/api"))
}

/// Immich's refusal as a sentence: its `message` (a string, or a list
/// of them for a form it would not take), else the status.
fn refusal(answer: &Answer) -> Error {
    let said = serde_json::from_str::<Value>(&answer.body)
        .ok()
        .and_then(|v| match v.get("message")? {
            Value::String(s) => Some(s.clone()),
            Value::Array(a) => Some(
                a.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("; "),
            ),
            _ => None,
        });
    let why = match (answer.status, said) {
        (401, Some(s)) => format!("the API key was refused: {s}"),
        (401, None) => "the API key was refused".into(),
        (403, Some(s)) => format!("the API key may not do this: {s}"),
        (404, None) => "no Immich API at that address".into(),
        (status, Some(s)) => format!("HTTP {status}: {s}"),
        (status, None) => format!("HTTP {status}"),
    };
    // The key refused or short of a permission fails every call alike:
    // the setup's, not the file's.
    if matches!(answer.status, 401 | 403) {
        Error::Setup(why)
    } else {
        Error::Refused(why)
    }
}

/// How many files the server is asked about in one call.
const ASKED_AT_ONCE: usize = 1000;

/// A file's SHA-1, in hex, read through once; [`Error::Canceled`] when
/// `run` is stopped meanwhile.
fn sha1_of(path: &Path, run: &Run) -> Result<String> {
    use std::io::Read;
    let file_err = |source| Error::File {
        path: path.to_path_buf(),
        source,
    };
    let mut file = std::fs::File::open(path).map_err(file_err)?;
    let mut hash = Sha1::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if run.stopped() {
            return Err(Error::Canceled);
        }
        match file.read(&mut buf).map_err(file_err)? {
            0 => return Ok(format!("{:x}", hash.finalize())),
            n => hash.update(&buf[..n]),
        }
    }
}

/// An XMP sidecar that says `description` and nothing else: Immich
/// reads it over the file's own words, and the file stays as exported.
fn description_xmp(description: &str) -> String {
    let words = description
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n \
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n  \
         <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n   \
         <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{words}</rdf:li></rdf:Alt></dc:description>\n  \
         </rdf:Description>\n \
         </rdf:RDF>\n\
         </x:xmpmeta>\n"
    )
}

/// A file the server has.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Has {
    id: String,
    trashed: bool,
}

/// The server, under one setup, through one transport.
pub struct Client<'a> {
    root: String,
    key: String,
    http: &'a dyn Transport,
}

impl<'a> Client<'a> {
    pub fn new(plugin: &Immich, config: &Config, http: &'a dyn Transport) -> Result<Self> {
        if let Some(missing) = plugin.missing(config) {
            return Err(Error::Setup(missing));
        }
        Ok(Self {
            root: api_root(&config["server"])?,
            key: config["api_key"].trim().to_string(),
            http,
        })
    }

    fn call(&self, method: Method, path: &str, body: Body) -> Result<Value> {
        self.call_in(method, path, body, None)
    }

    /// A call, watched on `run` when it sends a file.
    fn call_in(
        &self,
        method: Method,
        path: &str,
        body: Body,
        run: Option<&Arc<Run>>,
    ) -> Result<Value> {
        let answer = self.ask(method, path, body, run)?;
        serde_json::from_str(&answer.body).map_err(|_| {
            // A web page where the API should be: a proxy's, or the
            // address of something else.
            Error::Answer(format!(
                "{}{path} did not answer as Immich does (HTTP {})",
                self.root, answer.status
            ))
        })
    }

    /// A call whose answer says nothing but that it was done.
    fn done(&self, method: Method, path: &str, body: Value) -> Result<()> {
        self.ask(method, path, Body::Json(body), None).map(|_| ())
    }

    /// A call's answer, when it is no refusal.
    fn ask(
        &self,
        method: Method,
        path: &str,
        body: Body,
        run: Option<&Arc<Run>>,
    ) -> Result<Answer> {
        let url = format!("{}{path}", self.root);
        let headers = [
            ("x-api-key", self.key.as_str()),
            ("Accept", "application/json"),
        ];
        let answer = match run {
            Some(run) => self.http.call_watched(method, &url, &headers, body, run)?,
            None => self.http.call(method, &url, &headers, body)?,
        };
        if !(200..300).contains(&answer.status) {
            return Err(refusal(&answer));
        }
        Ok(answer)
    }

    /// The albums, by name.
    pub fn albums(&self) -> Result<Vec<Target>> {
        let v = self.call(Method::Get, "/albums", Body::None)?;
        let list = v
            .as_array()
            .ok_or_else(|| Error::Answer("the album list is not a list".into()))?;
        let mut albums: Vec<Target> = list
            .iter()
            .filter_map(|a| {
                Some(Target {
                    id: a.get("id")?.as_str()?.to_string(),
                    name: a.get("albumName")?.as_str()?.to_string(),
                    count: a.get("assetCount").and_then(Value::as_u64),
                })
            })
            .collect();
        albums.sort_by_key(|a| a.name.to_lowercase());
        log::info!("immich: {} albums at {}", albums.len(), self.root);
        Ok(albums)
    }

    /// Which files of these SHA-1s the server has, by the SHA-1.
    fn having(&self, sums: &[&str]) -> Result<HashMap<String, Has>> {
        let mut had = HashMap::new();
        for sums in sums.chunks(ASKED_AT_ONCE) {
            let assets: Vec<Value> = sums
                .iter()
                .map(|s| json!({ "id": s, "checksum": s }))
                .collect();
            let v = self.call(
                Method::Post,
                "/assets/bulk-upload-check",
                Body::Json(json!({ "assets": assets })),
            )?;
            let results = v
                .get("results")
                .and_then(Value::as_array)
                .ok_or_else(|| Error::Answer("the check of the files has no results".into()))?;
            had.extend(results.iter().filter_map(|r| {
                // Only a duplicate has an asset.
                Some((
                    r.get("id")?.as_str()?.to_string(),
                    Has {
                        id: r.get("assetId")?.as_str()?.to_string(),
                        trashed: r.get("isTrashed").and_then(Value::as_bool) == Some(true),
                    },
                ))
            }));
        }
        Ok(had)
    }

    /// Put the asset `new` in the place of `old`: in its albums, shared
    /// links and stack, a favorite if it was, and `old` in the server's
    /// trash. `old` goes only once `new` has all that.
    fn replace(&self, old: &str, new: &str) -> Result<()> {
        // Not its sidecar: the new file brings its own words.
        self.done(
            Method::Put,
            "/assets/copy",
            json!({ "sourceId": old, "targetId": new, "sidecar": false }),
        )?;
        self.done(
            Method::Delete,
            "/assets",
            json!({ "ids": [old], "force": false }),
        )
    }

    /// Send one file; its asset's id and whether the server had it.
    fn upload(&self, item: &Item, run: &Arc<Run>) -> Result<(String, bool)> {
        let path = item.path.as_path();
        let file_err = |source| Error::File {
            path: path.to_path_buf(),
            source,
        };
        let file = std::fs::File::open(path).map_err(file_err)?;
        let meta = file.metadata().map_err(file_err)?;
        let modified = meta.modified().unwrap_or(std::time::SystemTime::now());
        let when = crate::time::iso(modified);
        let name = name_of(path);
        let stamp = modified
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let device_asset = format!("{name}-{}-{stamp}", meta.len());
        let boundary = format!(
            "greycard{:016x}{:08x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0),
            std::process::id()
        );
        let mut form = Form::new(boundary)
            .text("deviceAssetId", &device_asset)
            .text("deviceId", DEVICE)
            .text("fileCreatedAt", &when)
            .text("fileModifiedAt", &when)
            .text("filename", &name);
        if let Some(words) = &item.description {
            form = form.small_file(
                "sidecarData",
                &format!("{name}.xmp"),
                "application/xml",
                description_xmp(words).as_bytes(),
            );
        }
        let content_type = form.content_type();
        let (reader, len) = form.with_file("assetData", &name, mime_of(path), file, meta.len());
        let started = std::time::Instant::now();
        let v = self.call_in(
            Method::Post,
            "/assets",
            Body::Stream {
                reader: Box::new(reader),
                len,
                content_type,
            },
            Some(run),
        )?;
        let id = v
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Answer("an upload's answer has no id".into()))?;
        let duplicate = v.get("status").and_then(Value::as_str) == Some("duplicate");
        let seconds = started.elapsed().as_secs_f64();
        log::info!(
            "immich: {name} ({}) {} in {seconds:.1} s, {}",
            crate::size_words(meta.len()),
            if duplicate { "there already" } else { "sent" },
            crate::rate_words(meta.len(), seconds)
        );
        Ok((id.to_string(), duplicate))
    }

    /// File `ids` into the album `id`. An asset there already is no
    /// failure; any other refusal is.
    fn file_into(&self, id: &str, ids: &[String]) -> Result<()> {
        let v = self.call(
            Method::Put,
            &format!("/albums/{id}/assets"),
            Body::Json(json!({ "ids": ids })),
        )?;
        let refused: Vec<String> = v
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r.get("success").and_then(Value::as_bool) == Some(false))
            .filter_map(|r| r.get("error").and_then(Value::as_str))
            .filter(|e| *e != "duplicate")
            .map(str::to_string)
            .collect();
        match refused.first() {
            None => Ok(()),
            Some(why) => Err(Error::Refused(format!(
                "{} not filed into the album: {why}",
                refused.len()
            ))),
        }
    }

    /// Make the album `name` with `ids` in it; its id.
    fn make_album(&self, name: &str, ids: &[String]) -> Result<String> {
        let v = self.call(
            Method::Post,
            "/albums",
            Body::Json(json!({ "albumName": name, "assetIds": ids })),
        )?;
        v.get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| Error::Answer("a new album's answer has no id".into()))
    }

    pub fn send(
        &self,
        to: &Destination,
        files: &[Item],
        step: &mut dyn FnMut(Step),
        run: &Arc<Run>,
    ) -> Result<Report> {
        // An album by name is looked for first, so a mistyped key or
        // address fails before any file goes, and a second set under
        // one name joins the first's album rather than make another.
        let album = match to {
            Destination::Nowhere => None,
            Destination::Existing { id, name } => Some((Some(id.clone()), name.clone())),
            Destination::New { name } => {
                let name = name.trim();
                if name.is_empty() {
                    return Err(Error::Setup("the new album has no name".into()));
                }
                let found = self.albums()?.into_iter().find(|a| a.name == name);
                Some((found.map(|a| a.id), name.to_string()))
            }
        };
        let mut report = Report::default();
        step(Step::Checking);
        let mut sums: Vec<Result<String>> = Vec::new();
        for item in files {
            match sha1_of(&item.path, run) {
                Err(Error::Canceled) => {
                    report.canceled = true;
                    return Ok(report);
                }
                sum => sums.push(sum),
            }
        }
        // The versions to be replaced are asked about too: one the user
        // has deleted since, or that is no longer the file we sent, is
        // left alone.
        let mut asked: Vec<&str> = sums
            .iter()
            .flatten()
            .map(String::as_str)
            .chain(
                files
                    .iter()
                    .filter_map(|f| f.replaces.as_ref())
                    .map(|e| e.sha1.as_str()),
            )
            .collect();
        asked.sort_unstable();
        asked.dedup();
        let had = match self.having(&asked) {
            Ok(had) => Some(had),
            // Gone, or the key refused: so would every file be.
            Err(e @ (Error::Transport(_) | Error::Setup(_))) => return Err(e),
            // A server without the check still says so of each file as
            // it gets it.
            Err(e) => {
                log::warn!("immich: could not ask which files are there: {e}; sending them all");
                None
            }
        };
        let has = |sum: &str| had.as_ref().and_then(|h| h.get(sum));
        for (index, (item, sum)) in files.iter().zip(sums).enumerate() {
            if run.stopped() {
                report.canceled = true;
                break;
            }
            let name = name_of(&item.path);
            step(Step::Sending {
                index,
                total: files.len(),
                name: name.clone(),
            });
            let went = sum.and_then(|sum| match has(&sum) {
                // Filed, it would show in no album.
                Some(h) if h.trashed => Err(Error::Refused(
                    "it is in Immich's trash: restore it there".into(),
                )),
                Some(h) => {
                    log::info!("immich: {name} there already, not sent");
                    Ok((h.id.clone(), true, sum))
                }
                None => self
                    .upload(item, run)
                    .map(|(id, duplicate)| (id, duplicate, sum)),
            });
            match went {
                Ok((id, duplicate, sha1)) => {
                    if duplicate {
                        report.duplicates += 1;
                    } else {
                        report.sent += 1;
                    }
                    report.went.push(Went { index, id, sha1 });
                }
                // Stopped in the middle of a file: whether the server
                // kept it is unknown, so it is counted neither way.
                Err(Error::Canceled) => {
                    report.canceled = true;
                    break;
                }
                // A server that is not there, a connection that stalled,
                // or a key refused, fails every file after this one
                // alike: the send stops, filing what went before it.
                Err(e @ (Error::Transport(_) | Error::Setup(_))) if report.went.is_empty() => {
                    return Err(e);
                }
                Err(e @ (Error::Transport(_) | Error::Setup(_))) => {
                    report.failed.push((name, e.to_string()));
                    break;
                }
                Err(e) => {
                    log::warn!("immich: {name}: {e}");
                    report.failed.push((name, e.to_string()));
                }
            }
        }
        let ids: Vec<String> = report.went.iter().map(|w| w.id.clone()).collect();
        if let Some((id, name)) = album
            && !ids.is_empty()
        {
            step(Step::Filing {
                album: name.clone(),
            });
            let id = match id {
                Some(id) => {
                    self.file_into(&id, &ids)?;
                    id
                }
                None => {
                    report.made = true;
                    self.make_album(&name, &ids)?
                }
            };
            log::info!(
                "immich: {} filed into {}the album {name}",
                ids.len(),
                if report.made { "the new " } else { "" }
            );
            report.album = Some(name);
            report.link = Some(self.album_page(&id));
            report.album_id = Some(id);
        }
        let replacing: Vec<(&Item, &Earlier, String)> = report
            .went
            .iter()
            .filter_map(|w| {
                let item = &files[w.index];
                Some((item, item.replaces.as_ref()?, w.id.clone()))
            })
            // Never a file of this very send, unchanged or gone back to.
            .filter(|(_, old, _)| !ids.contains(&old.id))
            .collect();
        if !replacing.is_empty() {
            step(Step::Replacing);
        }
        for (item, old, new) in replacing {
            let name = name_of(&item.path);
            let there = match &had {
                Some(_) => has(&old.sha1).is_some_and(|h| h.id == old.id && !h.trashed),
                None => {
                    report.unreplaced.push((
                        name,
                        "the server could not say whether the version sent before is there".into(),
                    ));
                    continue;
                }
            };
            if !there {
                log::info!("immich: {name}: the version sent before is gone; nothing to replace");
                continue;
            }
            match self.replace(&old.id, &new) {
                Ok(()) => {
                    log::info!("immich: {name} took the place of the version sent before");
                    report.replaced += 1;
                }
                Err(e) => {
                    log::warn!("immich: {name} not put in the place of the one before: {e}");
                    let every = matches!(e, Error::Transport(_) | Error::Setup(_));
                    report.unreplaced.push((name, e.to_string()));
                    // As with the files: the rest would fail alike.
                    if every {
                        break;
                    }
                }
            }
        }
        Ok(report)
    }

    /// An album's page in Immich's web app.
    fn album_page(&self, id: &str) -> String {
        let web = self.root.strip_suffix("/api").unwrap_or(&self.root);
        format!("{web}/albums/{id}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::sync::Mutex;

    /// A server that answers from a list, in order, and keeps what it
    /// was asked.
    #[derive(Default)]
    struct Fake {
        answers: Mutex<Vec<Answer>>,
        asked: Mutex<Vec<(Method, String, String)>>,
        /// What it has, asked by SHA-1: the SHA-1, the id, and whether
        /// it is in the trash. The asking is counted apart.
        has: Vec<(String, &'static str, bool)>,
        checks: Mutex<usize>,
        /// No check: a server from before there was one.
        old: bool,
    }

    impl Fake {
        fn answering(answers: &[(u16, &str)]) -> Self {
            Self {
                answers: Mutex::new(
                    answers
                        .iter()
                        .rev()
                        .map(|(status, body)| Answer {
                            status: *status,
                            body: body.to_string(),
                        })
                        .collect(),
                ),
                ..Self::default()
            }
        }

        fn asked(&self) -> Vec<(Method, String, String)> {
            self.asked.lock().unwrap().clone()
        }
    }

    impl Transport for Fake {
        fn call(
            &self,
            method: Method,
            url: &str,
            headers: &[(&str, &str)],
            body: Body,
        ) -> Result<Answer> {
            assert!(headers.contains(&("x-api-key", "KEY")));
            let body = match body {
                Body::None => String::new(),
                Body::Json(v) => v.to_string(),
                Body::Stream { mut reader, .. } => {
                    let mut s = String::new();
                    reader.read_to_string(&mut s).unwrap();
                    s
                }
            };
            if url.ends_with("/bulk-upload-check") {
                *self.checks.lock().unwrap() += 1;
                if self.old {
                    return Ok(Answer {
                        status: 404,
                        body: String::new(),
                    });
                }
                let v: Value = serde_json::from_str(&body).unwrap();
                let results: Vec<Value> = v["assets"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|a| {
                        let sum = a["checksum"].as_str().unwrap();
                        match self.has.iter().find(|(s, _, _)| s == sum) {
                            Some((_, id, trashed)) => json!({
                                "id": a["id"], "action": "reject", "reason": "duplicate",
                                "assetId": id, "isTrashed": trashed
                            }),
                            None => json!({ "id": a["id"], "action": "accept" }),
                        }
                    })
                    .collect();
                return Ok(Answer {
                    status: 200,
                    body: json!({ "results": results }).to_string(),
                });
            }
            self.asked
                .lock()
                .unwrap()
                .push((method, url.to_string(), body));
            // A status of 0 is no answer at all: the network failing.
            match self.answers.lock().unwrap().pop() {
                Some(a) if a.status == 0 => Err(Error::Transport(a.body)),
                Some(a) => Ok(a),
                None => Err(Error::Transport("nothing more to answer".into())),
            }
        }
    }

    fn config() -> Config {
        [("server", "nas:2283/"), ("api_key", " KEY ")]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn files(n: usize) -> (std::path::PathBuf, Vec<Item>) {
        let dir = std::env::temp_dir().join(format!(
            "greycard-immich-{}-{n}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        greycard_core::testing::remove_dir_retry(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let files = (0..n)
            .map(|i| {
                let p = dir.join(format!("f{i}.jpg"));
                std::fs::write(&p, format!("picture {i}")).unwrap();
                p.into()
            })
            .collect();
        (dir, files)
    }

    /// The SHA-1 of the file `files` makes at `i`.
    fn sum(i: usize) -> String {
        format!("{:x}", Sha1::digest(format!("picture {i}")))
    }

    fn went(index: usize, id: &str) -> Went {
        Went {
            index,
            id: id.into(),
            sha1: sum(index),
        }
    }

    fn trip() -> Destination {
        Destination::Existing {
            id: "alb".into(),
            name: "Trip".into(),
        }
    }

    #[test]
    fn a_files_sha1_is_the_published_one() {
        let dir = std::env::temp_dir().join(format!("greycard-sha1-{}", std::process::id()));
        std::fs::write(&dir, b"abc").unwrap();
        assert_eq!(
            sha1_of(&dir, &Run::new()).unwrap(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        std::fs::remove_file(&dir).unwrap();
    }

    /// A file the server has by its SHA-1 is not sent, and is filed;
    /// one in its trash is said, since no album would show it.
    #[test]
    fn a_file_the_server_has_is_filed_and_not_sent() {
        let (dir, files) = files(3);
        let fake = Fake {
            has: vec![(sum(0), "x0", false), (sum(2), "x2", true)],
            ..Fake::answering(&[(201, r#"{"id":"x1","status":"created"}"#), (200, "[]")])
        };
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        let r = c.send(&trip(), &files, &mut |_| {}, &Run::new()).unwrap();
        assert_eq!((r.sent, r.duplicates), (1, 1));
        assert_eq!(r.failed.len(), 1);
        assert_eq!(r.failed[0].0, "f2.jpg");
        assert!(r.failed[0].1.contains("trash"));
        let asked = fake.asked();
        assert_eq!(asked.len(), 2, "one upload and the filing");
        assert!(asked[0].2.contains("picture 1"));
        assert_eq!(asked[1].2, r#"{"ids":["x0","x1"]}"#);
        greycard_core::testing::remove_dir_retry(&dir);
    }

    /// A title for a file with no caption goes beside it as a sidecar,
    /// escaped; a file with none has no sidecar.
    #[test]
    fn a_description_goes_as_a_sidecar() {
        let (dir, mut files) = files(2);
        files[0].description = Some("Salt & <light>".into());
        let fake = Fake::answering(&[
            (201, r#"{"id":"x1","status":"created"}"#),
            (201, r#"{"id":"x2","status":"created"}"#),
        ]);
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        c.send(&Destination::Nowhere, &files, &mut |_| {}, &Run::new())
            .unwrap();
        let asked = fake.asked();
        assert!(
            asked[0]
                .2
                .contains("name=\"sidecarData\"; filename=\"f0.jpg.xmp\"")
        );
        assert!(asked[0].2.contains(">Salt &amp; &lt;light&gt;</rdf:li>"));
        assert!(!asked[1].2.contains("sidecarData"));
        greycard_core::testing::remove_dir_retry(&dir);
    }

    fn replacing(item: &mut Item, id: &str, sha1: &str) {
        item.replaces = Some(Earlier {
            id: id.into(),
            sha1: sha1.into(),
        });
    }

    /// The new version takes the old one's place, and only then does
    /// the old go to the trash. One the user deleted, and an asset that
    /// is no longer the file we sent, are left alone.
    #[test]
    fn a_new_version_replaces_only_what_was_sent() {
        let (dir, mut files) = files(3);
        replacing(&mut files[0], "old0", "s0");
        replacing(&mut files[1], "old1", "s1");
        replacing(&mut files[2], "old2", "s2");
        let fake = Fake {
            has: vec![
                ("s0".into(), "old0", false),
                ("s1".into(), "old1", true),
                ("s2".into(), "another", false),
            ],
            ..Fake::answering(&[
                (201, r#"{"id":"x0","status":"created"}"#),
                (201, r#"{"id":"x1","status":"created"}"#),
                (201, r#"{"id":"x2","status":"created"}"#),
                (200, "[]"),
                (204, ""),
                (204, ""),
            ])
        };
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        let r = c.send(&trip(), &files, &mut |_| {}, &Run::new()).unwrap();
        assert_eq!((r.sent, r.replaced), (3, 1));
        assert!(r.unreplaced.is_empty());
        let asked = fake.asked();
        assert_eq!(asked.len(), 6);
        assert_eq!(asked[4].0, Method::Put);
        assert_eq!(asked[4].1, "http://nas:2283/api/assets/copy");
        let copy: Value = serde_json::from_str(&asked[4].2).unwrap();
        assert_eq!(
            copy,
            json!({ "sourceId": "old0", "targetId": "x0", "sidecar": false })
        );
        assert_eq!(asked[5].0, Method::Delete);
        assert_eq!(asked[5].1, "http://nas:2283/api/assets");
        let gone: Value = serde_json::from_str(&asked[5].2).unwrap();
        assert_eq!(gone, json!({ "ids": ["old0"], "force": false }));
        greycard_core::testing::remove_dir_retry(&dir);
    }

    /// A key that may not copy: both versions stay, nothing is deleted,
    /// and it is said once rather than tried for each file.
    #[test]
    fn a_version_that_cannot_be_replaced_stays() {
        let (dir, mut files) = files(2);
        replacing(&mut files[0], "old0", "s0");
        replacing(&mut files[1], "old1", "s1");
        let fake = Fake {
            has: vec![("s0".into(), "old0", false), ("s1".into(), "old1", false)],
            ..Fake::answering(&[
                (201, r#"{"id":"x0","status":"created"}"#),
                (201, r#"{"id":"x1","status":"created"}"#),
                (200, "[]"),
                (
                    403,
                    r#"{"message":"Missing required permission: asset.copy"}"#,
                ),
            ])
        };
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        let r = c.send(&trip(), &files, &mut |_| {}, &Run::new()).unwrap();
        assert_eq!((r.sent, r.replaced), (2, 0));
        assert_eq!(r.unreplaced.len(), 1);
        assert!(r.unreplaced[0].1.contains("asset.copy"));
        assert!(fake.asked().iter().all(|a| a.0 != Method::Delete));
        greycard_core::testing::remove_dir_retry(&dir);
    }

    /// Exported again and come out the same: the file sent before is
    /// this one, and stays.
    #[test]
    fn an_unchanged_file_replaces_nothing() {
        let (dir, mut files) = files(1);
        replacing(&mut files[0], "x0", &sum(0));
        let fake = Fake {
            has: vec![(sum(0), "x0", false)],
            ..Fake::answering(&[(200, "[]")])
        };
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        let r = c.send(&trip(), &files, &mut |_| {}, &Run::new()).unwrap();
        assert_eq!((r.duplicates, r.replaced), (1, 0));
        assert_eq!(fake.asked().len(), 1, "the filing alone");
        greycard_core::testing::remove_dir_retry(&dir);
    }

    /// A server with no check is sent every file, and nothing on it is
    /// deleted, since it cannot say what is there.
    #[test]
    fn a_server_without_the_check_is_sent_everything() {
        let (dir, mut files) = files(1);
        replacing(&mut files[0], "old0", "s0");
        let fake = Fake {
            old: true,
            ..Fake::answering(&[(201, r#"{"id":"x0","status":"created"}"#), (200, "[]")])
        };
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        let r = c.send(&trip(), &files, &mut |_| {}, &Run::new()).unwrap();
        assert_eq!((r.sent, r.unreplaced.len()), (1, 1));
        assert_eq!(fake.asked().len(), 2);
        greycard_core::testing::remove_dir_retry(&dir);
    }

    #[test]
    fn the_address_becomes_the_apis_root() {
        assert_eq!(api_root("nas:2283").unwrap(), "http://nas:2283/api");
        assert_eq!(
            api_root(" https://photos.example.org/api/ ").unwrap(),
            "https://photos.example.org/api"
        );
        assert_eq!(
            api_root("https://example.org/immich").unwrap(),
            "https://example.org/immich/api"
        );
        assert!(api_root("ftp://nas").is_err());
        assert!(api_root("  ").is_err());
    }

    #[test]
    fn albums_are_listed_by_name() {
        let fake = Fake::answering(&[(
            200,
            r#"[{"id":"b","albumName":"zoo","assetCount":3},{"id":"a","albumName":"Alps"},{"bad":1}]"#,
        )]);
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        let albums = c.albums().unwrap();
        assert_eq!(
            albums,
            vec![
                Target {
                    id: "a".into(),
                    name: "Alps".into(),
                    count: None
                },
                Target {
                    id: "b".into(),
                    name: "zoo".into(),
                    count: Some(3)
                },
            ]
        );
        assert_eq!(fake.asked()[0].1, "http://nas:2283/api/albums");
    }

    #[test]
    fn a_refused_key_is_said() {
        let fake = Fake::answering(&[(
            401,
            r#"{"message":"Invalid API key","error":"Unauthorized","statusCode":401}"#,
        )]);
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        let e = c.albums().unwrap_err().to_string();
        assert_eq!(e, "the API key was refused: Invalid API key");
        let page = Fake::answering(&[(200, "<html>")]);
        let c = Client::new(&Immich, &config(), &page).unwrap();
        assert!(
            c.albums()
                .unwrap_err()
                .to_string()
                .contains("did not answer")
        );
    }

    #[test]
    fn files_go_then_are_filed_into_the_album() {
        let (dir, files) = files(2);
        let fake = Fake::answering(&[
            (201, r#"{"id":"x1","status":"created"}"#),
            (200, r#"{"id":"x2","status":"duplicate"}"#),
            (
                200,
                r#"[{"id":"x1","success":true},{"id":"x2","success":false,"error":"duplicate"}]"#,
            ),
        ]);
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        let mut steps = Vec::new();
        let to = Destination::Existing {
            id: "alb".into(),
            name: "Trip".into(),
        };
        let r = c
            .send(&to, &files, &mut |s| steps.push(s), &Run::new())
            .unwrap();
        assert_eq!(
            r,
            Report {
                sent: 1,
                duplicates: 1,
                album: Some("Trip".into()),
                album_id: Some("alb".into()),
                link: Some("http://nas:2283/albums/alb".into()),
                went: vec![went(0, "x1"), went(1, "x2")],
                ..Report::default()
            }
        );
        assert_eq!(*fake.checks.lock().unwrap(), 1);
        let asked = fake.asked();
        assert_eq!(asked[0].1, "http://nas:2283/api/assets");
        assert!(asked[0].2.contains("name=\"deviceId\"\r\n\r\ngreycard\r\n"));
        assert!(asked[0].2.contains("filename=\"f0.jpg\""));
        assert!(asked[0].2.contains("\r\n\r\npicture 0\r\n"));
        assert_eq!(asked[2].0, Method::Put);
        assert_eq!(asked[2].1, "http://nas:2283/api/albums/alb/assets");
        assert_eq!(asked[2].2, r#"{"ids":["x1","x2"]}"#);
        assert_eq!(
            steps.last(),
            Some(&Step::Filing {
                album: "Trip".into()
            })
        );
        greycard_core::testing::remove_dir_retry(&dir);
    }

    #[test]
    fn a_new_album_is_made_unless_one_of_its_name_is_there() {
        let (dir, files) = files(1);
        let made = Fake::answering(&[
            (200, r#"[{"id":"o","albumName":"Other"}]"#),
            (201, r#"{"id":"x1","status":"created"}"#),
            (201, r#"{"id":"new","albumName":"Trip"}"#),
        ]);
        let c = Client::new(&Immich, &config(), &made).unwrap();
        let to = Destination::New {
            name: " Trip ".into(),
        };
        let r = c.send(&to, &files, &mut |_| {}, &Run::new()).unwrap();
        assert!(r.made);
        let asked = made.asked();
        assert_eq!(asked[2].0, Method::Post);
        assert_eq!(asked[2].1, "http://nas:2283/api/albums");
        assert_eq!(asked[2].2, r#"{"albumName":"Trip","assetIds":["x1"]}"#);

        let joined = Fake::answering(&[
            (200, r#"[{"id":"t","albumName":"Trip"}]"#),
            (201, r#"{"id":"x1","status":"created"}"#),
            (200, r#"[{"id":"x1","success":true}]"#),
        ]);
        let c = Client::new(&Immich, &config(), &joined).unwrap();
        let r = c.send(&to, &files, &mut |_| {}, &Run::new()).unwrap();
        assert!(!r.made);
        assert_eq!(joined.asked()[2].1, "http://nas:2283/api/albums/t/assets");
        greycard_core::testing::remove_dir_retry(&dir);
    }

    #[test]
    fn a_failing_file_is_counted_and_the_rest_go() {
        let (dir, files) = files(3);
        let fake = Fake::answering(&[
            (201, r#"{"id":"x1","status":"created"}"#),
            (400, r#"{"message":["unsupported file type"]}"#),
            (201, r#"{"id":"x3","status":"created"}"#),
        ]);
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        let r = c
            .send(&Destination::Nowhere, &files, &mut |_| {}, &Run::new())
            .unwrap();
        assert_eq!(r.sent, 2);
        assert_eq!(
            r.failed,
            vec![(
                "f1.jpg".to_string(),
                "HTTP 400: unsupported file type".to_string()
            )]
        );
        // No album: nothing more asked than the three files.
        assert_eq!(fake.asked().len(), 3);
        greycard_core::testing::remove_dir_retry(&dir);
    }

    #[test]
    fn a_refusal_of_the_first_file_stops_the_send() {
        let (dir, files) = files(2);
        let fake = Fake::answering(&[(403, r#"{"message":"Missing permission: asset.upload"}"#)]);
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        let e = c
            .send(&Destination::Nowhere, &files, &mut |_| {}, &Run::new())
            .unwrap_err();
        assert_eq!(
            e.to_string(),
            "the API key may not do this: Missing permission: asset.upload"
        );
        assert_eq!(fake.asked().len(), 1);
        greycard_core::testing::remove_dir_retry(&dir);
    }

    /// Stopped as the second file starts: the first is filed, the
    /// second never asked of the server.
    #[test]
    fn a_canceled_send_files_what_went() {
        let (dir, files) = files(2);
        let fake = Fake::answering(&[(201, r#"{"id":"x1","status":"created"}"#), (200, "[]")]);
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        let run = Run::new();
        let to = Destination::Existing {
            id: "a".into(),
            name: "A".into(),
        };
        let r = c
            .send(
                &to,
                &files,
                &mut |s| {
                    if matches!(s, Step::Sending { index: 1, .. }) {
                        run.stop();
                    }
                },
                &run,
            )
            .unwrap();
        assert!(r.canceled);
        assert_eq!(r.sent, 1);
        assert!(r.failed.is_empty());
        let asked = fake.asked();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[1].0, Method::Put);
        greycard_core::testing::remove_dir_retry(&dir);
    }

    /// The server gone after the first file: the send stops there,
    /// rather than wait on it once a file, and files what went.
    #[test]
    fn a_server_lost_midway_stops_the_send_and_files_what_went() {
        let (dir, files) = files(3);
        let fake = Fake::answering(&[
            (201, r#"{"id":"x1","status":"created"}"#),
            (0, "the connection stalled: nothing could be sent for 60 s"),
            (200, "[]"),
        ]);
        let c = Client::new(&Immich, &config(), &fake).unwrap();
        let to = Destination::Existing {
            id: "a".into(),
            name: "A".into(),
        };
        let r = c.send(&to, &files, &mut |_| {}, &Run::new()).unwrap();
        assert_eq!(r.sent, 1);
        assert_eq!(r.failed.len(), 1);
        assert!(r.failed[0].1.contains("stalled"), "{:?}", r.failed);
        assert_eq!(r.album.as_deref(), Some("A"));
        // Two uploads and the filing: the third file was not tried.
        assert_eq!(fake.asked().len(), 3);
        greycard_core::testing::remove_dir_retry(&dir);
    }
}
