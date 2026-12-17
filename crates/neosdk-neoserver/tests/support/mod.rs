#![allow(dead_code)]
//! Simulated NeoServer for integration tests.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;

#[derive(Clone)]
pub struct MockServer {
    pub state: MockState,
    pub base_url: String,
}

#[derive(Clone, Default)]
pub struct MockState {
    pub capabilities: Arc<Mutex<Value>>,
    pub expected_bearer: Arc<Mutex<Option<String>>>,
    pub response_version: Arc<Mutex<String>>,
    pub hits: Arc<Mutex<HashMap<String, usize>>>,
    pub last_headers: Arc<Mutex<BTreeMap<String, String>>>,
    pub last_query: Arc<Mutex<String>>,
    pub last_body: Arc<Mutex<Value>>,
}

impl MockState {
    pub fn hits(&self, route: &str) -> usize {
        self.hits
            .lock()
            .expect("hits")
            .get(route)
            .copied()
            .unwrap_or(0)
    }

    pub fn hit(&self, route: &str) -> usize {
        let mut hits = self.hits.lock().expect("hits");
        let entry = hits.entry(route.to_owned()).or_default();
        *entry += 1;
        *entry
    }

    pub fn last_headers(&self) -> BTreeMap<String, String> {
        self.last_headers.lock().expect("headers").clone()
    }

    pub fn last_query(&self) -> String {
        self.last_query.lock().expect("query").clone()
    }

    pub fn last_body(&self) -> Value {
        self.last_body.lock().expect("body").clone()
    }

    pub fn clear_hits(&self) {
        self.hits.lock().expect("hits").clear();
    }

    pub fn set_bearer(&self, token: Option<&str>) {
        *self.expected_bearer.lock().expect("bearer") = token.map(str::to_owned);
    }

    pub fn set_capabilities(&self, value: Value) {
        *self.capabilities.lock().expect("capabilities") = value;
    }

    pub fn set_response_version(&self, version: &str) {
        *self.response_version.lock().expect("version") = version.to_owned();
    }
}

pub async fn start() -> MockServer {
    let state = MockState {
        capabilities: Arc::new(Mutex::new(default_capabilities())),
        expected_bearer: Arc::new(Mutex::new(None)),
        response_version: Arc::new(Mutex::new("v1".to_owned())),
        hits: Arc::new(Mutex::new(HashMap::new())),
        last_headers: Arc::new(Mutex::new(BTreeMap::new())),
        last_query: Arc::new(Mutex::new(String::new())),
        last_body: Arc::new(Mutex::new(Value::Null)),
    };
    let app = Router::new()
        .route("/api/capabilities", get(capabilities))
        .route("/api/items", get(items))
        .route("/api/item", get(item_get).put(item_put))
        .route("/api/problem", get(problem_handler))
        .route("/api/problem-mismatch", get(problem_mismatch))
        .route("/api/unauthorized", get(unauthorized))
        .route("/api/not-modified", get(not_modified))
        .route("/api/bad-cursor", get(bad_cursor))
        .route("/api/retry-get", get(retry_get))
        .route("/api/retry-post", post(retry_post))
        .route("/api/limited", get(limited))
        .route("/api/no-content", axum::routing::delete(no_content))
        .route("/api/slow", get(slow))
        .with_state(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    MockServer {
        state,
        base_url: format!("http://{address}/api"),
    }
}

fn default_capabilities() -> Value {
    json!({
        "api_version": "v1",
        "supported_versions": ["v1"],
        "capabilities": [
            {"name": "catalog", "version": 2},
            {"name": "search", "version": 1}
        ],
        "limits": {"default_page_size": 25, "max_page_size": 100}
    })
}

fn capture(headers: &HeaderMap, state: &MockState, route: &str) -> Result<(), Response> {
    let mut captured = BTreeMap::new();
    for (name, value) in headers {
        if let Ok(value) = value.to_str() {
            captured.insert(name.as_str().to_ascii_lowercase(), value.to_owned());
        }
    }
    *state.last_headers.lock().expect("headers") = captured;
    state.hit(route);
    let expected = state.expected_bearer.lock().expect("bearer").clone();
    if let Some(expected) = expected {
        let actual = headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok());
        if actual != Some(format!("Bearer {expected}").as_str()) {
            return Err(problem_response(
                401,
                "urn:test:unauthorized",
                "Unauthorized",
            ));
        }
    }
    Ok(())
}

fn versioned_body(state: &MockState, status: StatusCode, body: Value) -> Response {
    let version = state.response_version.lock().expect("version").clone();
    let mut response = (status, Json(body)).into_response();
    if let Ok(value) = HeaderValue::from_str(&version) {
        response
            .headers_mut()
            .insert(HeaderName::from_static("x-neoserver-api-version"), value);
    }
    response
}

fn problem_response(status: u16, kind: &str, title: &str) -> Response {
    let code = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (
        code,
        [(header::CONTENT_TYPE, "application/problem+json")],
        json!({
            "type": kind,
            "title": title,
            "status": status,
            "detail": "structured problem",
            "required_permission": "neoserver.catalog.read"
        })
        .to_string(),
    )
        .into_response()
}

async fn capabilities(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(response) = capture(&headers, &state, "capabilities") {
        return response;
    }
    let body = state.capabilities.lock().expect("capabilities").clone();
    versioned_body(&state, StatusCode::OK, body)
}

