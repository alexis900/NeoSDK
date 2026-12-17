//! Conformance checks for the NeoID profile (scopes and identity normalization).

use std::path::Path;

use anyhow::{Context, Result, bail};
use neosdk_core::{OrganizationId, SdkError, SecretString};
use neosdk_neoid::{ClientAuth, IdTokenClaims, NeoIdConfig, UserInfo, identity_from_claims};
use serde_json::Value;

use crate::load_json;

pub(crate) fn run_cases(fixtures: &Path) -> Result<()> {
    let root = load_json(&fixtures.join("neoid/cases.json"))?;
    run_scope_cases(&root)?;
    run_identity_cases(&root)?;
    Ok(())
}

fn run_scope_cases(root: &Value) -> Result<()> {
    for case in root["scope_cases"]
        .as_array()
        .context("scope_cases array")?
    {
        let name = case["name"].as_str().unwrap_or("scope");
        let permissions = case["application_permissions"]
            .as_array()
            .context("application_permissions")?
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>();
        let client_auth = match case.get("client_auth").and_then(Value::as_str) {
            Some("public") => ClientAuth::Public,
            _ => ClientAuth::ConfidentialSecret(SecretString::new("test-secret")),
        };
        let mut config = NeoIdConfig::new(
            "https://id.example.test",
            "neohub",
            client_auth,
            "https://app.example.test/callback",
        )
        .with_application_permissions(permissions);
        if let Some(offline_access) = case.get("offline_access").and_then(Value::as_bool) {
            config = config.with_offline_access(offline_access);
        }
        if let Some(organization) = case.get("organization").and_then(Value::as_str) {
            config = config.with_organization(organization);
        }
        let oidc = config
            .to_oidc_config()
            .with_context(|| format!("{name}: build OIDC config"))?;
        let expected_scopes = case["expected_scopes"]
            .as_array()
            .context("expected_scopes")?
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if oidc.scopes != expected_scopes {
            bail!("{name}: scopes {:?} != {:?}", oidc.scopes, expected_scopes);
        }
        if let Some(expected_org) = case
            .get("expected_organization_param")
            .and_then(Value::as_str)
        {
            let actual = oidc
                .extra_authorization_params
                .iter()
                .find(|(key, _)| key == "neoid_organization")
                .map(|(_, value)| value.as_str());
            if actual != Some(expected_org) {
                bail!("{name}: organization param mismatch");
            }
        }
    }
    Ok(())
}

fn run_identity_cases(root: &Value) -> Result<()> {
    for case in root["identity_cases"]
        .as_array()
        .context("identity_cases array")?
    {
        let name = case["name"].as_str().unwrap_or("identity");
        let claims: IdTokenClaims = serde_json::from_value(case["claims"].clone())
            .with_context(|| format!("{name}: claims"))?;
        let userinfo = case
            .get("userinfo")
            .filter(|value| !value.is_null())
            .map(|value| serde_json::from_value::<UserInfo>(value.clone()))
            .transpose()
            .with_context(|| format!("{name}: userinfo"))?;
        let expected_org = case
            .get("expected_org_id")
            .and_then(Value::as_str)
            .map(str::parse::<OrganizationId>)
            .transpose()
            .with_context(|| format!("{name}: expected_org_id"))?;
        let result = identity_from_claims(&claims, userinfo.as_ref(), expected_org.as_ref());
        if let Some(expected_error) = case.get("expected_error").and_then(Value::as_str) {
            let actual = match result {
                Ok(_) => bail!("{name}: expected error {expected_error}, got identity"),
                Err(SdkError::OrganizationScope) => "organization_scope",
                Err(SdkError::Protocol(_)) => "protocol",
                Err(_) => "other",
            };
            if actual != expected_error {
                bail!("{name}: expected error {expected_error}, got {actual}");
            }
            continue;
        }
        let identity = result.with_context(|| format!("{name}: identity"))?;
        let expected = case["expected"].as_object().context("expected object")?;
        if identity.subject.as_str() != expected["subject"].as_str().unwrap_or_default() {
            bail!("{name}: subject mismatch");
        }
        if identity.organization.slug != expected["org_slug"].as_str().unwrap_or_default() {
            bail!("{name}: organization slug mismatch");
        }
        if identity.organization.id.to_string() != expected["org_id"].as_str().unwrap_or_default() {
            bail!("{name}: organization id mismatch");
        }
        if let Some(permissions) = expected.get("permissions").and_then(Value::as_array) {
            let mut expected_permissions = permissions
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>();
            expected_permissions.sort();
            let mut actual_permissions = identity
                .permissions
                .iter()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            actual_permissions.sort();
            if actual_permissions != expected_permissions {
                bail!("{name}: permissions mismatch");
            }
        }
        if let Some(aal) = expected.get("aal").and_then(Value::as_i64)
            && i64::from(identity.assurance.aal) != aal
        {
            bail!("{name}: aal mismatch");
        }
        if let Some(amr) = expected.get("amr").and_then(Value::as_array) {
            let expected_amr = amr
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect::<Vec<_>>();
            if identity.assurance.amr != expected_amr {
                bail!("{name}: amr mismatch");
            }
        }
        if let Some(auth_time) = expected.get("auth_time")
            && identity.assurance.auth_time != auth_time.as_i64()
        {
            bail!("{name}: auth_time mismatch");
        }
        if let Some(sid) = expected.get("sid")
            && identity.provider_session_id.as_deref() != sid.as_str()
        {
            bail!("{name}: sid mismatch");
        }
        if let Some(expected_name) = expected.get("name")
            && identity.profile.name.as_deref() != expected_name.as_str()
        {
            bail!("{name}: name mismatch");
        }
        if let Some(expected_email) = expected.get("email")
            && identity.profile.email.as_deref() != expected_email.as_str()
        {
            bail!("{name}: email mismatch");
        }
    }
    Ok(())
}
