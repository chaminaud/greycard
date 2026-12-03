//! Flickr: exports sent to a Flickr account, into an album chosen from
//! the account's, or one made by name.
//!
//! Through Flickr's API with OAuth 1.0a. The user makes an API key and
//! its secret for themselves (flickr.com/services/apps/create, a
//! non-commercial key), so no key of greycard's own is in the source.
//! Connect then takes the authorization a step at a time:
//!
//! 1. With no token, it asks Flickr for a request token and gives the
//!    window Flickr's page to authorize greycard with write access; the
//!    request token is kept in the account.
//! 2. The page shows a code (`oob`: greycard has no page of its own to
//!    come back to). Typed into the account's Code field, the next
//!    Connect trades it and the request token for an access token,
//!    kept in the account, and lists the albums.
//! 3. From then on Connect lists the albums, and a send uses the token.
//!
//! A token Flickr no longer takes (revoked, or the key changed) is
//! dropped by the Connect that finds it so, which then starts at 1.
//!
//! - `flickr.photosets.getList` lists the albums ("photosets").
//! - `up.flickr.com/services/upload/`, a multipart form, sends one file
//!   and answers with its photo's id, in XML.
//! - `flickr.photosets.create` makes an album around a first photo;
//!   `flickr.photosets.addPhoto` adds each of the others.
//!
//! Flickr keeps no file by its content, so a file sent twice is two
//! photos. The files go one at a time and are filed once all have
//! gone, so a set stopped or failing halfway still files what went.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;

use crate::multipart::{Form, mime_of};
use crate::transport::{Body, Http, Method, Transport};
use crate::{
    Config, Connection, Destination, Error, Field, FieldKind, Plugin, Report, Result, Run, Step,
    Target, Then, name_of,
};

/// The plugin.
pub struct Flickr;

const REQUEST_TOKEN: &str = "https://www.flickr.com/services/oauth/request_token";
const AUTHORIZE: &str = "https://www.flickr.com/services/oauth/authorize";
const ACCESS_TOKEN: &str = "https://www.flickr.com/services/oauth/access_token";
const REST: &str = "https://api.flickr.com/services/rest";
const UPLOAD: &str = "https://up.flickr.com/services/upload/";

/// The keys kept in the account past its fields, by the authorization.
const REQUEST: &str = "request_token";
const REQUEST_SECRET: &str = "request_secret";
const ACCESS: &str = "access_token";
const ACCESS_SECRET: &str = "access_secret";
const USER: &str = "username";

static FIELDS: [Field; 3] = [
    Field {
        key: "api_key",
        label: "API key",
        kind: FieldKind::Text,
        placeholder: "",
    },
    Field {
        key: "api_secret",
        label: "Secret",
        kind: FieldKind::Secret,
        placeholder: "",
    },
    Field {
        key: "code",
        label: "Code",
        kind: FieldKind::Text,
        placeholder: "123-456-789",
    },
];

impl Plugin for Flickr {
    fn id(&self) -> &'static str {
        "flickr"
    }

    fn name(&self) -> &'static str {
        "Flickr"
    }

    fn fields(&self) -> &'static [Field] {
        &FIELDS
    }

    /// The key and its secret; the code is typed only once asked for.
    fn missing(&self, config: &Config) -> Option<String> {
        FIELDS[..2]
            .iter()
            .find(|f| empty(config, f.key))
            .map(|f| format!("{} is empty", f.label))
    }

    fn ready(&self, config: &Config) -> Option<String> {
        self.missing(config).or_else(|| {
            (empty(config, ACCESS) || empty(config, ACCESS_SECRET))
                .then(|| "not authorized yet: Connect to authorize greycard".to_string())
        })
    }

    fn targets(&self, config: &Config) -> Result<Vec<Target>> {
        Client::new(config, &Http::default())?.albums()
    }

    fn connect(&self, config: &Config) -> Result<Connection> {
        Client::new(config, &Http::default())?.connect()
    }

    fn send(
        &self,
        config: &Config,
        to: &Destination,
        files: &[PathBuf],
        step: &mut dyn FnMut(Step),
        run: &Arc<Run>,
    ) -> Result<Report> {
        Client::new(config, &Http::default())?.send(to, files, step, run)
    }
}

