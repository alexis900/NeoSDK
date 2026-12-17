//! Optional NeoServer API client: versioning, capabilities, cursor pagination,
//! ETag/If-Match, idempotent retries and delegated bearer tokens.
//!
//! This crate does not implement sync, outbox, conflict resolution or events;
//! those remain responsibilities of each application.

mod capabilities;
mod client;
mod config;
mod page;
mod request;

pub use capabilities::{Capability, ServerCapabilities, ServerLimits};
pub use client::NeoServerClient;
pub use config::{
    API_VERSION_HEADER, AuthSource, BearerTokenSource, DEFAULT_API_VERSION, DEFAULT_MAX_PAGE_SIZE,
    DEFAULT_MAX_RESPONSE_BYTES, MAX_MAX_PAGE_SIZE, NeoServerConfig, SUPPORTED_API_VERSIONS,
};
pub use neosdk_http::{HttpClientConfig, HttpMethod, RetryPolicy};
pub use page::{CursorPage, PageRequest};
pub use request::{NeoServerRequest, NeoServerResponse};
