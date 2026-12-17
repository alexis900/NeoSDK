//! Integration tests against a simulated NeoServer.

mod support;

use std::sync::Arc;
use std::time::Duration;

use neosdk_core::{AuthenticationError, ConfigError, ProtocolError, SdkError, SecretString};
use neosdk_http::{HttpClientConfig, HttpMethod, RetryPolicy};
use neosdk_neoserver::{
    AuthSource, BearerTokenSource, NeoServerClient, NeoServerConfig, PageRequest,
};
use serde::Deserialize;
use serde_json::{Value, json};
use support::{MockServer, start};

struct StaticToken(Option<String>);

impl BearerTokenSource for StaticToken {
    fn token(&self) -> Option<SecretString> {
        self.0.clone().map(SecretString::new)
    }
}

fn http_config() -> HttpClientConfig {
    HttpClientConfig {
        allow_loopback_http: true,
        user_agent_product: "nas/1.0".to_owned(),
        retry: RetryPolicy {
            max_retries: 2,
            base_delay: Duration::from_millis(1),
            max_delay: Duration::from_millis(5),
        },
        ..HttpClientConfig::default()
    }
}

fn client(server: &MockServer) -> NeoServerClient {
    NeoServerClient::new(NeoServerConfig::new(&server.base_url).with_http(http_config()))
        .expect("client")
}

