//! JWKS cache with single-flight refresh on an unknown `kid`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::DecodingKey;
use neosdk_core::{ProtocolError, SdkError, TransportError, TransportErrorKind};
use neosdk_http::{HttpClient, HttpMethod, RetryPolicy};
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::Mutex as AsyncMutex;
use url::Url;

const JWKS_TTL: Duration = Duration::from_secs(300);
const JWKS_FAILURE_COOLDOWN: Duration = Duration::from_secs(30);
const MIN_RSA_MODULUS_BYTES: usize = 256;

#[derive(Clone)]
pub(crate) struct JwksCache {
    client: HttpClient,
    url: Url,
    ttl: Duration,
    state: Arc<StdMutex<CacheState>>,
    fetch_lock: Arc<AsyncMutex<()>>,
}

struct CacheState {
    entry: Option<CacheEntry>,
    last_failure: Option<Instant>,
}

struct CacheEntry {
    fetched_at: Instant,
    keys: HashMap<String, DecodingKey>,
    forced_refresh: bool,
}

#[derive(Debug, Deserialize)]
struct JwksDocument {
    keys: Vec<Jwk>,
}

#[derive(Debug, Deserialize)]
struct Jwk {
    kid: Option<String>,
    kty: Option<String>,
    #[serde(rename = "use")]
    key_use: Option<String>,
    alg: Option<String>,
    n: Option<String>,
    e: Option<String>,
    #[serde(flatten)]
    extra: HashMap<String, Value>,
}

impl JwksCache {
    pub(crate) fn new(client: HttpClient, url: Url) -> Self {
        Self {
            client,
            url,
            ttl: JWKS_TTL,
            state: Arc::new(StdMutex::new(CacheState {
                entry: None,
                last_failure: None,
            })),
            fetch_lock: Arc::new(AsyncMutex::new(())),
        }
    }

    pub(crate) async fn key(&self, kid: &str) -> Result<DecodingKey, SdkError> {
        if let Some(key) = self.lookup(kid)? {
            return Ok(key);
        }
        let _fetch_guard = self.fetch_lock.lock().await;
        if let Some(key) = self.lookup(kid)? {
            return Ok(key);
        }
        let result = self.fetch_keys().await;
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match result {
            Ok(keys) => {
                let forced = state
                    .entry
                    .as_ref()
                    .is_some_and(|entry| entry.fetched_at.elapsed() < self.ttl);
                let selected = keys.get(kid).cloned();
                state.entry = Some(CacheEntry {
                    fetched_at: Instant::now(),
                    keys,
                    forced_refresh: forced || selected.is_none(),
                });
                state.last_failure = None;
                selected.ok_or(SdkError::Protocol(ProtocolError::InvalidToken))
            }
            Err(error) => {
                state.last_failure = Some(Instant::now());
                Err(error)
            }
        }
    }

    fn lookup(&self, kid: &str) -> Result<Option<DecodingKey>, SdkError> {
        let state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = state.entry.as_ref()
            && entry.fetched_at.elapsed() < self.ttl
        {
            if let Some(key) = entry.keys.get(kid) {
                return Ok(Some(key.clone()));
            }
            if entry.forced_refresh {
                return Err(SdkError::Protocol(ProtocolError::InvalidToken));
            }
        }
        if state
            .last_failure
            .is_some_and(|failed_at| failed_at.elapsed() < JWKS_FAILURE_COOLDOWN)
        {
            return Err(SdkError::Protocol(ProtocolError::InvalidToken));
        }
        Ok(None)
    }

    async fn fetch_keys(&self) -> Result<HashMap<String, DecodingKey>, SdkError> {
        let response = self
            .client
            .request_url(HttpMethod::Get, self.url.as_str())?
            .retry(RetryPolicy::none())
            .send()
            .await
            .map_err(sanitize_jwks_error)?;
        let document: JwksDocument = response
            .json()
            .map_err(|_| SdkError::Protocol(ProtocolError::InvalidJwks))?;
        parse_keys(document)
    }
}

fn sanitize_jwks_error(error: SdkError) -> SdkError {
    match error {
        SdkError::Api(problem) if problem.status >= 500 => {
            SdkError::Transport(TransportError::new(TransportErrorKind::Other))
        }
        SdkError::Api(_) => SdkError::Protocol(ProtocolError::InvalidJwks),
        other => other,
    }
}

