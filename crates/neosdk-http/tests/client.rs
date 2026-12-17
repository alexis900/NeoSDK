//! Integration tests for the HTTP client against a local mock server.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use neosdk_core::{SdkError, TransportErrorKind};
use neosdk_http::{HttpClient, HttpClientConfig, HttpMethod, RetryPolicy};
use serde_json::{Value, json};
use tokio::net::TcpListener;

#[derive(Clone, Default)]
struct MockState {
    retry_hits: Arc<AtomicUsize>,
    limited_hits: Arc<AtomicUsize>,
    limited_long_hits: Arc<AtomicUsize>,
    post_hits: Arc<AtomicUsize>,
}

async fn start_server() -> (MockState, String) {
    let state = MockState::default();
    let app = Router::new()
        .route("/json", get(json_handler))
        .route("/echo", get(echo_handler))
        .route("/problem", get(problem_handler))
        .route("/retry", get(retry_handler))
        .route("/limited", get(limited_handler))
        .route("/limited-long", get(limited_long_handler))
        .route("/limited-date", get(limited_date_handler))
        .route("/retry-post", post(post_handler))
        .route("/large", get(large_handler))
        .route("/redirect", get(redirect_handler))
        .route("/not-modified", get(not_modified_handler))
        .route("/problem-mismatch", get(problem_mismatch_handler))
        .route("/problem-minimal", get(problem_minimal_handler))
        .route("/slow", get(slow_handler))
        .with_state(state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (state, format!("http://{address}"))
}

fn config() -> HttpClientConfig {
    HttpClientConfig {
        allow_loopback_http: true,
        user_agent_product: "http-test/1.0".to_owned(),
        retry: RetryPolicy {
            max_retries: 2,
            base_delay: Duration::from_millis(1),
            max_delay: Duration::from_millis(5),
        },
        ..HttpClientConfig::default()
    }
}

async fn json_handler() -> Json<Value> {
    Json(json!({"ok": true}))
}

async fn echo_handler(headers: HeaderMap) -> Json<Value> {
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let request_id = headers
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    Json(json!({"user_agent": user_agent, "request_id": request_id}))
}

async fn problem_handler() -> Response {
    (
        StatusCode::FORBIDDEN,
        [(header::CONTENT_TYPE, "application/problem+json")],
        r#"{"type":"urn:test:forbidden","title":"Forbidden","status":403,"required_permission":"neohub.app.read"}"#,
    )
        .into_response()
}

async fn retry_handler(State(state): State<MockState>) -> Response {
    let hit = state.retry_hits.fetch_add(1, Ordering::SeqCst) + 1;
    if hit < 3 {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "0")],
            "try later",
        )
            .into_response()
    } else {
        (StatusCode::OK, Json(json!({"attempts": hit}))).into_response()
    }
}

async fn limited_handler(State(state): State<MockState>) -> Response {
    state.limited_hits.fetch_add(1, Ordering::SeqCst);
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, "0")],
        "slow down",
    )
        .into_response()
}

async fn limited_long_handler(State(state): State<MockState>) -> Response {
    state.limited_long_hits.fetch_add(1, Ordering::SeqCst);
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, "3600")],
        "slow down for an hour",
    )
        .into_response()
}

async fn limited_date_handler() -> Response {
    let date = httpdate::fmt_http_date(SystemTime::now() - Duration::from_secs(5));
    (
        StatusCode::TOO_MANY_REQUESTS,
        [(header::RETRY_AFTER, &date)],
        "slow down",
    )
        .into_response()
}

async fn not_modified_handler() -> Response {
    (StatusCode::NOT_MODIFIED, [(header::ETAG, "\"rev-1\"")], "").into_response()
}

async fn problem_mismatch_handler() -> Response {
    (
        StatusCode::FORBIDDEN,
        [(
            header::CONTENT_TYPE,
            "Application/Problem+JSON; charset=utf-8",
        )],
        r#"{"status":401,"detail":"secret-detail","secret_extension":"secret-value"}"#,
    )
        .into_response()
}

