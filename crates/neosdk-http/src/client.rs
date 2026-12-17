//! Reqwest-backed HTTP client implementation.

use std::time::Duration;

use neosdk_core::{ConfigError, ProblemDetails, SdkError, TransportError, TransportErrorKind};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, RETRY_AFTER};
use reqwest::{Certificate, Method, StatusCode};

use crate::config::{HARD_MAX_RESPONSE_BYTES, HttpClientConfig, HttpMethod, RetryPolicy};
use crate::request::{HttpRequest, HttpResponse, RequestAuth, RequestBody};

/// HTTP client with strict TLS, response limits and sanitized errors.
#[derive(Clone)]
pub struct HttpClient {
    client: reqwest::Client,
    max_response_bytes: usize,
    allow_loopback_http: bool,
    retry: RetryPolicy,
    timeout: Duration,
}

impl std::fmt::Debug for HttpClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HttpClient")
            .field("max_response_bytes", &self.max_response_bytes)
            .field("allow_loopback_http", &self.allow_loopback_http)
            .finish_non_exhaustive()
    }
}

impl HttpClient {
    /// Builds the client with strict TLS verification and no redirects.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Configuration`] when configuration or CA PEM is invalid.
    pub fn new(config: HttpClientConfig) -> Result<Self, SdkError> {
        config.validate()?;
        let user_agent = config.user_agent()?;
        let mut builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(config.timeout)
            .connect_timeout(config.connect_timeout)
            .user_agent(user_agent);
        if let Some(pem) = config.additional_root_ca_pem.as_deref() {
            let text = std::str::from_utf8(pem).map_err(|_| ConfigError::InvalidValue {
                field: "http.additional_root_ca_pem",
                reason: "invalid PEM root certificate",
            })?;
            if !text.contains("-----BEGIN CERTIFICATE-----")
                || !text.contains("-----END CERTIFICATE-----")
            {
                return Err(ConfigError::InvalidValue {
                    field: "http.additional_root_ca_pem",
                    reason: "invalid PEM root certificate",
                }
                .into());
            }
            let certificate =
                Certificate::from_pem(pem).map_err(|_| ConfigError::InvalidValue {
                    field: "http.additional_root_ca_pem",
                    reason: "invalid PEM root certificate",
                })?;
            builder = builder.add_root_certificate(certificate);
        }
        let client = builder
            .build()
            .map_err(|_| SdkError::Transport(TransportError::new(TransportErrorKind::Other)))?;
        Ok(Self {
            client,
            max_response_bytes: config.max_response_bytes,
            allow_loopback_http: config.allow_loopback_http,
            retry: config.retry,
            timeout: config.timeout,
        })
    }

