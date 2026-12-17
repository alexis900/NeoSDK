//! Reqwest-backed HTTP client implementation.

use std::error::Error as _;
use std::time::{Duration, Instant, SystemTime};

use neosdk_core::{ConfigError, ProblemDetails, SdkError, TransportError, TransportErrorKind};
use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderName, HeaderValue, RETRY_AFTER};
use reqwest::{Certificate, Method, StatusCode};

use crate::config::{
    HARD_MAX_RESPONSE_BYTES, HttpClientConfig, HttpMethod, MAX_RETRY_AFTER_SECONDS, RetryPolicy,
};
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
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(config.timeout)
            .connect_timeout(config.connect_timeout)
            .user_agent(user_agent);
        let mut has_custom_ca = false;
        if let Some(pem) = config.additional_root_ca_pem.as_deref() {
            let certificates =
                Certificate::from_pem_bundle(pem).map_err(|_| ConfigError::InvalidValue {
                    field: "http.additional_root_ca_pem",
                    reason: "invalid PEM root certificate",
                })?;
            if certificates.is_empty() {
                return Err(ConfigError::InvalidValue {
                    field: "http.additional_root_ca_pem",
                    reason: "invalid PEM root certificate",
                }
                .into());
            }
            for certificate in certificates {
                builder = builder.add_root_certificate(certificate);
            }
            has_custom_ca = true;
        }
        let client = builder.build().map_err(|_| {
            if has_custom_ca {
                SdkError::Configuration(ConfigError::InvalidValue {
                    field: "http.additional_root_ca_pem",
                    reason: "invalid PEM root certificate",
                })
            } else {
                SdkError::Transport(TransportError::new(TransportErrorKind::Other))
            }
        })?;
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
        validate_auth(&request.auth)?;
        let explicitly_idempotent = request.idempotent;
        let deadline = Instant::now() + timeout;

        let mut attempt = 0_u32;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(timeout_error());
            }
            let result = self.send_once(&request, max_bytes, remaining).await;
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
                        if retry_after.is_some_and(|delay| {
                            delay > Duration::from_secs(MAX_RETRY_AFTER_SECONDS)
                        }) {
                            return finalize_response(raw, request.raw_status);
                        }
                        let delay = retry.delay(attempt, retry_after);
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        if delay >= remaining {
                            return Err(timeout_error());
                        }
                        tokio::time::sleep(delay).await;
                        attempt += 1;
                        continue;
                    }
                    return finalize_response(raw, request.raw_status);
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
                        let delay = retry.delay(attempt, None);
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        if delay >= remaining {
                            return Err(timeout_error());
                        }
                        tokio::time::sleep(delay).await;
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

fn timeout_error() -> SdkError {
    SdkError::Transport(TransportError::new(TransportErrorKind::Timeout))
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
        if name.eq_ignore_ascii_case(AUTHORIZATION.as_str())
            || HeaderName::from_bytes(name.as_bytes()).is_err()
            || HeaderValue::from_str(value).is_err()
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

fn validate_auth(auth: &RequestAuth) -> Result<(), SdkError> {
    match auth {
        RequestAuth::Bearer(token) => {
            let value = token.expose_secret();
            if value.is_empty()
                || value.len() > 16 * 1024
                || value.bytes().any(|byte| !(0x21..=0x7e).contains(&byte))
                || HeaderValue::from_str(&format!("Bearer {value}")).is_err()
            {
                return Err(ConfigError::InvalidValue {
                    field: "http.auth",
                    reason: "invalid bearer token",
                }
                .into());
            }
        }
        RequestAuth::Basic { username, password } => {
            if username.is_empty()
                || username.len() > 256
                || username
                    .bytes()
                    .any(|byte| byte == b':' || byte.is_ascii_control() || byte == b' ')
                || password.expose_secret().len() > 4096
            {
                return Err(ConfigError::InvalidValue {
                    field: "http.auth",
                    reason: "invalid basic credentials",
                }
                .into());
            }
        }
        RequestAuth::None => {}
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
    let value = headers
        .iter()
        .find(|(name, _)| name == RETRY_AFTER.as_str())
        .map(|(_, value)| value.trim())?;
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    httpdate::parse_http_date(value).ok().map(|when| {
        when.duration_since(SystemTime::now())
            .unwrap_or(Duration::ZERO)
    })
}

fn cap_retry_after(delay: Option<Duration>) -> Option<Duration> {
    delay.map(|delay| delay.min(Duration::from_secs(MAX_RETRY_AFTER_SECONDS)))
}

fn is_tls_error(error: &reqwest::Error) -> bool {
    error
        .source()
        .is_some_and(|source| error_chain_contains_rustls(source, 0))
}

fn error_chain_contains_rustls(error: &(dyn std::error::Error + 'static), depth: u8) -> bool {
    if depth > 16 {
        return false;
    }
    if error.downcast_ref::<rustls::Error>().is_some() {
        return true;
    }
    if let Some(io_error) = error.downcast_ref::<std::io::Error>()
        && let Some(inner) = io_error.get_ref()
        && error_chain_contains_rustls(inner, depth + 1)
    {
        return true;
    }
    error
        .source()
        .is_some_and(|source| error_chain_contains_rustls(source, depth + 1))
}

fn map_reqwest_error(error: reqwest::Error) -> RawError {
    let kind = if error.is_timeout() {
        TransportErrorKind::Timeout
    } else if is_tls_error(&error) {
        TransportErrorKind::Tls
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

fn finalize_response(raw: RawResponse, raw_status: bool) -> Result<HttpResponse, SdkError> {
    if raw_status {
        Ok(HttpResponse::new(raw.status, raw.headers, raw.body))
    } else {
        map_response(raw.status, raw.headers, raw.body)
    }
}

pub(crate) fn map_response(
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
) -> Result<HttpResponse, SdkError> {
    if (300..400).contains(&status) && status != 304 {
        return Err(SdkError::Transport(TransportError::new(
            TransportErrorKind::Protocol,
        )));
    }
    if status == 429 {
        let retry_after = cap_retry_after(parse_retry_after(&headers));
        return Err(SdkError::RateLimited { retry_after });
    }
    if status >= 400 {
        let content_type = headers
            .iter()
            .find(|(name, _)| name == "content-type")
            .map(|(_, value)| value.as_str())
            .unwrap_or("");
        let is_problem = content_type.split(';').next().is_some_and(|media| {
            media
                .trim()
                .eq_ignore_ascii_case("application/problem+json")
        });
        if is_problem && let Ok(mut problem) = serde_json::from_slice::<ProblemDetails>(&body) {
            problem.status = status;
            if problem.title.is_empty() {
                problem.title = StatusCode::from_u16(status)
                    .ok()
                    .and_then(|code| code.canonical_reason())
                    .unwrap_or("HTTP error")
                    .to_owned();
            }
            return Err(problem.into());
        }
        let title = StatusCode::from_u16(status)
            .ok()
            .and_then(|code| code.canonical_reason())
            .unwrap_or("HTTP error");
        return Err(ProblemDetails::from_status(status, title).into());
    }
    Ok(HttpResponse::new(status, headers, body))
}