async fn problem_minimal_handler() -> Response {
    (
        StatusCode::BAD_REQUEST,
        [(header::CONTENT_TYPE, "application/problem+json")],
        r#"{"detail":"minimal"}"#,
    )
        .into_response()
}

async fn post_handler(State(state): State<MockState>) -> Response {
    state.post_hits.fetch_add(1, Ordering::SeqCst);
    (StatusCode::SERVICE_UNAVAILABLE, "unavailable").into_response()
}

async fn large_handler() -> String {
    "x".repeat(100)
}

async fn redirect_handler() -> Response {
    (
        StatusCode::FOUND,
        [(header::LOCATION, "http://127.0.0.1/elsewhere")],
    )
        .into_response()
}

async fn slow_handler() -> Json<Value> {
    tokio::time::sleep(Duration::from_millis(200)).await;
    Json(json!({"slow": true}))
}

#[tokio::test]
async fn gets_json_and_sends_user_agent_and_correlation_id() {
    let (_, base) = start_server().await;
    let client = HttpClient::new(config()).expect("client");
    let response = client
        .request_url(HttpMethod::Get, &format!("{base}/echo"))
        .expect("request")
        .correlation_id("req-123")
        .send()
        .await
        .expect("response");
    let body: Value = response.json().expect("json");
    assert_eq!(body["request_id"], "req-123");
    let user_agent = body["user_agent"].as_str().expect("user agent");
    assert!(user_agent.contains("http-test/1.0"));
    assert!(user_agent.contains("NeoSDK/"));

    let json_response = client
        .request_url(HttpMethod::Get, &format!("{base}/json"))
        .expect("request")
        .send()
        .await
        .expect("response");
    let json: Value = json_response.json().expect("json");
    assert_eq!(json["ok"], true);
}

