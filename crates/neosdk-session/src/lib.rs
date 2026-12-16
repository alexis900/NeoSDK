//! Application session primitives: opaque tokens, cookies, CSRF and origin checks.
//!
//! This crate does not own a database schema or session store; the host keeps
//! persistence, lifetime policy and revocation.

use neosdk_core::{ConfigError, SecretString, constant_time_eq, random_token, sha256};

/// Header carrying the double-submit CSRF token.
pub const CSRF_HEADER: &str = "x-csrf-token";

/// Fresh opaque session and CSRF tokens.
#[derive(Debug, Clone)]
pub struct NewSessionMaterial {
    /// Opaque session token sent only in the session cookie.
    pub session_token: SecretString,
    /// Double-submit CSRF token sent as a readable cookie and header.
    pub csrf_token: SecretString,
}

/// Generates fresh 256-bit session and CSRF tokens.
#[must_use]
pub fn new_session_material() -> NewSessionMaterial {
    NewSessionMaterial {
        session_token: random_token(),
        csrf_token: random_token(),
    }
}

/// SHA-256 digest used to store opaque tokens.
#[must_use]
pub fn hash_token(token: &str) -> [u8; 32] {
    sha256(token.as_bytes())
}

/// Cookie naming and attributes for one application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionCookieConfig {
    session_name: String,
    csrf_name: String,
    secure: bool,
}

impl SessionCookieConfig {
    /// Builds cookie names such as `neohub_session` or `__Host-neohub_session`.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] if the application token is empty, too long or
    /// contains unsafe characters.
    pub fn new(app: &str, secure: bool) -> Result<Self, ConfigError> {
        if app.is_empty()
            || app.len() > 32
            || !app
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
        {
            return Err(ConfigError::InvalidValue {
                field: "session.app",
                reason: "must be lowercase alphanumeric or underscore and at most 32 bytes",
            });
        }
        let prefix = if secure { "__Host-" } else { "" };
        Ok(Self {
            session_name: format!("{prefix}{app}_session"),
            csrf_name: format!("{prefix}{app}_csrf"),
            secure,
        })
    }

    /// Cookie name for the opaque session token.
    #[must_use]
    pub fn session_name(&self) -> &str {
        &self.session_name
    }

    /// Cookie name for the double-submit CSRF token.
    #[must_use]
    pub fn csrf_name(&self) -> &str {
        &self.csrf_name
    }

    /// Whether cookies carry the `Secure` attribute and `__Host-` prefix.
    #[must_use]
    pub const fn secure(&self) -> bool {
        self.secure
    }

    /// Builds the `Set-Cookie` value for the session cookie.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] if the token contains unsafe cookie characters.
    pub fn session_cookie(&self, value: &str) -> Result<String, ConfigError> {
        validate_cookie_value(value)?;
        Ok(self.cookie(&self.session_name, value, true, false))
    }

    /// Builds the `Set-Cookie` value for the CSRF cookie.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] if the token contains unsafe cookie characters.
    pub fn csrf_cookie(&self, value: &str) -> Result<String, ConfigError> {
        validate_cookie_value(value)?;
        Ok(self.cookie(&self.csrf_name, value, false, false))
    }

    /// Builds the `Set-Cookie` value that clears the session cookie.
    #[must_use]
    pub fn clear_session_cookie(&self) -> String {
        self.cookie(&self.session_name, "", true, true)
    }

    /// Builds the `Set-Cookie` value that clears the CSRF cookie.
    #[must_use]
    pub fn clear_csrf_cookie(&self) -> String {
        self.cookie(&self.csrf_name, "", false, true)
    }

    fn cookie(&self, name: &str, value: &str, http_only: bool, clear: bool) -> String {
        let mut cookie = format!("{name}={value}; Path=/; SameSite=Lax");
        if http_only {
            cookie.push_str("; HttpOnly");
        }
        if clear {
            cookie.push_str("; Max-Age=0");
        }
        if self.secure {
            cookie.push_str("; Secure");
        }
        cookie
    }
}

