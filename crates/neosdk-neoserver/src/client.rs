//! NeoServer HTTP client with version/capability negotiation and pagination.

use std::sync::{Arc, RwLock};

use neosdk_core::{ConfigError, SdkError, parse_base_url};
use neosdk_http::{HttpClient, HttpMethod};
use serde::de::DeserializeOwned;
use url::Url;

use crate::capabilities::ServerCapabilities;
use crate::config::{NeoServerConfig, SUPPORTED_API_VERSIONS};
use crate::page::{CursorPage, PageRequest, valid_cursor};
use crate::request::NeoServerRequest;

/// Optional NeoServer API client.
#[derive(Clone)]
pub struct NeoServerClient {
    config: NeoServerConfig,
    base_url: Url,
    http: HttpClient,
    capabilities: Arc<RwLock<Option<ServerCapabilities>>>,
}

impl std::fmt::Debug for NeoServerClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NeoServerClient")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl NeoServerClient {
    /// Validates configuration and builds the client.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Configuration`] for invalid URL, API version,
    /// limits, HTTP options or CA PEM.
    pub fn new(config: NeoServerConfig) -> Result<Self, SdkError> {
        config.validate()?;
        let mut base_url = parse_base_url(&config.base_url, config.http.allow_loopback_http)?;
        if !base_url.path().ends_with('/') {
            let path = format!("{}/", base_url.path());
            base_url.set_path(&path);
        }
        let http = HttpClient::new(config.http.clone())?;
        Ok(Self {
            config,
            base_url,
            http,
            capabilities: Arc::new(RwLock::new(None)),
        })
    }

    /// Validated configuration.
    #[must_use]
    pub fn config(&self) -> &NeoServerConfig {
        &self.config
    }

    /// Starts a request to a resource path relative to `base_url`.
    ///
    /// `path` must not contain a scheme, `..` segments, query or fragment;
    /// use the builder's query helpers instead.
    #[must_use]
    pub fn request(&self, method: HttpMethod, path: impl Into<String>) -> NeoServerRequest<'_> {
        NeoServerRequest::new(self, method, path)
    }

    /// Starts a GET request to a resource path.
    #[must_use]
    pub fn get(&self, path: impl Into<String>) -> NeoServerRequest<'_> {
        self.request(HttpMethod::Get, path)
    }

    /// Fetches and validates `GET /capabilities`, updating the cached copy.
    ///
    /// # Errors
    ///
    /// Returns configuration, transport, API, protocol or
    /// [`SdkError::Unsupported`] for an incompatible API version.
    pub async fn capabilities(&self) -> Result<ServerCapabilities, SdkError> {
        let result = async {
            let response = self.get("/capabilities").send().await?;
            let capabilities: ServerCapabilities = response.json()?;
            capabilities.validate(&self.config.api_version)?;
            Ok::<_, SdkError>(capabilities)
        }
        .await;
        match result {
            Ok(capabilities) => {
                if let Ok(mut cached) = self.capabilities.write() {
                    *cached = Some(capabilities.clone());
                }
                Ok(capabilities)
            }
            Err(error) => {
                if matches!(
                    error,
                    SdkError::Unsupported {
                        capability: "api_version"
                    } | SdkError::Protocol(_)
                ) && let Ok(mut cached) = self.capabilities.write()
                {
                    *cached = None;
                }
                Err(error)
            }
        }
    }

    /// Returns the last successful capabilities document without network I/O.
    #[must_use]
    pub fn cached_capabilities(&self) -> Option<ServerCapabilities> {
        self.capabilities
            .read()
            .ok()
            .and_then(|cached| cached.clone())
    }

    /// Checks the cached capabilities for `name` at `minimum_version`.
    ///
    /// Returns `false` until [`NeoServerClient::capabilities`] or
    /// [`NeoServerClient::require_capability`] has loaded the document.
    #[must_use]
    pub fn supports(&self, name: &str, minimum_version: u32) -> bool {
        self.cached_capabilities()
            .is_some_and(|capabilities| capabilities.supports(name, minimum_version))
    }

    /// Loads capabilities when needed and requires `capability` at
    /// `minimum_version`.
    ///
    /// # Errors
    ///
    /// Returns the capabilities fetch error or [`SdkError::Unsupported`] when
    /// the capability or version is absent.
    pub async fn require_capability(
        &self,
        capability: &'static str,
        minimum_version: u32,
    ) -> Result<ServerCapabilities, SdkError> {
        let capabilities = match self.cached_capabilities() {
            Some(cached) => cached,
            None => self.capabilities().await?,
        };
        if !capabilities.supports(capability, minimum_version) {
            return Err(SdkError::Unsupported { capability });
        }
        Ok(capabilities)
    }

    /// Fetches one cursor page from `path` using `limit` and opaque `cursor`.
    ///
    /// # Errors
    ///
    /// Returns configuration, transport, API, protocol or unsupported errors.
    pub async fn get_page<T: DeserializeOwned>(
        &self,
        path: &str,
        page: &PageRequest,
    ) -> Result<CursorPage<T>, SdkError> {
        let server_max = self
            .cached_capabilities()
            .and_then(|capabilities| capabilities.limits.max_page_size)
            .unwrap_or(self.config.max_page_size);
        page.validate(self.config.max_page_size.min(server_max))?;
        let mut request = self.get(path).query_opt("cursor", page.cursor.clone());
        if let Some(limit) = page.limit {
            request = request.query("limit", limit.to_string());
        }
        let page: CursorPage<T> = request.send().await?.json()?;
        if page
            .next_cursor
            .as_deref()
            .is_some_and(|cursor| !valid_cursor(cursor))
        {
            return Err(neosdk_core::ProtocolError::InvalidResponse.into());
        }
        Ok(page)
    }

    /// Machine-to-machine credentials are not offered by NeoID yet; always
    /// returns [`SdkError::Unsupported`] instead of simulating one.
    ///
    /// # Errors
    ///
    /// Always returns [`SdkError::Unsupported`] for `client_credentials`.
    pub fn client_credentials() -> Result<(), SdkError> {
        Err(SdkError::Unsupported {
            capability: "client_credentials",
        })
    }

    pub(crate) fn http(&self) -> &HttpClient {
        &self.http
    }

    pub(crate) fn bearer_token(&self) -> Result<Option<neosdk_core::SecretString>, SdkError> {
        match &self.config.auth {
            crate::config::AuthSource::None => Ok(None),
            crate::config::AuthSource::Bearer(source) => source
                .token()
                .filter(|token| valid_bearer_token(token.expose_secret()))
                .map(Some)
                .ok_or(SdkError::Authentication(
                    neosdk_core::AuthenticationError::NotAuthenticated,
                )),
        }
    }

    pub(crate) fn endpoint_url(
        &self,
        path: &str,
        query: &[(String, String)],
    ) -> Result<Url, SdkError> {
        let relative = path.trim_matches('/');
        if relative.is_empty()
            || path
                .bytes()
                .any(|byte| byte.is_ascii_control() || byte == b' ')
            || path.starts_with("//")
            || path.contains("://")
            || path.contains('\\')
            || path.contains('?')
            || path.contains('#')
            || contains_encoded_path_delimiter(path)
            || relative
                .split('/')
                .any(|segment| segment.is_empty() || segment == "." || segment == "..")
        {
            return Err(ConfigError::InvalidValue {
                field: "request.path",
                reason: "must be a relative resource path without traversal or query",
            }
            .into());
        }
        let mut url = self
            .base_url
            .join(relative)
            .map_err(|_| ConfigError::InvalidUrl {
                field: "request.path",
            })?;
        if url.origin() != self.base_url.origin() || !url.path().starts_with(self.base_url.path()) {
            return Err(ConfigError::InvalidValue {
                field: "request.path",
                reason: "must remain under base_url",
            }
            .into());
        }
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        Ok(url)
    }

    /// Supported contract versions compiled into this SDK.
    #[must_use]
    pub const fn supported_api_versions() -> &'static [&'static str] {
        SUPPORTED_API_VERSIONS
    }
}

