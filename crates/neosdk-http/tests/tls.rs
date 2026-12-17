//! TLS integration tests with an ephemeral local server.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use neosdk_core::{SdkError, TransportErrorKind};
use neosdk_http::{HttpClient, HttpClientConfig, HttpMethod};
use tokio::net::TcpListener;

fn config() -> HttpClientConfig {
    HttpClientConfig {
        allow_loopback_http: true,
        user_agent_product: "tls-test/1.0".to_owned(),
        retry: neosdk_http::RetryPolicy {
            max_retries: 2,
            base_delay: std::time::Duration::from_millis(1),
            max_delay: std::time::Duration::from_millis(5),
        },
        ..HttpClientConfig::default()
    }
}

async fn start_tls_server() -> (String, String, Arc<AtomicUsize>) {
    let certified =
        rcgen::generate_simple_self_signed(vec!["127.0.0.1".to_owned()]).expect("certificate");
    let ca_pem = certified.cert.pem();
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(
        certified.signing_key.serialize_der(),
    ));
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("protocol versions")
        .with_no_client_auth()
        .with_single_cert(vec![certified.cert.der().clone()], key)
        .expect("server config");
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("addr");
    let accepts = Arc::new(AtomicUsize::new(0));
    let accepts_clone = accepts.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let acceptor = acceptor.clone();
            let accepts = accepts_clone.clone();
            tokio::spawn(async move {
                accepts.fetch_add(1, Ordering::SeqCst);
                let Ok(mut stream) = acceptor.accept(stream).await else {
                    return;
                };
                use tokio::io::AsyncWriteExt as _;
                let _ = stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                    .await;
                let _ = stream.shutdown().await;
            });
        }
    });
    (format!("https://{address}/"), ca_pem, accepts)
}

#[tokio::test]
async fn trusts_explicit_custom_ca_and_rejects_untrusted_tls() {
    let (url, ca_pem, _) = start_tls_server().await;
    let mut trusted = config();
    trusted.additional_root_ca_pem = Some(ca_pem.into_bytes());
    let client = HttpClient::new(trusted).expect("client");
    let response = client
        .request_url(HttpMethod::Get, &url)
        .expect("request")
        .send()
        .await
        .expect("response with custom CA");
    assert_eq!(response.status(), 200);
    assert_eq!(response.body(), b"ok");

    let (untrusted_url, _, accepts) = start_tls_server().await;
    let client = HttpClient::new(config()).expect("client");
    let error = client
        .request_url(HttpMethod::Get, &untrusted_url)
        .expect("request")
        .send()
        .await
        .expect_err("untrusted certificate");
    assert!(
        matches!(
            error,
            SdkError::Transport(ref transport) if transport.kind == TransportErrorKind::Tls
        ),
        "unexpected error: {error:?}"
    );
    assert_eq!(accepts.load(Ordering::SeqCst), 1);
}
