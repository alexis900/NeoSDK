//! Shared primitives for NeoSDK: errors, configuration validation, secrets,
//! cryptographic helpers and identity types.

pub mod config;
pub mod crypto;
pub mod error;
pub mod problem;
pub mod secret;
pub mod types;
pub mod version;

pub use config::{
    ConfigError, parse_base_url, parse_issuer, parse_redirect_uri, validate_endpoint,
};
pub use crypto::{
    CryptoError, TokenCipher, constant_time_eq, pkce_challenge, random_token, sha256,
};
pub use error::{AuthenticationError, ProtocolError, SdkError, TransportError, TransportErrorKind};
pub use problem::ProblemDetails;
pub use secret::SecretString;
pub use types::{
    Assurance, Organization, OrganizationId, PermissionSet, Principal, Profile, Subject,
};
pub use version::{SDK_VERSION, user_agent};
