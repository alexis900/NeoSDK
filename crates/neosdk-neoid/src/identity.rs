//! Normalization of NeoID claims and UserInfo into a principal.

use neosdk_core::{
    Assurance, Organization, OrganizationId, PermissionSet, Principal, Profile, SdkError,
};
use neosdk_oidc::{IdTokenClaims, UserInfo};
use serde_json::Value;

const MAX_CLOCK_SKEW_SECONDS: i64 = 60;

/// Authenticated NeoID identity.
pub type NeoIdIdentity = Principal;

/// Builds an identity from ID token claims and optional UserInfo.
///
/// UserInfo takes precedence for current organization membership, permissions
/// and profile claims; the validated ID token is the sole source of assurance
/// values (`aal`, `amr`, `auth_time`) and session identifiers. Subject and
/// organization must agree when both are present, and `org`/`org_id` must be
/// supplied as a coherent pair by one source.
///
/// # Errors
///
/// Returns [`SdkError::Protocol`] for missing/invalid claims or
/// [`SdkError::OrganizationScope`] when the expected organization differs.
pub fn identity_from_claims(
    claims: &IdTokenClaims,
    userinfo: Option<&UserInfo>,
    expected_organization: Option<&OrganizationId>,
) -> Result<NeoIdIdentity, SdkError> {
    let subject = claims.subject.trim();
    if subject.is_empty() {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    }
    if let Some(info) = userinfo
        && info.subject.trim() != subject
    {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    }
    let claims_org = claims.claim_str("org");
    let claims_org_id = claims.claim_str("org_id");
    let info_org = userinfo.and_then(|info| info.claim_str("org"));
    let info_org_id = userinfo.and_then(|info| info.claim_str("org_id"));
    if let (Some(left), Some(right)) = (claims_org, info_org)
        && left != right
    {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    }
    if let (Some(left), Some(right)) = (claims_org_id, info_org_id)
        && left != right
    {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    }
    let (org_slug, org_id_raw) = match (info_org, info_org_id) {
        (Some(slug), Some(id)) => (slug, id),
        (None, None) => match (claims_org, claims_org_id) {
            (Some(slug), Some(id)) => (slug, id),
            _ => return Err(neosdk_core::ProtocolError::InvalidResponse.into()),
        },
        _ => return Err(neosdk_core::ProtocolError::InvalidResponse.into()),
    };
    let organization_id: OrganizationId = org_id_raw
        .trim()
        .parse()
        .map_err(|_| neosdk_core::ProtocolError::InvalidResponse)?;
    if let Some(expected) = expected_organization
        && &organization_id != expected
    {
        return Err(SdkError::OrganizationScope);
    }
    let org_slug = normalize_slug(org_slug)?;
    let assurance = assurance_from_claims(claims)?;

    let permissions = match userinfo {
        Some(info) => info.claim_strings("permissions"),
        None => claims.claim_strings("permissions"),
    };
    let (email, email_verified) = match userinfo {
        Some(info) if info.email.is_some() || info.email_verified.is_some() => {
            (info.email.clone(), info.email_verified)
        }
        _ => (
            claims.claim_str("email").map(str::to_owned),
            claims.claim("email_verified").and_then(Value::as_bool),
        ),
    };
    let profile = Profile {
        name: userinfo
            .and_then(|info| info.name.clone())
            .or_else(|| claims.claim_str("name").map(str::to_owned)),
        email,
        email_verified,
        picture: userinfo
            .and_then(|info| info.picture.clone())
            .or_else(|| claims.claim_str("picture").map(str::to_owned)),
        locale: userinfo
            .and_then(|info| info.locale.clone())
            .or_else(|| claims.claim_str("locale").map(str::to_owned)),
    };
    Ok(Principal {
        subject: neosdk_core::Subject::new(subject),
        organization: Organization {
            id: organization_id,
            slug: org_slug,
        },
        permissions: PermissionSet::new(permissions),
        assurance,
        provider_session_id: claims.claim_str("sid").map(str::to_owned),
        profile,
    })
}

