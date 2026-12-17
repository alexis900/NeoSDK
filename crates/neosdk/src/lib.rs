//! NeoSDK facade: stable re-exports and feature-gated integration modules.
//!
//! Default features enable the NeoID profile (`neoid`). For a smaller
//! footprint disable default features and enable only what is needed.

pub use neosdk_core as core;
pub use neosdk_core::{
    Assurance, AuthenticationError, ConfigError, CryptoError, Organization, OrganizationId,
    PermissionSet, Principal, ProblemDetails, Profile, ProtocolError, SdkError, SecretString,
    Subject, TokenCipher, TransportError, TransportErrorKind,
};

#[cfg(feature = "http")]
pub use neosdk_http as http;
#[cfg(feature = "neoid")]
pub use neosdk_neoid as neoid;
#[cfg(feature = "neoserver")]
pub use neosdk_neoserver as neoserver;
#[cfg(feature = "neoid")]
pub use neosdk_oidc as oidc;
#[cfg(feature = "session")]
pub use neosdk_session as session;

/// Canonical SDK version.
pub const VERSION: &str = neosdk_core::SDK_VERSION;

#[cfg(test)]
mod tests {
    use super::VERSION;

    #[test]
    fn version_is_declared() {
        assert_eq!(VERSION, env!("CARGO_PKG_VERSION"));
    }
}