    /// Starts a request for `method` and `url`.
    #[must_use]
    pub fn request<'a>(&'a self, method: HttpMethod, url: url::Url) -> HttpRequest<'a> {
        HttpRequest::new(self, method, url)
    }

    /// Starts a request after parsing `url`.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Configuration`] when the URL is invalid.
    pub fn request_url<'a>(
        &'a self,
        method: HttpMethod,
        url: &str,
    ) -> Result<HttpRequest<'a>, SdkError> {
        let url = url::Url::parse(url).map_err(|_| ConfigError::InvalidUrl { field: "url" })?;
        Ok(self.request(method, url))
    }

    pub(crate) async fn send(&self, request: HttpRequest<'_>) -> Result<HttpResponse, SdkError> {
        crate::validate_request_url(&request.url, self.allow_loopback_http)?;
        let max_bytes = validate_limit(
            request
                .max_response_bytes
                .unwrap_or(self.max_response_bytes),
        )?;
        let timeout = request.timeout.unwrap_or(self.timeout);
        if timeout.is_zero() || timeout > Duration::from_secs(300) {
            return Err(ConfigError::InvalidValue {
                field: "http.timeout",
                reason: "must be between 1ms and 300s",
            }
            .into());
        }
        let retry = request.retry.clone().unwrap_or_else(|| self.retry.clone());
        retry.validate()?;
        validate_headers(&request.headers)?;
        let explicitly_idempotent = request.idempotent;

        let mut attempt = 0_u32;
        loop {
            let result = self.send_once(&request, max_bytes, timeout).await;
            match result {
                Ok(raw) => {
                    let status = raw.status;
                    if retry.should_retry_with(
                        request.method,
                        attempt,
                        Some(status),
                        false,
                        explicitly_idempotent,
                    ) {
                        let retry_after = parse_retry_after(&raw.headers);
                        tokio::time::sleep(retry.delay(attempt, retry_after)).await;
                        attempt += 1;
                        continue;
                    }
                    return map_raw_response(raw);
                }
                Err(error) => {
                    let retryable = matches!(error, RawError::Transport(ref t) if t.is_retryable());
                    if retry.should_retry_with(
                        request.method,
                        attempt,
                        None,
                        retryable,
                        explicitly_idempotent,
                    ) {
                        tokio::time::sleep(retry.delay(attempt, None)).await;
                        attempt += 1;
                        continue;
                    }
                    return Err(raw_error_to_sdk(error));
                }
            }
        }
    }

    async fn send_once(
        &self,
        request: &HttpRequest<'_>,
        max_bytes: usize,
        timeout: Duration,
    ) -> Result<RawResponse, RawError> {
        let method = match request.method {
            HttpMethod::Get => Method::GET,
            HttpMethod::Head => Method::HEAD,
            HttpMethod::Post => Method::POST,
            HttpMethod::Put => Method::PUT,
            HttpMethod::Patch => Method::PATCH,
            HttpMethod::Delete => Method::DELETE,
        };
        let mut builder = self
            .client
            .request(method, request.url.clone())
            .timeout(timeout);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        builder = match &request.auth {
            RequestAuth::None => builder,
            RequestAuth::Bearer(token) => builder.bearer_auth(token.expose_secret()),
            RequestAuth::Basic { username, password } => {
                builder.basic_auth(username, Some(password.expose_secret()))
            }
        };
        builder = match &request.body {
            None => builder,
            Some(RequestBody::Form(fields)) => builder.form(fields),
            Some(RequestBody::Json(bytes)) => builder
                .header(CONTENT_TYPE, "application/json")
                .body(bytes.clone()),
        };
        let mut response = builder.send().await.map_err(map_reqwest_error)?;
        let status = response.status().as_u16();
        let headers = collect_headers(&response);
        if let Some(length) = response.content_length()
            && length > max_bytes as u64
        {
            return Err(RawError::Transport(TransportError::new(
                TransportErrorKind::ResponseTooLarge,
            )));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(map_reqwest_error)? {
            if body.len().saturating_add(chunk.len()) > max_bytes {
                return Err(RawError::Transport(TransportError::new(
                    TransportErrorKind::ResponseTooLarge,
                )));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(RawResponse {
            status,
            headers,
            body,
        })
    }
}

struct RawResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

enum RawError {
    Transport(TransportError),
}

fn validate_limit(limit: usize) -> Result<usize, SdkError> {
    if limit == 0 || limit > HARD_MAX_RESPONSE_BYTES {
        return Err(ConfigError::InvalidValue {
            field: "http.max_response_bytes",
            reason: "must be between 1 byte and 16 MiB",
        }
        .into());
    }
    Ok(limit)
}

fn validate_headers(headers: &[(String, String)]) -> Result<(), SdkError> {
    for (name, value) in headers {
        if name.is_empty()
            || value.bytes().any(|byte| byte == b'\r' || byte == b'\n')
            || name.eq_ignore_ascii_case(AUTHORIZATION.as_str())
        {
            return Err(ConfigError::InvalidValue {
                field: "http.header",
                reason: "invalid header name/value or use bearer/basic helper",
            }
            .into());
        }
    }
    Ok(())
}

fn collect_headers(response: &reqwest::Response) -> Vec<(String, String)> {
    response
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_ascii_lowercase(), value.to_owned()))
        })
        .collect()
}

fn parse_retry_after(headers: &[(String, String)]) -> Option<Duration> {
    headers
        .iter()
        .find(|(name, _)| name == RETRY_AFTER.as_str())
        .and_then(|(_, value)| value.trim().parse::<u64>().ok())
        .map(Duration::from_secs)
}

fn map_reqwest_error(error: reqwest::Error) -> RawError {
    let kind = if error.is_timeout() {
        TransportErrorKind::Timeout
    } else if error.is_connect() {
        TransportErrorKind::Connect
    } else if error.is_redirect() {
        TransportErrorKind::Protocol
    } else if error.is_builder() {
        TransportErrorKind::InvalidUrl
    } else {
        TransportErrorKind::Other
    };
    RawError::Transport(TransportError::new(kind))
}

fn raw_error_to_sdk(error: RawError) -> SdkError {
    match error {
        RawError::Transport(transport) => SdkError::Transport(transport),
    }
}

fn map_raw_response(raw: RawResponse) -> Result<HttpResponse, SdkError> {
    if (300..400).contains(&raw.status) {
        return Err(SdkError::Transport(TransportError::new(
            TransportErrorKind::Protocol,
        )));
    }
    if raw.status == 429 {
        let retry_after = parse_retry_after(&raw.headers);
        return Err(SdkError::RateLimited { retry_after });
    }
    if raw.status >= 400 {
        let content_type = raw
            .headers
            .iter()
            .find(|(name, _)| name == "content-type")
            .map(|(_, value)| value.as_str())
            .unwrap_or("");
        if content_type.starts_with("application/problem+json")
            && let Ok(problem) = serde_json::from_slice::<ProblemDetails>(&raw.body)
        {
            return Err(problem.into());
        }
        let title = StatusCode::from_u16(raw.status)
            .ok()
            .and_then(|status| status.canonical_reason())
            .unwrap_or("HTTP error");
        return Err(ProblemDetails::from_status(raw.status, title).into());
    }
    Ok(HttpResponse::new(raw.status, raw.headers, raw.body))
}
