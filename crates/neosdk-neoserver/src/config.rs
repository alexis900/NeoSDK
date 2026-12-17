//! Configuration and delegated bearer-token plumbing for NeoServer.

use std::fmt;
use std::sync::Arc;

use neosdk_core::{ConfigError, SecretString, parse_base_url};
use neosdk_http::HttpClientConfig;

/// Header carrying the NeoServer API contract version.
pub const API_VERSION_HEADER: &str = "x-neoserver-api-version";
/// Default and currently supported API contract version.
pub const DEFAULT_API_VERSION: &str = "v1";
/// Contract versions implemented by this SDK release.
pub const SUPPORTED_API_VERSIONS: &[&str] = &[DEFAULT_API_VERSION];
/// Default maximum page size accepted by [`crate::PageRequest`].
pub const DEFAULT_MAX_PAGE_SIZE: u32 = 100;
/// Hard upper bound for the configured page size.
pub const MAX_MAX_PAGE_SIZE: u32 = 1000;
/// Default maximum response body size for NeoServer calls (2 MiB).
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

/// Source of a delegated bearer token supplied by the host.
///
/// The SDK calls [`BearerTokenSource::token`] for each request and never
/// stores, logs or persists the returned secret.
pub trait BearerTokenSource: Send + Sync {
    /// Returns the current token, or `None` when no session is available.
    fn token(&self) -> Option<SecretString>;
}

/// Authentication source for NeoServer requests.
#[derive(Clone, Default)]
pub enum AuthSource {
    /// Anonymous requests (only endpoints explicitly allowing it).
    #[default]
    None,
    /// Delegated bearer token from the host.
    Bearer(Arc<dyn BearerTokenSource>),
}

impl fmt::Debug for AuthSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("None"),
            Self::Bearer(_) => formatter.write_str("Bearer(<redacted>)"),
        }
    }
}

/// NeoServer client configuration.
#[derive(Debug, Clone)]
pub struct NeoServerConfig {
    /// Base URL of the NeoServer API (for example `https://server.home.arpa/api`).
    pub base_url: String,
    /// API contract version negotiated with the server.
    pub api_version: String,
    /// Underlying HTTP client options (TLS, CA, timeouts, limits, retries).
    pub http: HttpClientConfig,
    /// Optional delegated bearer authentication.
    pub auth: AuthSource,
    /// Maximum page size accepted by [`crate::PageRequest`].
    pub max_page_size: u32,
}

impl NeoServerConfig {
    /// Builds a configuration with secure defaults.
    #[must_use]
    pub fn new(base_url: impl Into<String>) -> Self {
        let http = HttpClientConfig {
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            ..HttpClientConfig::default()
        };
        Self {
            base_url: base_url.into(),
            api_version: DEFAULT_API_VERSION.to_owned(),
            http,
            auth: AuthSource::None,
            max_page_size: DEFAULT_MAX_PAGE_SIZE,
        }
    }

    /// Replaces the HTTP client options.
    #[must_use]
    pub fn with_http(mut self, http: HttpClientConfig) -> Self {
        self.http = http;
        self
    }

    /// Selects the API contract version to request.
    #[must_use]
    pub fn with_api_version(mut self, api_version: impl Into<String>) -> Self {
        self.api_version = api_version.into();
        self
    }

    /// Sets the delegated bearer-token source.
    #[must_use]
    pub fn with_bearer(mut self, source: Arc<dyn BearerTokenSource>) -> Self {
        self.auth = AuthSource::Bearer(source);
        self
    }

    /// Sets the maximum accepted page size.
    #[must_use]
    pub fn with_max_page_size(mut self, max_page_size: u32) -> Self {
        self.max_page_size = max_page_size;
        self
    }

    /// Validates the configuration before building a client.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] for an invalid base URL, API version, page size
    /// or HTTP client configuration.
    pub fn validate(&self) -> Result<(), ConfigError> {
        parse_base_url(&self.base_url, self.http.allow_loopback_http)?;
        if !SUPPORTED_API_VERSIONS.contains(&self.api_version.as_str()) {
            return Err(ConfigError::InvalidValue {
                field: "api_version",
                reason: "is not supported by this SDK",
            });
        }
        if self.max_page_size == 0 || self.max_page_size > MAX_MAX_PAGE_SIZE {
            return Err(ConfigError::InvalidValue {
                field: "max_page_size",
                reason: "must be between 1 and 1000",
            });
        }
        self.http.validate()
    }
}

#[cfg(test)]
mod tests {
    use neosdk_http::HttpClientConfig;

    use super::{MAX_MAX_PAGE_SIZE, NeoServerConfig};

    #[test]
    fn validates_base_url_version_and_limits() {
        let valid =
            NeoServerConfig::new("https://server.example.test/api").with_http(HttpClientConfig {
                user_agent_product: "app/1.0".to_owned(),
                ..HttpClientConfig::default()
            });
        valid.validate().expect("valid config");
        assert_eq!(
            NeoServerConfig::new("https://server.example.test/api")
                .http
                .max_response_bytes,
            super::DEFAULT_MAX_RESPONSE_BYTES
        );

        let insecure =
            NeoServerConfig::new("http://server.example.test/api").with_http(HttpClientConfig {
                user_agent_product: "app/1.0".to_owned(),
                ..HttpClientConfig::default()
            });
        assert!(insecure.validate().is_err());

        let unsupported = valid.clone().with_api_version("v9");
        assert!(unsupported.validate().is_err());

        let zero_page = valid.clone().with_max_page_size(0);
        assert!(zero_page.validate().is_err());
        let huge_page = valid.with_max_page_size(MAX_MAX_PAGE_SIZE + 1);
        assert!(huge_page.validate().is_err());
    }
}
