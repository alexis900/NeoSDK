//! JWKS cache with refresh on unknown `kid`.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use jsonwebtoken::DecodingKey;
use neosdk_core::{ProtocolError, SdkError};
use neosdk_http::{HttpClient, HttpMethod};
use serde::Deserialize;
use serde_json::Value;
use url::Url;

const JWKS_TTL: Duration = Duration::from_secs(300);

#[derive(Clone)]
pub(crate) struct JwksCache {
    client: HttpClient,
    url: Url,
    ttl: Duration,
    cache: std::sync::Arc<Mutex<Option<CacheEntry>>>,
}

struct CacheEntry {
    fetched_at: Instant,
    keys: HashMap<String, DecodingKey>,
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
            cache: std::sync::Arc::new(Mutex::new(None)),
        }
    }

    pub(crate) async fn key(&self, kid: &str) -> Result<DecodingKey, SdkError> {
        {
            let guard = self
                .cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(entry) = guard.as_ref()
                && entry.fetched_at.elapsed() < self.ttl
                && let Some(key) = entry.keys.get(kid)
            {
                return Ok(key.clone());
            }
        }
        self.fetch(kid).await
    }

    async fn fetch(&self, kid: &str) -> Result<DecodingKey, SdkError> {
        let response = self
            .client
            .request_url(HttpMethod::Get, self.url.as_str())?
            .send()
            .await?;
        let document: JwksDocument = response
            .json()
            .map_err(|_| SdkError::Protocol(ProtocolError::InvalidJwks))?;
        let keys = parse_keys(document)?;
        let selected = keys.get(kid).cloned();
        let mut guard = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(CacheEntry {
            fetched_at: Instant::now(),
            keys,
        });
        selected.ok_or(SdkError::Protocol(ProtocolError::InvalidToken))
    }
}

fn parse_keys(document: JwksDocument) -> Result<HashMap<String, DecodingKey>, SdkError> {
    let mut keys = HashMap::new();
    for key in document.keys {
        if key.extra.contains_key("jku") || key.extra.contains_key("x5u") {
            continue;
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
        if let Ok(decoding) = DecodingKey::from_rsa_components(&n, &e) {
            keys.insert(kid, decoding);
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

    use super::{JwksDocument, parse_keys};

    #[test]
    fn rejects_empty_and_non_rsa_key_sets() {
        let document: JwksDocument = serde_json::from_str(
            r#"{"keys":[{"kty":"EC","kid":"k1","use":"sig"},{"kty":"RSA","kid":"k2","jku":"https://evil","n":"AQAB","e":"AQAB"}]}"#,
        )
        .expect("jwks");
        assert!(matches!(
            parse_keys(document),
            Err(SdkError::Protocol(ProtocolError::InvalidJwks))
        ));
    }
}