fn empty(config: &Config, key: &str) -> bool {
    config.get(key).is_none_or(|v| v.trim().is_empty())
}

fn get<'c>(config: &'c Config, key: &str) -> &'c str {
    config.get(key).map(|v| v.trim()).unwrap_or("")
}

/// `s` percent-encoded as OAuth 1.0a asks (RFC 5849 3.6): every byte
/// but the unreserved ones.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `s` percent-decoded, `+` a space, as a form-encoded answer has it.
fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(b) => {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                    None => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A form-encoded answer (`a=1&b=2`) as its pairs.
fn form_pairs(body: &str) -> Vec<(String, String)> {
    body.trim()
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((k, v)) => (decode(k), decode(v)),
            None => (decode(p), String::new()),
        })
        .collect()
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The signature of a request (RFC 5849 3.4): HMAC-SHA1 over the method,
/// the address and every parameter but the file, sorted, keyed by the
/// two secrets.
pub fn signature(
    method: &str,
    url: &str,
    params: &[(String, String)],
    consumer_secret: &str,
    token_secret: &str,
) -> String {
    let mut pairs: Vec<(String, String)> =
        params.iter().map(|(k, v)| (encode(k), encode(v))).collect();
    pairs.sort();
    let joined = pairs
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    let base = format!("{method}&{}&{}", encode(url), encode(&joined));
    let key = format!("{}&{}", encode(consumer_secret), encode(token_secret));
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, key.as_bytes());
    base64(ring::hmac::sign(&key, base.as_bytes()).as_ref())
}

/// A nonce: 16 random bytes in hex.
fn nonce() -> String {
    use ring::rand::SecureRandom;
    let mut bytes = [0u8; 16];
    if ring::rand::SystemRandom::new().fill(&mut bytes).is_err() {
        // No random source: the time's nanoseconds, unique enough for
        // a nonce, which Flickr checks only against replay.
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        bytes.copy_from_slice(&t.to_le_bytes());
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn timestamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .to_string()
}

/// A Flickr answer's refusal as an error: its `message`, and for an
/// authorization refused (codes 96 to 99), a word on what to do.
fn refused(code: i64, message: &str) -> Error {
    if (96..=99).contains(&code) {
        Error::Refused(format!(
            "Flickr refused the authorization ({message}): Connect again to authorize greycard"
        ))
    } else {
        Error::Refused(format!("Flickr: {message} (code {code})"))
    }
}

/// The account, through one transport.
pub struct Client<'a> {
    key: String,
    secret: String,
    config: Config,
    http: &'a dyn Transport,
}

impl<'a> Client<'a> {
    pub fn new(config: &Config, http: &'a dyn Transport) -> Result<Self> {
        if let Some(missing) = Flickr.missing(config) {
            return Err(Error::Setup(missing));
        }
        Ok(Self {
            key: get(config, "api_key").to_string(),
            secret: get(config, "api_secret").to_string(),
            config: config.clone(),
            http,
        })
    }

    /// `params` with the OAuth ones and the signature added, for
    /// `method` at `url` under the token `token` (`""` for none) and
    /// its secret.
    fn signed(
        &self,
        method: &str,
        url: &str,
        mut params: Vec<(String, String)>,
        token: &str,
        token_secret: &str,
    ) -> Vec<(String, String)> {
        params.extend([
            ("oauth_consumer_key".into(), self.key.clone()),
            ("oauth_nonce".into(), nonce()),
            ("oauth_signature_method".into(), "HMAC-SHA1".into()),
            ("oauth_timestamp".into(), timestamp()),
            ("oauth_version".into(), "1.0".into()),
        ]);
        if !token.is_empty() {
            params.push(("oauth_token".into(), token.to_string()));
        }
        let sig = signature(method, url, &params, &self.secret, token_secret);
        params.push(("oauth_signature".into(), sig));
        params
    }

