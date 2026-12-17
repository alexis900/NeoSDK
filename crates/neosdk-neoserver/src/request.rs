//! Request builder, response wrapper and retry/error mapping.

use std::time::Duration;

use neosdk_core::{AuthenticationError, ConfigError, ProtocolError, SdkError};
use neosdk_http::{HttpMethod, HttpResponse, RetryPolicy};
use serde::Serialize;
use serde_json::Value;

use crate::client::NeoServerClient;
use crate::config::API_VERSION_HEADER;

const RESERVED_HEADERS: [&str; 18] = [
    "authorization",
    "proxy-authorization",
    "x-neoserver-api-version",
    "if-match",
    "if-none-match",
    "idempotency-key",
    "x-request-id",
    "accept",
    "host",
    "cookie",
    "set-cookie",
    "content-type",
    "content-length",
    "transfer-encoding",
    "connection",
    "proxy-connection",
    "user-agent",
    "upgrade",
];

/// Fluent request bound to a [`NeoServerClient`].
pub struct NeoServerRequest<'a> {
    pub(crate) client: &'a NeoServerClient,
    pub(crate) method: HttpMethod,
    pub(crate) path: String,
    pub(crate) query: Vec<(String, String)>,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) correlation_id: Option<String>,
    pub(crate) if_match: Option<String>,
    pub(crate) if_none_match: Option<String>,
    pub(crate) idempotency_key: Option<String>,
    pub(crate) idempotent: bool,
    pub(crate) body: Option<Value>,
    pub(crate) max_response_bytes: Option<usize>,
    pub(crate) timeout: Option<Duration>,
    pub(crate) retry: Option<RetryPolicy>,
}

impl<'a> NeoServerRequest<'a> {
    pub(crate) fn new(
        client: &'a NeoServerClient,
        method: HttpMethod,
        path: impl Into<String>,
    ) -> Self {
        Self {
            client,
            method,
            path: path.into(),
            query: Vec::new(),
            headers: Vec::new(),
            correlation_id: None,
            if_match: None,
            if_none_match: None,
            idempotency_key: None,
            idempotent: method.is_safe_to_retry(),
            body: None,
            max_response_bytes: None,
            timeout: None,
            retry: None,
        }
    }

    /// Appends a query parameter.
    #[must_use]
    pub fn query(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.query.push((key.into(), value.into()));
        self
    }

    /// Appends a query parameter when `value` is present.
    #[must_use]
    pub fn query_opt(mut self, key: &str, value: Option<impl Into<String>>) -> Self {
        if let Some(value) = value {
            self.query.push((key.to_owned(), value.into()));
        }
        self
    }

    /// Adds a non-reserved request header such as `traceparent`.
    #[must_use]
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Propagates a request correlation identifier as `X-Request-Id`.
    #[must_use]
    pub fn correlation_id(mut self, id: impl Into<String>) -> Self {
        self.correlation_id = Some(id.into());
        self
    }

    /// Sets the `If-Match` header using an ETag obtained from a previous response.
    #[must_use]
    pub fn if_match(mut self, etag: impl Into<String>) -> Self {
        self.if_match = Some(etag.into());
        self
    }

    /// Sets the `If-None-Match` header using an ETag obtained from a previous response.
    #[must_use]
    pub fn if_none_match(mut self, etag: impl Into<String>) -> Self {
        self.if_none_match = Some(etag.into());
        self
    }

    /// Adds an `Idempotency-Key` header and marks the request as safe to retry.
    #[must_use]
    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self.idempotent = true;
        self
    }

    /// Explicitly marks the request as idempotent for retry purposes.
    #[must_use]
    pub fn idempotent(mut self, idempotent: bool) -> Self {
        self.idempotent = idempotent;
        self
    }

    /// Sets a JSON request body.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Protocol`] if the value cannot be serialized.
    pub fn json<T: Serialize>(mut self, value: &T) -> Result<Self, SdkError> {
        self.body = Some(
            serde_json::to_value(value)
                .map_err(|_| SdkError::Protocol(ProtocolError::InvalidResponse))?,
        );
        Ok(self)
    }

    /// Overrides the maximum response size for this call.
    #[must_use]
    pub fn max_response_bytes(mut self, max: usize) -> Self {
        self.max_response_bytes = Some(max);
        self
    }

    /// Overrides the timeout for this call.
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Overrides the retry policy for this call.
    #[must_use]
    pub fn retry(mut self, policy: RetryPolicy) -> Self {
        self.retry = Some(policy);
        self
    }

    /// Executes the request.
    ///
    /// # Errors
    ///
    /// Returns configuration, authentication, transport, rate limit, protocol
    /// or structured API errors.
    pub async fn send(self) -> Result<NeoServerResponse, SdkError> {
        let config = self.client.config();
        validate_request_input(&self)?;
        let url = self.client.endpoint_url(&self.path, &self.query)?;
        let mut request = self.client.http().request(self.method, url);
        request = request
            .header(API_VERSION_HEADER, &config.api_version)
            .header("accept", "application/json");
        if let Some(id) = &self.correlation_id {
            request = request.correlation_id(id);
        }
        for (name, value) in &self.headers {
            request = request.header(name, value);
        }
        if let Some(etag) = &self.if_match {
            request = request.header("if-match", etag);
        }
        if let Some(etag) = &self.if_none_match {
            request = request.header("if-none-match", etag);
        }
        if let Some(key) = &self.idempotency_key {
            request = request.header("idempotency-key", key);
        }
        if let Some(body) = &self.body {
            request = request.json(body)?;
        }
        if let Some(max) = self.max_response_bytes {
            request = request.max_response_bytes(max);
        }
        if let Some(timeout) = self.timeout {
            request = request.timeout(timeout);
        }
        if let Some(policy) = self.retry {
            request = request.retry(policy);
        }
        if let Some(token) = self.client.bearer_token()? {
            request = request.bearer(&token);
        }
        let raw = request
            .idempotent(self.idempotent)
            .raw_status(true)
            .send()
            .await?;
        if let Some(version) = raw.header(API_VERSION_HEADER)
            && version != config.api_version
        {
            return Err(SdkError::Unsupported {
                capability: "api_version",
            });
        }
        let response = raw.error_for_status().map_err(map_error)?;
        Ok(NeoServerResponse { inner: response })
    }
}

