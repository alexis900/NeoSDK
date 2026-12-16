//! Repository checks that are not part of the build.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

const MAX_CODE_LINES: usize = 600;

fn main() -> Result<()> {
    let command = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "check-arch".to_owned());
    match command.as_str() {
        "check-arch" => check_arch(),
        "check-lines" => check_lines(),
        "check" => {
            check_arch()?;
            check_lines()
        }
        other => {
            bail!("unknown xtask command {other:?}; expected check, check-arch or check-lines")
        }
    }
}

fn check_arch() -> Result<()> {
    let root = workspace_root()?;
    let allowlist = allowlist(&root.join("docs/architecture/modules.toml"))?;
    let known: BTreeSet<&str> = allowlist.keys().map(String::as_str).collect();

    for (module, allowed) in &allowlist {
        let manifest = root.join("crates").join(module).join("Cargo.toml");
        let content = std::fs::read_to_string(&manifest)
            .with_context(|| format!("cannot read {}", manifest.display()))?;
        let document: toml::Value = toml::from_str(&content)?;
        let Some(dependencies) = document.get("dependencies").and_then(toml::Value::as_table)
        else {
            continue;
        };
        for dependency in dependencies.keys() {
            if known.contains(dependency.as_str()) && !allowed.contains(dependency) {
                bail!("{module} depends on {dependency}, which is not allowed");
            }
        }
    }
    println!("architecture: ok");
    Ok(())
}

fn check_lines() -> Result<()> {
    let root = workspace_root()?;
    let mut violations = Vec::new();
    for directory in ["crates", "tools", "examples", "xtask"] {
        let path = root.join(directory);
        if path.is_dir() {
            scan_rust_files(&path, &mut violations)?;
        }
    }
    if violations.is_empty() {
        println!("lines: ok (max {MAX_CODE_LINES} per Rust file)");
        Ok(())
    } else {
        for (path, lines) in violations {
            eprintln!(
                "{}: {lines} lines (max {MAX_CODE_LINES}); split or refactor it",
                path.display()
            );
        }
        bail!("Rust files exceed the {MAX_CODE_LINES}-line limit")
    }
}

fn scan_rust_files(directory: &Path, violations: &mut Vec<(PathBuf, usize)>) -> Result<()> {
    for entry in std::fs::read_dir(directory)
        .with_context(|| format!("cannot read {}", directory.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "target") {
                continue;
            }
            scan_rust_files(&path, violations)?;
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let content = std::fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            let lines = content.lines().count();
            if lines > MAX_CODE_LINES {
                violations.push((path, lines));
            }
        }
    }
    Ok(())
}

fn workspace_root() -> Result<PathBuf> {
    Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("workspace root")?
        .to_path_buf())
}

fn allowlist(path: &Path) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let content =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let document: toml::Value = toml::from_str(&content)?;
    let modules = document
        .get("modules")
        .and_then(toml::Value::as_table)
        .context("missing [modules] table")?;
    let mut allowlist = BTreeMap::new();
    for (name, value) in modules {
        let allowed = value
            .as_array()
            .context("module allowlist must be an array")?
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_owned)
                    .context("module names must be strings")
            })
            .collect::<Result<BTreeSet<_>>>()?;
        allowlist.insert(name.clone(), allowed);
    }
    Ok(allowlist)
}