    fn query(params: &[(String, String)]) -> String {
        params
            .iter()
            .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
            .collect::<Vec<_>>()
            .join("&")
    }

    /// A GET of `url` with `params`, signed under `token`; the answer's
    /// text, a non-2xx status as a refusal.
    fn get(
        &self,
        url: &str,
        params: Vec<(String, String)>,
        token: &str,
        token_secret: &str,
    ) -> Result<String> {
        let params = self.signed("GET", url, params, token, token_secret);
        let full = format!("{url}?{}", Self::query(&params));
        let answer = self.http.call(Method::Get, &full, &[], Body::None)?;
        if !(200..300).contains(&answer.status) {
            let said = form_pairs(&answer.body)
                .into_iter()
                .find(|(k, _)| k == "oauth_problem")
                .map(|(_, v)| v)
                .unwrap_or_else(|| answer.body.trim().chars().take(200).collect());
            return Err(Error::Refused(format!(
                "Flickr refused (HTTP {}): {said}",
                answer.status
            )));
        }
        Ok(answer.body)
    }

    /// A REST method, under the access token: by GET to read, by POST
    /// (a form) to change. Its answer's JSON, `stat` checked.
    fn rest(&self, write: bool, name: &str, mut params: Vec<(String, String)>) -> Result<Value> {
        params.extend([
            ("method".into(), name.to_string()),
            ("format".into(), "json".into()),
            ("nojsoncallback".into(), "1".into()),
        ]);
        let token = get(&self.config, ACCESS).to_string();
        let token_secret = get(&self.config, ACCESS_SECRET).to_string();
        let body = if write {
            let params = self.signed("POST", REST, params, &token, &token_secret);
            let form = Self::query(&params).into_bytes();
            let len = form.len() as u64;
            let answer = self.http.call(
                Method::Post,
                REST,
                &[],
                Body::Stream {
                    reader: Box::new(Cursor::new(form)),
                    len,
                    content_type: "application/x-www-form-urlencoded".into(),
                },
            )?;
            answer.body
        } else {
            self.get(REST, params, &token, &token_secret)?
        };
        let v: Value = serde_json::from_str(&body)
            .map_err(|_| Error::Answer(format!("{name}: not Flickr's JSON")))?;
        if v.get("stat").and_then(Value::as_str) != Some("ok") {
            return Err(refused(
                v.get("code").and_then(Value::as_i64).unwrap_or(0),
                v.get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("refused"),
            ));
        }
        Ok(v)
    }

