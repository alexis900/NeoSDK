//! NeoID profile configuration.

use std::fmt;

use neosdk_core::{ConfigError, OrganizationId, SdkError};
use neosdk_oidc::{ClientAuth, HttpClientConfig, OidcConfig};

const BASE_SCOPES: [&str; 4] = ["openid", "profile", "email", "offline_access"];

/// Configuration for a NeoID relying party.
#[derive(Clone)]
pub struct NeoIdConfig {
    /// Provider issuer URL.
    pub issuer: String,
    /// OAuth client identifier.
    pub client_id: String,
    /// Client authentication mode.
    pub client_auth: ClientAuth,
    /// Exact registered redirect URI.
    pub redirect_uri: String,
    /// Registered post-logout redirect URI.
    pub post_logout_redirect_uri: Option<String>,
    /// Application permission scopes (`<app>.*`) to request.
    pub application_permissions: Vec<String>,
    /// Organization slug hint sent as `neoid_organization`.
    pub organization: Option<String>,
    /// Stable organization id enforced on every login.
    pub expected_organization_id: Option<OrganizationId>,
    /// Whether to request the `offline_access` scope for refresh tokens.
    pub request_offline_access: bool,
    /// HTTP client configuration.
    pub http: HttpClientConfig,
    /// Allow loopback HTTP redirect URIs (native/development).
    pub allow_loopback_redirect: bool,
    /// Allow custom-scheme redirect URIs (native apps).
    pub allow_custom_scheme_redirect: bool,
}

impl fmt::Debug for NeoIdConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NeoIdConfig")
            .field("issuer", &self.issuer)
            .field("client_id", &self.client_id)
            .field("client_auth", &self.client_auth)
            .field("redirect_uri", &self.redirect_uri)
            .field("post_logout_redirect_uri", &self.post_logout_redirect_uri)
            .field("application_permissions", &self.application_permissions)
            .field("organization", &self.organization)
            .field("expected_organization_id", &self.expected_organization_id)
            .field("request_offline_access", &self.request_offline_access)
            .finish_non_exhaustive()
    }
}

impl NeoIdConfig {
    /// Builds a configuration with safe defaults.
    #[must_use]
    pub fn new(
        issuer: impl Into<String>,
        client_id: impl Into<String>,
        client_auth: ClientAuth,
        redirect_uri: impl Into<String>,
    ) -> Self {
        let request_offline_access = !matches!(client_auth, ClientAuth::Public);
        Self {
            issuer: issuer.into(),
            client_id: client_id.into(),
            client_auth,
            redirect_uri: redirect_uri.into(),
            post_logout_redirect_uri: None,
            application_permissions: Vec::new(),
            organization: None,
            expected_organization_id: None,
            request_offline_access,
            http: HttpClientConfig::default(),
            allow_loopback_redirect: false,
            allow_custom_scheme_redirect: false,
        }
    }

    /// Sets application permissions requested as scopes.
    #[must_use]
    pub fn with_application_permissions(
        mut self,
        permissions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.application_permissions = permissions.into_iter().map(Into::into).collect();
        self
    }

    /// Sets the organization slug hint.
    #[must_use]
    pub fn with_organization(mut self, organization: impl Into<String>) -> Self {
        self.organization = Some(organization.into());
        self
    }

    /// Sets the stable organization id enforced after login.
    #[must_use]
    pub fn with_expected_organization(mut self, organization_id: OrganizationId) -> Self {
        self.expected_organization_id = Some(organization_id);
        self
    }

    /// Sets the post-logout redirect URI.
    #[must_use]
    pub fn with_post_logout_redirect(mut self, uri: impl Into<String>) -> Self {
        self.post_logout_redirect_uri = Some(uri.into());
        self
    }

    /// Enables or disables requesting `offline_access`.
    ///
    /// Confidential clients request it by default; public/native clients do
    /// not unless explicitly enabled.
    #[must_use]
    pub fn with_offline_access(mut self, enabled: bool) -> Self {
        self.request_offline_access = enabled;
        self
    }

    /// Sets HTTP options.
    #[must_use]
    pub fn with_http(mut self, http: HttpClientConfig) -> Self {
        self.http = http;
        self
    }

    /// Enables native loopback and custom-scheme redirects.
    #[must_use]
    pub fn with_native_redirects(mut self) -> Self {
        self.allow_loopback_redirect = true;
        self.allow_custom_scheme_redirect = true;
        self
    }

