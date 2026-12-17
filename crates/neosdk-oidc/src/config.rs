//! OIDC client configuration and validation.

use std::fmt;

use neosdk_core::{ConfigError, SdkError, SecretString, parse_issuer, parse_redirect_uri};
use neosdk_http::HttpClientConfig;

const RESERVED_AUTH_PARAMS: [&str; 9] = [
    "client_id",
    "redirect_uri",
    "response_type",
    "scope",
    "state",
    "nonce",
    "code_challenge",
    "code_challenge_method",
    "response_mode",
];

/// Client authentication method at the token endpoint.
#[derive(Clone)]
pub enum ClientAuth {
    /// Public client with PKCE and no secret.
    Public,
    /// Confidential client using `client_secret_basic`.
    ConfidentialSecret(SecretString),
    /// Confidential client using `client_secret_post` (legacy compatibility).
    ConfidentialSecretPost(SecretString),
}

impl fmt::Debug for ClientAuth {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Public => formatter.write_str("Public"),
            Self::ConfidentialSecret(_) => formatter.write_str("ConfidentialSecret(***)"),
            Self::ConfidentialSecretPost(_) => formatter.write_str("ConfidentialSecretPost(***)"),
        }
    }
}

/// Generic OIDC relying party configuration.
#[derive(Clone)]
pub struct OidcConfig {
    /// Provider issuer URL.
    pub issuer: String,
    /// OAuth client identifier.
    pub client_id: String,
    /// Client authentication method.
    pub client_auth: ClientAuth,
    /// Exact registered redirect URI.
    pub redirect_uri: String,
    /// Registered post-logout redirect URI.
    pub post_logout_redirect_uri: Option<String>,
    /// Requested scopes; must include `openid`.
    pub scopes: Vec<String>,
    /// HTTP client configuration.
    pub http: HttpClientConfig,
    /// Extra authorization query parameters (for example provider profiles).
    pub extra_authorization_params: Vec<(String, String)>,
    /// Allow loopback HTTP redirect URIs (native/development).
    pub allow_loopback_redirect: bool,
    /// Allow custom-scheme redirect URIs (native apps).
    pub allow_custom_scheme_redirect: bool,
}

impl fmt::Debug for OidcConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OidcConfig")
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .field("client_auth", &self.client_auth)
            .field("redirect_uri", &self.redirect_uri)
            .field("post_logout_redirect_uri", &self.post_logout_redirect_uri)
            .field("scopes", &self.scopes)
            .field(
                "extra_authorization_param_names",
                &self
                    .extra_authorization_params
                    .iter()
                    .map(|(key, _)| key.as_str())
                    .collect::<Vec<_>>(),
            )
            .finish_non_exhaustive()
    }
}

impl OidcConfig {
    /// Builds a minimal configuration; callers add scopes and options.
    #[must_use]
    pub fn new(
        issuer: impl Into<String>,
        client_id: impl Into<String>,
        client_auth: ClientAuth,
        redirect_uri: impl Into<String>,
    ) -> Self {
        Self {
            issuer: issuer.into(),
            client_id: client_id.into(),
            client_auth,
            redirect_uri: redirect_uri.into(),
            post_logout_redirect_uri: None,
            scopes: vec!["openid".to_owned()],
            http: HttpClientConfig::default(),
            extra_authorization_params: Vec::new(),
            allow_loopback_redirect: false,
            allow_custom_scheme_redirect: false,
        }
    }

    /// Sets requested scopes.
    #[must_use]
    pub fn with_scopes(mut self, scopes: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.scopes = scopes.into_iter().map(Into::into).collect();
        self
    }

    /// Sets the post-logout redirect URI.
    #[must_use]
    pub fn with_post_logout_redirect(mut self, uri: impl Into<String>) -> Self {
        self.post_logout_redirect_uri = Some(uri.into());
        self
    }

    /// Sets HTTP client options.
    #[must_use]
    pub fn with_http(mut self, http: HttpClientConfig) -> Self {
        self.http = http;
        self
    }

    /// Adds an extra authorization query parameter.
    #[must_use]
    pub fn with_extra_param(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.extra_authorization_params
            .push((key.into(), value.into()));
        self
    }

    /// Enables native loopback and custom-scheme redirects.
    #[must_use]
    pub fn with_native_redirects(mut self) -> Self {
        self.allow_loopback_redirect = true;
        self.allow_custom_scheme_redirect = true;
        self
    }

