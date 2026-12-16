//! Minimal confidential backend flow that prints a NeoID authorization URL.
//!
//! Required environment:
//! - `NEOID_ISSUER`
//! - `NEOID_CLIENT_ID`
//! - `NEOID_CLIENT_SECRET` (the example never prints it)
//! - `NEOID_REDIRECT_URI`

use neosdk::SecretString;
use neosdk::neoid::{ClientAuth, NeoIdClient, NeoIdConfig};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let issuer = required("NEOID_ISSUER")?;
    let client_id = required("NEOID_CLIENT_ID")?;
    let secret = required("NEOID_CLIENT_SECRET")?;
    let redirect_uri = required("NEOID_REDIRECT_URI")?;

    let client = NeoIdClient::discover(
        NeoIdConfig::new(
            issuer,
            client_id,
            ClientAuth::ConfidentialSecret(SecretString::new(secret)),
            redirect_uri,
        )
        .with_organization("homelab")
        .with_application_permissions(["neohub.app.read"]),
    )
    .await?;

    let request = client.begin_authorization()?;
    println!("authorization_url = {}", request.url);
    println!("state = {}", request.state.expose_secret());
    println!("nonce = {}", request.nonce.expose_secret());
    println!("pkce_verifier = {}", request.pkce_verifier.expose_secret());
    println!("Store the three secrets securely until the callback; never log them.");
    Ok(())
}

fn required(name: &str) -> Result<String, Box<dyn std::error::Error>> {
    std::env::var(name).map_err(|_| format!("missing environment variable {name}").into())
}
