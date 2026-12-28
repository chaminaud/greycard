//! What a plugin asks a server through: one call, an answer's status
//! and text. Behind a trait so a plugin's tests answer for the server.

use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use crate::run::{Counted, Run, STALL, watch};
use crate::{Error, Result};

/// A request's body.
pub enum Body {
    None,
    Json(serde_json::Value),
    /// A streamed body of a known length and type.
    Stream {
        reader: Box<dyn Read + Send>,
        len: u64,
        content_type: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Delete,
}

/// The server's answer: its status, and its body as text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: String,
}

pub trait Transport: Send + Sync {
    /// `method` `url` with `headers` and `body`. A status of any kind
    /// is an answer; only no answer at all is an error.
    fn call(
        &self,
        method: Method,
        url: &str,
        headers: &[(&str, &str)],
        body: Body,
    ) -> Result<Answer>;

    /// The same, for a call that sends a file: its bytes counted on
    /// `run`, and the call left behind once `run` is stopped or the
    /// body stands still for [`STALL`]. A transport with no network of
    /// its own (a test's) answers as `call` does.
    fn call_watched(
        &self,
        method: Method,
        url: &str,
        headers: &[(&str, &str)],
        body: Body,
        run: &Arc<Run>,
    ) -> Result<Answer> {
        if run.stopped() {
            return Err(Error::Canceled);
        }
        self.call(method, url, headers, body)
    }
}

/// The network, through ureq.
#[derive(Clone)]
pub struct Http {
    agent: ureq::Agent,
}

/// How long an answer may be: an album list, never a picture.
const ANSWER_LIMIT: u64 = 16 << 20;

impl Default for Http {
    fn default() -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            // A server on the home network is often plain HTTP.
            .https_only(false)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(15)))
            // A large file over a slow uplink: the body may take its
            // time, the answer after it not much.
            .timeout_recv_response(Some(Duration::from_secs(300)))
            .user_agent(format!("greycard/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self { agent }
    }
}

impl Transport for Http {
    fn call(
        &self,
        method: Method,
        url: &str,
        headers: &[(&str, &str)],
        body: Body,
    ) -> Result<Answer> {
        let gone = |e: ureq::Error| Error::Transport(format!("could not reach the server: {e}"));
        let response = match method {
            Method::Get => {
                let mut r = self.agent.get(url);
                for (k, v) in headers {
                    r = r.header(*k, *v);
                }
                r.call()
            }
            Method::Post | Method::Put | Method::Delete => {
                let mut r = match method {
                    Method::Post => self.agent.post(url),
                    Method::Put => self.agent.put(url),
                    // Immich names what to delete in the body, which
                    // ureq sends with a DELETE only when told to.
                    _ => self.agent.delete(url).force_send_body(),
                };
                for (k, v) in headers {
                    r = r.header(*k, *v);
                }
                match body {
                    Body::None => r.send_empty(),
                    Body::Json(v) => r
                        .content_type("application/json")
                        .send(serde_json::to_vec(&v).expect("a JSON value writes")),
                    Body::Stream {
                        reader,
                        len,
                        content_type,
                    } => r
                        .content_type(content_type)
                        .header("Content-Length", len.to_string())
                        .send(ureq::SendBody::from_owned_reader(reader)),
                }
            }
        };
        let mut response = response.map_err(gone)?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(ANSWER_LIMIT)
            .read_to_string()
            .map_err(gone)?;
        Ok(Answer { status, body })
    }

    fn call_watched(
        &self,
        method: Method,
        url: &str,
        headers: &[(&str, &str)],
        body: Body,
        run: &Arc<Run>,
    ) -> Result<Answer> {
        if run.stopped() {
            return Err(Error::Canceled);
        }
        run.begin_file();
        let given_up = Arc::new(AtomicBool::new(false));
        let body = match body {
            Body::Stream {
                reader,
                len,
                content_type,
            } => Body::Stream {
                reader: Box::new(Counted::new(reader, run.clone(), given_up.clone())),
                len,
                content_type,
            },
            other => other,
        };
        // Owned, for a thread that may outlive this call.
        let http = self.clone();
        let url = url.to_string();
        let headers: Vec<(String, String)> = headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        watch(run, &given_up, STALL, move || {
            let headers: Vec<(&str, &str)> = headers
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            http.call(method, &url, &headers, body)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// Immich reads what to delete from the body, which a DELETE does
    /// not have by habit: it goes out on the wire, whole.
    #[test]
    fn a_delete_carries_its_body() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api/assets", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 1024];
            while !String::from_utf8_lossy(&got).contains("\"old\"") {
                let n = socket.read(&mut buf).unwrap();
                assert!(n > 0, "ended before its body");
                got.extend_from_slice(&buf[..n]);
            }
            socket
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .unwrap();
            String::from_utf8(got).unwrap()
        });
        let body = Body::Json(serde_json::json!({ "ids": ["old"] }));
        let answer = Http::default()
            .call(Method::Delete, &url, &[], body)
            .unwrap();
        assert_eq!((answer.status, answer.body.as_str()), (204, ""));
        assert!(server.join().unwrap().starts_with("DELETE /api/assets "));
    }
}
