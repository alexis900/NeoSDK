//! NeoID profile on top of the generic OIDC client.

mod client;
mod config;
mod identity;

pub use client::{NeoIdClient, NeoIdLogin};
pub use config::NeoIdConfig;
pub use identity::{NeoIdIdentity, identity_from_claims, identity_from_userinfo};
pub use neosdk_oidc::{
    AuthorizationRequest, ClientAuth, HttpClientConfig, IdTokenClaims, TokenSet, UserInfo,
};
