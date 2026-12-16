//! Generic OpenID Connect relying party primitives for NeoSDK.

mod claims;
mod client;
mod config;
mod jwks;
mod metadata;
mod types;

pub use claims::IdTokenClaims;
pub use client::OidcClient;
pub use config::{ClientAuth, OidcConfig};
pub use metadata::ProviderMetadata;
pub use neosdk_http::HttpClientConfig;
pub use types::{AuthorizationRequest, TokenSet, UserInfo};

pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}
