//! End-to-end OIDC flows against the mock provider.

mod support;

use std::collections::HashMap;
use std::time::Duration;

use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use neosdk_core::{AuthenticationError, ProtocolError, SdkError, SecretString, pkce_challenge};
use neosdk_http::{HttpClientConfig, RetryPolicy};
use neosdk_oidc::{ClientAuth, OidcClient, OidcConfig};
use serde_json::json;
use support::{MockAuth, MockOp};

fn http_config() -> HttpClientConfig {
    HttpClientConfig {
        allow_loopback_http: true,
        retry: RetryPolicy {
            max_retries: 1,
            base_delay: Duration::from_millis(1),
            max_delay: Duration::from_millis(5),
        },
        ..HttpClientConfig::default()
    }
}

fn basic_auth() -> MockAuth {
    MockAuth::Basic {
        client_id: "neohub".to_owned(),
        secret: "client-secret".to_owned(),
    }
}

async fn confidential_client(issuer: &str) -> OidcClient {
    let config = OidcConfig::new(
        issuer,
        "neohub",
        ClientAuth::ConfidentialSecret(SecretString::new("client-secret")),
        "https://hub.example.test/v1/auth/callback",
    )
    .with_scopes(["openid", "profile", "email", "offline_access"])
    .with_post_logout_redirect("https://hub.example.test/")
    .with_http(http_config());
    OidcClient::discover(config).await.expect("discover")
}

fn query_map(url: &url::Url) -> HashMap<String, String> {
    url.query_pairs().into_owned().collect()
}

#[tokio::test]
async fn authorization_and_confidential_code_flow() {
    let (op, issuer) = MockOp::start(basic_auth()).await;
    let client = confidential_client(&issuer).await;
    let request = client.begin_authorization().expect("authorize");
    let query = query_map(&request.url);
    assert_eq!(query.get("client_id").map(String::as_str), Some("neohub"));
    assert_eq!(query.get("response_type").map(String::as_str), Some("code"));
    assert_eq!(
        query.get("redirect_uri").map(String::as_str),
        Some("https://hub.example.test/v1/auth/callback")
    );
    assert_eq!(
        query.get("code_challenge").map(String::as_str),
        Some(pkce_challenge(request.pkce_verifier.expose_secret()).as_str())
    );
    assert_eq!(
        query.get("code_challenge_method").map(String::as_str),
        Some("S256")
    );
    assert_eq!(
        query.get("state").map(String::as_str),
        Some(request.state.expose_secret())
    );
    assert_eq!(
        query.get("nonce").map(String::as_str),
        Some(request.nonce.expose_secret())
    );
    let debug = format!("{request:?}");
    assert!(!debug.contains(request.state.expose_secret()));
    assert!(!debug.contains(request.pkce_verifier.expose_secret()));

    let (code, state) = op.issue_code_from_url(&request.url);
    assert_eq!(state, request.state.expose_secret());
    let tokens = client
        .exchange_code(
            &code,
            "https://hub.example.test/v1/auth/callback",
            &request.pkce_verifier,
            &request.nonce,
        )
        .await
        .expect("exchange");
    assert_eq!(tokens.token_type, "Bearer");
    assert_eq!(tokens.expires_in, Duration::from_secs(600));
    assert!(tokens.id_token.is_some());
    assert!(tokens.refresh_token.is_some());
    assert!(tokens.scope.contains(&"openid".to_owned()));
    let access = tokens.access_token.expose_secret().to_owned();
    let refresh = tokens
        .refresh_token
        .as_ref()
        .expect("refresh")
        .expose_secret()
        .to_owned();
    let token_debug = format!("{tokens:?}");
    assert!(!token_debug.contains(&access));
    assert!(!token_debug.contains(&refresh));
    assert_eq!(op.last_access(), access);
    assert_eq!(op.last_refresh(), refresh);

    let info = client
        .userinfo(&tokens.access_token)
        .await
        .expect("userinfo");
    assert_eq!(info.subject, "0190f2f4-0000-7000-8000-000000000001");
    assert_eq!(info.claim_str("org"), Some("homelab"));
    assert_eq!(
        info.claim_strings("permissions"),
        vec!["neohub.app.read", "neohub.app.manage"]
    );

    let claims = client
        .validate_id_token(
            tokens.id_token.as_ref().expect("id").expose_secret(),
            Some(&request.nonce),
        )
        .await
        .expect("claims");
    assert_eq!(claims.subject, "0190f2f4-0000-7000-8000-000000000001");
    assert_eq!(claims.claim_str("org"), Some("homelab"));
    let error = client
        .validate_id_token(
            tokens.id_token.as_ref().expect("id").expose_secret(),
            Some(&SecretString::new("wrong-nonce")),
        )
        .await
        .expect_err("wrong nonce");
    assert!(matches!(
        error,
        SdkError::Protocol(ProtocolError::InvalidNonce)
    ));
    let missing_expected = client
        .validate_id_token(tokens.id_token.as_ref().expect("id").expose_secret(), None)
        .await
        .expect_err("missing expected nonce");
    assert!(matches!(
        missing_expected,
        SdkError::Protocol(ProtocolError::InvalidNonce)
    ));

    client
        .revoke(
            &tokens.refresh_token.expect("refresh"),
            Some("refresh_token"),
        )
        .await
        .expect("revoke");
    assert!(op.revoke_requests().contains(&refresh));
    let logout = client
        .end_session_url(tokens.id_token.as_ref().expect("id").expose_secret())
        .expect("logout");
    let logout_query = query_map(&logout);
    assert_eq!(logout.path(), "/oauth2/logout");
    assert_eq!(
        logout_query
            .get("post_logout_redirect_uri")
            .map(String::as_str),
        Some("https://hub.example.test/")
    );
    assert!(logout_query.contains_key("id_token_hint"));
}

