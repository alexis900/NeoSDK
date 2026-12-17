//! Mock NeoID-like OpenID Provider for integration tests.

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
use neosdk_core::pkce_challenge;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use url::Url;

#[derive(Clone)]
pub enum MockAuth {
    Basic { client_id: String, secret: String },
    Public { client_id: String },
    Post { client_id: String, secret: String },
}

#[derive(Clone)]
pub struct TokenData {
    pub sub: String,
    pub org: String,
    pub org_id: String,
    pub permissions: Vec<String>,
    pub name: String,
    pub email: String,
}

struct CodeData {
    redirect_uri: String,
    challenge: String,
    nonce: String,
    data: TokenData,
}

struct KeyMaterial {
    encoding: EncodingKey,
    jwk: Value,
}

struct OpState {
    issuer: String,
    auth: MockAuth,
    key: KeyMaterial,
    active_kid: String,
    codes: HashMap<String, CodeData>,
    access_tokens: HashMap<String, TokenData>,
    refresh_tokens: HashMap<String, TokenData>,
    used_refresh: HashSet<String>,
    revoked_refresh: HashSet<String>,
    jwks_fetches: usize,
    revoke_requests: Vec<String>,
    reject_exchange: bool,
    fail_refresh: bool,
    userinfo_reject: bool,
    last_access: Option<String>,
    last_refresh: Option<String>,
    refresh_nonce: Option<String>,
}

#[derive(Clone)]
pub struct MockOp {
    state: Arc<Mutex<OpState>>,
}

impl MockOp {
    fn lock(&self) -> std::sync::MutexGuard<'_, OpState> {
        self.state.lock().expect("mock state")
    }

    pub async fn start(auth: MockAuth) -> (Self, String) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("addr");
        let issuer = format!("http://{address}");
        let key = load_key();
        let op = Self {
            state: Arc::new(Mutex::new(OpState {
                issuer: issuer.clone(),
                auth,
                key,
                active_kid: "test-kid-1".to_owned(),
                codes: HashMap::new(),
                access_tokens: HashMap::new(),
                refresh_tokens: HashMap::new(),
                used_refresh: HashSet::new(),
                revoked_refresh: HashSet::new(),
                jwks_fetches: 0,
                revoke_requests: Vec::new(),
                reject_exchange: false,
                fail_refresh: false,
                userinfo_reject: false,
                last_access: None,
                last_refresh: None,
                refresh_nonce: None,
            })),
        };
        let app = Router::new()
            .route("/.well-known/openid-configuration", get(discovery))
            .route("/.well-known/jwks.json", get(jwks))
            .route("/oauth2/token", post(token))
            .route("/oauth2/userinfo", get(userinfo))
            .route("/oauth2/revoke", post(revoke))
            .with_state(op.clone());
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (op, issuer)
    }

    pub fn issue_code_from_url(&self, url: &Url) -> (String, String) {
        let query: HashMap<String, String> = url.query_pairs().into_owned().collect();
        assert_eq!(query.get("response_type").map(String::as_str), Some("code"));
        assert_eq!(
            query.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        let state_value = query.get("state").expect("state").clone();
        let nonce = query.get("nonce").expect("nonce").clone();
        let challenge = query.get("code_challenge").expect("challenge").clone();
        let redirect_uri = query.get("redirect_uri").expect("redirect").clone();
        let code = format!("code-{}", neosdk_core::random_token().expose_secret());
        let mut mock = self.lock();
        mock.codes.insert(
            code.clone(),
            CodeData {
                redirect_uri,
                challenge,
                nonce,
                data: TokenData {
                    sub: "0190f2f4-0000-7000-8000-000000000001".to_owned(),
                    org: "homelab".to_owned(),
                    org_id: "0190f2f4-0000-7000-8000-000000000002".to_owned(),
                    permissions: vec!["neohub.app.read".to_owned(), "neohub.app.manage".to_owned()],
                    name: "Ada".to_owned(),
                    email: "ada@example.test".to_owned(),
                },
            },
        );
        (code, state_value)
    }

    pub fn set_active_kid(&self, kid: &str) {
        self.lock().active_kid = kid.to_owned();
    }

    pub fn set_reject_exchange(&self, reject: bool) {
        self.lock().reject_exchange = reject;
    }

    pub fn set_fail_refresh(&self, fail: bool) {
        self.lock().fail_refresh = fail;
    }

    pub fn set_userinfo_reject(&self, reject: bool) {
        self.lock().userinfo_reject = reject;
    }

    pub fn set_refresh_nonce(&self, nonce: Option<&str>) {
        self.lock().refresh_nonce = nonce.map(str::to_owned);
    }

    pub fn jwks_fetches(&self) -> usize {
        self.lock().jwks_fetches
    }

    pub fn revoke_requests(&self) -> Vec<String> {
        self.lock().revoke_requests.clone()
    }

    pub fn last_access(&self) -> String {
        self.lock().last_access.clone().expect("last access")
    }

    pub fn last_refresh(&self) -> String {
        self.lock().last_refresh.clone().expect("last refresh")
    }

    pub fn sign_id_token(&self, claims: &Value, kid: Option<&str>) -> String {
        let state = self.lock();
        let kid = kid.unwrap_or(&state.active_kid);
        let header = Header {
            typ: Some("JWT".to_owned()),
            alg: Algorithm::RS256,
            kid: Some(kid.to_owned()),
            ..Header::default()
        };
        encode(&header, claims, &state.key.encoding).expect("sign id token")
    }
}

