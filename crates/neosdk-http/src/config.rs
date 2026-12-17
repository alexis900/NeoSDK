//! HTTP client configuration, methods and retry policy.

use std::net::IpAddr;
use std::time::Duration;

use neosdk_core::{ConfigError, user_agent};
use rand::Rng as _;
use url::{Host, Url};

/// Default maximum response body size (1 MiB).
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 1024 * 1024;
/// Hard upper bound accepted for `max_response_bytes` (16 MiB).
pub const HARD_MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// HTTP client configuration with secure defaults.
#[derive(Debug, Clone)]
pub struct HttpClientConfig {
    /// Global request timeout.
    pub timeout: Duration,
    /// TCP/TLS connection timeout.
    pub connect_timeout: Duration,
    /// Maximum accepted response body size.
    pub max_response_bytes: usize,
    /// Optional additional PEM root certificate (for an internal CA).
    pub additional_root_ca_pem: Option<Vec<u8>>,
    /// Product token included in `User-Agent`.
    pub user_agent_product: String,
    /// Allow loopback HTTP in explicit development/native configurations.
    pub allow_loopback_http: bool,
    /// Retry policy for safe idempotent requests.
    pub retry: RetryPolicy,
}

impl Default for HttpClientConfig {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(3),
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            additional_root_ca_pem: None,
            user_agent_product: "neosdk".to_owned(),
            allow_loopback_http: false,
            retry: RetryPolicy::default(),
        }
    }
}

impl HttpClientConfig {
    /// Validates timeouts, sizes, user agent and CA configuration.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when a value is outside safe bounds.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.timeout.is_zero() || self.timeout > Duration::from_secs(300) {
            return Err(ConfigError::InvalidValue {
                field: "http.timeout",
                reason: "must be between 1ms and 300s",
            });
        }
        if self.connect_timeout.is_zero() || self.connect_timeout > self.timeout {
            return Err(ConfigError::InvalidValue {
                field: "http.connect_timeout",
                reason: "must be positive and not exceed timeout",
            });
        }
        if self.max_response_bytes == 0 || self.max_response_bytes > HARD_MAX_RESPONSE_BYTES {
            return Err(ConfigError::InvalidValue {
                field: "http.max_response_bytes",
                reason: "must be between 1 byte and 16 MiB",
            });
        }
        if let Some(pem) = self.additional_root_ca_pem.as_deref() {
            validate_ca_pem(pem)?;
        }
        user_agent(&self.user_agent_product)?;
        self.retry.validate()?;
        Ok(())
    }

    pub(crate) fn user_agent(&self) -> Result<String, ConfigError> {
        user_agent(&self.user_agent_product)
    }
}

/// HTTP methods supported by the generic client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    /// GET.
    Get,
    /// HEAD.
    Head,
    /// POST.
    Post,
    /// PUT.
    Put,
    /// PATCH.
    Patch,
    /// DELETE.
    Delete,
}

impl HttpMethod {
    /// String representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }

    /// Whether the method is safe to retry automatically by default.
    #[must_use]
    pub const fn is_safe_to_retry(self) -> bool {
        matches!(self, Self::Get | Self::Head)
    }
}

/// Bounded retry policy with exponential backoff and jitter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Maximum number of retries after the initial attempt.
    pub max_retries: u32,
    /// Base backoff delay.
    pub base_delay: Duration,
    /// Maximum backoff delay.
    pub max_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_retries: 2,
            base_delay: Duration::from_millis(200),
            max_delay: Duration::from_secs(5),
        }
    }
}

impl RetryPolicy {
    /// Policy that never retries.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            max_retries: 0,
            base_delay: Duration::ZERO,
            max_delay: Duration::ZERO,
        }
    }

    /// Validates delay bounds.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when retries exceed the hard limit or delays are
    /// inconsistent.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.max_retries > 5 {
            return Err(ConfigError::InvalidValue {
                field: "http.retry.max_retries",
                reason: "must not exceed 5",
            });
        }
        if self.max_retries > 0
            && (self.base_delay.is_zero()
                || self.max_delay < self.base_delay
                || self.max_delay > Duration::from_secs(MAX_RETRY_AFTER_SECONDS))
        {
            return Err(ConfigError::InvalidValue {
                field: "http.retry.delay",
                reason: "base delay must be positive and delays at most 60s",
            });
        }
        Ok(())
    }

    /// Decides whether to retry an attempt.
    ///
    /// `attempt` is the number of retries already scheduled (0 for the first
    /// retry decision). Only safe methods are retried automatically.
    #[must_use]
    pub fn should_retry(
        &self,
        method: HttpMethod,
        attempt: u32,
        status: Option<u16>,
        transport_retryable: bool,
    ) -> bool {
        self.should_retry_with(method, attempt, status, transport_retryable, false)
    }

    /// Decides whether to retry an attempt, optionally allowing an explicitly
    /// idempotent mutation (for example POST with `Idempotency-Key`).
    #[must_use]
    pub fn should_retry_with(
        &self,
        method: HttpMethod,
        attempt: u32,
        status: Option<u16>,
        transport_retryable: bool,
        explicitly_idempotent: bool,
    ) -> bool {
        if attempt >= self.max_retries || (!method.is_safe_to_retry() && !explicitly_idempotent) {
            return false;
        }
        if let Some(status) = status {
            matches!(status, 408 | 429 | 500 | 502 | 503 | 504)
        } else {
            transport_retryable
        }
    }

    /// Computes backoff delay for a retry attempt.
    #[must_use]
    pub fn delay(&self, attempt: u32, retry_after: Option<Duration>) -> Duration {
        if let Some(retry_after) = retry_after {
            return retry_after.min(Duration::from_secs(MAX_RETRY_AFTER_SECONDS));
        }
        if self.base_delay.is_zero() {
            return Duration::ZERO;
        }
        let multiplier = 1_u32.checked_shl(attempt.min(8)).unwrap_or(256);
        let base = self
            .base_delay
            .saturating_mul(multiplier)
            .min(self.max_delay);
        let jitter_cap_ms = u64::try_from(base.as_millis()).unwrap_or(u64::MAX) / 4;
        let jitter_ms = if jitter_cap_ms == 0 {
            0
        } else {
            rand::thread_rng().gen_range(0..=jitter_cap_ms)
        };
        base.saturating_sub(Duration::from_millis(jitter_ms))
    }
}

