//! Conformance checks for URL validation, problem+json and retry decisions.

use std::path::Path;

use anyhow::{Context, Result, bail};
use neosdk_core::{ProblemDetails, parse_issuer, parse_redirect_uri};
use neosdk_http::{HttpMethod, RetryPolicy};
use serde_json::Value;

use crate::load_json;

pub(crate) fn run_cases(fixtures: &Path) -> Result<()> {
    let root = load_json(&fixtures.join("http/cases.json"))?;
    run_url_cases(&root)?;
    run_problem_cases(&root)?;
    run_retry_cases(&root)?;
    Ok(())
}

fn run_url_cases(root: &Value) -> Result<()> {
    for case in root["url_cases"].as_array().context("url_cases array")? {
        let name = case["name"]
            .as_str()
            .or_else(|| case["value"].as_str())
            .unwrap_or("url");
        let value = case["value"].as_str().context("value")?;
        let allow_loopback = case["allow_loopback_http"].as_bool().unwrap_or(false);
        let allow_custom = case["allow_custom"].as_bool().unwrap_or(false);
        let expected_error = case["expected"].as_str() == Some("error");
        let result: Result<String, _> = match case["kind"].as_str() {
            Some("issuer") => parse_issuer(value, allow_loopback),
            Some("redirect") => {
                parse_redirect_uri(value, allow_loopback, allow_custom).map(|url| url.to_string())
            }
            other => bail!("unknown URL case kind {other:?}"),
        };
        match (expected_error, result) {
            (true, Err(_)) => {}
            (true, Ok(_)) => bail!("{name}: expected error but validation succeeded"),
            (false, Err(error)) => bail!("{name}: unexpected error: {error}"),
            (false, Ok(actual)) => {
                if let Some(expected) = case.get("expected_value").and_then(Value::as_str)
                    && actual != expected
                {
                    bail!("{name}: expected {expected}, got {actual}");
                }
            }
        }
    }
    Ok(())
}

fn run_problem_cases(root: &Value) -> Result<()> {
    for case in root["problem_cases"]
        .as_array()
        .context("problem_cases array")?
    {
        let name = case["name"].as_str().unwrap_or("problem");
        let problem: ProblemDetails = serde_json::from_value(case["json"].clone())
            .with_context(|| format!("{name}: invalid problem"))?;
        let expected = &case["expected"];
        if problem.kind != expected["type"].as_str().unwrap_or_default()
            || problem.title != expected["title"].as_str().unwrap_or_default()
            || Some(i64::from(problem.status)) != expected["status"].as_i64()
        {
            bail!("{name}: problem fields mismatch");
        }
        if let Some(detail) = expected.get("detail").and_then(Value::as_str)
            && problem.detail.as_deref() != Some(detail)
        {
            bail!("{name}: detail mismatch");
        }
        if let Some(permission) = expected.get("required_permission").and_then(Value::as_str)
            && problem.extension_str("required_permission") != Some(permission)
        {
            bail!("{name}: required_permission mismatch");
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