    /// Validates and normalizes the configuration.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Configuration`] when a field violates a rule.
    pub(crate) fn validate(mut self) -> Result<Self, SdkError> {
        self.issuer = parse_issuer(&self.issuer, self.http.allow_loopback_http)?;
        if self.client_id.trim().is_empty() || self.client_id.len() > 128 {
            return Err(ConfigError::InvalidValue {
                field: "client_id",
                reason: "must be non-empty and at most 128 characters",
            }
            .into());
        }
        if self
            .client_id
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control() || byte == b':')
        {
            return Err(ConfigError::InvalidValue {
                field: "client_id",
                reason: "must not contain whitespace, control characters or ':'",
            }
            .into());
        }
        match &self.client_auth {
            ClientAuth::Public => {}
            ClientAuth::ConfidentialSecret(secret) | ClientAuth::ConfidentialSecretPost(secret) => {
                if secret.is_empty() {
                    return Err(ConfigError::InvalidValue {
                        field: "client_secret",
                        reason: "confidential clients require a secret",
                    }
                    .into());
                }
            }
        }
        self.redirect_uri = parse_redirect_uri(
            &self.redirect_uri,
            self.allow_loopback_redirect,
            self.allow_custom_scheme_redirect,
        )?
        .as_str()
        .to_owned();
        if let Some(post_logout) = self.post_logout_redirect_uri.as_mut() {
            *post_logout = parse_redirect_uri(
                post_logout,
                self.allow_loopback_redirect,
                self.allow_custom_scheme_redirect,
            )?
            .as_str()
            .to_owned();
        }
        self.scopes = normalize_scopes(std::mem::take(&mut self.scopes))?;
        validate_extra_params(&self.extra_authorization_params)?;
        self.http.validate()?;
        Ok(self)
    }
}

fn normalize_scopes(scopes: Vec<String>) -> Result<Vec<String>, SdkError> {
    let mut normalized = Vec::new();
    for scope in scopes {
        let trimmed = scope.trim();
        if trimmed.is_empty()
            || trimmed
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
        {
            return Err(ConfigError::InvalidValue {
                field: "scopes",
                reason: "scopes must be non-empty tokens without whitespace",
            }
            .into());
        }
        if !normalized
            .iter()
            .any(|existing: &String| existing == trimmed)
        {
            normalized.push(trimmed.to_owned());
        }
    }
    if !normalized.iter().any(|scope| scope == "openid") {
        return Err(ConfigError::InvalidValue {
            field: "scopes",
            reason: "openid scope is required",
        }
        .into());
    }
    Ok(normalized)
}

fn validate_extra_params(params: &[(String, String)]) -> Result<(), SdkError> {
    for (key, value) in params {
        if key.is_empty()
            || key
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
            || value.bytes().any(|byte| byte.is_ascii_control())
        {
            return Err(ConfigError::InvalidValue {
                field: "extra_authorization_params",
                reason: "invalid parameter name or value",
            }
            .into());
        }
        if RESERVED_AUTH_PARAMS.contains(&key.as_str()) {
            return Err(ConfigError::InvalidValue {
                field: "extra_authorization_params",
                reason: "must not override standard authorization parameters",
            }
            .into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use neosdk_core::SecretString;

    use super::{ClientAuth, OidcConfig};

    #[test]
    fn validates_and_normalizes_config() {
        let config = OidcConfig::new(
            "https://id.example.test/",
            "app",
            ClientAuth::ConfidentialSecret(SecretString::new("secret")),
            "https://app.example.test/cb",
        )
        .with_scopes(["openid", "profile", "profile"])
        .with_extra_param("neoid_organization", "homelab")
        .validate()
        .expect("valid config");
        assert_eq!(config.issuer, "https://id.example.test");
        assert_eq!(config.scopes, vec!["openid", "profile"]);
    }

    #[test]
    fn rejects_insecure_or_conflicting_config() {
        let ok = OidcConfig::new(
            "https://id.example.test",
            "app",
            ClientAuth::Public,
            "https://app.example.test/cb",
        );
        assert!(
            OidcConfig {
                scopes: vec!["profile".to_owned()],
                ..ok.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            ok.clone()
                .with_extra_param("state", "override")
                .validate()
                .is_err()
        );
        assert!(
            OidcConfig {
                client_auth: ClientAuth::ConfidentialSecret(SecretString::default()),
                ..ok.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            OidcConfig {
                issuer: "http://id.example.test".to_owned(),
                ..ok.clone()
            }
            .validate()
            .is_err()
        );
        assert!(
            OidcConfig {
                client_id: "bad:client".to_owned(),
                ..ok
            }
            .validate()
            .is_err()
        );
    }
}