#[tokio::test]
async fn maps_problem_json_to_structured_error() {
    let (_, base) = start_server().await;
    let client = HttpClient::new(config()).expect("client");
    let error = client
        .request_url(HttpMethod::Get, &format!("{base}/problem"))
        .expect("request")
        .send()
        .await
        .expect_err("problem");
    match error {
        SdkError::Api(problem) => {
            assert_eq!(problem.kind, "urn:test:forbidden");
            assert_eq!(problem.status, 403);
            assert_eq!(problem.title, "Forbidden");
            assert_eq!(
                problem.extension_str("required_permission"),
                Some("neohub.app.read")
            );
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[tokio::test]
async fn retries_safe_requests_but_not_mutations() {
    let (state, base) = start_server().await;
    let client = HttpClient::new(config()).expect("client");
    let response = client
        .request_url(HttpMethod::Get, &format!("{base}/retry"))
        .expect("request")
        .send()
        .await
        .expect("response after retries");
    let body: Value = response.json().expect("json");
    assert_eq!(body["attempts"], 3);
    assert_eq!(state.retry_hits.load(Ordering::SeqCst), 3);

    let error = client
        .request_url(HttpMethod::Post, &format!("{base}/retry-post"))
        .expect("request")
        .send()
        .await
        .expect_err("post error");
    assert!(matches!(error, SdkError::Api(problem) if problem.status == 503));
    assert_eq!(state.post_hits.load(Ordering::SeqCst), 1);

    // Only an explicit idempotency marker enables retries for mutations.
    state.post_hits.store(0, Ordering::SeqCst);
    let error = client
        .request_url(HttpMethod::Post, &format!("{base}/retry-post"))
        .expect("request")
        .idempotent(true)
        .header("idempotency-key", "retry-key")
        .send()
        .await
        .expect_err("post error after retries");
    assert!(matches!(error, SdkError::Api(problem) if problem.status == 503));
    assert_eq!(state.post_hits.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn rate_limit_is_returned_with_retry_after_after_bounded_retries() {
    let (state, base) = start_server().await;
    let client = HttpClient::new(config()).expect("client");
    let error = client
        .request_url(HttpMethod::Get, &format!("{base}/limited"))
        .expect("request")
        .send()
        .await
        .expect_err("rate limited");
    match error {
        SdkError::RateLimited { retry_after } => {
            assert_eq!(retry_after, Some(Duration::ZERO));
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(state.limited_hits.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn enforces_body_limit_and_rejects_redirects() {
    let (_, base) = start_server().await;
    let client = HttpClient::new(config()).expect("client");
    let error = client
        .request_url(HttpMethod::Get, &format!("{base}/large"))
        .expect("request")
        .max_response_bytes(16)
        .send()
        .await
        .expect_err("too large");
    assert!(matches!(
        error,
        SdkError::Transport(transport) if transport.kind == TransportErrorKind::ResponseTooLarge
    ));
    let error = client
        .request_url(HttpMethod::Get, &format!("{base}/redirect"))
        .expect("request")
        .send()
        .await
        .expect_err("redirect");
    assert!(matches!(
        error,
        SdkError::Transport(transport) if transport.kind == TransportErrorKind::Protocol
    ));
}

#[tokio::test]
async fn maps_problem_json_with_http_status_and_redacts_debug() {
    let (_, base) = start_server().await;
    let client = HttpClient::new(config()).expect("client");
    let error = client
        .request_url(HttpMethod::Get, &format!("{base}/problem-mismatch"))
        .expect("request")
        .send()
        .await
        .expect_err("problem mismatch");
    match &error {
        SdkError::Api(problem) => {
            assert_eq!(problem.status, 403);
            assert_eq!(problem.kind, "about:blank");
            assert_eq!(problem.title, "Forbidden");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    let debug = format!("{error:?}");
    assert!(!debug.contains("secret-detail"));
    assert!(!debug.contains("secret-value"));

    let error = client
        .request_url(HttpMethod::Get, &format!("{base}/problem-minimal"))
        .expect("request")
        .send()
        .await
        .expect_err("minimal problem");
    assert!(matches!(
        error,
        SdkError::Api(problem) if problem.status == 400 && problem.title == "Bad Request"
    ));
}

#[tokio::test]
async fn allows_not_modified_but_rejects_other_redirects() {
    let (_, base) = start_server().await;
    let client = HttpClient::new(config()).expect("client");
    let response = client
        .request_url(HttpMethod::Get, &format!("{base}/not-modified"))
        .expect("request")
        .header("if-none-match", "\"rev-1\"")
        .send()
        .await
        .expect("304 response");
    assert_eq!(response.status(), 304);
    assert_eq!(response.header("etag"), Some("\"rev-1\""));
}

#[tokio::test]
async fn retry_after_supports_http_dates_and_refuses_excessive_delays() {
    let (state, base) = start_server().await;
    let client = HttpClient::new(config()).expect("client");
    let error = client
        .request_url(HttpMethod::Get, &format!("{base}/limited-date"))
        .expect("request")
        .retry(RetryPolicy::none())
        .send()
        .await
        .expect_err("rate limited date");
    assert!(matches!(
        error,
        SdkError::RateLimited {
            retry_after: Some(delay)
        } if delay == Duration::ZERO
    ));

    let error = client
        .request_url(HttpMethod::Get, &format!("{base}/limited-long"))
        .expect("request")
        .send()
        .await
        .expect_err("long rate limit");
    assert!(matches!(
        error,
        SdkError::RateLimited {
            retry_after: Some(delay)
        } if delay == Duration::from_secs(60)
    ));
    assert_eq!(state.limited_long_hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn total_timeout_covers_retries_and_sleeps() {
    let (_, base) = start_server().await;
    let client = HttpClient::new(config()).expect("client");
    let started = Instant::now();
    let error = client
        .request_url(HttpMethod::Get, &format!("{base}/slow"))
        .expect("request")
        .timeout(Duration::from_millis(100))
        .retry(RetryPolicy {
            max_retries: 2,
            base_delay: Duration::from_millis(1),
            max_delay: Duration::from_millis(5),
        })
        .send()
        .await
        .expect_err("timeout");
    assert!(matches!(
        error,
        SdkError::Transport(transport) if transport.kind == TransportErrorKind::Timeout
    ));
    assert!(started.elapsed() < Duration::from_millis(200));
}

#[tokio::test]
async fn maps_tls_handshake_failure_without_retrying() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("addr");
    let accepts = Arc::new(AtomicUsize::new(0));
    let accepts_clone = accepts.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            accepts_clone.fetch_add(1, Ordering::SeqCst);
            let _ = stream.try_write(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        }
    });
    let client = HttpClient::new(config()).expect("client");
    let error = client
        .request_url(HttpMethod::Get, &format!("https://{address}/"))
        .expect("request")
        .send()
        .await
        .expect_err("tls failure");
    assert!(
        matches!(
            error,
            SdkError::Transport(ref transport) if transport.kind == TransportErrorKind::Tls
        ),
        "unexpected error: {error:?}"
    );
    assert_eq!(accepts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn rejects_invalid_headers_auth_and_ca_but_validates_marker_pem() {
    let (_, base) = start_server().await;
    let client = HttpClient::new(config()).expect("client");
    for (name, value) in [
        ("bad name", "value"),
        ("x-test", "bad\r\nvalue"),
        ("authorization", "Bearer injected"),
    ] {
        let error = client
            .request_url(HttpMethod::Get, &format!("{base}/json"))
            .expect("request")
            .header(name, value)
            .send()
            .await
            .expect_err("invalid header");
        assert!(matches!(error, SdkError::Configuration(_)));
    }
    let error = client
        .request_url(HttpMethod::Get, &format!("{base}/json"))
        .expect("request")
        .bearer(&neosdk_core::SecretString::new("bad\ntoken"))
        .send()
        .await
        .expect_err("invalid bearer");
    assert!(matches!(error, SdkError::Configuration(_)));
    let error = client
        .request_url(HttpMethod::Get, &format!("{base}/json"))
        .expect("request")
        .basic_auth("bad:user", &neosdk_core::SecretString::new("secret"))
        .send()
        .await
        .expect_err("invalid basic username");
    assert!(matches!(error, SdkError::Configuration(_)));

    let mut bad_ca = config();
    bad_ca.additional_root_ca_pem =
        Some(b"-----BEGIN CERTIFICATE-----\nnot-base64!!!\n-----END CERTIFICATE-----".to_vec());
    assert!(matches!(
        HttpClient::new(bad_ca),
        Err(SdkError::Configuration(_))
    ));
}

#[tokio::test]
async fn rejects_invalid_ca_insecure_remote_urls_and_timeouts() {
    let mut bad_ca = config();
    bad_ca.additional_root_ca_pem = Some(b"not a certificate".to_vec());
    assert!(matches!(
        HttpClient::new(bad_ca),
        Err(SdkError::Configuration(_))
    ));

    let (_, base) = start_server().await;
    let client = HttpClient::new(config()).expect("client");
    let error = client
        .request_url(HttpMethod::Get, "http://example.test/")
        .expect("request")
        .send()
        .await
        .expect_err("remote http");
    assert!(matches!(error, SdkError::Configuration(_)));

    let error = client
        .request_url(HttpMethod::Get, &format!("{base}/slow"))
        .expect("request")
        .timeout(Duration::from_millis(20))
        .retry(RetryPolicy::none())
        .send()
        .await
        .expect_err("timeout");
    assert!(matches!(
        error,
        SdkError::Transport(transport) if transport.kind == TransportErrorKind::Timeout
    ));
}
