//! Minimal public-client/native backend configuration (no client secret).
//!
//! The mobile app opens the authorization URL in the system browser; the
//! backend receives `code` and `code_verifier` and exchanges them without a
//! client secret. This example only prints the authorization request.

use neosdk::neoid::{ClientAuth, HttpClientConfig, NeoIdClient, NeoIdConfig};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let issuer = required("NEOID_ISSUER")?;
    let client_id = required("NEOID_CLIENT_ID")?;
    let redirect_uri = required("NEOID_REDIRECT_URI")?;
    let allow_loopback_http = std::env::var("NEOID_ALLOW_LOOPBACK_HTTP")
        .map(|value| value == "true")
        .unwrap_or(false);

    let client = NeoIdClient::discover(
        NeoIdConfig::new(issuer, client_id, ClientAuth::Public, redirect_uri)
            .with_native_redirects()
            .with_offline_access(false)
            .with_http(HttpClientConfig {
                allow_loopback_http,
                ..HttpClientConfig::default()
            }),
    )
    .await?;

    let request = client.begin_authorization()?;
    let mut endpoint = request.url.clone();
    endpoint.set_query(None);
    endpoint.set_fragment(None);
    println!("authorization_endpoint = {endpoint}");
    println!(
        "Keep state, nonce and pkce_verifier out of logs and pass them to the backend securely."
    );
    Ok(())
}

fn required(name: &str) -> Result<String, Box<dyn std::error::Error>> {
    std::env::var(name).map_err(|_| format!("missing environment variable {name}").into())
}
