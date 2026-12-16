//! Integration tests for NeoIdClient against a mock NeoID provider.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use neosdk_core::{OrganizationId, SdkError, SecretString, pkce_challenge};
use neosdk_neoid::{ClientAuth, HttpClientConfig, NeoIdClient, NeoIdConfig};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use url::Url;

type Shared = Arc<Mutex<OpState>>;

struct OpState {
    issuer: String,
    encoding: EncodingKey,
    jwk: Value,
    codes: HashMap<String, CodeData>,
    access_tokens: HashMap<String, Value>,
    refresh_tokens: HashMap<String, Value>,
    used_refresh: HashSet<String>,
    revoked: HashSet<String>,
    jwks_fetches: usize,
    revoke_requests: Vec<String>,
}

#[derive(Clone)]
struct CodeData {
    redirect_uri: String,
    challenge: String,
    nonce: String,
    access_token: String,
}

async fn start() -> (Shared, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("addr");
    let issuer = format!("http://{address}");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/keys/test-rsa-2048.json");
    let document: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("key")).expect("key json");
    let encoding = EncodingKey::from_rsa_pem(
        document["private_key_pem"]
            .as_str()
            .expect("pem")
            .as_bytes(),
    )
    .expect("encoding");
    let state = Arc::new(Mutex::new(OpState {
        issuer: issuer.clone(),
        encoding,
        jwk: document["jwk"].clone(),
        codes: HashMap::new(),
        access_tokens: HashMap::new(),
        refresh_tokens: HashMap::new(),
        used_refresh: HashSet::new(),
        revoked: HashSet::new(),
        jwks_fetches: 0,
        revoke_requests: Vec::new(),
    }));
    let app = Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/.well-known/jwks.json", get(jwks))
        .route("/oauth2/token", post(token))
        .route("/oauth2/userinfo", get(userinfo))
        .route("/oauth2/revoke", post(revoke))
        .with_state(state.clone());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (state, issuer)
}

async fn discovery(State(state): State<Shared>) -> Json<Value> {
    let issuer = state.lock().expect("state").issuer.clone();
    Json(json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/oauth2/authorize"),
        "token_endpoint": format!("{issuer}/oauth2/token"),
        "userinfo_endpoint": format!("{issuer}/oauth2/userinfo"),
        "jwks_uri": format!("{issuer}/.well-known/jwks.json"),
        "revocation_endpoint": format!("{issuer}/oauth2/revoke"),
        "end_session_endpoint": format!("{issuer}/oauth2/logout"),
        "code_challenge_methods_supported": ["S256"],
        "id_token_signing_alg_values_supported": ["RS256"]
    }))
}

async fn jwks(State(state): State<Shared>) -> Json<Value> {
    let mut guard = state.lock().expect("state");
    guard.jwks_fetches += 1;
    Json(json!({"keys": [guard.jwk.clone()]}))
}

async fn token(
    State(state): State<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let BasicAuth { client_id, secret } = parse_basic(&headers).unwrap_or(BasicAuth {
        client_id: String::new(),
        secret: String::new(),
    });
    if client_id != "neohub" || secret != "client-secret" || form.contains_key("client_secret") {
        return oauth_error();
    }
    let mut guard = state.lock().expect("state");
    match form.get("grant_type").map(String::as_str).unwrap_or("") {
        "authorization_code" => {
            let code = form.get("code").cloned().unwrap_or_default();
            let Some(data) = guard.codes.remove(&code) else {
                return oauth_error();
            };
            if data.redirect_uri != form.get("redirect_uri").cloned().unwrap_or_default() {
                return oauth_error();
            }
            let verifier = form.get("code_verifier").cloned().unwrap_or_default();
            if pkce_challenge(&verifier) != data.challenge {
                return oauth_error();
            }
            let tokens = issue_tokens(&mut guard, &data.access_token, Some(&data.nonce));
            (StatusCode::OK, Json(tokens)).into_response()
        }
        "refresh_token" => {
            let token = form.get("refresh_token").cloned().unwrap_or_default();
            if guard.used_refresh.contains(&token) || guard.revoked.contains(&token) {
                return oauth_error();
            }
            let Some(claims) = guard.refresh_tokens.get(&token).cloned() else {
                return oauth_error();
            };
            guard.used_refresh.insert(token);
            let access = format!("access-{}", neosdk_core::random_token().expose_secret());
            let tokens = issue_tokens_with_claims(&mut guard, claims, access, None);
            (StatusCode::OK, Json(tokens)).into_response()
        }
        _ => oauth_error(),
    }
}