    /// Builds the generic OIDC configuration including NeoID scopes/hint.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Configuration`] for invalid permissions or organization.
    pub fn to_oidc_config(&self) -> Result<OidcConfig, SdkError> {
        let mut scopes = BASE_SCOPES
            .iter()
            .filter(|scope| **scope != "offline_access" || self.request_offline_access)
            .map(|scope| (*scope).to_owned())
            .collect::<Vec<_>>();
        let mut seen = scopes.clone();
        for permission in &self.application_permissions {
            let trimmed = permission.trim();
            if !is_application_permission(trimmed) {
                return Err(ConfigError::InvalidValue {
                    field: "application_permissions",
                    reason: "permissions must use the <app>.* token format",
                }
                .into());
            }
            if !seen.iter().any(|existing| existing == trimmed) {
                seen.push(trimmed.to_owned());
                scopes.push(trimmed.to_owned());
            }
        }
        let mut config = OidcConfig::new(
            self.issuer.clone(),
            self.client_id.clone(),
            self.client_auth.clone(),
            self.redirect_uri.clone(),
        )
        .with_scopes(scopes)
        .with_http(self.http.clone());
        config.post_logout_redirect_uri = self.post_logout_redirect_uri.clone();
        config.allow_loopback_redirect = self.allow_loopback_redirect;
        config.allow_custom_scheme_redirect = self.allow_custom_scheme_redirect;
        if let Some(organization) = &self.organization {
            let trimmed = organization.trim();
            if trimmed.is_empty()
                || trimmed
                    .bytes()
                    .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
            {
                return Err(ConfigError::InvalidValue {
                    field: "organization",
                    reason: "must be a non-empty slug without whitespace",
                }
                .into());
            }
            config
                .extra_authorization_params
                .push(("neoid_organization".to_owned(), trimmed.to_owned()));
        }
        Ok(config)
    }
}

fn is_application_permission(permission: &str) -> bool {
    let mut segments = permission.split('.');
    let Some(first) = segments.next() else {
        return false;
    };
    if first.is_empty() || !is_permission_segment(first) {
        return false;
    }
    let mut count = 1;
    for segment in segments {
        if segment.is_empty() || !is_permission_segment(segment) {
            return false;
        }
        count += 1;
    }
    count >= 2
}

fn is_permission_segment(segment: &str) -> bool {
    segment
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use neosdk_core::{OrganizationId, SecretString};
    use neosdk_oidc::ClientAuth;

    use super::NeoIdConfig;

    #[test]
    fn builds_scopes_and_organization_hint() {
        let id: OrganizationId = "0190f2f4-0000-7000-8000-000000000002"
            .parse()
            .expect("organization id");
        let config = NeoIdConfig::new(
            "https://id.example.test",
            "neohub",
            ClientAuth::ConfidentialSecret(SecretString::new("secret")),
            "https://hub.example.test/v1/auth/callback",
        )
        .with_application_permissions(["neohub.app.read", "neohub.app.read", "neohub.app.manage"])
        .with_organization("homelab")
        .with_expected_organization(id);
        let oidc = config.to_oidc_config().expect("oidc config");
        assert_eq!(
            oidc.scopes,
            vec![
                "openid",
                "profile",
                "email",
                "offline_access",
                "neohub.app.read",
                "neohub.app.manage"
            ]
        );
        assert_eq!(
            oidc.extra_authorization_params,
            vec![("neoid_organization".to_owned(), "homelab".to_owned())]
        );
    }

    #[test]
    fn rejects_invalid_permissions_and_organization() {
        let base = NeoIdConfig::new(
            "https://id.example.test",
            "neohub",
            ClientAuth::Public,
            "https://hub.example.test/cb",
        );
        assert!(
            NeoIdConfig {
                application_permissions: vec!["bad permission".to_owned()],
                ..base.clone()
            }
            .to_oidc_config()
            .is_err()
        );
        assert!(
            NeoIdConfig {
                application_permissions: vec!["notaprefixedpermission".to_owned()],
                ..base.clone()
            }
            .to_oidc_config()
            .is_err()
        );
        let public_default = NeoIdConfig::new(
            "https://id.example.test",
            "neohub",
            ClientAuth::Public,
            "https://hub.example.test/cb",
        );
        let oidc = public_default.to_oidc_config().expect("oidc config");
        assert!(!oidc.scopes.iter().any(|scope| scope == "offline_access"));
        let public_explicit = public_default.with_offline_access(true);
        let oidc = public_explicit.to_oidc_config().expect("oidc config");
        assert!(oidc.scopes.iter().any(|scope| scope == "offline_access"));
        let confidential = NeoIdConfig::new(
            "https://id.example.test",
            "neohub",
            ClientAuth::ConfidentialSecret(SecretString::new("secret")),
            "https://hub.example.test/cb",
        );
        let oidc = confidential.to_oidc_config().expect("oidc config");
        assert!(oidc.scopes.iter().any(|scope| scope == "offline_access"));
        assert!(
            NeoIdConfig {
                organization: Some("bad org".to_owned()),
                ..base
            }
            .to_oidc_config()
            .is_err()
        );
    }
}
