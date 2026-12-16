//! Secure HTTP client, retry policy and RFC 9457 error handling.

mod client;
mod config;
mod request;

pub use client::HttpClient;
pub use config::{HttpClientConfig, HttpMethod, RetryPolicy};
pub use request::{HttpRequest, HttpResponse};

pub(crate) fn validate_request_url(
    url: &url::Url,
    allow_loopback_http: bool,
) -> Result<(), neosdk_core::ConfigError> {
    crate::config::validate_url(url, allow_loopback_http)
}
