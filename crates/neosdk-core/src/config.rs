//! URL and configuration validation with fail-closed defaults.

use std::net::IpAddr;

use thiserror::Error;
use url::{Host, Url};

/// Configuration validation failure. Values are never included in errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ConfigError {
    /// A field is not a valid absolute URL.
    #[error("{field}: invalid URL")]
    InvalidUrl {
        /// Field name.
        field: &'static str,
    },
    /// A field violates a security rule.
    #[error("{field}: {reason}")]
    InvalidValue {
        /// Field name.
        field: &'static str,
        /// Human-readable reason without the rejected value.
        reason: &'static str,
    },
}

fn is_loopback_host(host: Option<Host<&str>>) -> bool {
    match host {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(address)) => IpAddr::V4(address).is_loopback(),
        Some(Host::Ipv6(address)) => IpAddr::V6(address).is_loopback(),
        None => false,
    }
}

fn validate_common(
    field: &'static str,
    value: &str,
    allow_loopback_http: bool,
    allow_query_fragment: bool,
) -> Result<Url, ConfigError> {
    let url = Url::parse(value).map_err(|_| ConfigError::InvalidUrl { field })?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ConfigError::InvalidValue {
            field,
            reason: "must not contain credentials",
        });
    }
    if !allow_query_fragment && (url.query().is_some() || url.fragment().is_some()) {
        return Err(ConfigError::InvalidValue {
            field,
            reason: "must not contain query or fragment",
        });
    }
    if url.fragment().is_some() {
        return Err(ConfigError::InvalidValue {
            field,
            reason: "must not contain a fragment",
        });
    }
    match url.scheme() {
        "https" => {}
        "http" => {
            if !allow_loopback_http || !is_loopback_host(url.host()) {
                return Err(ConfigError::InvalidValue {
                    field,
                    reason: "must use https except for explicit loopback development",
                });
            }
        }
        _ => {
            return Err(ConfigError::InvalidValue {
                field,
                reason: "must use https",
            });
        }
    }
    if url.host().is_none() {
        return Err(ConfigError::InvalidUrl { field });
    }
    Ok(url)
}

/// Validates an OIDC issuer URL and normalizes its trailing slash.
///
/// # Errors
///
/// Returns [`ConfigError`] when the URL is invalid, uses credentials, has a
/// query/fragment or uses an insecure scheme outside explicit loopback.
pub fn parse_issuer(value: &str, allow_loopback_http: bool) -> Result<String, ConfigError> {
    let trimmed = value.trim();
    let url = validate_common("issuer", trimmed, allow_loopback_http, false)?;
    let normalized = if url.path() == "/" {
        url.origin().ascii_serialization()
    } else {
        url.as_str().to_owned()
    };
    Ok(normalized)
}

/// Validates an endpoint advertised by a provider.
///
/// # Errors
///
/// Returns [`ConfigError`] when the endpoint is not an absolute secure URL.
pub fn validate_endpoint(
    field: &'static str,
    value: &str,
    allow_loopback_http: bool,
) -> Result<Url, ConfigError> {
    validate_common(field, value.trim(), allow_loopback_http, false)
}

/// Validates a base URL used by an HTTP client.
///
/// # Errors
///
/// Returns [`ConfigError`] when the base URL is not a secure absolute URL.
pub fn parse_base_url(value: &str, allow_loopback_http: bool) -> Result<Url, ConfigError> {
    validate_common("base_url", value.trim(), allow_loopback_http, false)
}

