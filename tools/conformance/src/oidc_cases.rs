//! OIDC conformance checks: PKCE vectors and ID token validation with a mock provider.

use std::path::Path;

use anyhow::{Context, Result, bail};
use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use neosdk_core::{ProtocolError, SdkError, SecretString, pkce_challenge};
use neosdk_http::HttpClientConfig;
use neosdk_oidc::{ClientAuth, OidcClient, OidcConfig};
use serde_json::{Map, Value, json};

use crate::load_json;

pub(crate) fn run_pkce(fixtures: &Path) -> Result<()> {
    let root = load_json(&fixtures.join("oidc/pkce.json"))?;
    for vector in root["vectors"].as_array().context("vectors array")? {
        let verifier = vector["verifier"].as_str().context("verifier")?;
        let expected = vector["challenge"].as_str().context("challenge")?;
        let actual = pkce_challenge(verifier);
        if actual != expected {
            bail!("PKCE mismatch: expected {expected}, got {actual}");
        }
    }
    Ok(())
}

#[derive(Clone)]
struct MockState {
    metadata: Value,
    jwks: Value,
}

pub(crate) async fn run_id_token_cases(fixtures: &Path) -> Result<()> {
    let key_doc = load_json(&fixtures.join("keys/test-rsa-2048.json"))?;
    let pem = key_doc["private_key_pem"]
        .as_str()
        .context("private key pem")?;
    let jwk = key_doc["jwk"].clone();
    let kid = key_doc["kid"].as_str().unwrap_or("test-kid-1").to_owned();
    let encoding = EncodingKey::from_rsa_pem(pem.as_bytes()).context("test key")?;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .context("bind mock provider")?;
    let address = listener.local_addr().context("mock address")?;
    let issuer = format!("http://{address}");
    let metadata = json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/oauth2/authorize"),
        "token_endpoint": format!("{issuer}/oauth2/token"),
        "jwks_uri": format!("{issuer}/.well-known/jwks.json"),
        "code_challenge_methods_supported": ["S256"],
        "id_token_signing_alg_values_supported": ["RS256"]
    });
    let state = MockState {
        metadata,
        jwks: json!({"keys": [jwk]}),
    };
    let app = Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/.well-known/jwks.json", get(jwks))
        .with_state(state);
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let http = HttpClientConfig {
        allow_loopback_http: true,
        ..HttpClientConfig::default()
    };
    let config = OidcConfig::new(
        issuer.clone(),
        "neohub",
        ClientAuth::Public,
        "https://app.example.test/callback",
    )
    .with_scopes(["openid"])
    .with_http(http);
    let client = OidcClient::discover(config).await?;

    let cases_doc = load_json(&fixtures.join("oidc/id_token_cases.json"))?;
    let expected_nonce = cases_doc["expected_nonce"]
        .as_str()
        .unwrap_or("expected-nonce")
        .to_owned();
    let base_claims = cases_doc["base_claims"]
        .as_object()
        .context("base_claims object")?
        .clone();
    let now = unix_now();

    for case in cases_doc["cases"].as_array().context("cases array")? {
        let name = case["name"].as_str().unwrap_or("case");
        let token = sign_case(&issuer, &kid, &encoding, &base_claims, case, now)?;
        let result = client
            .validate_id_token(&token, Some(&SecretString::new(expected_nonce.clone())))
            .await;
        let actual = classify(result);
        let expected = case["expected"].as_str().unwrap_or_default();
        if actual != expected {
            bail!("{name}: expected {expected}, got {actual}");
        }
    }
    server.abort();
    Ok(())
}

fn sign_case(
    issuer: &str,
    default_kid: &str,
    encoding: &EncodingKey,
    base_claims: &Map<String, Value>,
    case: &Value,
    now: i64,
) -> Result<String> {
    let mut claims = Map::new();
    for (key, value) in base_claims {
        claims.insert(key.clone(), resolve_placeholder(value, issuer, now));
    }
    claims.insert("exp".to_owned(), json!(now + 600));
    claims.insert("iat".to_owned(), json!(now));
    if let Some(overrides) = case.get("overrides").and_then(Value::as_object) {
        for (key, value) in overrides {
            if key == "exp_offset" {
                claims.insert("exp".to_owned(), json!(now + value.as_i64().unwrap_or(0)));
            } else if key == "iat_offset" {
                claims.insert("iat".to_owned(), json!(now + value.as_i64().unwrap_or(0)));
            } else if key == "nbf_offset" {
                claims.insert("nbf".to_owned(), json!(now + value.as_i64().unwrap_or(0)));
            } else {
                claims.insert(key.clone(), resolve_placeholder(value, issuer, now));
            }
        }
    }
    if let Some(omit) = case.get("omit").and_then(Value::as_array) {
        for key in omit.iter().filter_map(Value::as_str) {
            claims.remove(key);
        }
    }
    let header_overrides = case.get("header").and_then(Value::as_object);
    let alg = match header_overrides
        .and_then(|header| header.get("alg"))
        .and_then(Value::as_str)
    {
        Some("HS256") => Algorithm::HS256,
        _ => Algorithm::RS256,
    };
    let kid = header_overrides
        .and_then(|header| header.get("kid"))
        .and_then(Value::as_str)
        .unwrap_or(default_kid)
        .to_owned();
    let header = Header {
        typ: Some("JWT".to_owned()),
        alg,
        kid: Some(kid),
        jku: header_overrides
            .and_then(|header| header.get("jku"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        x5u: header_overrides
            .and_then(|header| header.get("x5u"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        ..Header::default()
    };
    let token = if alg == Algorithm::HS256 {
        encode(
            &header,
            &claims,
            &EncodingKey::from_secret(b"conformance-secret"),
        )?
    } else {
        encode(&header, &claims, encoding)?
    };
    if case["sign"].as_str() == Some("mutate") {
        let (prefix, signature) = token.rsplit_once('.').context("jwt signature")?;
        let mut chars: Vec<char> = signature.chars().collect();
        chars[0] = if chars[0] == 'A' { 'B' } else { 'A' };
        let mutated: String = chars.into_iter().collect();
        Ok(format!("{prefix}.{mutated}"))
    } else {
        Ok(token)
    }
}

fn resolve_placeholder(value: &Value, issuer: &str, now: i64) -> Value {
    match value.as_str() {
        Some("${issuer}") => json!(issuer),
        Some("${now}") => json!(now),
        Some("${client_id}") => json!("neohub"),
        _ => value.clone(),
    }
}

fn classify(result: Result<neosdk_oidc::IdTokenClaims, SdkError>) -> &'static str {
    match result {
        Ok(_) => "ok",
        Err(SdkError::Protocol(ProtocolError::InvalidToken)) => "invalid_token",
        Err(SdkError::Protocol(ProtocolError::InvalidNonce)) => "invalid_nonce",
        Err(_) => "other",
    }
}

async fn discovery(State(state): State<MockState>) -> Json<Value> {
    Json(state.metadata)
}

async fn jwks(State(state): State<MockState>) -> Json<Value> {
    Json(state.jwks)
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_secs()).unwrap_or(0))
}