struct BasicAuth {
    client_id: String,
    secret: String,
}

fn parse_basic(headers: &HeaderMap) -> Option<BasicAuth> {
    let decoded = headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Basic ")
        .and_then(|value| STANDARD.decode(value).ok())
        .and_then(|bytes| String::from_utf8(bytes).ok())?;
    let (client_id, secret) = decoded.split_once(':')?;
    Some(BasicAuth {
        client_id: client_id.to_owned(),
        secret: secret.to_owned(),
    })
}

fn oauth_error() -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error": "invalid_grant", "error_description": "mock rejection"})),
    )
        .into_response()
}

fn issue_tokens(guard: &mut OpState, access: &str, nonce: Option<&str>) -> Value {
    let claims = json!({
        "sub": "0190f2f4-0000-7000-8000-000000000001",
        "org": "homelab",
        "org_id": "0190f2f4-0000-7000-8000-000000000002",
        "permissions": ["neohub.app.read", "neohub.app.manage"],
        "name": "Ada",
        "email": "ada@example.test"
    });
    let access = access.to_owned();
    issue_tokens_with_claims(guard, claims, access, nonce)
}

fn issue_tokens_with_claims(
    guard: &mut OpState,
    claims: Value,
    access: String,
    nonce: Option<&str>,
) -> Value {
    let refresh = format!("refresh-{}", neosdk_core::random_token().expose_secret());
    guard.access_tokens.insert(access.clone(), claims.clone());
    guard.refresh_tokens.insert(refresh.clone(), claims.clone());
    let now = unix_now();
    let mut id_claims = claims;
    id_claims["iss"] = json!(guard.issuer);
    id_claims["aud"] = json!("neohub");
    id_claims["exp"] = json!(now + 600);
    id_claims["iat"] = json!(now);
    id_claims["auth_time"] = json!(now - 30);
    id_claims["amr"] = json!(["pwd", "totp"]);
    id_claims["aal"] = json!(2);
    id_claims["acr"] = json!("urn:neoid:aal2");
    id_claims["sid"] = json!("sid-1");
    if let Some(nonce) = nonce {
        id_claims["nonce"] = json!(nonce);
    }
    let header = Header {
        typ: Some("JWT".to_owned()),
        alg: Algorithm::RS256,
        kid: Some("test-kid-1".to_owned()),
        ..Header::default()
    };
    let id_token = encode(&header, &id_claims, &guard.encoding).expect("id token");
    json!({
        "access_token": access,
        "token_type": "Bearer",
        "expires_in": 600,
        "refresh_token": refresh,
        "id_token": id_token,
        "scope": "openid profile email offline_access neohub.app.read neohub.app.manage"
    })
}

async fn userinfo(State(state): State<Shared>, headers: HeaderMap) -> Response {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .unwrap_or("")
        .to_owned();
    let guard = state.lock().expect("state");
    let Some(claims) = guard.access_tokens.get(&token) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    (
        StatusCode::OK,
        Json(json!({
            "sub": claims["sub"],
            "name": "Ada",
            "email": "ada@example.test",
            "org": claims["org"],
            "org_id": claims["org_id"],
            "permissions": claims["permissions"]
        })),
    )
        .into_response()
}

async fn revoke(
    State(state): State<Shared>,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let token = form.get("token").cloned().unwrap_or_default();
    let mut guard = state.lock().expect("state");
    guard.revoke_requests.push(token.clone());
    guard.revoked.insert(token);
    StatusCode::OK.into_response()
}

fn issue_code(state: &Shared, auth_url: &Url) -> (String, String) {
    let query: HashMap<String, String> = auth_url.query_pairs().into_owned().collect();
    let code = format!("code-{}", neosdk_core::random_token().expose_secret());
    let state_value = query.get("state").expect("state").clone();
    state.lock().expect("state").codes.insert(
        code.clone(),
        CodeData {
            redirect_uri: query.get("redirect_uri").expect("redirect").clone(),
            challenge: query.get("code_challenge").expect("challenge").clone(),
            nonce: query.get("nonce").expect("nonce").clone(),
            access_token: format!("access-{}", neosdk_core::random_token().expose_secret()),
        },
    );
    (code, state_value)
}