    /// Connect: the next step of the authorization, or the albums.
    pub fn connect(&self) -> Result<Connection> {
        let drop = |keys: &[&str]| -> Vec<(String, Option<String>)> {
            keys.iter().map(|k| (k.to_string(), None)).collect()
        };
        if !empty(&self.config, ACCESS) && !empty(&self.config, ACCESS_SECRET) {
            return match self.albums() {
                Ok(albums) => Ok(Connection {
                    keep: Vec::new(),
                    then: Then::Listed(albums),
                }),
                // A token no longer taken: dropped, so the next Connect
                // asks again.
                Err(Error::Refused(why)) if why.starts_with("Flickr refused the authorization") => {
                    log::warn!("flickr: the access token was refused; dropped");
                    Ok(Connection {
                        keep: drop(&[ACCESS, ACCESS_SECRET, USER]),
                        then: Then::Refused(why),
                    })
                }
                Err(e) => Err(e),
            };
        }
        let code = get(&self.config, "code");
        if !code.is_empty() && !empty(&self.config, REQUEST) {
            return self.trade(code);
        }
        // Step 1: a request token, and the page to authorize it.
        let body = self.get(
            REQUEST_TOKEN,
            vec![("oauth_callback".into(), "oob".into())],
            "",
            "",
        )?;
        let pairs = form_pairs(&body);
        let find = |k: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
        };
        let (Some(token), Some(secret)) = (find("oauth_token"), find("oauth_token_secret")) else {
            return Err(Error::Answer("Flickr's request token is missing".into()));
        };
        log::info!("flickr: request token got; the browser is to authorize it");
        let url = format!("{AUTHORIZE}?oauth_token={}&perms=write", encode(&token));
        Ok(Connection {
            keep: vec![
                (REQUEST.into(), Some(token)),
                (REQUEST_SECRET.into(), Some(secret)),
                ("code".into(), None),
            ],
            then: Then::Visit(url),
        })
    }

    /// Step 2: the code typed and the request token traded for an
    /// access token, then the albums under it.
    fn trade(&self, code: &str) -> Result<Connection> {
        let answer = self.get(
            ACCESS_TOKEN,
            vec![("oauth_verifier".into(), code.to_string())],
            get(&self.config, REQUEST),
            get(&self.config, REQUEST_SECRET),
        );
        let body = match answer {
            Ok(body) => body,
            // A code mistyped or a request token gone stale: both are
            // dropped, and the next Connect starts again.
            Err(Error::Refused(why)) => {
                log::warn!("flickr: the code was refused: {why}");
                return Ok(Connection {
                    keep: vec![
                        (REQUEST.into(), None),
                        (REQUEST_SECRET.into(), None),
                        ("code".into(), None),
                    ],
                    then: Then::Refused(format!(
                        "the code was refused ({why}): Connect to ask Flickr again"
                    )),
                });
            }
            Err(e) => return Err(e),
        };
        let pairs = form_pairs(&body);
        let find = |k: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
        };
        let (Some(token), Some(secret)) = (find("oauth_token"), find("oauth_token_secret")) else {
            return Err(Error::Answer("Flickr's access token is missing".into()));
        };
        let user = find("username").unwrap_or_default();
        log::info!("flickr: authorized as {user}");
        let mut config = self.config.clone();
        config.insert(ACCESS.into(), token.clone());
        config.insert(ACCESS_SECRET.into(), secret.clone());
        let albums = Client {
            config,
            key: self.key.clone(),
            secret: self.secret.clone(),
            http: self.http,
        }
        .albums()?;
        Ok(Connection {
            keep: vec![
                (ACCESS.into(), Some(token)),
                (ACCESS_SECRET.into(), Some(secret)),
                (USER.into(), Some(user)),
                (REQUEST.into(), None),
                (REQUEST_SECRET.into(), None),
                ("code".into(), None),
            ],
            then: Then::Listed(albums),
        })
    }

    /// The albums, by name, every page of them.
    pub fn albums(&self) -> Result<Vec<Target>> {
        if empty(&self.config, ACCESS) {
            return Err(Error::Setup(
                "not authorized yet: Connect to authorize greycard".into(),
            ));
        }
        let mut albums = Vec::new();
        let mut page = 1u64;
        loop {
            let v = self.rest(
                false,
                "flickr.photosets.getList",
                vec![
                    ("per_page".into(), "500".into()),
                    ("page".into(), page.to_string()),
                ],
            )?;
            let sets = &v["photosets"];
            for s in sets["photoset"].as_array().into_iter().flatten() {
                let Some(id) = s["id"].as_str() else { continue };
                let name = s["title"]["_content"].as_str().unwrap_or("").to_string();
                let count = s["photos"]
                    .as_u64()
                    .or_else(|| s["photos"].as_str().and_then(|n| n.parse().ok()));
                albums.push(Target {
                    id: id.to_string(),
                    name,
                    count,
                });
            }
            let pages = sets["pages"]
                .as_u64()
                .or_else(|| sets["pages"].as_str().and_then(|n| n.parse().ok()))
                .unwrap_or(1);
            if page >= pages {
                break;
            }
            page += 1;
        }
        albums.sort_by_key(|a| a.name.to_lowercase());
        log::info!("flickr: {} albums", albums.len());
        Ok(albums)
    }

    /// Send one file; its photo's id.
    fn upload(&self, path: &Path, run: &Arc<Run>) -> Result<String> {
        let file_err = |source| Error::File {
            path: path.to_path_buf(),
            source,
        };
        let file = std::fs::File::open(path).map_err(file_err)?;
        let len = file.metadata().map_err(file_err)?.len();
        let name = name_of(path);
        // The file is not signed, only the other fields.
        let params = self.signed(
            "POST",
            UPLOAD,
            Vec::new(),
            get(&self.config, ACCESS),
            get(&self.config, ACCESS_SECRET),
        );
        let boundary = format!("greycard{}", nonce());
        let mut form = Form::new(boundary);
        for (k, v) in &params {
            form = form.text(k, v);
        }
        let content_type = form.content_type();
        let (reader, body_len) = form.with_file("photo", &name, mime_of(path), file, len);
        let started = std::time::Instant::now();
        let answer = self.http.call_watched(
            Method::Post,
            UPLOAD,
            &[],
            Body::Stream {
                reader: Box::new(reader),
                len: body_len,
                content_type,
            },
            run,
        )?;
        let body = answer.body;
        if let Some(id) = between(&body, "<photoid>", "</photoid>") {
            let seconds = started.elapsed().as_secs_f64();
            log::info!(
                "flickr: {name} ({}) sent in {seconds:.1} s, {}",
                crate::size_words(len),
                crate::rate_words(len, seconds)
            );
            return Ok(id.trim().to_string());
        }
        let code = attribute(&body, "code")
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        let msg = attribute(&body, "msg").unwrap_or_else(|| {
            if (200..300).contains(&answer.status) {
                "no photo id in the answer".into()
            } else {
                format!("HTTP {}", answer.status)
            }
        });
        Err(refused(code, &msg))
    }

    /// File `ids` into the album `id`; one already there is no failure.
    fn file_into(&self, id: &str, ids: &[String]) -> Result<()> {
        for photo in ids {
            match self.rest(
                true,
                "flickr.photosets.addPhoto",
                vec![
                    ("photoset_id".into(), id.to_string()),
                    ("photo_id".into(), photo.clone()),
                ],
            ) {
                Ok(_) => {}
                // 3: the photo is in the album already.
                Err(Error::Refused(why)) if why.ends_with("(code 3)") => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Make the album `name` around `ids`' first, the others added.
    fn make_album(&self, name: &str, ids: &[String]) -> Result<String> {
        let v = self.rest(
            true,
            "flickr.photosets.create",
            vec![
                ("title".into(), name.to_string()),
                ("primary_photo_id".into(), ids[0].clone()),
            ],
        )?;
        let id = v["photoset"]["id"]
            .as_str()
            .map(str::to_string)
            .or_else(|| v["photoset"]["id"].as_u64().map(|n| n.to_string()))
            .ok_or_else(|| Error::Answer("a new album's answer has no id".into()))?;
        self.file_into(&id, &ids[1..])?;
        Ok(id)
    }

    pub fn send(
        &self,
        to: &Destination,
        files: &[PathBuf],
        step: &mut dyn FnMut(Step),
        run: &Arc<Run>,
    ) -> Result<Report> {
        if let Some(why) = Flickr.ready(&self.config) {
            return Err(Error::Setup(why));
        }
        // An album by name is looked for first, so a token refused fails
        // before any file goes, and a second set under one name joins
        // the first's album.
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
                Ok(id) => {
                    report.sent += 1;
                    ids.push(id);
                }
                Err(Error::Canceled) => {
                    report.canceled = true;
                    break;
                }
                // Unreachable, stalled, or the authorization refused:
                // every file after fails alike, so the send stops,
                // filing what went.
                Err(e @ (Error::Transport(_) | Error::Setup(_))) if ids.is_empty() => {
                    return Err(e);
                }
                Err(Error::Refused(why)) if why.starts_with("Flickr refused the authorization") => {
                    if ids.is_empty() {
                        return Err(Error::Refused(why));
                    }
                    report.failed.push((name, why));
                    break;
                }
                Err(e @ (Error::Transport(_) | Error::Setup(_))) => {
                    report.failed.push((name, e.to_string()));
                    break;
                }
                Err(e) => {
                    log::warn!("flickr: {name}: {e}");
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
                "flickr: {} filed into {}the album {name}",
                ids.len(),
                if report.made { "the new " } else { "" }
            );
            report.album = Some(name);
        }
        Ok(report)
    }
}

/// The text between `open` and `close` in `s`.
fn between<'s>(s: &'s str, open: &str, close: &str) -> Option<&'s str> {
    let at = s.find(open)? + open.len();
    let end = s[at..].find(close)? + at;
    Some(&s[at..end])
}