fn validate_cookie_value(value: &str) -> Result<(), ConfigError> {
    if value.len() > 4096
        || value
            .bytes()
            .any(|byte| byte.is_ascii_control() || matches!(byte, b';' | b' ' | b',' | b'"'))
    {
        return Err(ConfigError::InvalidValue {
            field: "cookie.value",
            reason: "must be a safe cookie token without separators or controls",
        });
    }
    Ok(())
}

/// Checks an `Origin` header against the exact expected origin.
#[must_use]
pub fn verify_origin(expected_origin: &str, provided: Option<&str>) -> bool {
    !expected_origin.is_empty() && provided.is_some_and(|origin| origin == expected_origin)
}

/// Validates a double-submit CSRF token (cookie, header and stored hash).
#[must_use]
pub fn verify_csrf(expected_hash: &[u8], cookie_token: &str, header_token: &str) -> bool {
    if cookie_token.is_empty() || header_token.is_empty() || cookie_token != header_token {
        return false;
    }
    constant_time_eq(expected_hash, &hash_token(header_token))
}

/// Extracts one cookie value from a `Cookie` header by exact name.
#[must_use]
pub fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header.split(';').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        (key == name).then_some(value)
    })
}

#[cfg(test)]
mod tests {
    use super::{
        SessionCookieConfig, cookie_value, hash_token, new_session_material, verify_csrf,
        verify_origin,
    };

    #[test]
    fn cookie_names_and_attributes_match_production_rules() {
        let prod = SessionCookieConfig::new("neohub", true).expect("config");
        assert_eq!(prod.session_name(), "__Host-neohub_session");
        assert_eq!(prod.csrf_name(), "__Host-neohub_csrf");
        let session = prod.session_cookie("abc_DEF-123").expect("cookie");
        assert!(session.starts_with("__Host-neohub_session=abc_DEF-123;"));
        assert!(session.contains("HttpOnly"));
        assert!(session.contains("Secure"));
        assert!(session.contains("SameSite=Lax"));
        let csrf = prod.csrf_cookie("csrf-token").expect("cookie");
        assert!(!csrf.contains("HttpOnly"));
        assert!(csrf.contains("Secure"));
        assert!(prod.clear_session_cookie().contains("Max-Age=0"));
        assert!(prod.clear_csrf_cookie().contains("Max-Age=0"));

        let dev = SessionCookieConfig::new("neohub", false).expect("dev");
        assert_eq!(dev.session_name(), "neohub_session");
        assert!(
            !dev.session_cookie("token")
                .expect("cookie")
                .contains("Secure")
        );
    }

    #[test]
    fn rejects_invalid_apps_and_cookie_values() {
        assert!(SessionCookieConfig::new("", true).is_err());
        assert!(SessionCookieConfig::new("Bad App", true).is_err());
        let config = SessionCookieConfig::new("neohub", true).expect("config");
        assert!(config.session_cookie("bad;value").is_err());
        assert!(config.session_cookie("bad\r\nvalue").is_err());
    }

    #[test]
    fn csrf_is_bound_to_session_and_header_matches_cookie() {
        let material = new_session_material();
        let hash = hash_token(material.csrf_token.expose_secret());
        let token = material.csrf_token.expose_secret();
        assert!(verify_csrf(&hash, token, token));
        assert!(!verify_csrf(&hash, token, "other"));
        assert!(!verify_csrf(&hash, token, ""));
        assert!(!verify_csrf(&hash, "other", "other"));
        assert_eq!(material.session_token.expose_secret().len(), 43);
    }

    #[test]
    fn origin_requires_exact_match_and_cookie_parser_is_exact() {
        assert!(verify_origin(
            "https://hub.example",
            Some("https://hub.example")
        ));
        assert!(!verify_origin(
            "https://hub.example",
            Some("https://evil.example")
        ));
        assert!(!verify_origin("", Some("")));
        assert!(!verify_origin("https://hub.example", None));
        let header = "a=1; neohub_session=token; other=x";
        assert_eq!(cookie_value(header, "neohub_session"), Some("token"));
        assert_eq!(cookie_value(header, "session"), None);
    }
}
