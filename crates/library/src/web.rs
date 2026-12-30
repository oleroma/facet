//! Requests to the web.

use crate::Res;
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;
use ureq::tls::TlsConfig;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Request {
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// Sent when there is one; a plain read otherwise.
    pub body: Option<String>,
    /// Hands a redirect back instead of following it.
    pub once: bool,
}

pub struct Answer {
    pub status: u16,
    /// Where a redirect leads.
    pub location: Option<String>,
    pub body: Box<dyn Read + Send>,
}

pub trait Web: Send + Sync {
    fn send(&self, r: &Request) -> Res<Answer>;
}

impl Answer {
    /// The whole body, or the status and what the server says when it refuses.
    pub fn bytes(self) -> Res<Vec<u8>> {
        let mut out = Vec::new();
        self.ok()?.body.read_to_end(&mut out).map_err(|e| e.to_string())?;
        Ok(out)
    }
    pub fn ok(mut self) -> Res<Answer> {
        if (200..300).contains(&self.status) {
            return Ok(self);
        }
        let mut said = String::new();
        // What it says about a failure may not be text.
        let _ = self.body.read_to_string(&mut said);
        Err(format!("{} {said}", self.status))
    }
}

const WAIT: Duration = Duration::from_secs(30);
const MOST_REDIRECTS: u32 = 10;

pub struct Internet {
    following: ureq::Agent,
    once: ureq::Agent,
}

impl Default for Internet {
    fn default() -> Self {
        // Deprecated for lacking post-quantum keys, which GitHub doesn't ask for; its
        // replacement, aws-lc, needs CMake on the PC.
        #[expect(deprecated)]
        let ring = rustls::crypto::ring::default_provider();
        let tls = TlsConfig::builder().unversioned_rustls_crypto_provider(Arc::new(ring)).build();
        let agent = |redirects| {
            ureq::Agent::config_builder()
                .tls_config(tls.clone())
                .http_status_as_error(false)
                .https_only(true)
                .max_redirects(redirects)
                .max_redirects_will_error(redirects > 0)
                // A redirect to another server must not get the token.
                .redirect_auth_headers(ureq::config::RedirectAuthHeaders::SameHost)
                .timeout_connect(Some(WAIT))
                .timeout_recv_response(Some(WAIT))
                .user_agent("Facet")
                .build()
                .into()
        };
        Internet { following: agent(MOST_REDIRECTS), once: agent(0) }
    }
}

/// How a request begins its message when the server was never reached.
pub const UNREACHED: &str = "No connection: ";

impl Web for Internet {
    fn send(&self, r: &Request) -> Res<Answer> {
        let agent = if r.once { &self.once } else { &self.following };
        let sent = match &r.body {
            Some(body) => r.headers.iter().fold(agent.post(&r.url), |q, (k, v)| q.header(k, v)).send(body.as_str()),
            None => r.headers.iter().fold(agent.get(&r.url), |q, (k, v)| q.header(k, v)).call(),
        };
        let answer = sent.map_err(|e| format!("{UNREACHED}{e}"))?;
        let location = answer.headers().get("location").and_then(|l| l.to_str().ok()).map(str::to_string);
        let status = answer.status().as_u16();
        Ok(Answer { status, location, body: Box::new(answer.into_body().into_with_config().limit(u64::MAX).reader()) })
    }
}
