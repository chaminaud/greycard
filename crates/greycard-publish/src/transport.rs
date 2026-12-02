//! What a plugin asks a server through: one call, an answer's status
//! and text. Behind a trait so a plugin's tests answer for the server.

use std::io::Read;
use std::time::Duration;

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
}

/// The network, through ureq.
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
            Method::Post | Method::Put => {
                let mut r = if method == Method::Post {
                    self.agent.post(url)
                } else {
                    self.agent.put(url)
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
}
