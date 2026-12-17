//! Identity, organization and permission types shared across modules.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::SdkError;

/// Stable organization identifier from NeoID (`org_id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OrganizationId(Uuid);

impl OrganizationId {
    /// Wraps a UUID.
    #[must_use]
    pub const fn new(value: Uuid) -> Self {
        Self(value)
    }

    /// Builds an organization id from an existing UUID.
    #[must_use]
    pub const fn as_uuid(&self) -> &Uuid {
        &self.0
    }
}

impl fmt::Display for OrganizationId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl FromStr for OrganizationId {
    type Err = uuid::Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(Self(Uuid::parse_str(value)?))
    }
}

/// Subject identifier from the identity provider.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Subject(String);

impl Subject {
    /// Wraps a subject identifier.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Borrows the identifier.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Subject {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Organization scope of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Organization {
    /// Stable organization identifier.
    pub id: OrganizationId,
    /// Organization slug; informative and may change.
    pub slug: String,
}

/// Effective application permissions granted by the provider.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PermissionSet(BTreeSet<String>);

impl PermissionSet {
    /// Builds a set from permission strings.
    #[must_use]
    pub fn new(permissions: impl IntoIterator<Item = String>) -> Self {
        Self(permissions.into_iter().collect())
    }

    /// Inserts a permission.
    pub fn insert(&mut self, permission: impl Into<String>) {
        self.0.insert(permission.into());
    }

    /// Returns whether the exact permission is granted.
    #[must_use]
    pub fn has(&self, permission: &str) -> bool {
        self.0.contains(permission)
    }

    /// Returns whether the set is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Number of permissions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Iterates permissions in deterministic order.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }
}

/// Assurance information derived from the validated ID token.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Assurance {
    /// Authentication assurance level; `0` means not declared.
    pub aal: i16,
    /// Authentication methods.
    pub amr: Vec<String>,
    /// Unix timestamp of the original authentication.
    pub auth_time: Option<i64>,
}

/// Optional profile claims used for account display.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// Display name.
    pub name: Option<String>,
    /// Email address.
    pub email: Option<String>,
    /// Whether the provider verified the email.
    pub email_verified: Option<bool>,
    /// Profile image URL.
    pub picture: Option<String>,
    /// Locale.
    pub locale: Option<String>,
}

impl fmt::Debug for Profile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Profile")
            .field("name_present", &self.name.is_some())
            .field("email", &"<redacted>")
            .field("email_verified", &self.email_verified)
            .field("picture_present", &self.picture.is_some())
            .field("locale", &self.locale)
            .finish()
    }
}

/// Authenticated principal derived from a validated session/token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Principal {
    /// Subject identifier.
    pub subject: Subject,
    /// Organization scope.
    pub organization: Organization,
    /// Effective permissions.
    pub permissions: PermissionSet,
    /// Authentication assurance.
    pub assurance: Assurance,
    /// Provider session identifier (`sid`), when present.
    pub provider_session_id: Option<String>,
    /// Optional profile claims.
    pub profile: Profile,
}

impl Principal {
    /// Checks whether the exact permission is granted.
    #[must_use]
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.has(permission)
    }

    /// Returns an authorization error unless the permission is granted.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::Authorization`] when the permission is missing.
    pub fn require_permission(&self, permission: &'static str) -> Result<(), SdkError> {
        if self.has_permission(permission) {
            Ok(())
        } else {
            Err(SdkError::Authorization {
                required_permission: permission,
            })
        }
    }

    /// Verifies that the session belongs to the expected organization id.
    ///
    /// # Errors
    ///
    /// Returns [`SdkError::OrganizationScope`] when organizations differ.
    pub fn ensure_organization(&self, expected: &OrganizationId) -> Result<(), SdkError> {
        if &self.organization.id == expected {
            Ok(())
        } else {
            Err(SdkError::OrganizationScope)
        }
    }

    /// Whether the principal has `aal >= 2` and a recent `auth_time`.
    #[must_use]
    pub fn has_fresh_step_up(&self, max_age: Duration, now_unix: i64) -> bool {
        if self.assurance.aal < 2 {
            return false;
        }
        let Some(auth_time) = self.assurance.auth_time else {
            return false;
        };
        let age = now_unix.saturating_sub(auth_time);
        age >= 0 && u64::try_from(age).is_ok_and(|age| age <= max_age.as_secs())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use uuid::Uuid;

    use super::{
        Assurance, Organization, OrganizationId, PermissionSet, Principal, Profile, Subject,
    };
    use crate::error::SdkError;

    fn principal(aal: i16, auth_time: Option<i64>, permissions: &[&str]) -> Principal {
        Principal {
            subject: Subject::new("subject-1"),
            organization: Organization {
                id: OrganizationId::new(Uuid::nil()),
                slug: "homelab".to_owned(),
            },
            permissions: PermissionSet::new(permissions.iter().map(|value| (*value).to_owned())),
            assurance: Assurance {
                aal,
                amr: vec!["pwd".to_owned()],
                auth_time,
            },
            provider_session_id: None,
            profile: Profile::default(),
        }
    }

    #[test]
    fn permission_and_organization_checks() {
        let principal = principal(2, Some(100), &["neohub.app.read"]);
        assert!(principal.has_permission("neohub.app.read"));
        assert!(principal.require_permission("neohub.app.read").is_ok());
        assert!(matches!(
            principal.require_permission("neohub.app.manage"),
            Err(SdkError::Authorization {
                required_permission: "neohub.app.manage"
            })
        ));
        assert!(
            principal
                .ensure_organization(&OrganizationId::new(Uuid::nil()))
                .is_ok()
        );
        assert!(matches!(
            principal.ensure_organization(&OrganizationId::new(Uuid::now_v7())),
            Err(SdkError::OrganizationScope)
        ));
    }

    #[test]
    fn step_up_requires_aal2_and_recent_auth_time() {
        let fresh = principal(2, Some(1000), &[]);
        assert!(fresh.has_fresh_step_up(Duration::from_secs(300), 1100));
        assert!(!fresh.has_fresh_step_up(Duration::from_secs(300), 1400));
        assert!(!principal(1, Some(1000), &[]).has_fresh_step_up(Duration::from_secs(300), 1100));
        assert!(!principal(2, None, &[]).has_fresh_step_up(Duration::from_secs(300), 1100));
    }
}
