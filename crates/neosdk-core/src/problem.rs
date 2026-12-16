//! RFC 9457 `application/problem+json` payloads.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A structured HTTP error following RFC 9457.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProblemDetails {
    /// URI identifying the problem type.
    #[serde(rename = "type")]
    pub kind: String,
    /// Short human-readable summary.
    pub title: String,
    /// HTTP status code.
    pub status: u16,
    /// Optional explanation for this occurrence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Optional URI referencing this occurrence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// Additional extension members not defined by RFC 9457.
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

impl fmt::Display for ProblemDetails {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "problem+json {}: {}", self.status, self.title)
    }
}

impl std::error::Error for ProblemDetails {}

impl ProblemDetails {
    /// Reads a string extension member such as `required_permission`.
    #[must_use]
    pub fn extension_str(&self, name: &str) -> Option<&str> {
        self.extensions.get(name).and_then(Value::as_str)
    }

    /// Returns a synthetic `about:blank` problem for a bare HTTP error status.
    #[must_use]
    pub fn from_status(status: u16, title: impl Into<String>) -> Self {
        Self {
            kind: "about:blank".to_owned(),
            title: title.into(),
            status,
            detail: None,
            instance: None,
            extensions: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ProblemDetails;

    #[test]
    fn parses_rfc_fields_and_extensions() {
        let raw = r#"{
            "type":"urn:neohub:forbidden",
            "title":"Forbidden",
            "status":403,
            "detail":"missing permission",
            "instance":"/v1/apps",
            "required_permission":"neohub.app.read"
        }"#;
        let problem: ProblemDetails = serde_json::from_str(raw).expect("problem");
        assert_eq!(problem.kind, "urn:neohub:forbidden");
        assert_eq!(problem.status, 403);
        assert_eq!(problem.detail.as_deref(), Some("missing permission"));
        assert_eq!(
            problem.extension_str("required_permission"),
            Some("neohub.app.read")
        );
    }
}
