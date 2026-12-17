//! Additional fail-closed tests for the NeoServer client.

mod support;

use std::sync::Arc;
use std::time::Duration;

use neosdk_core::{AuthenticationError, ProtocolError, SdkError, SecretString};
use neosdk_http::{HttpClientConfig, RetryPolicy};
use neosdk_neoserver::{BearerTokenSource, NeoServerClient, NeoServerConfig, PageRequest};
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

#[tokio::test]
async fn rejects_encoded_traversal_and_whitespace_in_paths() {
    let server = start().await;
    let client = client(&server);
    for path in [
        "/items/%2e%2e/admin",
        "/items/%252e%252e/admin",
        "/items/%2E%2E/admin",
        "/items%2f..%2fadmin",
        "/items%5cadmin",
        " /items",
        "/items ",
        "/items\t",
    ] {
        let error = client.get(path).send().await.expect_err("invalid path");
        assert!(matches!(error, SdkError::Configuration(_)), "{path}");
    }
    assert_eq!(server.state.hits("items"), 0);
}

#[tokio::test]
async fn rejects_reserved_and_transport_headers() {
    let server = start().await;
    let client = client(&server);
    for name in [
        "host",
        "cookie",
        "proxy-authorization",
        "content-type",
        "content-length",
        "transfer-encoding",
        "connection",
        "user-agent",
    ] {
        let error = client
            .get("/item")
            .header(name, "value")
            .send()
            .await
            .expect_err("reserved header");
        assert!(matches!(error, SdkError::Configuration(_)), "{name}");
    }
    assert_eq!(server.state.hits("item-get"), 0);
}

#[tokio::test]
async fn rejects_malformed_bearer_tokens_without_sending() {
    let server = start().await;
    for token in ["bad token", "bad\ntoken", "bad\tvalue", " bad", "=", "=="] {
        let client = client_with_token(&server, Some(token));
        let error = client
            .get("/item")
            .send()
            .await
            .expect_err("malformed token");
        assert!(matches!(
            error,
            SdkError::Authentication(AuthenticationError::NotAuthenticated)
        ));
    }
    assert_eq!(server.state.hits("item-get"), 0);
}

#[tokio::test]
async fn checks_api_version_on_error_responses() {
    let server = start().await;
    let client = client(&server);
    server.state.set_response_version("v2");
    let error = client
        .get("/unauthorized")
        .send()
        .await
        .expect_err("error version mismatch");
    assert!(matches!(
        error,
        SdkError::Unsupported {
            capability: "api_version"
        }
    ));
}

#[tokio::test]
async fn maps_problem_status_from_http_and_allows_304() {
    let server = start().await;
    let client = client(&server);
    let error = client
        .get("/problem-mismatch")
        .send()
        .await
        .expect_err("forbidden problem");
    match error {
        SdkError::Api(problem) => assert_eq!(problem.status, 403),
        other => panic!("unexpected error: {other:?}"),
    }

    let response = client
        .get("/not-modified")
        .if_none_match("\"rev-1\"")
        .send()
        .await
        .expect("304 response");
    assert_eq!(response.status(), 304);
    assert_eq!(response.etag(), Some("\"rev-1\""));
}

#[tokio::test]
async fn clears_cached_capabilities_after_failed_renegotiation() {
    let server = start().await;
    let client = client(&server);
    let capabilities = client.capabilities().await.expect("capabilities");
    assert!(capabilities.supports("catalog", 2));
    assert!(client.supports("catalog", 2));

    server.state.set_capabilities(serde_json::json!({
        "api_version": "v2",
        "supported_versions": ["v2"],
        "capabilities": [],
        "limits": {}
    }));
    let error = client
        .capabilities()
        .await
        .expect_err("incompatible capabilities");
    assert!(matches!(
        error,
        SdkError::Unsupported {
            capability: "api_version"
        }
    ));
    assert!(client.cached_capabilities().is_none());
    assert!(!client.supports("catalog", 2));
}

#[tokio::test]
async fn rejects_invalid_server_cursor_and_applies_server_limits() {
    let server = start().await;
    let client = client(&server);
    let error = client
        .get_page::<serde_json::Value>("/bad-cursor", &PageRequest::new())
        .await
        .expect_err("empty next cursor");
    assert!(matches!(
        error,
        SdkError::Protocol(ProtocolError::InvalidResponse)
    ));

    server.state.set_capabilities(serde_json::json!({
        "api_version": "v1",
        "supported_versions": ["v1"],
        "capabilities": [],
        "limits": {"default_page_size": 5, "max_page_size": 10}
    }));
    client.capabilities().await.expect("capabilities");
    let error = client
        .get_page::<serde_json::Value>("/items", &PageRequest::new().with_limit(20))
        .await
        .expect_err("server page limit");
    assert!(matches!(error, SdkError::Configuration(_)));
}
