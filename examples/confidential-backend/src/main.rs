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
    let mut endpoint = request.url.clone();
    endpoint.set_query(None);
    endpoint.set_fragment(None);
    println!("authorization_endpoint = {endpoint}");
    println!(
        "Generated state, nonce and pkce_verifier ({} bytes of secret material); \
         store them securely until the callback and never log them.",
        request.state.expose_secret().len()
            + request.nonce.expose_secret().len()
            + request.pkce_verifier.expose_secret().len()
    );
    Ok(())
}

fn required(name: &str) -> Result<String, Box<dyn std::error::Error>> {
    std::env::var(name).map_err(|_| format!("missing environment variable {name}").into())
}