fn parse_keys(document: JwksDocument) -> Result<HashMap<String, DecodingKey>, SdkError> {
    let mut keys = HashMap::new();
    for key in document.keys {
        if key.extra.contains_key("jku") || key.extra.contains_key("x5u") {
            continue;
        }
        if let Some(key_ops) = key.extra.get("key_ops") {
            let valid = key_ops.as_array().is_some_and(|operations| {
                operations
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|operation| operation == "verify")
                    && operations.iter().all(Value::is_string)
            });
            if !valid {
                continue;
            }
        }
        let Some(kid) = key.kid else { continue };
        if key.kty.as_deref() != Some("RSA") {
            continue;
        }
        if key.key_use.as_deref().is_some_and(|usage| usage != "sig") {
            continue;
        }
        if key.alg.as_deref().is_some_and(|alg| alg != "RS256") {
            continue;
        }
        let (Some(n), Some(e)) = (key.n, key.e) else {
            continue;
        };
        if n.is_empty() || e.is_empty() {
            continue;
        }
        let Ok(modulus) = URL_SAFE_NO_PAD.decode(n.trim_end_matches('=')) else {
            continue;
        };
        if modulus.len() < MIN_RSA_MODULUS_BYTES {
            continue;
        }
        if let Ok(decoding) = DecodingKey::from_rsa_components(&n, &e)
            && keys.insert(kid, decoding).is_some()
        {
            return Err(SdkError::Protocol(ProtocolError::InvalidJwks));
        }
    }
    if keys.is_empty() {
        return Err(SdkError::Protocol(ProtocolError::InvalidJwks));
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use neosdk_core::{ProtocolError, SdkError};
    use serde_json::Value;

    use super::{JwksDocument, parse_keys};

    fn valid_jwk(kid: &str) -> Value {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../fixtures/keys/test-rsa-2048.json"))
                .expect("fixture");
        let mut jwk = fixture["jwk"].clone();
        jwk["kid"] = Value::String(kid.to_owned());
        jwk
    }

    fn parse(
        keys: Vec<Value>,
    ) -> Result<super::HashMap<String, jsonwebtoken::DecodingKey>, SdkError> {
        let document: JwksDocument =
            serde_json::from_value(serde_json::json!({ "keys": keys })).expect("jwks");
        parse_keys(document)
    }

    #[test]
    fn rejects_empty_and_non_rsa_key_sets() {
        let mut rsa_with_jku = valid_jwk("jku");
        rsa_with_jku["jku"] = Value::String("https://evil.example/keys".to_owned());
        let mut non_sig = valid_jwk("enc");
        non_sig["use"] = Value::String("enc".to_owned());
        assert!(matches!(
            parse(vec![
                serde_json::json!({"kty":"EC","kid":"k1","use":"sig"}),
                rsa_with_jku,
                non_sig,
            ]),
            Err(SdkError::Protocol(ProtocolError::InvalidJwks))
        ));
    }

    #[test]
    fn rejects_duplicate_kid_small_keys_x5u_and_bad_key_ops() {
        let duplicate = parse(vec![valid_jwk("dup"), valid_jwk("dup")]);
        assert!(matches!(
            duplicate,
            Err(SdkError::Protocol(ProtocolError::InvalidJwks))
        ));

        let mut small = valid_jwk("small");
        small["n"] = Value::String("AQAB".to_owned());
        assert!(matches!(
            parse(vec![small]),
            Err(SdkError::Protocol(ProtocolError::InvalidJwks))
        ));

        let mut bad_ops = valid_jwk("ops");
        bad_ops["key_ops"] = serde_json::json!(["encrypt"]);
        assert!(matches!(
            parse(vec![bad_ops]),
            Err(SdkError::Protocol(ProtocolError::InvalidJwks))
        ));

        let mut malformed_ops = valid_jwk("ops-type");
        malformed_ops["key_ops"] = Value::String("verify".to_owned());
        assert!(matches!(
            parse(vec![malformed_ops]),
            Err(SdkError::Protocol(ProtocolError::InvalidJwks))
        ));

        let mut x5u = valid_jwk("x5u");
        x5u["x5u"] = Value::String("https://evil.example/cert".to_owned());
        assert!(matches!(
            parse(vec![x5u]),
            Err(SdkError::Protocol(ProtocolError::InvalidJwks))
        ));
    }
}
