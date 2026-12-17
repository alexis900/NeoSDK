//! Conformance checks for the optional NeoServer client contract.

use std::path::Path;

use anyhow::{Context, Result, bail};
use neosdk_core::SdkError;
use neosdk_http::{HttpClientConfig, HttpMethod, RetryPolicy};
use neosdk_neoserver::{NeoServerClient, NeoServerConfig, PageRequest, ServerCapabilities};
use serde_json::Value;

use crate::load_json;

pub(crate) fn run_cases(fixtures: &Path) -> Result<()> {
    let root = load_json(&fixtures.join("http/neoserver.json"))?;
    run_config_cases(&root)?;
    run_capabilities_cases(&root)?;
    run_pagination_cases(&root)?;
    run_retry_cases(&root)?;
    run_m2m_case(&root)?;
    Ok(())
}

fn run_config_cases(root: &Value) -> Result<()> {
    for case in root["config_cases"]
        .as_array()
        .context("config_cases array")?
    {
        let name = case["name"].as_str().unwrap_or("config");
        let allow_loopback = case["allow_loopback_http"].as_bool().unwrap_or(false);
        let config = NeoServerConfig::new(case["base_url"].as_str().context("base_url")?)
            .with_http(HttpClientConfig {
                allow_loopback_http: allow_loopback,
                ..HttpClientConfig::default()
            })
            .with_api_version(case["api_version"].as_str().unwrap_or("v1"))
            .with_max_page_size(u32::try_from(
                case["max_page_size"].as_u64().unwrap_or(100),
            )?);
        let actual = match NeoServerClient::new(config) {
            Ok(_) => "ok",
            Err(SdkError::Configuration(_)) => "configuration",
            Err(_) => "other",
        };
        let expected = case["expected"].as_str().unwrap_or_default();
        if actual != expected {
            bail!("{name}: expected {expected}, got {actual}");
        }
    }
    Ok(())
}

fn run_capabilities_cases(root: &Value) -> Result<()> {
    for case in root["capabilities_cases"]
        .as_array()
        .context("capabilities_cases array")?
    {
        let name = case["name"].as_str().unwrap_or("capabilities");
        let expected_version = case["expected_version"].as_str().unwrap_or("v1");
        let parsed: Result<ServerCapabilities, String> =
            serde_json::from_value(case["document"].clone()).map_err(|_| "protocol".to_owned());
        let result = parsed.and_then(|capabilities| {
            capabilities
                .validate(expected_version)
                .map_err(classify_error)
                .map(|()| capabilities)
        });
        if let Some(expected_error) = case.get("expected_error").and_then(Value::as_str) {
            match result {
                Ok(_) => bail!("{name}: expected error {expected_error}, got capabilities"),
                Err(actual) if actual == expected_error => {}
                Err(actual) => bail!("{name}: expected error {expected_error}, got {actual}"),
            }
            continue;
        }
        let capabilities = result.map_err(|error| anyhow::anyhow!("{name}: {error}"))?;
        for check in case["checks"].as_array().context("checks array")? {
            let capability = check["name"].as_str().context("capability name")?;
            let version = u32::try_from(check["version"].as_u64().context("capability version")?)?;
            let expected = check["expected"].as_bool().context("expected bool")?;
            let actual = capabilities.supports(capability, version);
            if actual != expected {
                bail!(
                    "{name}: supports({capability}, {version}) expected {expected}, got {actual}"
                );
            }
        }
    }
    Ok(())
}

fn run_pagination_cases(root: &Value) -> Result<()> {
    for case in root["pagination_cases"]
        .as_array()
        .context("pagination_cases array")?
    {
        let name = case["name"].as_str().unwrap_or("pagination");
        let max_page_size = u32::try_from(case["max_page_size"].as_u64().unwrap_or(100))?;
        let mut request = PageRequest::new();
        if let Some(limit) = case.get("limit").and_then(Value::as_u64) {
            request = request.with_limit(u32::try_from(limit)?);
        }
        if let Some(cursor) = case.get("cursor").and_then(Value::as_str) {
            request = request.with_cursor(cursor);
        }
        let actual = match request.validate(max_page_size) {
            Ok(()) => "ok",
            Err(_) => "error",
        };
        let expected = case["expected"].as_str().unwrap_or_default();
        if actual != expected {
            bail!("{name}: expected {expected}, got {actual}");
        }
    }
    Ok(())
}

fn run_retry_cases(root: &Value) -> Result<()> {
    let policy = RetryPolicy::default();
    for case in root["retry_cases"]
        .as_array()
        .context("retry_cases array")?
    {
        let method = match case["method"].as_str() {
            Some("GET") => HttpMethod::Get,
            Some("HEAD") => HttpMethod::Head,
            Some("POST") => HttpMethod::Post,
            Some("PUT") => HttpMethod::Put,
            Some("PATCH") => HttpMethod::Patch,
            Some("DELETE") => HttpMethod::Delete,
            other => bail!("unknown method {other:?}"),
        };
        let attempt = u32::try_from(case["attempt"].as_u64().context("attempt")?)?;
        let status = case["status"]
            .as_u64()
            .and_then(|value| u16::try_from(value).ok());
        let transport_retryable = case["transport_retryable"].as_bool().unwrap_or(false);
        let idempotent = case["idempotent"].as_bool().unwrap_or(false);
        let expected = case["expected"].as_bool().context("expected bool")?;
        let actual =
            policy.should_retry_with(method, attempt, status, transport_retryable, idempotent);
        if actual != expected {
            bail!(
                "{method:?} attempt {attempt} status {status:?}: expected {expected}, got {actual}"
            );
        }
    }
    Ok(())
}

fn run_m2m_case(root: &Value) -> Result<()> {
    let case = &root["m2m_case"];
    let capability = case["capability"].as_str().unwrap_or("client_credentials");
    let expected = case["expected_error"].as_str().unwrap_or("unsupported");
    let actual = match NeoServerClient::client_credentials() {
        Err(SdkError::Unsupported { capability: actual }) if actual == capability => "unsupported",
        Err(_) => "other",
        Ok(()) => "ok",
    };
    if actual != expected {
        bail!("m2m: expected {expected}, got {actual}");
    }
    Ok(())
}

fn classify_error(error: SdkError) -> String {
    match error {
        SdkError::Unsupported {
            capability: "api_version",
        } => "unsupported".to_owned(),
        SdkError::Protocol(_) => "protocol".to_owned(),
        _ => "other".to_owned(),
    }
}