fn valid_bearer_token(value: &str) -> bool {
    if value.is_empty() || value.len() > 16 * 1024 || value.starts_with('=') {
        return false;
    }
    let mut padding = false;
    for byte in value.bytes() {
        if byte == b'=' {
            padding = true;
        } else if padding
            || !(byte.is_ascii_alphanumeric()
                || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'+' | b'/'))
        {
            return false;
        }
    }
    true
}

fn contains_encoded_path_delimiter(path: &str) -> bool {
    let mut current = path.as_bytes().to_vec();
    for _ in 0..2 {
        let mut decoded = Vec::with_capacity(current.len());
        let mut changed = false;
        let mut index = 0;
        while index < current.len() {
            if current[index] == b'%'
                && index + 2 < current.len()
                && let (Some(high), Some(low)) =
                    (hex_value(current[index + 1]), hex_value(current[index + 2]))
            {
                let byte = (high << 4) | low;
                if matches!(byte, b'.' | b'/' | b'\\' | b'%') || byte <= 0x20 || byte == 0x7f {
                    return true;
                }
                decoded.push(byte);
                changed = true;
                index += 3;
                continue;
            }
            decoded.push(current[index]);
            index += 1;
        }
        if !changed {
            break;
        }
        current = decoded;
    }
    false
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
