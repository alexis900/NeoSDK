//! Request builder and response wrapper without exposing `reqwest` types.

use std::time::Duration;

use neosdk_core::{ProtocolError, SdkError, SecretString};

use crate::client::HttpClient;
use crate::config::{HttpMethod, RetryPolicy};

pub(crate) enum RequestBody {
    Form(Vec<(String, String)>),
    Json(Vec<u8>),
}

pub(crate) enum RequestAuth {
    None,
    Bearer(SecretString),
    Basic {
        username: String,
        password: SecretString,
    },
}

/// Fluent HTTP request bound to an [`HttpClient`].
pub struct HttpRequest<'a> {
    pub(crate) client: &'a HttpClient,
    pub(crate) method: HttpMethod,
    pub(crate) url: url::Url,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) auth: RequestAuth,
    pub(crate) body: Option<RequestBody>,
    pub(crate) max_response_bytes: Option<usize>,
    pub(crate) timeout: Option<Duration>,
    pub(crate) retry: Option<RetryPolicy>,
    pub(crate) idempotent: bool,
    pub(crate) raw_status: bool,
}

impl<'a> HttpRequest<'a> {
    pub(crate) fn new(client: &'a HttpClient, method: HttpMethod, url: url::Url) -> Self {
        Self {
            client,
            method,
            url,
            headers: Vec::new(),
            auth: RequestAuth::None,
            body: None,
            max_response_bytes: None,
            timeout: None,
            retry: None,
            idempotent: false,
            raw_status: false,
        }
    }

    /// Adds a header. Values are validated when the request is sent.
    #[must_use]
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    /// Sends an `Authorization: Bearer` header.
    #[must_use]
    pub fn bearer(self, token: &SecretString) -> Self {
        let mut request = self;
        request.auth = RequestAuth::Bearer(token.clone());
        request
    }

    /// Sends HTTP Basic authentication with `username:password`.
    #[must_use]
    pub fn basic_auth(self, username: &str, password: &SecretString) -> Self {
        let mut request = self;
        request.auth = RequestAuth::Basic {
            username: username.to_owned(),
            password: password.clone(),
        };
        request
    }

    /// Sends an `X-Request-Id` correlation header.
    #[must_use]
    pub fn correlation_id(self, id: &str) -> Self {
        self.header("x-request-id", id)
    }

    /// Sets a URL-encoded form body.
    #[must_use]
    pub fn form(mut self, fields: Vec<(String, String)>) -> Self {
        self.body = Some(RequestBody::Form(fields));
        self
    }

    /// Sets a JSON body.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Protocol`] if the value cannot be serialized.
    pub fn json<T: serde::Serialize>(mut self, value: &T) -> Result<Self, SdkError> {
        let bytes = serde_json::to_vec(value)
            .map_err(|_| SdkError::Protocol(ProtocolError::InvalidResponse))?;
        self.body = Some(RequestBody::Json(bytes));
        Ok(self)
    }

    /// Overrides the maximum response body size for this request.
    #[must_use]
    pub fn max_response_bytes(mut self, max: usize) -> Self {
        self.max_response_bytes = Some(max);
        self
    }

    /// Overrides the timeout for this request.
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Overrides the retry policy for this request.
    #[must_use]
    pub fn retry(mut self, policy: RetryPolicy) -> Self {
        self.retry = Some(policy);
        self
    }

    /// Marks the request as explicitly idempotent, allowing bounded retries
    /// even when the HTTP method is not GET/HEAD (for example POST with an
    /// `Idempotency-Key`). The caller is responsible for the semantics.
    #[must_use]
    pub fn idempotent(mut self, idempotent: bool) -> Self {
        self.idempotent = idempotent;
        self
    }

    /// Returns non-success HTTP responses as `Ok(HttpResponse)` instead of
    /// mapping them to [`SdkError`].
    ///
    /// Call [`HttpResponse::error_for_status`] to apply the standard status
    /// mapping after inspecting response headers.
    #[must_use]
    pub fn raw_status(mut self, raw: bool) -> Self {
        self.raw_status = raw;
        self
    }

    /// Executes the request with size limits, error mapping and bounded retries.
    ///
    /// # Errors
    ///
    /// Returns a typed [`SdkError`] for configuration, transport, rate limit or
    /// structured API errors.
    pub async fn send(self) -> Result<HttpResponse, SdkError> {
        self.client.send(self).await
    }
}

/// Completed HTTP response with bounded body.
pub struct HttpResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl std::fmt::Debug for HttpResponse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HttpResponse")
            .field("status", &self.status)
            .field("body_len", &self.body.len())
            .finish_non_exhaustive()
    }
}

impl HttpResponse {
    pub(crate) fn new(status: u16, headers: Vec<(String, String)>, body: Vec<u8>) -> Self {
        Self {
            status,
            headers,
            body,
        }
    }

    /// HTTP status code.
    #[must_use]
    pub const fn status(&self) -> u16 {
        self.status
    }

    /// Whether the status is 2xx.
    #[must_use]
    pub const fn is_success(&self) -> bool {
        self.status >= 200 && self.status < 300
    }

    /// Looks up a header value case-insensitively.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == &name.to_ascii_lowercase())
            .map(|(_, value)| value.as_str())
    }

    /// Raw response body.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// Consumes the response and returns the raw body.
    #[must_use]
    pub fn into_body(self) -> Vec<u8> {
        self.body
    }

    /// Maps this response to an error when its HTTP status is non-success or a
    /// redirect, applying `problem+json` parsing and rate-limit handling.
    ///
    /// # Errors
    ///
    /// Returns the same typed errors as [`HttpRequest::send`].
    pub fn error_for_status(self) -> Result<Self, SdkError> {
        crate::client::map_response(self.status, self.headers, self.body)
    }

    /// Deserializes the body as JSON.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Protocol`] when the body is not valid JSON.
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T, SdkError> {
        serde_json::from_slice(&self.body)
            .map_err(|_| SdkError::Protocol(ProtocolError::InvalidResponse))
    }
}
