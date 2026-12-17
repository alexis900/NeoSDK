//! OIDC relying party client: discovery, authorization, tokens and logout.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jsonwebtoken::{Algorithm, Validation, decode, decode_header};
use neosdk_core::{
    AuthenticationError, ProtocolError, SdkError, SecretString, TransportError, TransportErrorKind,
    pkce_challenge, random_token, sha256,
};
use neosdk_http::{HttpClient, HttpMethod, HttpResponse, RetryPolicy};
use serde::Deserialize;
use tokio::sync::OnceCell;
use url::Url;

use crate::claims::IdTokenClaims;
use crate::config::{ClientAuth, OidcConfig};
use crate::jwks::JwksCache;
use crate::metadata::{Endpoints, ProviderMetadata, discovery_url};
use crate::types::{AuthorizationRequest, TokenSet, UserInfo};
use crate::unix_now;

const CLOCK_SKEW_SECONDS: u64 = 60;
const MAX_ID_TOKEN_BYTES: usize = 16 * 1024;

type RefreshOutcome = Result<(TokenSet, Option<IdTokenClaims>), SdkError>;

struct RefreshFlight {
    cell: Arc<OnceCell<RefreshOutcome>>,
    participants: usize,
}

type RefreshFlights = Arc<Mutex<HashMap<[u8; 32], RefreshFlight>>>;

struct RefreshFlightGuard {
    key: [u8; 32],
    cell: Arc<OnceCell<RefreshOutcome>>,
    flights: RefreshFlights,
}

impl Drop for RefreshFlightGuard {
    fn drop(&mut self) {
        let mut flights = self
            .flights
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = flights.get_mut(&self.key)
            && Arc::ptr_eq(&entry.cell, &self.cell)
        {
            entry.participants = entry.participants.saturating_sub(1);
            if entry.participants == 0 {
                flights.remove(&self.key);
            }
        }
    }
}

/// Configured OIDC client with cached provider discovery and JWKS.
#[derive(Clone)]
pub struct OidcClient {
    config: OidcConfig,
    metadata: ProviderMetadata,
    endpoints: Endpoints,
    http: HttpClient,
    jwks: JwksCache,
    refresh_flights: RefreshFlights,
}