/// Successful NeoServer response with ETag and correlation helpers.
pub struct NeoServerResponse {
    inner: HttpResponse,
}

impl std::fmt::Debug for NeoServerResponse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NeoServerResponse")
            .field("status", &self.inner.status())
            .field("body_len", &self.inner.body().len())
            .finish_non_exhaustive()
    }
}

impl NeoServerResponse {
    /// HTTP status code.
    #[must_use]
    pub const fn status(&self) -> u16 {
        self.inner.status()
    }

    /// Whether the status is 2xx.
    #[must_use]
    pub const fn is_success(&self) -> bool {
        self.inner.is_success()
    }

    /// Looks up a response header case-insensitively.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.inner.header(name)
    }

    /// Entity tag returned by the server, usable with [`NeoServerRequest::if_match`].
    #[must_use]
    pub fn etag(&self) -> Option<&str> {
        self.inner.header("etag")
    }

    /// Correlation identifier echoed by the server.
    #[must_use]
    pub fn request_id(&self) -> Option<&str> {
        self.inner.header("x-request-id")
    }

    /// Raw response body.
    #[must_use]
    pub fn body(&self) -> &[u8] {
        self.inner.body()
    }

    /// Deserializes the response body as JSON, accepting unknown fields.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Protocol`] when the body is not valid JSON.
    pub fn json<T: serde::de::DeserializeOwned>(&self) -> Result<T, SdkError> {
        self.inner.json()
    }
}

fn validate_request_input(request: &NeoServerRequest<'_>) -> Result<(), SdkError> {
    for (name, value) in &request.headers {
        validate_header(name, value, false)?;
        if RESERVED_HEADERS
            .iter()
            .any(|reserved| name.eq_ignore_ascii_case(reserved))
        {
            return Err(ConfigError::InvalidValue {
                field: "request.header",
                reason: "header is managed by the SDK",
            }
            .into());
        }
    }
    if let Some(id) = &request.correlation_id
        && (id.is_empty()
            || id.len() > 128
            || id.bytes().any(|byte| !(0x21..=0x7e).contains(&byte)))
    {
        return Err(ConfigError::InvalidValue {
            field: "request.correlation_id",
            reason: "must be a visible ASCII token of at most 128 bytes",
        }
        .into());
    }
    for (field, value) in [
        ("if_match", request.if_match.as_deref()),
        ("if_none_match", request.if_none_match.as_deref()),
    ] {
        if let Some(value) = value {
            validate_header(field, value, true)?;
        }
    }
    if let Some(key) = &request.idempotency_key
        && (key.is_empty()
            || key.len() > 255
            || key.bytes().any(|byte| !(0x21..=0x7e).contains(&byte)))
    {
        return Err(ConfigError::InvalidValue {
            field: "request.idempotency_key",
            reason: "must be a visible ASCII token of at most 255 bytes",
        }
        .into());
    }
    Ok(())
}

fn validate_header(name: &str, value: &str, allow_spaces: bool) -> Result<(), SdkError> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        || value.is_empty()
        || value.len() > 2048
        || value.bytes().any(|byte| byte.is_ascii_control())
        || (!allow_spaces && value.bytes().any(|byte| byte == b' '))
    {
        return Err(ConfigError::InvalidValue {
            field: "request.header",
            reason: "invalid header name or value",
        }
        .into());
    }
    Ok(())
}

fn map_error(error: SdkError) -> SdkError {
    match error {
        SdkError::Api(problem) if problem.status == 401 => {
            SdkError::Authentication(AuthenticationError::TokenRejected(401))
        }
        other => other,
    }
}