/// An XML attribute's value, `name="..."`, unescaped of the five.
fn attribute(s: &str, name: &str) -> Option<String> {
    let v = between(s, &format!("{name}=\""), "\"")?;
    Some(
        v.replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::Answer;
    use std::io::Read;
    use std::sync::Mutex;

    /// A Flickr that answers from a list, in order, and keeps what it
    /// was asked: the method, the address and the body.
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
            _headers: &[(&str, &str)],
            body: Body,
        ) -> Result<Answer> {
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
            match self.answers.lock().unwrap().pop() {
                Some(a) if a.status == 0 => Err(Error::Transport(a.body)),
                Some(a) => Ok(a),
                None => Err(Error::Transport("nothing more to answer".into())),
            }
        }
    }

    fn config(pairs: &[(&str, &str)]) -> Config {
        [("api_key", "KEY"), ("api_secret", "SECRET")]
            .iter()
            .chain(pairs)
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn authorized() -> Config {
        config(&[(ACCESS, "AT"), (ACCESS_SECRET, "AS")])
    }

    fn files(n: usize) -> (PathBuf, Vec<PathBuf>) {
        let dir = std::env::temp_dir().join(format!(
            "greycard-flickr-{}-{n}-{:?}",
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

    /// RFC 5849's own example (1.2), and the encodings under it.
    #[test]
    fn a_request_is_signed_as_the_rfc_signs_it() {
        let params: Vec<(String, String)> = [
            ("file", "vacation.jpg"),
            ("size", "original"),
            ("oauth_consumer_key", "dpf43f3p2l4k3l03"),
            ("oauth_token", "nnch734d00sl2jdk"),
            ("oauth_signature_method", "HMAC-SHA1"),
            ("oauth_timestamp", "1191242096"),
            ("oauth_nonce", "kllo9940pd9333jh"),
            ("oauth_version", "1.0"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        assert_eq!(
            signature(
                "GET",
                "http://photos.example.net/photos",
                &params,
                "kd94hf93k423kf44",
                "pfkkdhi9sl3r4s00"
            ),
            "tR3+Ty81lMeYAr/Fid0kMTYa/WM="
        );
        assert_eq!(encode("a b&c=d/é~"), "a%20b%26c%3Dd%2F%C3%A9~");
        assert_eq!(decode("a%20b+c%3D"), "a b c=");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
    }

    #[test]
    fn the_key_and_secret_are_asked_and_then_the_authorization() {
        let mut c = Config::new();
        assert_eq!(Flickr.missing(&c).as_deref(), Some("API key is empty"));
        c.insert("api_key".into(), "k".into());
        assert_eq!(Flickr.missing(&c).as_deref(), Some("Secret is empty"));
        c.insert("api_secret".into(), "s".into());
        // The code is not asked for before it is shown.
        assert_eq!(Flickr.missing(&c), None);
        assert!(Flickr.ready(&c).unwrap().starts_with("not authorized yet"));
        c.insert(ACCESS.into(), "t".into());
        c.insert(ACCESS_SECRET.into(), "ts".into());
        assert_eq!(Flickr.ready(&c), None);
    }

    /// Connect a first time: a request token, kept, and Flickr's page.
    /// With the code typed: the token traded, kept, and the albums.
    #[test]
    fn connect_authorizes_a_step_at_a_time() {
        let fake = Fake::answering(&[(
            200,
            "oauth_callback_confirmed=true&oauth_token=RT%2B1&oauth_token_secret=RS",
        )]);
        let got = Client::new(&config(&[]), &fake).unwrap().connect().unwrap();
        assert_eq!(
            got.then,
            Then::Visit(format!("{AUTHORIZE}?oauth_token=RT%2B1&perms=write"))
        );
        assert!(got.keep.contains(&(REQUEST.into(), Some("RT+1".into()))));
        assert!(
            got.keep
                .contains(&(REQUEST_SECRET.into(), Some("RS".into())))
        );
        let asked = fake.asked();
        assert!(asked[0].1.starts_with(REQUEST_TOKEN));
        assert!(asked[0].1.contains("oauth_callback=oob"));
        assert!(asked[0].1.contains("oauth_signature="));

        let fake = Fake::answering(&[
            (
                200,
                "fullname=Me&oauth_token=AT&oauth_token_secret=AS&user_nsid=1%40N0&username=me",
            ),
            (
                200,
                r#"{"photosets":{"page":1,"pages":1,"photoset":[
                    {"id":"72","title":{"_content":"Trip"},"photos":12},
                    {"id":"71","title":{"_content":"alps"},"photos":"3"}]},"stat":"ok"}"#,
            ),
        ]);
        let c = config(&[
            (REQUEST, "RT"),
            (REQUEST_SECRET, "RS"),
            ("code", " 123-456-789 "),
        ]);
        let got = Client::new(&c, &fake).unwrap().connect().unwrap();
        assert_eq!(
            got.then,
            Then::Listed(vec![
                Target {
                    id: "71".into(),
                    name: "alps".into(),
                    count: Some(3)
                },
                Target {
                    id: "72".into(),
                    name: "Trip".into(),
                    count: Some(12)
                },
            ])
        );
        assert!(got.keep.contains(&(ACCESS.into(), Some("AT".into()))));
        assert!(
            got.keep
                .contains(&(ACCESS_SECRET.into(), Some("AS".into())))
        );
        assert!(got.keep.contains(&("code".into(), None)));
        let asked = fake.asked();
        assert!(asked[0].1.contains("oauth_verifier=123-456-789"));
        assert!(asked[0].1.contains("oauth_token=RT"));
        assert!(asked[1].1.contains("method=flickr.photosets.getList"));
        assert!(asked[1].1.contains("oauth_token=AT"));
    }

    #[test]
    fn a_refused_code_starts_again_and_a_refused_token_is_dropped() {
        let fake = Fake::answering(&[(401, "oauth_problem=token_rejected")]);
        let c = config(&[(REQUEST, "RT"), (REQUEST_SECRET, "RS"), ("code", "1")]);
        let got = Client::new(&c, &fake).unwrap().connect().unwrap();
        assert!(matches!(&got.then, Then::Refused(s) if s.contains("token_rejected")));
        assert!(got.keep.contains(&(REQUEST.into(), None)));

        let fake = Fake::answering(&[(
            200,
            r#"{"stat":"fail","code":98,"message":"Invalid auth token"}"#,
        )]);
        let got = Client::new(&authorized(), &fake)
            .unwrap()
            .connect()
            .unwrap();
        assert!(matches!(&got.then, Then::Refused(s) if s.contains("Invalid auth token")));
        assert!(got.keep.contains(&(ACCESS.into(), None)));
    }

    /// Two files sent, a third refused and counted, then a new album
    /// made around the first and the second added.
    #[test]
    fn files_go_then_a_new_album_is_made_around_them() {
        let (dir, files) = files(3);
        let fake = Fake::answering(&[
            (
                200,
                r#"{"photosets":{"pages":1,"photoset":[]},"stat":"ok"}"#,
            ),
            (200, "<rsp stat=\"ok\">\n<photoid>11</photoid>\n</rsp>"),
            (
                200,
                "<rsp stat=\"fail\"><err code=\"5\" msg=\"Filetype was not recognised\" /></rsp>",
            ),
            (200, "<rsp stat=\"ok\"><photoid>13</photoid></rsp>"),
            (200, r#"{"photoset":{"id":"99"},"stat":"ok"}"#),
            (200, r#"{"stat":"ok"}"#),
        ]);
        let c = Client::new(&authorized(), &fake).unwrap();
        let mut steps = Vec::new();
        let r = c
            .send(
                &Destination::New {
                    name: "Trip".into(),
                },
                &files,
                &mut |s| steps.push(s),
                &Run::new(),
            )
            .unwrap();
        assert_eq!(r.sent, 2);
        assert_eq!(
            r.failed,
            [(
                "f1.jpg".to_string(),
                "Flickr: Filetype was not recognised (code 5)".to_string()
            )]
        );
        assert!(r.made);
        assert_eq!(r.album.as_deref(), Some("Trip"));
        let asked = fake.asked();
        assert_eq!(asked.len(), 6);
        assert_eq!(asked[1].1, UPLOAD);
        assert!(asked[1].2.contains("name=\"oauth_signature\""));
        assert!(asked[1].2.contains("filename=\"f0.jpg\""));
        assert!(asked[1].2.contains("picture 0"));
        assert!(asked[4].2.contains("method=flickr.photosets.create"));
        assert!(asked[4].2.contains("primary_photo_id=11"));
        assert!(asked[5].2.contains("method=flickr.photosets.addPhoto"));
        assert!(asked[5].2.contains("photo_id=13"));
        assert!(matches!(steps.last(), Some(Step::Filing { .. })));
        greycard_core::testing::remove_dir_retry(&dir);
    }

    /// Into an album there: each photo added, one there already no
    /// failure; the connection lost on the second file stops the send.
    #[test]
    fn a_lost_connection_stops_and_files_what_went() {
        let (dir, files) = files(3);
        let fake = Fake::answering(&[
            (200, "<rsp stat=\"ok\"><photoid>11</photoid></rsp>"),
            (0, "the connection stalled: nothing could be sent for 60 s"),
            (
                200,
                r#"{"stat":"fail","code":3,"message":"Photo already in set"}"#,
            ),
        ]);
        let c = Client::new(&authorized(), &fake).unwrap();
        let r = c
            .send(
                &Destination::Existing {
                    id: "72".into(),
                    name: "Trip".into(),
                },
                &files,
                &mut |_| {},
                &Run::new(),
            )
            .unwrap();
        assert_eq!(r.sent, 1);
        assert_eq!(r.failed.len(), 1);
        assert!(r.failed[0].1.contains("stalled"));
        assert_eq!(r.album.as_deref(), Some("Trip"));
        assert_eq!(fake.asked().len(), 3, "the third file never tried");
        greycard_core::testing::remove_dir_retry(&dir);
    }

    #[test]
    fn a_send_before_the_authorization_is_refused() {
        let fake = Fake::default();
        let c = Client::new(&config(&[]), &fake).unwrap();
        let r = c.send(&Destination::Nowhere, &[], &mut |_| {}, &Run::new());
        assert!(matches!(r, Err(Error::Setup(s)) if s.starts_with("not authorized")));
        assert!(fake.asked().is_empty());
    }
}