fn config(issuer: &str, expected_org: OrganizationId) -> NeoIdConfig {
    let http = HttpClientConfig {
        allow_loopback_http: true,
        ..HttpClientConfig::default()
    };
    NeoIdConfig::new(
        issuer,
        "neohub",
        ClientAuth::ConfidentialSecret(SecretString::new("client-secret")),
        "https://hub.example.test/v1/auth/callback",
    )
    .with_application_permissions(["neohub.app.read", "neohub.app.manage"])
    .with_organization("homelab")
    .with_expected_organization(expected_org)
    .with_post_logout_redirect("https://hub.example.test/")
    .with_http(http)
}

#[tokio::test]
async fn full_neoid_login_refresh_userinfo_and_logout() {
    let (state, issuer) = start().await;
    let org: OrganizationId = "0190f2f4-0000-7000-8000-000000000002".parse().expect("org");
    let client = NeoIdClient::discover(config(&issuer, org))
        .await
        .expect("discover");
    let request = client.begin_authorization().expect("authorize");
    let query: HashMap<String, String> = request.url.query_pairs().into_owned().collect();
    assert_eq!(
        query.get("neoid_organization").map(String::as_str),
        Some("homelab")
    );
    let scope = query.get("scope").expect("scope");
    assert!(scope.contains("neohub.app.read"));
    assert!(scope.contains("neohub.app.manage"));
    let (code, _) = issue_code(&state, &request.url);
    let login = client
        .exchange_code(
            &code,
            "https://hub.example.test/v1/auth/callback",
            &request.pkce_verifier,
            &request.nonce,
        )
        .await
        .expect("login");
    assert_eq!(
        login.identity.subject.as_str(),
        "0190f2f4-0000-7000-8000-000000000001"
    );
    assert_eq!(login.identity.organization.slug, "homelab");
    assert_eq!(login.identity.organization.id, org);
    assert!(login.identity.has_permission("neohub.app.read"));
    assert_eq!(login.identity.assurance.aal, 2);
    assert_eq!(login.identity.assurance.amr, vec!["pwd", "totp"]);
    assert_eq!(login.identity.profile.name.as_deref(), Some("Ada"));
    assert_eq!(login.identity.provider_session_id.as_deref(), Some("sid-1"));

    let id_token = login.tokens.id_token.as_ref().expect("id token");
    let validated = client
        .validate_id_token(id_token.expose_secret(), Some(&request.nonce))
        .await
        .expect("validate standalone");
    assert_eq!(validated.organization.id, org);
    assert!(matches!(
        client
            .validate_id_token(id_token.expose_secret(), Some(&SecretString::new("wrong")))
            .await,
        Err(SdkError::Protocol(neosdk_core::ProtocolError::InvalidNonce))
    ));

    let old_refresh = login.tokens.refresh_token.expect("refresh");
    let refreshed = client
        .refresh(&old_refresh, Some(&request.nonce))
        .await
        .expect("refresh");
    assert_ne!(
        old_refresh.expose_secret(),
        refreshed
            .tokens
            .refresh_token
            .as_ref()
            .expect("new refresh")
            .expose_secret()
    );
    assert_eq!(refreshed.identity.subject, login.identity.subject);

    let userinfo = client
        .userinfo(&refreshed.tokens.access_token)
        .await
        .expect("userinfo");
    assert_eq!(userinfo.organization.slug, "homelab");
    client
        .revoke_refresh(refreshed.tokens.refresh_token.as_ref().expect("refresh"))
        .await
        .expect("revoke");
    assert!(!state.lock().expect("state").revoke_requests.is_empty());
    let logout = client
        .end_session_url(id_token.expose_secret())
        .expect("logout");
    let params: HashMap<String, String> = logout.query_pairs().into_owned().collect();
    assert_eq!(
        params.get("post_logout_redirect_uri").map(String::as_str),
        Some("https://hub.example.test/")
    );
    assert!(matches!(
        NeoIdClient::client_credentials(),
        Err(SdkError::Unsupported {
            capability: "client_credentials"
        })
    ));
}

#[tokio::test]
async fn enforces_expected_organization_on_login() {
    let (state, issuer) = start().await;
    let other_org: OrganizationId = "0190f2f4-0000-7000-8000-000000000099".parse().expect("org");
    let client = NeoIdClient::discover(config(&issuer, other_org))
        .await
        .expect("discover");
    let request = client.begin_authorization().expect("authorize");
    let (code, _) = issue_code(&state, &request.url);
    let error = client
        .exchange_code(
            &code,
            "https://hub.example.test/v1/auth/callback",
            &request.pkce_verifier,
            &request.nonce,
        )
        .await
        .expect_err("wrong org");
    assert!(matches!(error, SdkError::OrganizationScope));
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_secs()).unwrap_or(0))
}