#[tokio::test]
async fn public_native_client_exchanges_without_secret() {
    let (op, issuer) = MockOp::start(MockAuth::Public {
        client_id: "neolist-native".to_owned(),
    })
    .await;
    let config = OidcConfig::new(
        &issuer,
        "neolist-native",
        ClientAuth::Public,
        "http://127.0.0.1:8765/callback",
    )
    .with_scopes(["openid", "profile", "email"])
    .with_native_redirects()
    .with_http(http_config());
    let client = OidcClient::discover(config).await.expect("discover");
    let request = client.begin_authorization().expect("authorize");
    let query = query_map(&request.url);
    assert_eq!(
        query.get("redirect_uri").map(String::as_str),
        Some("http://127.0.0.1:8765/callback")
    );
    let (code, _) = op.issue_code_from_url(&request.url);
    let tokens = client
        .exchange_code(
            &code,
            "http://127.0.0.1:8765/callback",
            &request.pkce_verifier,
            &request.nonce,
        )
        .await
        .expect("public exchange");
    assert!(tokens.id_token.is_some());
}

#[tokio::test]
async fn post_client_auth_is_supported_for_legacy_providers() {
    let (op, issuer) = MockOp::start(MockAuth::Post {
        client_id: "neostore".to_owned(),
        secret: "post-secret".to_owned(),
    })
    .await;
    let config = OidcConfig::new(
        &issuer,
        "neostore",
        ClientAuth::ConfidentialSecretPost(SecretString::new("post-secret")),
        "https://store.example.test/callback",
    )
    .with_scopes(["openid"])
    .with_http(http_config());
    let client = OidcClient::discover(config).await.expect("discover");
    let request = client.begin_authorization().expect("authorize");
    let (code, _) = op.issue_code_from_url(&request.url);
    let tokens = client
        .exchange_code(
            &code,
            "https://store.example.test/callback",
            &request.pkce_verifier,
            &request.nonce,
        )
        .await
        .expect("post exchange");
    assert!(tokens.id_token.is_some());
}

