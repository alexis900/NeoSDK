//! Normalization of NeoID claims and UserInfo into a principal.

use neosdk_core::{
    Assurance, Organization, OrganizationId, PermissionSet, Principal, Profile, SdkError,
};
use neosdk_oidc::{IdTokenClaims, UserInfo};
use serde_json::Value;

/// Authenticated NeoID identity.
pub type NeoIdIdentity = Principal;

/// Builds an identity from ID token claims and optional UserInfo.
///
/// UserInfo takes precedence for current organization membership, permissions
/// and profile claims; the validated ID token supplies assurance and session
/// identifiers. Subject and organization must agree when both are present.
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
        && info.subject != subject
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
    let org_slug = info_org.or(claims_org);
    let org_id_raw = info_org_id.or(claims_org_id);
    let (Some(org_slug), Some(org_id_raw)) = (org_slug, org_id_raw) else {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    };
    let organization_id: OrganizationId = org_id_raw
        .parse()
        .map_err(|_| neosdk_core::ProtocolError::InvalidResponse)?;
    if let Some(expected) = expected_organization
        && &organization_id != expected
    {
        return Err(SdkError::OrganizationScope);
    }
    if org_slug.trim().is_empty() {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    }

    let permissions = match userinfo {
        Some(info) => info.claim_strings("permissions"),
        None => claims.claim_strings("permissions"),
    };
    let mut assurance = assurance_from_claims(claims);
    if let Some(info) = userinfo {
        if let Some(aal) = info.extra.get("aal").and_then(Value::as_i64) {
            assurance.aal = i16::try_from(aal).unwrap_or(0);
        }
        let userinfo_amr = info.claim_strings("amr");
        if !userinfo_amr.is_empty() {
            assurance.amr = userinfo_amr;
        }
        if let Some(auth_time) = info.extra.get("auth_time").and_then(Value::as_i64) {
            assurance.auth_time = Some(auth_time);
        }
    }
    let profile = Profile {
        name: userinfo
            .and_then(|info| info.name.clone())
            .or_else(|| claims.claim_str("name").map(str::to_owned)),
        email: userinfo
            .and_then(|info| info.email.clone())
            .or_else(|| claims.claim_str("email").map(str::to_owned)),
        email_verified: userinfo
            .and_then(|info| info.email_verified)
            .or_else(|| claims.claim("email_verified").and_then(Value::as_bool)),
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
            slug: org_slug.to_owned(),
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
/// Returns [`SdkError::Protocol`] for missing organization claims.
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
        .parse()
        .map_err(|_| neosdk_core::ProtocolError::InvalidResponse)?;
    if let Some(expected) = expected_organization
        && &organization_id != expected
    {
        return Err(SdkError::OrganizationScope);
    }
    if org_slug.trim().is_empty() {
        return Err(neosdk_core::ProtocolError::InvalidResponse.into());
    }
    let mut assurance = Assurance::default();
    if let Some(aal) = info.extra.get("aal").and_then(Value::as_i64) {
        assurance.aal = i16::try_from(aal).unwrap_or(0);
    }
    assurance.amr = info.claim_strings("amr");
    assurance.auth_time = info.extra.get("auth_time").and_then(Value::as_i64);
    Ok(Principal {
        subject: neosdk_core::Subject::new(subject),
        organization: Organization {
            id: organization_id,
            slug: org_slug.to_owned(),
        },
        permissions: PermissionSet::new(info.claim_strings("permissions")),
        assurance,
        provider_session_id: info.claim_str("sid").map(str::to_owned),
        profile: Profile {
            name: info.name.clone(),
            email: info.email.clone(),
            email_verified: info.email_verified,
            picture: info.picture.clone(),
            locale: info.locale.clone(),
        },
    })
}

fn assurance_from_claims(claims: &IdTokenClaims) -> Assurance {
    let aal = claims
        .claim("aal")
        .and_then(Value::as_i64)
        .and_then(|value| i16::try_from(value).ok())
        .or_else(|| {
            claims
                .acr
                .as_deref()
                .and_then(|acr| acr.strip_prefix("urn:neoid:aal"))
                .and_then(|level| level.parse::<i16>().ok())
        })
        .unwrap_or(0);
    Assurance {
        aal,
        amr: claims.amr.clone(),
        auth_time: claims.auth_time,
    }
}

#[cfg(test)]
mod tests {
    use neosdk_core::{OrganizationId, SdkError};
    use neosdk_oidc::{IdTokenClaims, UserInfo};

    use super::identity_from_claims;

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
}