/// Builds an identity from UserInfo when no ID token is available.
///
/// # Errors
///
/// Returns [`SdkError::Protocol`] for missing organization claims or
/// [`SdkError::OrganizationScope`] when the expected organization differs.
pub fn identity_from_userinfo(
    info: &UserInfo,
    expected_organization: Option<&OrganizationId>,
) -> Result<NeoIdIdentity, SdkError> {
    let subject = info.subject.trim();
    if subject.is_empty() {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    }
    let Some(org_slug) = info.claim_str("org") else {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    };
    let Some(org_id_raw) = info.claim_str("org_id") else {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    };
    let organization_id: OrganizationId = org_id_raw
        .trim()
        .parse()
        .map_err(|_| neosdk_core::ProtocolError::InvalidResponse)?;
    if let Some(expected) = expected_organization
        && &organization_id != expected
    {
        return Err(SdkError::OrganizationScope);
    }
    let org_slug = normalize_slug(org_slug)?;
    Ok(Principal {
        subject: neosdk_core::Subject::new(subject),
        organization: Organization {
            id: organization_id,
            slug: org_slug,
        },
        permissions: PermissionSet::new(info.claim_strings("permissions")),
        assurance: Assurance::default(),
        provider_session_id: None,
        profile: Profile {
            name: info.name.clone(),
            email: info.email.clone(),
            email_verified: info.email_verified,
            picture: info.picture.clone(),
            locale: info.locale.clone(),
        },
    })
}

fn normalize_slug(slug: &str) -> Result<String, SdkError> {
    let trimmed = slug.trim();
    if trimmed.is_empty()
        || trimmed
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
    {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    }
    Ok(trimmed.to_owned())
}

fn assurance_from_claims(claims: &IdTokenClaims) -> Result<Assurance, SdkError> {
    let aal = if claims.claim("aal").is_some() {
        parse_aal_value(claims.claim("aal"))?
    } else {
        let acr_aal = claims
            .acr
            .as_deref()
            .and_then(|acr| acr.strip_prefix("urn:neoid:aal"))
            .map(parse_acr_level)
            .transpose()?;
        acr_aal.unwrap_or(0)
    };
    let auth_time = parse_auth_time(claims.auth_time)?;
    Ok(Assurance {
        aal,
        amr: claims.amr.clone(),
        auth_time,
    })
}

fn parse_acr_level(level: &str) -> Result<i16, SdkError> {
    let parsed = level
        .parse::<i64>()
        .map_err(|_| neosdk_core::ProtocolError::InvalidResponse)?;
    checked_aal(parsed)
}

fn parse_aal_value(value: Option<&Value>) -> Result<i16, SdkError> {
    match value {
        None | Some(Value::Null) => Ok(0),
        Some(value) => {
            let parsed = value
                .as_i64()
                .ok_or(neosdk_core::ProtocolError::InvalidResponse)?;
            checked_aal(parsed)
        }
    }
}

fn checked_aal(value: i64) -> Result<i16, SdkError> {
    if !(0..=i64::from(i16::MAX)).contains(&value) {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    }
    i16::try_from(value).map_err(|_| neosdk_core::ProtocolError::InvalidResponse.into())
}

fn parse_auth_time(timestamp: Option<i64>) -> Result<Option<i64>, SdkError> {
    let Some(timestamp) = timestamp else {
        return Ok(None);
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        });
    if timestamp < 0 || timestamp > now.saturating_add(MAX_CLOCK_SKEW_SECONDS) {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    }
    Ok(Some(timestamp))
}

#[cfg(test)]
mod tests {
    use neosdk_core::{OrganizationId, SdkError};
    use neosdk_oidc::{IdTokenClaims, UserInfo};

    use super::{identity_from_claims, identity_from_userinfo};