fn client_with_token(server: &MockServer, token: Option<&str>) -> NeoServerClient {
    NeoServerClient::new(
        NeoServerConfig::new(&server.base_url)
            .with_http(http_config())
            .with_bearer(Arc::new(StaticToken(token.map(str::to_owned)))),
    )
    .expect("client")
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct Item {
    id: u32,
    #[serde(default)]
    name: Option<String>,
}

#[tokio::test]
async fn capabilities_negotiate_version_send_headers_and_require_capabilities() {
    let server = start().await;
    server.state.set_bearer(Some("delegated-token"));
    let client = client_with_token(&server, Some("delegated-token"));
    let capabilities = client.capabilities().await.expect("capabilities");
    assert_eq!(capabilities.api_version, "v1");
    assert!(capabilities.supports("catalog", 2));
    assert_eq!(capabilities.limits.max_page_size, Some(100));

    let headers = server.state.last_headers();
    assert_eq!(
        headers.get("x-neoserver-api-version").map(String::as_str),
        Some("v1")
    );
    assert_eq!(
        headers.get("authorization").map(String::as_str),
        Some("Bearer delegated-token")
    );
    let user_agent = headers.get("user-agent").expect("user agent");
    assert!(user_agent.contains("nas/1.0"));
    assert!(user_agent.contains("NeoSDK/"));

    assert!(client.supports("catalog", 2));
    assert!(!client.supports("catalog", 3));
    client
        .require_capability("catalog", 2)
        .await
        .expect("catalog capability");
    let error = client
        .require_capability("missing", 1)
        .await
        .expect_err("missing capability");
    assert!(matches!(
        error,
        SdkError::Unsupported {
            capability: "missing"
        }
    ));
    let debug = format!("{client:?}");
    assert!(!debug.contains("delegated-token"));
}

#[tokio::test]
async fn rejects_incompatible_versions_and_invalid_configuration() {
    let server = start().await;
    let client = client(&server);
    server.state.set_capabilities(json!({
        "api_version": "v2",
        "supported_versions": ["v2"],
        "capabilities": [],
        "limits": {}
    }));
    let error = client
        .capabilities()
        .await
        .expect_err("unsupported version");
    assert!(matches!(
        error,
        SdkError::Unsupported {
            capability: "api_version"
        }
    ));
    assert!(client.cached_capabilities().is_none());

    server.state.set_capabilities(json!({
        "api_version": "v1",
        "capabilities": [{"name": "catalog", "version": 0}]
    }));
    let error = client
        .capabilities()
        .await
        .expect_err("malformed capabilities");
    assert!(matches!(
        error,
        SdkError::Protocol(ProtocolError::InvalidResponse)
    ));

    server.state.set_capabilities(json!({
        "api_version": "v1",
        "supported_versions": ["v1"],
        "capabilities": [{"name": "catalog", "version": 1}]
    }));
    server.state.set_response_version("v2");
    let error = client
        .capabilities()
        .await
        .expect_err("response version mismatch");
    assert!(matches!(
        error,
        SdkError::Unsupported {
            capability: "api_version"
        }
    ));

    let insecure =
        NeoServerConfig::new("http://server.example.test/api").with_http(HttpClientConfig {
            user_agent_product: "app/1.0".to_owned(),
            ..HttpClientConfig::default()
        });
    assert!(matches!(
        NeoServerClient::new(insecure),
        Err(SdkError::Configuration(ConfigError::InvalidValue {
            field: "base_url",
            ..
        }))
    ));
    let unsupported = NeoServerConfig::new("https://server.example.test/api")
        .with_http(HttpClientConfig {
            user_agent_product: "app/1.0".to_owned(),
            ..HttpClientConfig::default()
        })
        .with_api_version("v9");
    assert!(matches!(
        NeoServerClient::new(unsupported),
        Err(SdkError::Configuration(_))
    ));
    let bad_path = NeoServerConfig::new("https://server.example.test/api?x=1");
    assert!(matches!(
        NeoServerClient::new(bad_path),
        Err(SdkError::Configuration(_))
    ));
    let loopback = NeoServerConfig::new("http://127.0.0.1:8080/api").with_http(http_config());
    assert!(NeoServerClient::new(loopback).is_ok());
}

#[tokio::test]
async fn cursor_pagination_is_opaque_and_bounded() {
    let server = start().await;
    let client = client(&server);
    let first: neosdk_neoserver::CursorPage<Item> = client
        .get_page("/items", &PageRequest::new().with_limit(1))
        .await
        .expect("first page");
    assert_eq!(
        first.items,
        vec![Item {
            id: 1,
            name: Some("first".to_owned())
        }]
    );
    assert!(first.has_next());
    let cursor = first.next_cursor.clone().expect("next cursor");
    assert_eq!(server.state.last_query(), "limit=1");

    let second: neosdk_neoserver::CursorPage<Item> = client
        .get_page(
            "/items",
            &PageRequest::new().with_limit(1).with_cursor(cursor),
        )
        .await
        .expect("second page");
    assert_eq!(
        second.items,
        vec![Item {
            id: 3,
            name: Some("third".to_owned())
        }]
    );
    assert!(!second.has_next());
    assert_eq!(server.state.last_query(), "cursor=next-1&limit=1");

    let hits = server.state.hits("items");
    let error = client
        .get_page::<Item>("/items", &PageRequest::new().with_limit(101))
        .await
        .expect_err("limit too large");
    assert!(matches!(error, SdkError::Configuration(_)));
    assert_eq!(server.state.hits("items"), hits);

    let error = client
        .get_page::<Item>("/items", &PageRequest::new().with_cursor("bad\ncursor"))
        .await
        .expect_err("bad cursor");
    assert!(matches!(error, SdkError::Configuration(_)));
}

#[tokio::test]
async fn etag_if_match_and_if_none_match_helpers() {
    let server = start().await;
    let client = client(&server);
    let fetched = client
        .get("/item")
        .if_none_match("\"rev-0\"")
        .send()
        .await
        .expect("get item");
    let etag = fetched.etag().expect("etag").to_owned();
    assert_eq!(etag, "\"rev-1\"");
    assert_eq!(
        server
            .state
            .last_headers()
            .get("if-none-match")
            .map(String::as_str),
        Some("\"rev-0\"")
    );

    let updated = client
        .request(HttpMethod::Put, "/item")
        .if_match(etag)
        .json(&json!({"name": "updated"}))
        .expect("json body")
        .send()
        .await
        .expect("update");
    assert_eq!(updated.status(), 200);
    assert_eq!(updated.etag(), Some("\"rev-2\""));
    assert_eq!(server.state.last_body(), json!({"name": "updated"}));
    assert_eq!(
        server
            .state
            .last_headers()
            .get("if-match")
            .map(String::as_str),
        Some("\"rev-1\"")
    );

    let error = client
        .request(HttpMethod::Put, "/item")
        .if_match("\"stale\"")
        .json(&json!({"name": "stale"}))
        .expect("json body")
        .send()
        .await
        .expect_err("stale etag");
    match error {
        SdkError::Api(problem) => {
            assert_eq!(problem.status, 412);
            assert_eq!(problem.kind, "urn:test:precondition-failed");
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[tokio::test]
async fn maps_problem_json_auth_errors_and_empty_responses() {
    let server = start().await;
    let client = client(&server);
    let error = client.get("/problem").send().await.expect_err("problem");
    match error {
        SdkError::Api(problem) => {
            assert_eq!(problem.status, 422);
            assert_eq!(problem.kind, "urn:test:validation");
            assert_eq!(
                problem.extension_str("required_permission"),
                Some("neoserver.catalog.read")
            );
            assert!(problem.extensions.contains_key("errors"));
        }
        other => panic!("unexpected error: {other:?}"),
    }
    let error = client
        .get("/unauthorized")
        .send()
        .await
        .expect_err("unauthorized");
    assert!(matches!(
        error,
        SdkError::Authentication(AuthenticationError::TokenRejected(401))
    ));

    let response = client
        .request(HttpMethod::Delete, "/no-content")
        .send()
        .await
        .expect("no content");
    assert_eq!(response.status(), 204);
    assert!(response.is_success());
    assert!(response.etag().is_none());
    assert!(matches!(
        response.json::<Value>(),
        Err(SdkError::Protocol(ProtocolError::InvalidResponse))
    ));

    let no_token = client_with_token(&server, None);
    let error = no_token
        .get("/item")
        .send()
        .await
        .expect_err("missing token");
    assert!(matches!(
        error,
        SdkError::Authentication(AuthenticationError::NotAuthenticated)
    ));
    assert_eq!(server.state.hits("item-get"), 0);
}

#[tokio::test]
async fn retries_get_and_explicit_idempotent_mutations_only() {
    let server = start().await;
    let client = client(&server);
    let response = client.get("/retry-get").send().await.expect("retried get");
    assert_eq!(response.json::<Value>().expect("json")["attempts"], 3);
    assert_eq!(server.state.hits("retry-get"), 3);

    let error = client
        .request(HttpMethod::Post, "/retry-post")
        .send()
        .await
        .expect_err("non-idempotent post");
    assert!(matches!(error, SdkError::Api(problem) if problem.status == 503));
    assert_eq!(server.state.hits("retry-post"), 1);

    server.state.clear_hits();
    let response = client
        .request(HttpMethod::Post, "/retry-post")
        .idempotency_key("operation-42")
        .send()
        .await
        .expect("idempotent post");
    assert_eq!(response.json::<Value>().expect("json")["attempts"], 3);
    assert_eq!(server.state.hits("retry-post"), 3);
    assert_eq!(
        server
            .state
            .last_headers()
            .get("idempotency-key")
            .map(String::as_str),
        Some("operation-42")
    );

    let hits = server.state.hits("limited");
    let error = client
        .get("/limited")
        .send()
        .await
        .expect_err("rate limited");
    match error {
        SdkError::RateLimited { retry_after } => {
            assert_eq!(retry_after, Some(Duration::ZERO));
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(server.state.hits("limited"), hits + 3);

    let error = client
        .get("/slow")
        .timeout(Duration::from_millis(20))
        .retry(RetryPolicy::none())
        .send()
        .await
        .expect_err("timeout");
    assert!(matches!(
        error,
        SdkError::Transport(transport)
            if transport.kind == neosdk_core::TransportErrorKind::Timeout
    ));
}

#[tokio::test]
async fn request_validation_and_machine_auth_are_fail_closed() {
    let server = start().await;
    let client = client(&server);
    for path in [
        "../secret",
        "https://evil.example/x",
        "/items?x=1",
        "//evil",
    ] {
        let error = client.get(path).send().await.expect_err("invalid path");
        assert!(matches!(error, SdkError::Configuration(_)), "{path}");
    }
    let error = client
        .get("/item")
        .header("authorization", "Bearer injected")
        .send()
        .await
        .expect_err("reserved header");
    assert!(matches!(error, SdkError::Configuration(_)));
    let error = client
        .get("/item")
        .correlation_id("bad id")
        .send()
        .await
        .expect_err("bad correlation");
    assert!(matches!(error, SdkError::Configuration(_)));
    let error = client
        .request(HttpMethod::Post, "/item")
        .idempotency_key("bad\nkey")
        .send()
        .await
        .expect_err("bad idempotency key");
    assert!(matches!(error, SdkError::Configuration(_)));

    let error = NeoServerClient::client_credentials().expect_err("m2m unsupported");
    assert!(matches!(
        error,
        SdkError::Unsupported {
            capability: "client_credentials"
        }
    ));
    let auth = AuthSource::Bearer(Arc::new(StaticToken(Some("secret-token".to_owned()))));
    let debug = format!("{auth:?}");
    assert!(!debug.contains("secret-token"));

    let response = client
        .get("/item")
        .correlation_id("req-123")
        .send()
        .await
        .expect("correlated request");
    assert_eq!(response.status(), 200);
    assert_eq!(
        server
            .state
            .last_headers()
            .get("x-request-id")
            .map(String::as_str),
        Some("req-123")
    );
}
