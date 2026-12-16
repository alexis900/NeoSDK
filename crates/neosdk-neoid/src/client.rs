//! NeoID profile client wrapping the generic OIDC client.

use neosdk_core::{SdkError, SecretString};
use neosdk_oidc::{OidcClient, TokenSet};
use url::Url;

use crate::config::NeoIdConfig;
use crate::identity::{NeoIdIdentity, identity_from_claims, identity_from_userinfo};

/// Successful NeoID login/refresh with identity and tokens.
#[derive(Debug, Clone)]
pub struct NeoIdLogin {
    /// Normalized NeoID identity.
    pub identity: NeoIdIdentity,
    /// Token set returned by NeoID (secrets redacted in `Debug`).
    pub tokens: TokenSet,
}

/// NeoID relying party client.
#[derive(Clone)]
pub struct NeoIdClient {
    config: NeoIdConfig,
    oidc: OidcClient,
}

impl std::fmt::Debug for NeoIdClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("NeoIdClient")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl NeoIdClient {
    /// Validates configuration and discovers NeoID endpoints.
    ///
    /// # Errors
    ///
    /// Returns configuration, transport or protocol errors.
    pub async fn discover(config: NeoIdConfig) -> Result<Self, SdkError> {
        let oidc_config = config.to_oidc_config()?;
        let oidc = OidcClient::discover(oidc_config).await?;
        Ok(Self { config, oidc })
    }

    /// Validated NeoID configuration.
    #[must_use]
    pub fn config(&self) -> &NeoIdConfig {
        &self.config
    }

    /// Underlying generic OIDC client.
    #[must_use]
    pub fn oidc(&self) -> &OidcClient {
        &self.oidc
    }

    /// Builds the NeoID authorization URL with PKCE, state and nonce.
    ///
    /// # Errors
    ///
    /// Returns a protocol error if the URL cannot be built.
    pub fn begin_authorization(&self) -> Result<neosdk_oidc::AuthorizationRequest, SdkError> {
        self.oidc.begin_authorization()
    }

    /// Exchanges an authorization code, validates tokens/UserInfo and returns
    /// the normalized NeoID identity.
    ///
    /// # Errors
    ///
    /// Returns authentication, protocol, transport or organization errors.
    pub async fn exchange_code(
        &self,
        code: &str,
        redirect_uri: &str,
        pkce_verifier: &SecretString,
        expected_nonce: &SecretString,
    ) -> Result<NeoIdLogin, SdkError> {
        let (tokens, claims) = self
            .oidc
            .exchange_code_with_claims(code, redirect_uri, pkce_verifier, expected_nonce)
            .await?;
        let info = self.oidc.userinfo(&tokens.access_token).await?;
        let identity = identity_from_claims(
            &claims,
            Some(&info),
            self.config.expected_organization_id.as_ref(),
        )?;
        Ok(NeoIdLogin { identity, tokens })
    }

    /// Validates a standalone ID token (for example in a native backend flow).
    ///
    /// # Errors
    ///
    /// Returns protocol, JWKS, transport or organization errors.
    pub async fn validate_id_token(
        &self,
        id_token: &str,
        expected_nonce: Option<&SecretString>,
    ) -> Result<NeoIdIdentity, SdkError> {
        let claims = self
            .oidc
            .validate_id_token(id_token, expected_nonce)
            .await?;
        identity_from_claims(&claims, None, self.config.expected_organization_id.as_ref())
    }

    /// Rotates a refresh token, revalidates UserInfo and returns the updated
    /// identity.
    ///
    /// # Errors
    ///
    /// Returns authentication, protocol, transport or organization errors.
    pub async fn refresh(
        &self,
        refresh_token: &SecretString,
        expected_nonce: Option<&SecretString>,
    ) -> Result<NeoIdLogin, SdkError> {
        let (tokens, claims) = self
            .oidc
            .refresh_with_claims(refresh_token, expected_nonce)
            .await?;
        let info = self.oidc.userinfo(&tokens.access_token).await?;
        let identity = match claims.as_ref() {
            Some(claims) => identity_from_claims(
                claims,
                Some(&info),
                self.config.expected_organization_id.as_ref(),
            )?,
            None => identity_from_userinfo(&info, self.config.expected_organization_id.as_ref())?,
        };
        Ok(NeoIdLogin { identity, tokens })
    }

    /// Fetches current UserInfo and normalizes it as a NeoID identity.
    ///
    /// # Errors
    ///
    /// Returns authentication, protocol, transport or organization errors.
    pub async fn userinfo(&self, access_token: &SecretString) -> Result<NeoIdIdentity, SdkError> {
        let info = self.oidc.userinfo(access_token).await?;
        identity_from_userinfo(&info, self.config.expected_organization_id.as_ref())
    }

    /// Revokes a refresh token at NeoID.
    ///
    /// # Errors
    ///
    /// Returns transport/API errors or [`SdkError::Unsupported`].
    pub async fn revoke_refresh(&self, refresh_token: &SecretString) -> Result<(), SdkError> {
        self.oidc.revoke(refresh_token, Some("refresh_token")).await
    }

    /// Builds the RP-initiated logout URL.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Unsupported`] if NeoID metadata lacks an end-session
    /// endpoint.
    pub fn end_session_url(&self, id_token_hint: &str) -> Result<Url, SdkError> {
        self.oidc.end_session_url(id_token_hint)
    }

    /// Capability not offered by NeoID 0.x; always returns `Unsupported`.
    ///
    /// # Errors
    ///
    /// Always returns [`SdkError::Unsupported`] for `client_credentials`.
    pub fn client_credentials() -> Result<(), SdkError> {
        Err(SdkError::Unsupported {
            capability: "client_credentials",
        })
    }
}