impl std::fmt::Debug for OidcClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OidcClient")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl OidcClient {
    /// Validates configuration and fetches provider discovery metadata.
    ///
    /// # Errors
    ///
    /// Returns configuration, transport or protocol errors.
    pub async fn discover(config: OidcConfig) -> Result<Self, SdkError> {
        let config = config.validate()?;
        let http = HttpClient::new(config.http.clone())?;
        let discovery = discovery_url(&config.issuer);
        let response = http
            .request_url(HttpMethod::Get, &discovery)?
            .header("accept", "application/json")
            .send()
            .await
            .map_err(map_discovery_error)?;
        let metadata: ProviderMetadata = response
            .json()
            .map_err(|_| SdkError::Protocol(ProtocolError::InvalidResponse))?;
        let endpoints = metadata.validate(&config.issuer, config.http.allow_loopback_http)?;
        let expected_auth_method = match &config.client_auth {
            ClientAuth::Public => "none",
            ClientAuth::ConfidentialSecret(_) => "client_secret_basic",
            ClientAuth::ConfidentialSecretPost(_) => "client_secret_post",
        };
        if !metadata.token_endpoint_auth_methods_supported.is_empty()
            && !metadata
                .token_endpoint_auth_methods_supported
                .iter()
                .any(|method| method == expected_auth_method)
        {
            return Err(SdkError::Protocol(ProtocolError::InvalidResponse));
        }
        let jwks = JwksCache::new(http.clone(), endpoints.jwks.clone());
        Ok(Self {
            config,
            metadata,
            endpoints,
            http,
            jwks,
            refresh_flights: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Validated client configuration.
    #[must_use]
    pub fn config(&self) -> &OidcConfig {
        &self.config
    }

    /// Provider discovery document.
    #[must_use]
    pub fn metadata(&self) -> &ProviderMetadata {
        &self.metadata
    }

    /// Builds the authorization URL and fresh PKCE/state/nonce material.
    ///
    /// # Errors
    ///
    /// Returns a protocol error if the authorization URL cannot be built.
    pub fn begin_authorization(&self) -> Result<AuthorizationRequest, SdkError> {
        let state = random_token();
        let nonce = random_token();
        let verifier = random_token();
        let challenge = pkce_challenge(verifier.expose_secret());
        let mut url = self.endpoints.authorization.clone();
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("client_id", &self.config.client_id)
                .append_pair("redirect_uri", &self.config.redirect_uri)
                .append_pair("response_type", "code")
                .append_pair("scope", &self.config.scopes.join(" "))
                .append_pair("state", state.expose_secret())
                .append_pair("nonce", nonce.expose_secret())
                .append_pair("code_challenge", &challenge)
                .append_pair("code_challenge_method", "S256");
            for (key, value) in &self.config.extra_authorization_params {
                query.append_pair(key, value);
            }
        }
        Ok(AuthorizationRequest {
            url,
            state,
            nonce,
            pkce_verifier: verifier,
        })
    }

    /// Exchanges an authorization code and validates the ID token.
    ///
    /// # Errors
    ///
    /// Returns authentication/protocol/transport errors.
    pub async fn exchange_code(
        &self,
        code: &str,
        redirect_uri: &str,
        pkce_verifier: &SecretString,
        expected_nonce: &SecretString,
    ) -> Result<TokenSet, SdkError> {
        self.exchange_code_with_claims(code, redirect_uri, pkce_verifier, expected_nonce)
            .await
            .map(|(tokens, _)| tokens)
    }

    /// Exchanges an authorization code and returns the validated ID token claims.
    ///
    /// # Errors
    ///
    /// Returns authentication/protocol/transport errors.
    pub async fn exchange_code_with_claims(
        &self,
        code: &str,
        redirect_uri: &str,
        pkce_verifier: &SecretString,
        expected_nonce: &SecretString,
    ) -> Result<(TokenSet, IdTokenClaims), SdkError> {
        if code.trim().is_empty()
            || redirect_uri != self.config.redirect_uri
            || pkce_verifier.is_empty()
            || expected_nonce.is_empty()
        {
            return Err(AuthenticationError::InvalidState.into());
        }
        let form = vec![
            ("grant_type".to_owned(), "authorization_code".to_owned()),
            ("code".to_owned(), code.to_owned()),
            ("redirect_uri".to_owned(), redirect_uri.to_owned()),
            (
                "code_verifier".to_owned(),
                pkce_verifier.expose_secret().to_owned(),
            ),
        ];
        let response = self.post_token(form).await?;
        let raw: RawTokenResponse = response.json()?;
        let id_token = raw
            .id_token
            .as_deref()
            .ok_or(SdkError::Protocol(ProtocolError::MissingToken))?;
        let claims = self
            .validate_id_token_internal(id_token, Some(expected_nonce), true)
            .await?;
        let tokens = raw.into_token_set()?;
        Ok((tokens, claims))
    }

    /// Rotates a refresh token and validates any returned ID token.
    ///
    /// # Errors
    ///
    /// Returns authentication/protocol/transport errors.
    pub async fn refresh(&self, refresh_token: &SecretString) -> Result<TokenSet, SdkError> {
        self.refresh_with_claims(refresh_token, None)
            .await
            .map(|(tokens, _)| tokens)
    }

    /// Rotates a refresh token and returns optional validated ID token claims.
    ///
    /// # Errors
    ///
    /// Returns authentication/protocol/transport errors.
    pub async fn refresh_with_claims(
        &self,
        refresh_token: &SecretString,
        expected_nonce: Option<&SecretString>,
    ) -> Result<(TokenSet, Option<IdTokenClaims>), SdkError> {
        if refresh_token.is_empty() {
            return Err(AuthenticationError::InvalidState.into());
        }
        if expected_nonce.is_some_and(SecretString::is_empty) {
            return Err(ProtocolError::InvalidNonce.into());
        }
        let key = sha256(refresh_token.expose_secret().as_bytes());
        let cell = {
            let mut flights = self
                .refresh_flights
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let entry = flights.entry(key).or_insert_with(|| RefreshFlight {
                cell: Arc::new(OnceCell::new()),
                participants: 0,
            });
            entry.participants += 1;
            entry.cell.clone()
        };
        let _guard = RefreshFlightGuard {
            key,
            cell: cell.clone(),
            flights: self.refresh_flights.clone(),
        };
        let outcome = cell
            .get_or_init(|| self.perform_refresh(refresh_token))
            .await
            .clone();
        let (tokens, claims) = outcome?;
        if let Some(claims) = claims.as_ref() {
            match expected_nonce {
                Some(expected) => {
                    claims.validate_claims(
                        &self.config.issuer,
                        &self.config.client_id,
                        Some(expected),
                        false,
                        unix_now(),
                    )?;
                }
                None if claims.nonce.is_some() => {
                    return Err(ProtocolError::InvalidNonce.into());
                }
                None => {}
            }
        }
        Ok((tokens, claims))
    }

    async fn perform_refresh(&self, refresh_token: &SecretString) -> RefreshOutcome {
        let form = vec![
            ("grant_type".to_owned(), "refresh_token".to_owned()),
            (
                "refresh_token".to_owned(),
                refresh_token.expose_secret().to_owned(),
            ),
        ];
        let response = self.post_token(form).await?;
        let raw: RawTokenResponse = response.json()?;
        let claims = match raw.id_token.as_deref() {
            Some(token) => Some(self.validate_id_token_internal(token, None, false).await?),
            None => None,
        };
        let tokens = raw.into_token_set()?;
        Ok((tokens, claims))
    }

    /// Validates an ID token against cached JWKS and provider claims.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::InvalidToken`] or [`ProtocolError::InvalidNonce`]
    /// for invalid tokens, or JWKS/transport errors.
    pub async fn validate_id_token(
        &self,
        id_token: &str,
        expected_nonce: Option<&SecretString>,
    ) -> Result<IdTokenClaims, SdkError> {
        self.validate_id_token_internal(id_token, expected_nonce, true)
            .await
    }

    /// Fetches UserInfo for an access token.
    ///
    /// # Errors
    ///
    /// Returns [`AuthenticationError::Revoked`] on 401, transport/protocol errors
    /// or [`SdkError::Unsupported`] if the provider has no UserInfo endpoint.
    pub async fn userinfo(&self, access_token: &SecretString) -> Result<UserInfo, SdkError> {
        let endpoint = self
            .endpoints
            .userinfo
            .as_ref()
            .ok_or(SdkError::Unsupported {
                capability: "userinfo",
            })?;
        let result = self
            .http
            .request(HttpMethod::Get, endpoint.clone())
            .bearer(access_token)
            .header("accept", "application/json")
            .send()
            .await;
        let response = result.map_err(map_userinfo_error)?;
        let info: UserInfo = response.json()?;
        if info.subject.trim().is_empty() {
            return Err(ProtocolError::InvalidResponse.into());
        }
        Ok(info)
    }

    /// Revokes a token at the provider revocation endpoint.
    ///
    /// # Errors
    ///
    /// Returns transport/API errors or [`SdkError::Unsupported`].
    pub async fn revoke(
        &self,
        token: &SecretString,
        token_type_hint: Option<&str>,
    ) -> Result<(), SdkError> {
        let endpoint = self
            .endpoints
            .revocation
            .as_ref()
            .ok_or(SdkError::Unsupported {
                capability: "revocation",
            })?
            .clone();
        let mut form = vec![("token".to_owned(), token.expose_secret().to_owned())];
        if let Some(hint) = token_type_hint {
            form.push(("token_type_hint".to_owned(), hint.to_owned()));
        }
        let mut request = self
            .http
            .request(HttpMethod::Post, endpoint)
            .header("accept", "application/json")
            .retry(RetryPolicy::none());
        request = self.with_client_auth(request, &mut form);
        request.form(form).send().await.map_err(map_revoke_error)?;
        Ok(())
    }

    /// Builds the RP-initiated logout URL.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Unsupported`] if the provider has no end-session endpoint.
    pub fn end_session_url(&self, id_token_hint: &str) -> Result<Url, SdkError> {
        let endpoint = self
            .endpoints
            .end_session
            .as_ref()
            .ok_or(SdkError::Unsupported {
                capability: "end_session",
            })?;
        let mut url = endpoint.clone();
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("id_token_hint", id_token_hint);
            if let Some(redirect) = &self.config.post_logout_redirect_uri {
                query.append_pair("post_logout_redirect_uri", redirect);
            }
        }
        Ok(url)
    }

    async fn post_token(&self, mut form: Vec<(String, String)>) -> Result<HttpResponse, SdkError> {
        let mut request = self
            .http
            .request(HttpMethod::Post, self.endpoints.token.clone())
            .header("accept", "application/json")
            .retry(RetryPolicy::none());
        request = self.with_client_auth(request, &mut form);
        request
            .form(form)
            .send()
            .await
            .map_err(map_token_endpoint_error)
    }

    fn with_client_auth<'a>(
        &self,
        request: neosdk_http::HttpRequest<'a>,
        form: &mut Vec<(String, String)>,
    ) -> neosdk_http::HttpRequest<'a> {
        match &self.config.client_auth {
            ClientAuth::Public => {
                form.push(("client_id".to_owned(), self.config.client_id.clone()));
                request
            }
            ClientAuth::ConfidentialSecret(secret) => {
                request.basic_auth(&self.config.client_id, secret)
            }
            ClientAuth::ConfidentialSecretPost(secret) => {
                form.push(("client_id".to_owned(), self.config.client_id.clone()));
                form.push((
                    "client_secret".to_owned(),
                    secret.expose_secret().to_owned(),
                ));
                request
            }
        }
    }

    async fn validate_id_token_internal(
        &self,
        id_token: &str,
        expected_nonce: Option<&SecretString>,
        require_nonce: bool,
    ) -> Result<IdTokenClaims, SdkError> {
        if id_token.is_empty() || id_token.len() > MAX_ID_TOKEN_BYTES {
            return Err(ProtocolError::InvalidToken.into());
        }
        let header = decode_header(id_token).map_err(|_| ProtocolError::InvalidToken)?;
        if header.alg != Algorithm::RS256
            || header.jku.is_some()
            || header.jwk.is_some()
            || header.x5u.is_some()
            || header.x5c.is_some()
            || header.x5t.is_some()
            || header.x5t_s256.is_some()
        {
            return Err(ProtocolError::InvalidToken.into());
        }
        let kid = header.kid.ok_or(ProtocolError::InvalidToken)?;
        let key = self.jwks.key(&kid).await?;
        let mut validation = Validation::new(Algorithm::RS256);
        validation.leeway = CLOCK_SKEW_SECONDS;
        validation.validate_nbf = true;
        validation.set_issuer(&[self.config.issuer.as_str()]);
        validation.set_audience(&[self.config.client_id.as_str()]);
        let mut required = HashSet::new();
        for claim in ["exp", "iat", "iss", "aud", "sub"] {
            required.insert(claim.to_owned());
        }
        validation.required_spec_claims = required;
        let claims = decode::<IdTokenClaims>(id_token, &key, &validation)
            .map_err(|_| ProtocolError::InvalidToken)?
            .claims;
        claims.validate_claims(
            &self.config.issuer,
            &self.config.client_id,
            expected_nonce,
            require_nonce,
            unix_now(),
        )?;
        Ok(claims)
    }
}

