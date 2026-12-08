//! Read the readiness status of one deployment-configured service endpoint.
#![forbid(unsafe_code)]

use futures_util::StreamExt;
use http::StatusCode;
use laravel::context::Context;
use laravel::http::client::{Client, reqwest};
use std::fmt;
use std::time::Duration;

const BODY_LIMIT: usize = 64;

/// The ready and not-ready states defined by the plain-text readiness protocol.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Readiness {
    Ready,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProbeError {
    InvalidEndpoint,
    InvalidTimeout,
    MissingContext,
    Timeout,
    Transport,
    UnexpectedStatus(StatusCode),
    BodyTooLarge,
    InvalidBody,
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEndpoint => f.write_str("readiness endpoint must be a fixed HTTP(S) URL without credentials, query, or fragment"),
            Self::InvalidTimeout => f.write_str("readiness timeout must be nonzero"),
            Self::MissingContext => f.write_str("readiness probe requires a Laravel application context"),
            Self::Timeout => f.write_str("readiness probe did not complete before its deadline"),
            Self::Transport => f.write_str("readiness endpoint could not be reached or read"),
            Self::UnexpectedStatus(status) => write!(f, "unexpected readiness status {status}"),
            Self::BodyTooLarge => f.write_str("readiness response exceeds 64 bytes"),
            Self::InvalidBody => f.write_str("response body does not match its readiness status"),
        }
    }
}

impl std::error::Error for ProbeError {}

/// Parse a 200/ready or 503/not ready response, allowing leading and trailing ASCII whitespace.
pub fn parse_readiness(status: StatusCode, body: &[u8]) -> Result<Readiness, ProbeError> {
    let (expected, state) = match status {
        StatusCode::OK => (&b"ready"[..], Readiness::Ready),
        StatusCode::SERVICE_UNAVAILABLE => (&b"not ready"[..], Readiness::Unavailable),
        _ => return Err(ProbeError::UnexpectedStatus(status)),
    };
    if body.len() > BODY_LIMIT {
        return Err(ProbeError::BodyTooLarge);
    }
    if body.trim_ascii() != expected {
        return Err(ProbeError::InvalidBody);
    }
    Ok(state)
}

/// HTTP client bound to a single trusted endpoint at construction.
#[derive(Clone)]
pub struct ReadinessClient {
    endpoint: reqwest::Url,
    client: Client,
    deadline: Duration,
}

impl ReadinessClient {
    /// Use an endpoint from trusted deployment configuration.
    pub fn new(endpoint: &str, deadline: Duration) -> Result<Self, ProbeError> {
        if deadline.is_zero() {
            return Err(ProbeError::InvalidTimeout);
        }
        let url = reqwest::Url::parse(endpoint).map_err(|_| ProbeError::InvalidEndpoint)?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(ProbeError::InvalidEndpoint);
        }
        let client = Client::new()
            .configure_transport(|transport| transport.redirect(reqwest::redirect::Policy::none()));
        Ok(Self {
            endpoint: url,
            client,
            deadline,
        })
    }

    /// GET the configured endpoint within a Laravel application context.
    pub async fn check(&self) -> Result<Readiness, ProbeError> {
        if Context::current().is_none() {
            return Err(ProbeError::MissingContext);
        }
        tokio::time::timeout(self.deadline, self.check_response())
            .await
            .map_err(|_| ProbeError::Timeout)?
    }

    async fn check_response(&self) -> Result<Readiness, ProbeError> {
        let response = self
            .client
            .get(self.endpoint.as_str())
            .accept("text/plain")
            .stream()
            .await
            .map_err(|_| ProbeError::Transport)?;
        let status = response.status();
        if !matches!(status, StatusCode::OK | StatusCode::SERVICE_UNAVAILABLE) {
            return Err(ProbeError::UnexpectedStatus(status));
        }
        let mut chunks = response.chunks();
        let mut body = Vec::new();
        while let Some(chunk) = chunks.next().await {
            let chunk = chunk.map_err(|_| ProbeError::Transport)?;
            if chunk.len() > BODY_LIMIT - body.len() {
                return Err(ProbeError::BodyTooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        parse_readiness(status, &body)
    }
}
