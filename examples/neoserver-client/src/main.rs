//! Minimal optional NeoServer client: capabilities, delegated bearer token and
//! an optional cursor-paginated GET.
//!
//! Required environment:
//! - `NEOSERVER_BASE_URL` (for example `https://server.home.arpa/api`)
//!
//! Optional environment:
//! - `NEOSERVER_TOKEN` (delegated NeoID bearer token; never printed)
//! - `NEOSERVER_RESOURCE_PATH` (resource path to fetch a page from)
//! - `NEOSERVER_ALLOW_LOOPBACK` (`true` only for local development/tests)

use std::sync::Arc;

use neosdk::http::HttpClientConfig;
use neosdk::neoserver::{
    BearerTokenSource, CursorPage, NeoServerClient, NeoServerConfig, PageRequest,
};
use neosdk::{SdkError, SecretString};
use serde_json::Value;

struct EnvToken(Option<SecretString>);

impl BearerTokenSource for EnvToken {
    fn token(&self) -> Option<SecretString> {
        self.0.clone()
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let base_url = required("NEOSERVER_BASE_URL")?;
    let allow_loopback = std::env::var("NEOSERVER_ALLOW_LOOPBACK")
        .map(|value| value == "true")
        .unwrap_or(false);
    let mut config = NeoServerConfig::new(base_url).with_http(HttpClientConfig {
        allow_loopback_http: allow_loopback,
        user_agent_product: "example-neoserver/0.3.0".to_owned(),
        ..HttpClientConfig::default()
    });
    if let Ok(token) = std::env::var("NEOSERVER_TOKEN") {
        config = config.with_bearer(Arc::new(EnvToken(Some(SecretString::new(token)))));
    }
    let client = NeoServerClient::new(config)?;

    let capabilities = client.capabilities().await?;
    println!("api_version = {}", capabilities.api_version);
    for capability in &capabilities.capabilities {
        println!("capability = {} v{}", capability.name, capability.version);
    }

    if let Ok(path) = std::env::var("NEOSERVER_RESOURCE_PATH") {
        let page: CursorPage<Value> = client
            .get_page(&path, &PageRequest::new().with_limit(25))
            .await?;
        println!("items = {}", page.items.len());
        println!("has_next = {}", page.has_next());
    }

    match NeoServerClient::client_credentials() {
        Err(SdkError::Unsupported { capability }) => {
            println!("machine_to_machine = unsupported ({capability})");
        }
        Err(error) => println!("machine_to_machine = error ({error})"),
        Ok(()) => println!("machine_to_machine = supported"),
    }
    Ok(())
}

fn required(name: &str) -> Result<String, Box<dyn std::error::Error>> {
    std::env::var(name).map_err(|_| format!("missing environment variable {name}").into())
}
