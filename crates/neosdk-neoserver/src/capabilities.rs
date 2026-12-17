//! NeoServer API version and capability negotiation.

use std::collections::HashSet;

use neosdk_core::{ProtocolError, SdkError};
use serde::{Deserialize, Serialize};

use crate::config::MAX_MAX_PAGE_SIZE;

/// Capability advertised by NeoServer with its monotonically increasing version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capability {
    /// Stable capability name.
    pub name: String,
    /// Capability version; larger values are backwards-compatible additions.
    pub version: u32,
}

/// Effective server limits advertised by `/capabilities`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerLimits {
    /// Server default page size, when advertised.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_page_size: Option<u32>,
    /// Server maximum page size, when advertised.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_page_size: Option<u32>,
}

/// Document returned by `GET /capabilities`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerCapabilities {
    /// Active API contract version.
    pub api_version: String,
    /// Other contract versions accepted by the server; empty means only
    /// `api_version` is advertised.
    #[serde(default)]
    pub supported_versions: Vec<String>,
    /// Advertised capabilities.
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    /// Effective limits.
    #[serde(default)]
    pub limits: ServerLimits,
}

impl ServerCapabilities {
    /// Returns whether the document advertises `name` at `minimum_version` or above.
    #[must_use]
    pub fn supports(&self, name: &str, minimum_version: u32) -> bool {
        self.capabilities
            .iter()
            .any(|capability| capability.name == name && capability.version >= minimum_version)
    }

    /// Returns whether the server accepts the expected contract version.
    #[must_use]
    pub fn supports_api_version(&self, expected: &str) -> bool {
        self.api_version == expected
            || self
                .supported_versions
                .iter()
                .any(|version| version == expected)
    }

    /// Validates version negotiation and advertised capabilities/limits.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Unsupported`] if the server does not accept the
    /// expected version and [`SdkError::Protocol`] for malformed documents.
    pub fn validate(&self, expected_version: &str) -> Result<(), SdkError> {
        if !valid_version_token(&self.api_version) {
            return Err(SdkError::Protocol(ProtocolError::InvalidResponse));
        }
        let mut versions = HashSet::new();
        for version in &self.supported_versions {
            if !valid_version_token(version) || !versions.insert(version.as_str()) {
                return Err(SdkError::Protocol(ProtocolError::InvalidResponse));
            }
        }
        if !self.supports_api_version(expected_version) {
            return Err(SdkError::Unsupported {
                capability: "api_version",
            });
        }
        let mut names = HashSet::new();
        for capability in &self.capabilities {
            if capability.name.is_empty()
                || capability.name.len() > 64
                || !capability
                    .name
                    .bytes()
                    .all(|byte| (0x21..=0x7e).contains(&byte))
                || capability.version == 0
                || !names.insert(capability.name.as_str())
            {
                return Err(SdkError::Protocol(ProtocolError::InvalidResponse));
            }
        }
        if let Some(max) = self.limits.max_page_size
            && (max == 0 || max > MAX_MAX_PAGE_SIZE)
        {
            return Err(SdkError::Protocol(ProtocolError::InvalidResponse));
        }
        if let Some(default) = self.limits.default_page_size
            && (default == 0
                || default > MAX_MAX_PAGE_SIZE
                || self.limits.max_page_size.is_some_and(|max| default > max))
        {
            return Err(SdkError::Protocol(ProtocolError::InvalidResponse));
        }
        Ok(())
    }
}

fn valid_version_token(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 32
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use neosdk_core::SdkError;
    use serde_json::json;

    use super::ServerCapabilities;

    #[test]
    fn parses_version_capabilities_and_limits() {
        let document: ServerCapabilities = serde_json::from_value(json!({
            "api_version": "v1",
            "supported_versions": ["v1"],
            "capabilities": [{"name": "catalog", "version": 2, "extra": true}],
            "limits": {"default_page_size": 25, "max_page_size": 100},
            "future_field": "ignored"
        }))
        .expect("capabilities");
        document.validate("v1").expect("valid v1");
        assert!(document.supports("catalog", 2));
        assert!(!document.supports("catalog", 3));
        assert!(!document.supports("other", 1));
        let compatible = ServerCapabilities {
            api_version: "v2".to_owned(),
            supported_versions: vec!["v1".to_owned(), "v2".to_owned()],
            capabilities: Vec::new(),
            limits: super::ServerLimits::default(),
        };
        assert!(compatible.supports_api_version("v1"));
        compatible.validate("v1").expect("v1 advertised");
        let duplicate_versions = ServerCapabilities {
            api_version: "v1".to_owned(),
            supported_versions: vec!["v1".to_owned(), "v1".to_owned()],
            capabilities: Vec::new(),
            limits: super::ServerLimits::default(),
        };
        assert!(matches!(
            duplicate_versions.validate("v1"),
            Err(SdkError::Protocol(_))
        ));
        assert!(matches!(
            document.validate("v2"),
            Err(SdkError::Unsupported {
                capability: "api_version"
            })
        ));
    }

    #[test]
    fn rejects_malformed_capabilities() {
        let zero = ServerCapabilities {
            api_version: "v1".to_owned(),
            supported_versions: Vec::new(),
            capabilities: vec![super::Capability {
                name: "catalog".to_owned(),
                version: 0,
            }],
            limits: super::ServerLimits::default(),
        };
        assert!(matches!(zero.validate("v1"), Err(SdkError::Protocol(_))));
        let bad_limits = ServerCapabilities {
            api_version: "v1".to_owned(),
            supported_versions: Vec::new(),
            capabilities: Vec::new(),
            limits: super::ServerLimits {
                default_page_size: Some(100),
                max_page_size: Some(10),
            },
        };
        assert!(matches!(
            bad_limits.validate("v1"),
            Err(SdkError::Protocol(_))
        ));
        let bad_name = ServerCapabilities {
            api_version: "v1".to_owned(),
            supported_versions: Vec::new(),
            capabilities: vec![super::Capability {
                name: "bad\nname".to_owned(),
                version: 1,
            }],
            limits: super::ServerLimits::default(),
        };
        assert!(matches!(
            bad_name.validate("v1"),
            Err(SdkError::Protocol(_))
        ));
        let duplicate = ServerCapabilities {
            api_version: "v1".to_owned(),
            supported_versions: Vec::new(),
            capabilities: vec![
                super::Capability {
                    name: "catalog".to_owned(),
                    version: 1,
                },
                super::Capability {
                    name: "catalog".to_owned(),
                    version: 2,
                },
            ],
            limits: super::ServerLimits::default(),
        };
        assert!(matches!(
            duplicate.validate("v1"),
            Err(SdkError::Protocol(_))
        ));
        let huge_limit = ServerCapabilities {
            api_version: "v1".to_owned(),
            supported_versions: Vec::new(),
            capabilities: Vec::new(),
            limits: super::ServerLimits {
                default_page_size: None,
                max_page_size: Some(u32::MAX),
            },
        };
        assert!(matches!(
            huge_limit.validate("v1"),
            Err(SdkError::Protocol(_))
        ));
    }
}
