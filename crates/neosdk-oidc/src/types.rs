//! Public OIDC request and response types with redacted secrets.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use neosdk_core::SecretString;
use serde::Deserialize;
use serde_json::Value;
use url::Url;

/// Authorization request material that the host must store securely.
pub struct AuthorizationRequest {
    /// Authorization URL to redirect the user to.
    pub url: Url,
    /// Opaque CSRF state; single-use on the host.
    pub state: SecretString,
    /// OIDC nonce bound to the ID token.
    pub nonce: SecretString,
    /// PKCE verifier for the code exchange.
    pub pkce_verifier: SecretString,
}

impl fmt::Debug for AuthorizationRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AuthorizationRequest")
            .field("url", &"<redacted>")
            .field("state", &"***")
            .field("nonce", &"***")
            .field("pkce_verifier", &"***")
            .finish()
    }
}

/// Token set returned by the provider.
#[derive(Clone)]
pub struct TokenSet {
    /// Bearer access token.
    pub access_token: SecretString,
    /// Rotated refresh token, when granted.
    pub refresh_token: Option<SecretString>,
    /// ID token, when issued.
    pub id_token: Option<SecretString>,
    /// Token type; normally `Bearer`.
    pub token_type: String,
    /// Access token lifetime.
    pub expires_in: Duration,
    /// Granted scope tokens.
    pub scope: Vec<String>,
}

impl fmt::Debug for TokenSet {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TokenSet")
            .field("access_token", &"***")
            .field("refresh_token", &self.refresh_token.as_ref().map(|_| "***"))
            .field("id_token", &self.id_token.as_ref().map(|_| "***"))
            .field("token_type", &self.token_type)
            .field("expires_in", &self.expires_in)
            .field("scope", &self.scope)
            .finish()
    }
}

/// Standard and provider-specific UserInfo claims.
#[derive(Clone, Deserialize)]
pub struct UserInfo {
    /// Subject identifier.
    #[serde(rename = "sub")]
    pub subject: String,
    /// Display name.
    #[serde(default)]
    pub name: Option<String>,
    /// Email.
    #[serde(default)]
    pub email: Option<String>,
    /// Whether the provider verified the email.
    #[serde(default)]
    pub email_verified: Option<bool>,
    /// Profile image URL.
    #[serde(default)]
    pub picture: Option<String>,
    /// Locale.
    #[serde(default)]
    pub locale: Option<String>,
    /// Additional claims not in the standard fields.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl fmt::Debug for UserInfo {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("UserInfo")
            .field("subject", &self.subject)
            .field("extra_claims", &self.extra.len())
            .finish_non_exhaustive()
    }
}

impl UserInfo {
    /// Reads a string claim from the additional claims.
    #[must_use]
    pub fn claim_str(&self, name: &str) -> Option<&str> {
        self.extra.get(name).and_then(Value::as_str)
    }

    /// Reads a string array claim from the additional claims.
    #[must_use]
    pub fn claim_strings(&self, name: &str) -> Vec<String> {
        self.extra
            .get(name)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }
}