#[derive(Deserialize)]
struct RawTokenResponse {
    access_token: String,
    token_type: String,
    expires_in: i64,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
    #[serde(default)]
    scope: String,
}

impl RawTokenResponse {
    fn into_token_set(self) -> Result<TokenSet, SdkError> {
        if self.access_token.is_empty()
            || self.token_type.is_empty()
            || !self.token_type.eq_ignore_ascii_case("bearer")
            || self.expires_in <= 0
        {
            return Err(ProtocolError::InvalidResponse.into());
        }
        let expires_in = Duration::from_secs(
            u64::try_from(self.expires_in).map_err(|_| ProtocolError::InvalidResponse)?,
        );
        let scope = self
            .scope
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        Ok(TokenSet {
            access_token: SecretString::new(self.access_token),
            refresh_token: self.refresh_token.map(SecretString::new),
            id_token: self.id_token.map(SecretString::new),
            token_type: self.token_type,
            expires_in,
            scope,
        })
    }
}

fn map_discovery_error(error: SdkError) -> SdkError {
    match error {
        SdkError::Api(problem) if problem.status >= 500 => {
            SdkError::Transport(TransportError::new(TransportErrorKind::Other))
        }
        SdkError::Api(_) => SdkError::Protocol(ProtocolError::InvalidResponse),
        other => other,
    }
}

