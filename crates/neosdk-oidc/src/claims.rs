//! ID token claims and claim-level validation.

use std::collections::BTreeMap;

use neosdk_core::{ProtocolError, SdkError, SecretString};
use serde::Deserialize;
use serde_json::Value;

const CLOCK_SKEW_SECONDS: i64 = 60;

/// Validated ID token claims with additional provider claims preserved.
#[derive(Debug, Clone, Deserialize)]
pub struct IdTokenClaims {
    /// Issuer (`iss`).
    #[serde(rename = "iss")]
    pub issuer: String,
    /// Subject (`sub`).
    #[serde(rename = "sub")]
    pub subject: String,
    /// Audience (`aud`), normalized to a list.
    #[serde(rename = "aud", deserialize_with = "deserialize_audience")]
    pub audience: Vec<String>,
    /// Expiration timestamp (`exp`).
    #[serde(rename = "exp")]
    pub expires_at: i64,
    /// Issued-at timestamp (`iat`).
    #[serde(rename = "iat")]
    pub issued_at: i64,
    /// Nonce (`nonce`).
    #[serde(default)]
    pub nonce: Option<String>,
    /// Authentication timestamp (`auth_time`).
    #[serde(default)]
    pub auth_time: Option<i64>,
    /// Authentication context class reference (`acr`).
    #[serde(default)]
    pub acr: Option<String>,
    /// Authentication methods (`amr`).
    #[serde(default)]
    pub amr: Vec<String>,
    /// Authorized party (`azp`).
    #[serde(default)]
    pub azp: Option<String>,
    /// Additional provider-specific claims (including NeoID profile claims).
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl IdTokenClaims {
    /// Returns an additional claim value.
    #[must_use]
    pub fn claim(&self, name: &str) -> Option<&Value> {
        self.extra.get(name)
    }

    /// Returns an additional string claim.
    #[must_use]
    pub fn claim_str(&self, name: &str) -> Option<&str> {
        self.extra.get(name).and_then(Value::as_str)
    }

    /// Returns an additional string-array claim.
    #[must_use]
    pub fn claim_strings(&self, name: &str) -> Vec<String> {
        self.extra
            .get(name)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn validate_claims(
        &self,
        issuer: &str,
        client_id: &str,
        expected_nonce: Option<&SecretString>,
        require_nonce: bool,
        now: i64,
    ) -> Result<(), SdkError> {
        if self.issuer != issuer {
            return Err(SdkError::Protocol(ProtocolError::InvalidToken));
        }
        if !self.audience.iter().any(|audience| audience == client_id) {
            return Err(SdkError::Protocol(ProtocolError::InvalidToken));
        }
        if self.expires_at <= now - CLOCK_SKEW_SECONDS || self.issued_at > now + CLOCK_SKEW_SECONDS
        {
            return Err(SdkError::Protocol(ProtocolError::InvalidToken));
        }
        if let Some(expected) = expected_nonce {
            match self.nonce.as_deref() {
                Some(nonce) if nonce == expected.expose_secret() => {}
                Some(_) => return Err(SdkError::Protocol(ProtocolError::InvalidNonce)),
                None if require_nonce => {
                    return Err(SdkError::Protocol(ProtocolError::InvalidNonce));
                }
                None => {}
            }
        }
        Ok(())
    }
}

fn deserialize_audience<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Audience {
        One(String),
        Many(Vec<String>),
    }
    match Audience::deserialize(deserializer)? {
        Audience::One(value) => Ok(vec![value]),
        Audience::Many(values) => Ok(values),
    }
}

#[cfg(test)]
mod tests {
    use neosdk_core::{ProtocolError, SdkError, SecretString};

    use super::IdTokenClaims;

    fn claims() -> IdTokenClaims {
        serde_json::from_str(
            r#"{
                "iss":"https://id.example.test",
                "sub":"subject-1",
                "aud":"app",
                "exp":1060,
                "iat":1000,
                "nonce":"nonce-1",
                "org":"homelab"
            }"#,
        )
        .expect("claims")
    }

    #[test]
    fn accepts_valid_claims_and_reads_extensions() {
        let claims = claims();
        claims
            .validate_claims(
                "https://id.example.test",
                "app",
                Some(&SecretString::new("nonce-1")),
                true,
                1000,
            )
            .expect("valid");
        assert_eq!(claims.claim_str("org"), Some("homelab"));
    }

    #[test]
    fn rejects_invalid_nonce_audience_issuer_and_time() {
        let claims = claims();
        assert!(matches!(
            claims.validate_claims(
                "https://id.example.test",
                "app",
                Some(&SecretString::new("wrong")),
                true,
                1000
            ),
            Err(SdkError::Protocol(ProtocolError::InvalidNonce))
        ));
        assert!(matches!(
            claims.validate_claims("https://id.example.test", "other", None, true, 1000),
            Err(SdkError::Protocol(ProtocolError::InvalidToken))
        ));
        assert!(
            claims
                .validate_claims("https://other.test", "app", None, true, 1000)
                .is_err()
        );
        assert!(
            claims
                .validate_claims("https://id.example.test", "app", None, true, 2000)
                .is_err()
        );
    }

    #[test]
    fn refresh_tokens_may_omit_nonce() {
        let mut claims = claims();
        claims.nonce = None;
        claims
            .validate_claims(
                "https://id.example.test",
                "app",
                Some(&SecretString::new("nonce-1")),
                false,
                1000,
            )
            .expect("nonce optional on refresh");
        assert!(matches!(
            claims.validate_claims(
                "https://id.example.test",
                "app",
                Some(&SecretString::new("nonce-1")),
                true,
                1000
            ),
            Err(SdkError::Protocol(ProtocolError::InvalidNonce))
        ));
    }

    #[test]
    fn parses_array_audience() {
        let claims: IdTokenClaims =
            serde_json::from_str(r#"{"iss":"i","sub":"s","aud":["a","b"],"exp":1,"iat":1}"#)
                .expect("claims");
        assert_eq!(claims.audience, vec!["a", "b"]);
    }
}