#[tokio::test]
async fn rejects_wrong_verifier_bad_redirect_and_bad_nonce() {
    let (op, issuer) = MockOp::start(basic_auth()).await;
    let client = confidential_client(&issuer).await;
    let request = client.begin_authorization().expect("authorize");
    let (code, _) = op.issue_code_from_url(&request.url);
    let error = client
        .exchange_code(
            &code,
            "https://hub.example.test/v1/auth/callback",
            &SecretString::new("wrong-verifier"),
            &request.nonce,
        )
        .await
        .expect_err("wrong verifier");
    assert!(matches!(
        error,
        SdkError::Authentication(AuthenticationError::TokenRejected(400))
    ));

    let request = client.begin_authorization().expect("authorize");
    let (code, _) = op.issue_code_from_url(&request.url);
    let error = client
        .exchange_code(
            &code,
            "https://hub.example.test/other-callback",
            &request.pkce_verifier,
            &request.nonce,
        )
        .await
        .expect_err("bad redirect");
    assert!(matches!(
        error,
        SdkError::Authentication(AuthenticationError::InvalidState)
    ));

    let request = client.begin_authorization().expect("authorize");
    let (code, _) = op.issue_code_from_url(&request.url);
    let error = client
        .exchange_code(
            &code,
            "https://hub.example.test/v1/auth/callback",
            &request.pkce_verifier,
            &SecretString::new("wrong-nonce"),
        )
        .await
        .expect_err("bad nonce");
    assert!(matches!(
        error,
        SdkError::Protocol(ProtocolError::InvalidNonce)
    ));

    let empty = client
        .exchange_code(
            "",
            "https://hub.example.test/v1/auth/callback",
            &request.pkce_verifier,
            &request.nonce,
        )
        .await
        .expect_err("empty code");
    assert!(matches!(
        empty,
        SdkError::Authentication(AuthenticationError::InvalidState)
    ));
    op.set_reject_exchange(true);
}

#[tokio::test]
async fn jwks_refreshes_for_new_kid_and_rejects_unknown_or_hs256() {
    let (op, issuer) = MockOp::start(basic_auth()).await;
    let client = confidential_client(&issuer).await;
    let request = client.begin_authorization().expect("authorize");
    let (code, _) = op.issue_code_from_url(&request.url);
    let tokens = client
        .exchange_code(
            &code,
            "https://hub.example.test/v1/auth/callback",
            &request.pkce_verifier,
            &request.nonce,
        )
        .await
        .expect("exchange");
    let id_token = tokens.id_token.expect("id token");
    client
        .validate_id_token(id_token.expose_secret(), Some(&request.nonce))
        .await
        .expect("valid token");
    let fetches = op.jwks_fetches();
    assert!(fetches >= 1);

    op.set_active_kid("kid-2");
    let now = unix_now();
    let claims = json!({
        "iss": issuer,
        "sub": "subject-2",
        "aud": "neohub",
        "exp": now + 600,
        "iat": now,
        "nonce": request.nonce.expose_secret()
    });
    let token = op.sign_id_token(&claims, Some("kid-2"));
    client
        .validate_id_token(&token, Some(&request.nonce))
        .await
        .expect("rotated kid accepted");
    assert!(op.jwks_fetches() > fetches);

    let before_unknown = op.jwks_fetches();
    let unknown = op.sign_id_token(&claims, Some("unknown-kid"));
    let error = client
        .validate_id_token(&unknown, Some(&request.nonce))
        .await
        .expect_err("unknown kid");
    assert!(matches!(
        error,
        SdkError::Protocol(ProtocolError::InvalidToken)
    ));
    assert_eq!(op.jwks_fetches(), before_unknown);

    let header = Header {
        typ: Some("JWT".to_owned()),
        alg: Algorithm::HS256,
        kid: Some("kid-2".to_owned()),
        ..Header::default()
    };
    let hs256 =
        encode(&header, &claims, &EncodingKey::from_secret(b"secret")).expect("hs256 token");
    let error = client
        .validate_id_token(&hs256, Some(&request.nonce))
        .await
        .expect_err("hs256");
    assert!(matches!(
        error,
        SdkError::Protocol(ProtocolError::InvalidToken)
    ));
}

#[tokio::test]
async fn concurrent_refresh_for_same_token_is_single_flight() {
    let (op, issuer) = MockOp::start(basic_auth()).await;
    let client = confidential_client(&issuer).await;
    let request = client.begin_authorization().expect("authorize");
    let (code, _) = op.issue_code_from_url(&request.url);
    let tokens = client
        .exchange_code(
            &code,
            "https://hub.example.test/v1/auth/callback",
            &request.pkce_verifier,
            &request.nonce,
        )
        .await
        .expect("exchange");
    let refresh = tokens.refresh_token.expect("refresh");
    let (first, second) = tokio::join!(client.refresh(&refresh), client.refresh(&refresh));
    let first = first.expect("first refresh");
    let second = second.expect("second refresh");
    assert_eq!(
        first.refresh_token.as_ref().expect("first").expose_secret(),
        second
            .refresh_token
            .as_ref()
            .expect("second")
            .expose_secret()
    );
    assert_eq!(
        op.last_refresh(),
        first.refresh_token.as_ref().expect("first").expose_secret()
    );
}