async fn items(
    State(state): State<MockState>,
    headers: HeaderMap,
    uri: axum::http::Uri,
) -> Response {
    if let Err(response) = capture(&headers, &state, "items") {
        return response;
    }
    *state.last_query.lock().expect("query") = uri.query().unwrap_or_default().to_owned();
    let query: HashMap<String, String> = uri
        .query()
        .unwrap_or_default()
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect();
    let body = if query.get("cursor").map(String::as_str) == Some("next-1") {
        json!({"items": [{"id": 3, "name": "third"}], "next_cursor": null, "extra": true})
    } else if query.get("limit").map(String::as_str) == Some("1") {
        json!({"items": [{"id": 1, "name": "first"}], "next_cursor": "next-1"})
    } else {
        json!({"items": [{"id": 1}, {"id": 2}], "next_cursor": null})
    };
    let mut response = versioned_body(&state, StatusCode::OK, body);
    response
        .headers_mut()
        .insert(header::ETAG, "\"list-1\"".parse().expect("etag"));
    response
}

async fn item_get(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(response) = capture(&headers, &state, "item-get") {
        return response;
    }
    let mut response = versioned_body(&state, StatusCode::OK, json!({"id": 1, "name": "item"}));
    response
        .headers_mut()
        .insert(header::ETAG, "\"rev-1\"".parse().expect("etag"));
    response
}

async fn item_put(
    State(state): State<MockState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Err(response) = capture(&headers, &state, "item-put") {
        return response;
    }
    *state.last_body.lock().expect("body") = body;
    let if_match = headers
        .get(header::IF_MATCH)
        .and_then(|value| value.to_str().ok());
    if if_match != Some("\"rev-1\"") {
        return problem_response(412, "urn:test:precondition-failed", "Precondition failed");
    }
    let mut response = versioned_body(&state, StatusCode::OK, json!({"id": 1, "name": "updated"}));
    response
        .headers_mut()
        .insert(header::ETAG, "\"rev-2\"".parse().expect("etag"));
    response
}

async fn problem_handler(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(response) = capture(&headers, &state, "problem") {
        return response;
    }
    let body = json!({
        "type": "urn:test:validation",
        "title": "Invalid request",
        "status": 422,
        "detail": "Some fields are invalid.",
        "required_permission": "neoserver.catalog.read",
        "errors": [{"field": "name", "message": "is required"}]
    });
    let mut response = versioned_body(&state, StatusCode::UNPROCESSABLE_ENTITY, body);
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/problem+json"),
    );
    response
}

async fn unauthorized(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(response) = capture(&headers, &state, "unauthorized") {
        return response;
    }
    let mut response = versioned_body(
        &state,
        StatusCode::UNAUTHORIZED,
        json!({
            "type": "urn:test:unauthorized",
            "title": "Unauthorized",
            "status": 401
        }),
    );
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/problem+json"),
    );
    response
}

async fn problem_mismatch(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(response) = capture(&headers, &state, "problem-mismatch") {
        return response;
    }
    let mut response = versioned_body(
        &state,
        StatusCode::FORBIDDEN,
        json!({
            "type": "urn:test:forbidden",
            "title": "Forbidden",
            "status": 401
        }),
    );
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/problem+json"),
    );
    response
}

async fn not_modified(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(response) = capture(&headers, &state, "not-modified") {
        return response;
    }
    let version = state.response_version.lock().expect("version").clone();
    let mut response = StatusCode::NOT_MODIFIED.into_response();
    if let Ok(value) = HeaderValue::from_str(&version) {
        response
            .headers_mut()
            .insert(HeaderName::from_static("x-neoserver-api-version"), value);
    }
    response
        .headers_mut()
        .insert(header::ETAG, "\"rev-1\"".parse().expect("etag"));
    response
}

async fn bad_cursor(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(response) = capture(&headers, &state, "bad-cursor") {
        return response;
    }
    versioned_body(
        &state,
        StatusCode::OK,
        json!({"items": [], "next_cursor": ""}),
    )
}

async fn retry_get(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(response) = capture(&headers, &state, "retry-get") {
        return response;
    }
    let hit = state.hit("retry-get-attempts");
    if hit < 3 {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "0")],
            "try later",
        )
            .into_response()
    } else {
        versioned_body(&state, StatusCode::OK, json!({"attempts": hit}))
    }
}

async fn retry_post(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(response) = capture(&headers, &state, "retry-post") {
        return response;
    }
    let hit = state.hit("retry-post-attempts");
    if any_idempotency_key(&headers) && hit >= 3 {
        versioned_body(&state, StatusCode::OK, json!({"attempts": hit}))
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "0")],
            "try later",
        )
            .into_response()
    }
}

fn any_idempotency_key(headers: &HeaderMap) -> bool {
    headers.contains_key("idempotency-key")
}

async fn limited(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(response) = capture(&headers, &state, "limited") {
        return response;
    }
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, "0")],
        "slow down",
    )
        .into_response()
}

async fn no_content(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(response) = capture(&headers, &state, "no-content") {
        return response;
    }
    StatusCode::NO_CONTENT.into_response()
}

async fn slow(State(state): State<MockState>, headers: HeaderMap) -> Response {
    if let Err(response) = capture(&headers, &state, "slow") {
        return response;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    versioned_body(&state, StatusCode::OK, json!({"slow": true}))
}