/// Validates an OAuth redirect URI.
///
/// HTTPS is required except for explicitly allowed loopback HTTP or custom
/// native schemes. Fragments and embedded credentials are always rejected.
///
/// # Errors
///
/// Returns [`ConfigError`] when the redirect URI is invalid.
pub fn parse_redirect_uri(
    value: &str,
    allow_loopback_http: bool,
    allow_custom_scheme: bool,
) -> Result<Url, ConfigError> {
    let trimmed = value.trim();
    if trimmed.bytes().any(|byte| byte.is_ascii_control()) {
        return Err(ConfigError::InvalidValue {
            field: "redirect_uri",
            reason: "must not contain control characters",
        });
    }
    if contains_wildcard(trimmed) {
        return Err(ConfigError::InvalidValue {
            field: "redirect_uri",
            reason: "must not contain wildcards",
        });
    }
    let url = Url::parse(trimmed).map_err(|_| ConfigError::InvalidUrl {
        field: "redirect_uri",
    })?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(ConfigError::InvalidValue {
            field: "redirect_uri",
            reason: "must not contain credentials",
        });
    }
    if url.fragment().is_some() {
        return Err(ConfigError::InvalidValue {
            field: "redirect_uri",
            reason: "must not contain a fragment",
        });
    }
    match url.scheme() {
        "https" => {
            if url.host().is_none() {
                return Err(ConfigError::InvalidUrl {
                    field: "redirect_uri",
                });
            }
        }
        "http" => {
            if !allow_loopback_http || !is_loopback_host(url.host()) {
                return Err(ConfigError::InvalidValue {
                    field: "redirect_uri",
                    reason: "http redirects are only allowed on explicit loopback",
                });
            }
        }
        scheme if allow_custom_scheme && is_safe_native_scheme(scheme) => {
            if url.host().is_none() && url.path().is_empty() {
                return Err(ConfigError::InvalidValue {
                    field: "redirect_uri",
                    reason: "native redirect must include a host or path",
                });
            }
        }
        _ => {
            return Err(ConfigError::InvalidValue {
                field: "redirect_uri",
                reason: "must use https or an allowed native scheme",
            });
        }
    }
    if url.as_str().len() > 2048 {
        return Err(ConfigError::InvalidValue {
            field: "redirect_uri",
            reason: "must not exceed 2048 characters",
        });
    }
    Ok(url)
}

fn contains_wildcard(value: &str) -> bool {
    value.contains('*') || value.to_ascii_lowercase().contains("%2a")
}

fn is_safe_native_scheme(scheme: &str) -> bool {
    !matches!(
        scheme,
        "javascript"
            | "data"
            | "file"
            | "vbscript"
            | "blob"
            | "about"
            | "mailto"
            | "tel"
            | "sms"
            | "intent"
            | "jar"
            | "view-source"
            | "chrome"
            | "chrome-extension"
            | "resource"
            | "moz-extension"
            | "filesystem"
            | "ws"
            | "wss"
            | "ftp"
            | "gopher"
    )
}

#[cfg(test)]
mod tests {
    use super::{parse_base_url, parse_issuer, parse_redirect_uri};

    #[test]
    fn issuer_requires_https_outside_loopback() {
        assert_eq!(
            parse_issuer("https://id.example.test/", false).expect("https issuer"),
            "https://id.example.test"
        );
        assert!(parse_issuer("http://id.example.test", false).is_err());
        assert!(parse_issuer("http://id.example.test", true).is_err());
        assert_eq!(
            parse_issuer("http://127.0.0.1:8080/", true).expect("loopback issuer"),
            "http://127.0.0.1:8080"
        );
        assert!(parse_issuer("https://user:pass@id.example.test", false).is_err());
        assert!(parse_issuer("https://id.example.test?x=1", false).is_err());
    }

    #[test]
    fn redirect_rules_cover_native_and_unsafe_cases() {
        assert!(parse_redirect_uri("https://app.example.test/cb", false, false).is_ok());
        assert!(parse_redirect_uri("http://127.0.0.1:8765/cb", false, false).is_err());
        assert!(parse_redirect_uri("http://127.0.0.1:8765/cb", true, false).is_ok());
        assert!(parse_redirect_uri("neosdk://callback", false, false).is_err());
        assert!(parse_redirect_uri("neosdk://callback", false, true).is_ok());
        assert!(parse_redirect_uri("https://app.example.test/cb#frag", false, false).is_err());
        assert!(parse_redirect_uri("https://user@app.example.test/cb", false, false).is_err());
        assert!(parse_redirect_uri("https://app.example.test/cb/*", false, false).is_err());
        assert!(parse_redirect_uri("https://app.example.test/cb?x=*", false, false).is_err());
        assert!(parse_redirect_uri("javascript:alert(1)", false, true).is_err());
        assert!(parse_redirect_uri("data:text/html,hi", false, true).is_err());
        assert!(parse_redirect_uri("file:///etc/passwd", false, true).is_err());
        assert!(parse_redirect_uri("neosdk://callback", false, true).is_ok());
    }

    #[test]
    fn issuer_preserves_non_root_paths_and_trailing_slash() {
        assert_eq!(
            parse_issuer("https://id.example.test/tenant/", false).expect("path issuer"),
            "https://id.example.test/tenant/"
        );
        assert_eq!(
            parse_issuer("https://id.example.test/tenant", false).expect("path issuer"),
            "https://id.example.test/tenant"
        );
    }

    #[test]
    fn base_url_validation_rejects_plain_http_remote() {
        assert!(parse_base_url("https://server.example.test/api", false).is_ok());
        assert!(parse_base_url("http://server.example.test/api", false).is_err());
        assert!(parse_base_url("http://127.0.0.1:8080/api", true).is_ok());
    }
}
