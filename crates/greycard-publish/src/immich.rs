//! Immich: exports sent to a self-hosted Immich server, into an album
//! chosen from the server's, or one made by name.
//!
//! Through Immich's REST API with an API key (`x-api-key`), made under
//! Account Settings > API Keys. The key needs `asset.upload`,
//! `album.read`, `album.create` and `albumAsset.create`, or all.
//!
//! - `GET /api/albums` lists the albums, and checks the key.
//! - `POST /api/assets`, a multipart form, sends one file. The answer's
//!   `status` is `created` or `duplicate`; a duplicate (the server has
//!   a file of that content already) still has an id, and is filed.
//! - `PUT /api/albums/{id}/assets` files the ids sent into an album;
//!   `POST /api/albums` makes one, with them in it.
//!
//! The files go one at a time and are filed once all have gone, so a
//! set stopped or failing halfway still files what went.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::multipart::{Form, mime_of};
use crate::transport::{Answer, Body, Http, Method, Transport};
use crate::{
    Config, Destination, Error, Field, FieldKind, Plugin, Report, Result, Run, Step, Target,
    name_of,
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

    fn targets(&self, config: &Config) -> Result<Vec<Target>> {
        Client::new(self, config, &Http::default())?.albums()
    }

    fn send(
        &self,
        config: &Config,
        to: &Destination,
        files: &[PathBuf],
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
        serde_json::from_str(&answer.body).map_err(|_| {
            // A web page where the API should be: a proxy's, or the
            // address of something else.
            Error::Answer(format!(
                "{url} did not answer as Immich does (HTTP {})",
                answer.status
            ))
        })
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

    /// Send one file; its asset's id and whether the server had it.
    fn upload(&self, path: &std::path::Path, run: &Arc<Run>) -> Result<(String, bool)> {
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
        let form = Form::new(boundary)
            .text("deviceAssetId", &device_asset)
            .text("deviceId", DEVICE)
            .text("fileCreatedAt", &when)
            .text("fileModifiedAt", &when)
            .text("filename", &name);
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
        files: &[PathBuf],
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
        let mut ids = Vec::new();
        for (index, path) in files.iter().enumerate() {
            if run.stopped() {
                report.canceled = true;
                break;
            }
            let name = name_of(path);
            step(Step::Sending {
                index,
                total: files.len(),
                name: name.clone(),
            });
            match self.upload(path, run) {
                Ok((id, duplicate)) => {
                    if duplicate {
                        report.duplicates += 1;
                    } else {
                        report.sent += 1;
                    }
                    ids.push(id);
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
                Err(e @ (Error::Transport(_) | Error::Setup(_))) if ids.is_empty() => {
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
        if let Some((id, name)) = album
            && !ids.is_empty()
        {
            step(Step::Filing {
                album: name.clone(),
            });
            match id {
                Some(id) => self.file_into(&id, &ids)?,
                None => {
                    self.make_album(&name, &ids)?;
                    report.made = true;
                }
            }
            log::info!(
                "immich: {} filed into {}the album {name}",
                ids.len(),
                if report.made { "the new " } else { "" }
            );
            report.album = Some(name);
        }
        Ok(report)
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

    fn files(n: usize) -> (PathBuf, Vec<PathBuf>) {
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
                p
            })
            .collect();
        (dir, files)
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
                ..Report::default()
            }
        );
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
