//! Stable error taxonomy shared by every module.

use std::time::Duration;

use thiserror::Error;

use crate::config::ConfigError;
use crate::crypto::CryptoError;
use crate::problem::ProblemDetails;

/// Top-level SDK error. `Debug` and `Display` never include secrets.
#[derive(Debug, Clone, Error)]
#[non_exhaustive]
pub enum SdkError {
    /// Invalid configuration or URL.
    #[error(transparent)]
    Configuration(#[from] ConfigError),
    /// Authentication flow or session is not valid.
    #[error(transparent)]
    Authentication(#[from] AuthenticationError),
    /// Caller lacks the required permission.
    #[error("missing permission: {required_permission}")]
    Authorization {
        /// Permission required by the application.
        required_permission: &'static str,
    },
    /// Resource belongs to a different organization than the session.
    #[error("resource is outside the session organization")]
    OrganizationScope,
    /// Cryptographic setup or operation failed.
    #[error(transparent)]
    Crypto(#[from] CryptoError),
    /// Network or HTTP transport failure.
    #[error(transparent)]
    Transport(#[from] TransportError),
    /// Server asked the caller to slow down.
    #[error("rate limited")]
    RateLimited {
        /// Server-provided delay, when available.
        retry_after: Option<Duration>,
    },
    /// Structured API error response.
    #[error(transparent)]
    Api(Box<ProblemDetails>),
    /// Invalid OIDC/HTTP protocol data.
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    /// Requested capability is not supported by the provider or SDK.
    #[error("unsupported capability: {capability}")]
    Unsupported {
        /// Capability name.
        capability: &'static str,
    },
    /// The host failed to read or persist its own data.
    #[error("storage operation failed")]
    Storage,
}

impl From<ProblemDetails> for SdkError {
    fn from(problem: ProblemDetails) -> Self {
        Self::Api(Box::new(problem))
    }
}

/// Authentication failures.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum AuthenticationError {
    /// No session was presented.
    #[error("not authenticated")]
    NotAuthenticated,
    /// Session expired, was revoked or failed revalidation.
    #[error("session expired or revoked")]
    SessionExpired,
    /// Login state is unknown, reused or expired.
    #[error("invalid or expired login state")]
    InvalidState,
    /// Token endpoint rejected the grant with an HTTP status.
    #[error("token request rejected ({0})")]
    TokenRejected(u16),
    /// Access token was revoked or rejected by UserInfo.
    #[error("access token revoked")]
    Revoked,
}

/// Protocol-level failures.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProtocolError {
    /// Token signature, algorithm, issuer, audience or expiry invalid.
    #[error("invalid token")]
    InvalidToken,
    /// Token nonce does not match the expected value.
    #[error("invalid token nonce")]
    InvalidNonce,
    /// JWKS document is invalid or has no usable key.
    #[error("invalid JWKS")]
    InvalidJwks,
    /// Provider returned a malformed response.
    #[error("invalid provider response")]
    InvalidResponse,
    /// Provider omitted a required token.
    #[error("missing token in provider response")]
    MissingToken,
}

/// Coarse transport error kind without URLs or secrets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportErrorKind {
    /// Request exceeded its timeout.
    Timeout,
    /// Connection or DNS failure.
    Connect,
    /// TLS verification or handshake failure.
    Tls,
    /// HTTP protocol error or unexpected redirect.
    Protocol,
    /// Response body exceeded the configured limit.
    ResponseTooLarge,
    /// Request URL is invalid.
    InvalidUrl,
    /// Other transport failure.
    Other,
}

/// Transport failure with a sanitized kind.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("transport error: {kind:?}")]
pub struct TransportError {
    /// Error category.
    pub kind: TransportErrorKind,
}

impl TransportError {
    /// Builds a transport error for a kind.
    #[must_use]
    pub const fn new(kind: TransportErrorKind) -> Self {
        Self { kind }
    }

    /// Whether a retry could reasonably succeed.
    #[must_use]
    pub const fn is_retryable(&self) -> bool {
        matches!(
            self.kind,
            TransportErrorKind::Timeout | TransportErrorKind::Connect | TransportErrorKind::Other
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{ProtocolError, SdkError, TransportError, TransportErrorKind};

    #[test]
    fn errors_have_stable_codes_without_secrets() {
        let error = SdkError::Protocol(ProtocolError::InvalidNonce);
        assert_eq!(error.to_string(), "invalid token nonce");
        assert_eq!(format!("{error:?}"), "Protocol(InvalidNonce)");
        let transport = TransportError::new(TransportErrorKind::Timeout);
        assert!(transport.is_retryable());
        assert!(!TransportError::new(TransportErrorKind::Tls).is_retryable());
    }
}