#[tokio::test]
async fn refresh_rejects_unexpected_nonce_and_jwks_refresh_is_single_flight() {
    let (op, issuer) = MockOp::start(basic_auth()).await;
    let client = confidential_client(&issuer).await;
    let request = client.begin_authorization().expect("authorize");
    let (code, _) = op.issue_code_from_url(&request.url);
    let tokens = client
        .exchange_code(
            &code,
            "https://hub.example.test/v1/auth/callback",
            &request.pkce_verifier,
            &request.nonce,
        )
        .await
        .expect("exchange");
    let refresh = tokens.refresh_token.expect("refresh");
    op.set_refresh_nonce(Some("unexpected-refresh-nonce"));
    let error = client
        .refresh(&refresh)
        .await
        .expect_err("unexpected nonce in refresh");
    assert!(matches!(
        error,
        SdkError::Protocol(ProtocolError::InvalidNonce)
    ));

    let now = unix_now();
    let claims = json!({
        "iss": issuer,
        "sub": "subject-2",
        "aud": "neohub",
        "exp": now + 600,
        "iat": now,
        "nonce": request.nonce.expose_secret()
    });
    let token_a = op.sign_id_token(&claims, Some("concurrent-kid-a"));
    let token_b = op.sign_id_token(&claims, Some("concurrent-kid-b"));
    let before = op.jwks_fetches();
    let (first, second) = tokio::join!(
        client.validate_id_token(&token_a, Some(&request.nonce)),
        client.validate_id_token(&token_b, Some(&request.nonce))
    );
    assert!(matches!(
        first,
        Err(SdkError::Protocol(ProtocolError::InvalidToken))
    ));
    assert!(matches!(
        second,
        Err(SdkError::Protocol(ProtocolError::InvalidToken))
    ));
    assert_eq!(op.jwks_fetches(), before + 1);
}

#[tokio::test]
async fn refresh_rotates_tokens_and_propagates_rejection() {
    let (op, issuer) = MockOp::start(basic_auth()).await;
    let client = confidential_client(&issuer).await;
    let request = client.begin_authorization().expect("authorize");
    let (code, _) = op.issue_code_from_url(&request.url);
    let tokens = client
        .exchange_code(
            &code,
            "https://hub.example.test/v1/auth/callback",
            &request.pkce_verifier,
            &request.nonce,
        )
        .await
        .expect("exchange");
    let old_refresh = tokens.refresh_token.expect("refresh");
    let refreshed = client.refresh(&old_refresh).await.expect("refresh");
    let new_refresh = refreshed.refresh_token.expect("new refresh");
    assert_ne!(new_refresh.expose_secret(), old_refresh.expose_secret());
    assert!(refreshed.id_token.is_some());
    assert_eq!(op.last_refresh(), new_refresh.expose_secret());

    let reuse = client
        .refresh(&old_refresh)
        .await
        .expect_err("reuse rejected");
    assert!(matches!(
        reuse,
        SdkError::Authentication(AuthenticationError::TokenRejected(400))
    ));

    op.set_fail_refresh(true);
    let failed = client
        .refresh(&new_refresh)
        .await
        .expect_err("refresh failure");
    assert!(matches!(
        failed,
        SdkError::Authentication(AuthenticationError::TokenRejected(400))
    ));
    assert!(!format!("{failed:?}").contains("verifier mismatch"));
    assert!(!failed.to_string().contains("verifier mismatch"));
}

#[tokio::test]
async fn userinfo_revocation_maps_to_authentication_error() {
    let (op, issuer) = MockOp::start(basic_auth()).await;
    let client = confidential_client(&issuer).await;
    let request = client.begin_authorization().expect("authorize");
    let (code, _) = op.issue_code_from_url(&request.url);
    let tokens = client
        .exchange_code(
            &code,
            "https://hub.example.test/v1/auth/callback",
            &request.pkce_verifier,
            &request.nonce,
        )
        .await
        .expect("exchange");
    let access = tokens.access_token;
    op.set_userinfo_reject(true);
    let error = client.userinfo(&access).await.expect_err("revoked");
    assert!(matches!(
        error,
        SdkError::Authentication(AuthenticationError::Revoked)
    ));
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_secs()).unwrap_or(0))
}
