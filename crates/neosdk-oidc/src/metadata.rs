//! OIDC discovery metadata parsing and validation.

use std::collections::BTreeMap;

use neosdk_core::{ProtocolError, SdkError, validate_endpoint};
use serde::Deserialize;
use serde_json::Value;
use url::Url;

/// OpenID Provider metadata returned by discovery.
#[derive(Debug, Clone, Deserialize)]
pub struct ProviderMetadata {
    /// Provider issuer.
    pub issuer: String,
    /// Authorization endpoint.
    pub authorization_endpoint: String,
    /// Token endpoint.
    pub token_endpoint: String,
    /// JWKS endpoint.
    pub jwks_uri: String,
    /// UserInfo endpoint.
    #[serde(default)]
    pub userinfo_endpoint: Option<String>,
    /// Revocation endpoint.
    #[serde(default)]
    pub revocation_endpoint: Option<String>,
    /// RP-initiated logout endpoint.
    #[serde(default)]
    pub end_session_endpoint: Option<String>,
    /// Supported response types.
    #[serde(default)]
    pub response_types_supported: Vec<String>,
    /// Supported grant types.
    #[serde(default)]
    pub grant_types_supported: Vec<String>,
    /// Supported PKCE methods.
    #[serde(default)]
    pub code_challenge_methods_supported: Vec<String>,
    /// Supported ID token signing algorithms.
    #[serde(default)]
    pub id_token_signing_alg_values_supported: Vec<String>,
    /// Supported token endpoint auth methods.
    #[serde(default)]
    pub token_endpoint_auth_methods_supported: Vec<String>,
    /// Additional provider metadata.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Clone)]
pub(crate) struct Endpoints {
    pub authorization: Url,
    pub token: Url,
    pub jwks: Url,
    pub userinfo: Option<Url>,
    pub revocation: Option<Url>,
    pub end_session: Option<Url>,
}

pub(crate) fn discovery_url(issuer: &str) -> String {
    format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    )
}

impl ProviderMetadata {
    pub(crate) fn validate(
        &self,
        expected_issuer: &str,
        allow_loopback_http: bool,
    ) -> Result<Endpoints, SdkError> {
        if self.issuer != expected_issuer {
            return Err(SdkError::Protocol(ProtocolError::InvalidResponse));
        }
        if !self.response_types_supported.is_empty()
            && !self
                .response_types_supported
                .iter()
                .any(|response_type| response_type == "code")
        {
            return Err(SdkError::Protocol(ProtocolError::InvalidResponse));
        }
        if !self.grant_types_supported.is_empty()
            && !self
                .grant_types_supported
                .iter()
                .any(|grant| grant == "authorization_code")
        {
            return Err(SdkError::Protocol(ProtocolError::InvalidResponse));
        }
        if !self.code_challenge_methods_supported.is_empty()
            && !self
                .code_challenge_methods_supported
                .iter()
                .any(|method| method == "S256")
        {
            return Err(SdkError::Protocol(ProtocolError::InvalidResponse));
        }
        if !self.id_token_signing_alg_values_supported.is_empty()
            && !self
                .id_token_signing_alg_values_supported
                .iter()
                .any(|alg| alg == "RS256")
        {
            return Err(SdkError::Protocol(ProtocolError::InvalidResponse));
        }
        let authorization = validate_endpoint(
            "authorization_endpoint",
            &self.authorization_endpoint,
            allow_loopback_http,
        )?;
        let token = validate_endpoint("token_endpoint", &self.token_endpoint, allow_loopback_http)?;
        let jwks = validate_endpoint("jwks_uri", &self.jwks_uri, allow_loopback_http)?;
        let userinfo = self
            .userinfo_endpoint
            .as_deref()
            .map(|value| validate_endpoint("userinfo_endpoint", value, allow_loopback_http))
            .transpose()?;
        let revocation = self
            .revocation_endpoint
            .as_deref()
            .map(|value| validate_endpoint("revocation_endpoint", value, allow_loopback_http))
            .transpose()?;
        let end_session = self
            .end_session_endpoint
            .as_deref()
            .map(|value| validate_endpoint("end_session_endpoint", value, allow_loopback_http))
            .transpose()?;
        Ok(Endpoints {
            authorization,
            token,
            jwks,
            userinfo,
            revocation,
            end_session,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::ProviderMetadata;

    fn base_metadata() -> ProviderMetadata {
        serde_json::from_str(
            r#"{
                "issuer":"https://id.example.test",
                "authorization_endpoint":"https://id.example.test/oauth2/authorize",
                "token_endpoint":"https://id.example.test/oauth2/token",
                "jwks_uri":"https://id.example.test/.well-known/jwks.json",
                "code_challenge_methods_supported":["S256"],
                "id_token_signing_alg_values_supported":["RS256"]
            }"#,
        )
        .expect("metadata")
    }

    #[test]
    fn discovery_url_avoids_double_slash_for_path_issuers() {
        assert_eq!(
            super::discovery_url("https://id.example.test/tenant/"),
            "https://id.example.test/tenant/.well-known/openid-configuration"
        );
        assert_eq!(
            super::discovery_url("https://id.example.test"),
            "https://id.example.test/.well-known/openid-configuration"
        );
    }

    #[test]
    fn validates_issuer_and_endpoints() {
        let metadata = base_metadata();
        assert!(metadata.validate("https://id.example.test", false).is_ok());
        assert!(
            metadata
                .validate("https://other.example.test", false)
                .is_err()
        );
    }

    #[test]
    fn rejects_unsupported_response_and_grant_types() {
        let mut metadata = base_metadata();
        metadata.response_types_supported = vec!["token".to_owned()];
        assert!(metadata.validate("https://id.example.test", false).is_err());
        let mut metadata = base_metadata();
        metadata.grant_types_supported = vec!["client_credentials".to_owned()];
        assert!(metadata.validate("https://id.example.test", false).is_err());
    }

    #[test]
    fn rejects_missing_required_capabilities() {
        let mut metadata = base_metadata();
        metadata.code_challenge_methods_supported = vec!["plain".to_owned()];
        assert!(metadata.validate("https://id.example.test", false).is_err());
        let mut metadata = base_metadata();
        metadata.id_token_signing_alg_values_supported = vec!["HS256".to_owned()];
        assert!(metadata.validate("https://id.example.test", false).is_err());
    }
}