impl OpState {
    fn validate_client_auth(&self, headers: &HeaderMap, form: &HashMap<String, String>) -> bool {
        match &self.auth {
            MockAuth::Basic { client_id, secret } => {
                let decoded = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.strip_prefix("Basic "))
                    .and_then(|value| STANDARD.decode(value).ok())
                    .and_then(|bytes| String::from_utf8(bytes).ok());
                decoded.as_deref() == Some(&format!("{client_id}:{secret}"))
                    && !form.contains_key("client_secret")
            }
            MockAuth::Public { client_id } => {
                headers.get(header::AUTHORIZATION).is_none()
                    && form.get("client_id").map(String::as_str) == Some(client_id.as_str())
                    && !form.contains_key("client_secret")
            }
            MockAuth::Post { client_id, secret } => {
                headers.get(header::AUTHORIZATION).is_none()
                    && form.get("client_id").map(String::as_str) == Some(client_id.as_str())
                    && form.get("client_secret").map(String::as_str) == Some(secret.as_str())
            }
        }
    }

    fn issue_tokens(&mut self, data: &TokenData, nonce: Option<&str>) -> Value {
        let access = format!("access-{}", neosdk_core::random_token().expose_secret());
        let refresh = format!("refresh-{}", neosdk_core::random_token().expose_secret());
        self.access_tokens.insert(access.clone(), data.clone());
        self.refresh_tokens.insert(refresh.clone(), data.clone());
        self.last_access = Some(access.clone());
        self.last_refresh = Some(refresh.clone());
        let now = now_unix();
        let mut claims = json!({
            "iss": self.issuer,
            "sub": data.sub,
            "aud": match &self.auth {
                MockAuth::Basic { client_id, .. } | MockAuth::Public { client_id } | MockAuth::Post { client_id, .. } => client_id,
            },
            "exp": now + 600,
            "iat": now,
            "auth_time": now - 10,
            "amr": ["pwd"],
            "aal": 2,
            "acr": "urn:neoid:aal2",
            "sid": "sid-1",
            "org": data.org,
            "org_id": data.org_id,
            "permissions": data.permissions,
            "name": data.name,
            "email": data.email
        });
        if let Some(nonce) = nonce {
            claims["nonce"] = json!(nonce);
        }
        let header = Header {
            typ: Some("JWT".to_owned()),
            alg: Algorithm::RS256,
            kid: Some(self.active_kid.clone()),
            ..Header::default()
        };
        let id_token = encode(&header, &claims, &self.key.encoding).expect("id token");
        json!({
            "access_token": access,
            "token_type": "Bearer",
            "expires_in": 600,
            "refresh_token": refresh,
            "id_token": id_token,
            "scope": "openid profile email offline_access"
        })
    }
}

