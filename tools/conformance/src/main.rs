//! Language-neutral conformance fixture runner for NeoSDK.

mod http_cases;
mod neoid_cases;
mod neoserver_cases;
mod oidc_cases;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

fn main() -> Result<()> {
    let fixtures = fixture_dir()?;
    let runtime = tokio::runtime::Runtime::new().context("tokio runtime")?;
    let mut failures = Vec::new();
    let run = |name: &str, result: Result<()>, failures: &mut Vec<String>| match result {
        Ok(()) => println!("ok: {name}"),
        Err(error) => {
            println!("FAIL: {name}: {error:#}");
            failures.push(name.to_owned());
        }
    };

    run(
        "fixtures/oidc/pkce.json",
        oidc_cases::run_pkce(&fixtures),
        &mut failures,
    );
    run(
        "fixtures/oidc/id_token_cases.json",
        runtime.block_on(oidc_cases::run_id_token_cases(&fixtures)),
        &mut failures,
    );
    run(
        "fixtures/neoid/cases.json",
        neoid_cases::run_cases(&fixtures),
        &mut failures,
    );
    run(
        "fixtures/http/cases.json",
        http_cases::run_cases(&fixtures),
        &mut failures,
    );
    run(
        "fixtures/http/neoserver.json",
        neoserver_cases::run_cases(&fixtures),
        &mut failures,
    );

    if failures.is_empty() {
        println!("conformance: ok");
        Ok(())
    } else {
        bail!("conformance failed: {}", failures.join(", "))
    }
}

fn fixture_dir() -> Result<PathBuf> {
    if let Some(arg) = std::env::args().nth(1) {
        let path = PathBuf::from(arg);
        if path.is_dir() {
            return Ok(path);
        }
        bail!("fixtures directory not found: {}", path.display());
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("fixtures");
    if root.is_dir() {
        return Ok(root);
    }
    bail!("fixtures directory not found")
}

pub(crate) fn load_json(path: &Path) -> Result<serde_json::Value> {
    let content =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_str(&content).with_context(|| format!("invalid JSON in {}", path.display()))
}