pub(crate) const MAX_RETRY_AFTER_SECONDS: u64 = 60;

fn validate_ca_pem(pem: &[u8]) -> Result<(), ConfigError> {
    let certificates =
        reqwest::Certificate::from_pem_bundle(pem).map_err(|_| ConfigError::InvalidValue {
            field: "http.additional_root_ca_pem",
            reason: "invalid PEM root certificate",
        })?;
    if certificates.is_empty() {
        return Err(ConfigError::InvalidValue {
            field: "http.additional_root_ca_pem",
            reason: "invalid PEM root certificate",
        });
    }
    Ok(())
}

pub(crate) fn is_loopback_host(host: Option<Host<&str>>) -> bool {
    match host {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(address)) => IpAddr::V4(address).is_loopback(),
        Some(Host::Ipv6(address)) => IpAddr::V6(address).is_loopback(),
        None => false,
    }
}

pub(crate) fn validate_url(url: &Url, allow_loopback_http: bool) -> Result<(), ConfigError> {
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ConfigError::InvalidValue {
            field: "url",
            reason: "must not contain credentials",
        });
    }
    match url.scheme() {
        "https" => Ok(()),
        "http" if allow_loopback_http && is_loopback_host(url.host()) => Ok(()),
        "http" => Err(ConfigError::InvalidValue {
            field: "url",
            reason: "must use https except for explicit loopback development",
        }),
        _ => Err(ConfigError::InvalidValue {
            field: "url",
            reason: "must use https",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::{HttpClientConfig, HttpMethod, RetryPolicy};

    #[test]
    fn default_config_is_valid_and_safe() {
        let config = HttpClientConfig::default();
        config.validate().expect("valid default");
        assert!(!config.allow_loopback_http);
        assert_eq!(config.retry.max_retries, 2);
    }

    #[test]
    fn invalid_configuration_is_rejected() {
        let zero_timeout = HttpClientConfig {
            timeout: std::time::Duration::ZERO,
            ..HttpClientConfig::default()
        };
        assert!(zero_timeout.validate().is_err());
        let zero_limit = HttpClientConfig {
            max_response_bytes: 0,
            ..HttpClientConfig::default()
        };
        assert!(zero_limit.validate().is_err());
        let bad_user_agent = HttpClientConfig {
            user_agent_product: "bad\r\n".to_owned(),
            ..HttpClientConfig::default()
        };
        assert!(bad_user_agent.validate().is_err());
        let malformed_ca = HttpClientConfig {
            additional_root_ca_pem: Some(
                b"-----BEGIN CERTIFICATE-----\nnot-base64!!!\n-----END CERTIFICATE-----".to_vec(),
            ),
            ..HttpClientConfig::default()
        };
        assert!(malformed_ca.validate().is_err());
        let excessive_delay = RetryPolicy {
            max_retries: 1,
            base_delay: std::time::Duration::from_secs(120),
            max_delay: std::time::Duration::from_secs(120),
        };
        assert!(excessive_delay.validate().is_err());
    }

    #[test]
    fn retry_delay_is_bounded_and_jittered() {
        let policy = RetryPolicy {
            max_retries: 2,
            base_delay: std::time::Duration::from_millis(5),
            max_delay: std::time::Duration::from_millis(5),
        };
        let mut delays = std::collections::BTreeSet::new();
        for _ in 0..100 {
            let delay = policy.delay(2, None);
            assert!(delay <= policy.max_delay);
            delays.insert(delay);
        }
        assert!(delays.len() > 1);
        assert_eq!(
            policy.delay(0, Some(std::time::Duration::from_secs(3600))),
            std::time::Duration::from_secs(60)
        );
    }

    #[test]
    fn retries_only_safe_methods_and_transient_statuses() {
        let policy = RetryPolicy::default();
        assert!(policy.should_retry(HttpMethod::Get, 0, Some(503), false));
        assert!(policy.should_retry(HttpMethod::Head, 1, None, true));
        assert!(!policy.should_retry(HttpMethod::Post, 0, Some(503), true));
        assert!(!policy.should_retry(HttpMethod::Get, 0, Some(400), false));
        assert!(!policy.should_retry(HttpMethod::Get, 2, Some(503), false));
    }
}