fn load_key() -> KeyMaterial {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/keys/test-rsa-2048.json");
    let content = std::fs::read_to_string(path).expect("test key fixture");
    let document: Value = serde_json::from_str(&content).expect("test key json");
    let pem = document["private_key_pem"].as_str().expect("pem");
    KeyMaterial {
        encoding: EncodingKey::from_rsa_pem(pem.as_bytes()).expect("encoding key"),
        jwk: document["jwk"].clone(),
    }
}

async fn discovery(State(op): State<MockOp>) -> Json<Value> {
    let state = op.lock();
    Json(json!({
        "issuer": state.issuer,
        "authorization_endpoint": format!("{}/oauth2/authorize", state.issuer),
        "token_endpoint": format!("{}/oauth2/token", state.issuer),
        "userinfo_endpoint": format!("{}/oauth2/userinfo", state.issuer),
        "jwks_uri": format!("{}/.well-known/jwks.json", state.issuer),
        "revocation_endpoint": format!("{}/oauth2/revoke", state.issuer),
        "end_session_endpoint": format!("{}/oauth2/logout", state.issuer),
        "code_challenge_methods_supported": ["S256"],
        "id_token_signing_alg_values_supported": ["RS256"],
        "token_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post", "none"]
    }))
}

async fn jwks(State(op): State<MockOp>) -> Json<Value> {
    let mut state = op.lock();
    state.jwks_fetches += 1;
    let mut jwk = state.key.jwk.clone();
    jwk["kid"] = json!(state.active_kid);
    Json(json!({"keys": [jwk]}))
}

async fn token(
    State(op): State<MockOp>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let mut state = op.lock();
    if !state.validate_client_auth(&headers, &form) {
        return oauth_error("invalid_client");
    }
    let grant = form.get("grant_type").map(String::as_str).unwrap_or("");
    match grant {
        "authorization_code" => {
            let code = form.get("code").cloned().unwrap_or_default();
            let Some(data) = state.codes.remove(&code) else {
                return oauth_error("invalid_grant");
            };
            if data.redirect_uri != form.get("redirect_uri").cloned().unwrap_or_default() {
                return oauth_error("invalid_grant");
            }
            let verifier = form.get("code_verifier").cloned().unwrap_or_default();
            if pkce_challenge(&verifier) != data.challenge || state.reject_exchange {
                return oauth_error("invalid_grant");
            }
            let tokens = state.issue_tokens(&data.data, Some(&data.nonce));
            (StatusCode::OK, Json(tokens)).into_response()
        }
        "refresh_token" => {
            let token = form.get("refresh_token").cloned().unwrap_or_default();
            if state.fail_refresh
                || state.used_refresh.contains(&token)
                || state.revoked_refresh.contains(&token)
            {
                return oauth_error("invalid_grant");
            }
            let Some(data) = state.refresh_tokens.get(&token).cloned() else {
                return oauth_error("invalid_grant");
            };
            state.used_refresh.insert(token);
            let nonce = state.refresh_nonce.clone();
            let tokens = state.issue_tokens(&data, nonce.as_deref());
            (StatusCode::OK, Json(tokens)).into_response()
        }
        _ => oauth_error("unsupported_grant_type"),
    }
}

fn oauth_error(code: &str) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({"error": code, "error_description": "verifier mismatch"})),
    )
        .into_response()
}

async fn userinfo(State(op): State<MockOp>, headers: HeaderMap) -> Response {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .unwrap_or("")
        .to_owned();
    let state = op.lock();
    if state.userinfo_reject {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(data) = state.access_tokens.get(&token) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    (
        StatusCode::OK,
        Json(json!({
            "sub": data.sub,
            "name": data.name,
            "email": data.email,
            "org": data.org,
            "org_id": data.org_id,
            "permissions": data.permissions
        })),
    )
        .into_response()
}

async fn revoke(State(op): State<MockOp>, Form(form): Form<HashMap<String, String>>) -> Response {
    let token = form.get("token").cloned().unwrap_or_default();
    let mut state = op.lock();
    state.revoke_requests.push(token.clone());
    state.revoked_refresh.insert(token);
    StatusCode::OK.into_response()
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_secs()).unwrap_or(0))
}