    fn claims() -> IdTokenClaims {
        serde_json::from_str(
            r#"{
                "iss":"https://id.example.test",
                "sub":"0190f2f4-0000-7000-8000-000000000001",
                "aud":"neohub",
                "exp":2000,
                "iat":1000,
                "nonce":"n",
                "auth_time":900,
                "amr":["pwd","totp"],
                "aal":2,
                "acr":"urn:neoid:aal2",
                "sid":"sid-1",
                "org":"homelab",
                "org_id":"0190f2f4-0000-7000-8000-000000000002",
                "name":"Ada",
                "email":"ada@example.test"
            }"#,
        )
        .expect("claims")
    }

    fn userinfo() -> UserInfo {
        serde_json::from_str(
            r#"{
                "sub":"0190f2f4-0000-7000-8000-000000000001",
                "name":"Ada",
                "email":"ada@example.test",
                "org":"homelab",
                "org_id":"0190f2f4-0000-7000-8000-000000000002",
                "permissions":["neohub.app.read","neohub.app.manage"]
            }"#,
        )
        .expect("userinfo")
    }

    #[test]
    fn merges_validated_claims_and_userinfo() {
        let identity = identity_from_claims(&claims(), Some(&userinfo()), None).expect("identity");
        assert_eq!(
            identity.subject.as_str(),
            "0190f2f4-0000-7000-8000-000000000001"
        );
        assert_eq!(identity.organization.slug, "homelab");
        assert_eq!(
            identity.organization.id.to_string(),
            "0190f2f4-0000-7000-8000-000000000002"
        );
        assert!(identity.has_permission("neohub.app.read"));
        assert_eq!(identity.assurance.aal, 2);
        assert_eq!(identity.assurance.amr, vec!["pwd", "totp"]);
        assert_eq!(identity.assurance.auth_time, Some(900));
        assert_eq!(identity.provider_session_id.as_deref(), Some("sid-1"));
        assert!(identity.require_permission("neohub.app.read").is_ok());
        assert!(matches!(
            identity.require_permission("neohub.admin"),
            Err(SdkError::Authorization { .. })
        ));
    }

    #[test]
    fn rejects_org_mismatch_subject_mismatch_and_missing_org() {
        let expected: OrganizationId = "0190f2f4-0000-7000-8000-000000000999"
            .parse()
            .expect("uuid");
        assert!(matches!(
            identity_from_claims(&claims(), Some(&userinfo()), Some(&expected)),
            Err(SdkError::OrganizationScope)
        ));
        let mut info = userinfo();
        info.subject = "other-subject".to_owned();
        assert!(identity_from_claims(&claims(), Some(&info), None).is_err());
        let mut bad_claims = claims();
        bad_claims.extra.remove("org_id");
        assert!(identity_from_claims(&bad_claims, None, None).is_err());
    }

    #[test]
    fn derives_aal_from_acr_when_claim_is_absent() {
        let mut claims = claims();
        claims.extra.remove("aal");
        let identity = identity_from_claims(&claims, None, None).expect("identity");
        assert_eq!(identity.assurance.aal, 2);
        assert_eq!(identity.organization.slug, "homelab");
    }

    #[test]
    fn keeps_email_and_verified_flag_from_the_same_source() {
        let mut token = claims();
        token
            .extra
            .insert("email_verified".to_owned(), serde_json::json!(true));
        let mut info = userinfo();
        info.email = Some("new@example.test".to_owned());
        info.email_verified = None;
        let identity = identity_from_claims(&token, Some(&info), None).expect("identity");
        assert_eq!(identity.profile.email.as_deref(), Some("new@example.test"));
        assert_eq!(identity.profile.email_verified, None);

        let mut info_missing = userinfo();
        info_missing.email = None;
        info_missing.email_verified = None;
        let identity = identity_from_claims(&token, Some(&info_missing), None).expect("identity");
        assert_eq!(identity.profile.email.as_deref(), Some("ada@example.test"));
        assert_eq!(identity.profile.email_verified, Some(true));
    }

    #[test]
    fn does_not_trust_userinfo_for_assurance() {
        let info: UserInfo = serde_json::from_str(
            r#"{
                "sub":"0190f2f4-0000-7000-8000-000000000001",
                "org":"homelab",
                "org_id":"0190f2f4-0000-7000-8000-000000000002",
                "aal":4,
                "amr":["passkey"],
                "auth_time":1500
            }"#,
        )
        .expect("userinfo");
        let identity = identity_from_claims(&claims(), Some(&info), None).expect("identity");
        assert_eq!(identity.assurance.aal, 2);
        assert_eq!(identity.assurance.amr, vec!["pwd", "totp"]);
        assert_eq!(identity.assurance.auth_time, Some(900));
    }

    #[test]
    fn rejects_negative_assurance_and_slug_with_controls() {
        let mut bad = claims();
        bad.extra.insert("aal".to_owned(), serde_json::json!(-1));
        assert!(identity_from_claims(&bad, None, None).is_err());

        let mut bad_slug = claims();
        bad_slug
            .extra
            .insert("org".to_owned(), serde_json::json!("home\nlab"));
        assert!(identity_from_claims(&bad_slug, None, None).is_err());

        let mut info = userinfo();
        info.subject = format!(" {} ", info.subject);
        assert!(identity_from_claims(&claims(), Some(&info), None).is_ok());

        let mut info = userinfo();
        info.extra
            .insert("org".to_owned(), serde_json::json!(" homelab "));
        let identity = identity_from_userinfo(&info, None).expect("userinfo identity");
        assert_eq!(identity.organization.slug, "homelab");
    }
}