fn map_userinfo_error(error: SdkError) -> SdkError {
    match error {
        SdkError::Api(problem) if problem.status == 401 => {
            SdkError::Authentication(AuthenticationError::Revoked)
        }
        SdkError::Api(problem) if problem.status >= 500 => {
            SdkError::Transport(TransportError::new(TransportErrorKind::Other))
        }
        SdkError::Api(problem) => {
            SdkError::Authentication(AuthenticationError::TokenRejected(problem.status))
        }
        other => other,
    }
}

fn map_revoke_error(error: SdkError) -> SdkError {
    match error {
        SdkError::Api(problem) if problem.status >= 500 => {
            SdkError::Transport(TransportError::new(TransportErrorKind::Other))
        }
        SdkError::Api(problem) => {
            SdkError::Authentication(AuthenticationError::TokenRejected(problem.status))
        }
        other => other,
    }
}

fn map_token_endpoint_error(error: SdkError) -> SdkError {
    match error {
        SdkError::Api(problem) if problem.status < 500 => {
            SdkError::Authentication(AuthenticationError::TokenRejected(problem.status))
        }
        SdkError::Api(_) => SdkError::Transport(TransportError::new(TransportErrorKind::Other)),
        SdkError::RateLimited { .. } => {
            SdkError::Authentication(AuthenticationError::TokenRejected(429))
        }
        other => other,
    }
}
