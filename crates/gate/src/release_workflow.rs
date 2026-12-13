//! Release workflow Ed25519 secret-inheritance gate.
//!
//! Scans `<repo_root>/.github/workflows/release*.yml` (and `.yaml`), ignoring
//! `release-manual-reusable.yml` itself. Whenever a release workflow invokes
//! `release-manual-reusable.yml` with `delta_enabled: true`, it must forward
//! secrets (`secrets: inherit` or explicit `RELEASE_ED25519_PRIVATE_KEY_HEX:`)
//! so that optional Ed25519 manifest signing works out of the box once the
//! repository or organization secret is configured.

use std::path::Path;

/// Inspect a single workflow YAML string and return `true` if it delegates to
/// `release-manual-reusable.yml` with `delta_enabled: true` yet omits secret
/// forwarding (`secrets: inherit` or `RELEASE_ED25519_PRIVATE_KEY_HEX:`).
fn is_missing_secret_forwarding(content: &str) -> bool {
    let mut uses_reusable = false;
    let mut delta_enabled = false;
    let mut forwards_secret = false;

    for raw_line in content.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.contains("release-manual-reusable.yml") {
            uses_reusable = true;
        }
        if let Some(val) = line.strip_prefix("delta_enabled:") {
            if val.trim().eq_ignore_ascii_case("true") {
                delta_enabled = true;
            }
        }
        if let Some(val) = line.strip_prefix("secrets:") {
            if val.trim() == "inherit" {
                forwards_secret = true;
            }
        }
        if line.starts_with("RELEASE_ED25519_PRIVATE_KEY_HEX:") {
            forwards_secret = true;
        }
    }

    uses_reusable && delta_enabled && !forwards_secret
}

/// Find all release workflow files under `<repo_root>/.github/workflows/`
/// that enable delta releases via `release-manual-reusable.yml` without
/// forwarding secrets.
pub fn find_violations(repo_root: &Path) -> Result<Vec<String>, String> {
    let wf_dir = repo_root.join(".github").join("workflows");
    if !wf_dir.is_dir() {
        return Ok(Vec::new());
    }

    let entries = std::fs::read_dir(&wf_dir)
        .map_err(|err| format!("failed to read {}: {err}", wf_dir.display()))?;

    let mut violations = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|err| format!("failed to read entry in {}: {err}", wf_dir.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|err| format!("failed to inspect {}: {err}", entry.path().display()))?;
        if !file_type.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if name == "release-manual-reusable.yml"
            || !(name.starts_with("release") && (name.ends_with(".yml") || name.ends_with(".yaml")))
        {
            continue;
        }
        let content = std::fs::read_to_string(entry.path())
            .map_err(|err| format!("failed to read {}: {err}", entry.path().display()))?;
        if is_missing_secret_forwarding(&content) {
            violations.push(format!(".github/workflows/{name}"));
        }
    }

    violations.sort();
    Ok(violations)
}

/// Run the release workflow secret-forwarding gate.
///
/// Returns `0` when all release workflows pass, or `1` after printing
/// actionable guidance to stderr.
pub fn check(repo_root: &Path) -> Result<u8, String> {
    let violations = find_violations(repo_root)?;
    if violations.is_empty() {
        return Ok(0);
    }

    eprintln!(
        "[gate] 检测到以下增量发版工作流调用了 release-manual-reusable.yml 且开启了 delta_enabled: true，但未透传签名密钥："
    );
    for path in &violations {
        eprintln!("  - {path}");
    }
    eprintln!(
        "[gate] 请在对应 job 下添加 `secrets: inherit`（或显式传入 `RELEASE_ED25519_PRIVATE_KEY_HEX`），确保配置 Secret 后自动启用 Ed25519 清单签名。"
    );
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "pengj-gate-release-wf-{label}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn allows_missing_workflows_dir() {
        let dir = make_temp_dir("empty");
        assert!(find_violations(&dir).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn allows_delta_release_with_secrets_inherit() {
        let dir = make_temp_dir("ok-inherit");
        let wf_dir = dir.join(".github").join("workflows");
        std::fs::create_dir_all(&wf_dir).unwrap();
        std::fs::write(
            wf_dir.join("release.yml"),
            "jobs:\n  release:\n    uses: pengjiaxusz/pengj-templates/.github/workflows/release-manual-reusable.yml@main\n    secrets: inherit\n    with:\n      delta_enabled: true\n",
        )
        .unwrap();
        assert!(find_violations(&dir).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn allows_delta_release_with_explicit_secret() {
        let dir = make_temp_dir("ok-explicit");
        let wf_dir = dir.join(".github").join("workflows");
        std::fs::create_dir_all(&wf_dir).unwrap();
        std::fs::write(
            wf_dir.join("release.yml"),
            "jobs:\n  release:\n    uses: pengjiaxusz/pengj-templates/.github/workflows/release-manual-reusable.yml@main\n    secrets:\n      RELEASE_ED25519_PRIVATE_KEY_HEX: ${{ secrets.RELEASE_ED25519_PRIVATE_KEY_HEX }}\n    with:\n      delta_enabled: true\n",
        )
        .unwrap();
        assert!(find_violations(&dir).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn allows_non_delta_release_without_secrets() {
        let dir = make_temp_dir("ok-non-delta");
        let wf_dir = dir.join(".github").join("workflows");
        std::fs::create_dir_all(&wf_dir).unwrap();
        std::fs::write(
            wf_dir.join("release.yml"),
            "jobs:\n  release:\n    uses: pengjiaxusz/pengj-templates/.github/workflows/release-manual-reusable.yml@main\n    with:\n      delta_enabled: false\n",
        )
        .unwrap();
        assert!(find_violations(&dir).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_delta_release_missing_secrets_inherit() {
        let dir = make_temp_dir("fail-missing");
        let wf_dir = dir.join(".github").join("workflows");
        std::fs::create_dir_all(&wf_dir).unwrap();
        std::fs::write(
            wf_dir.join("release.yml"),
            "jobs:\n  release:\n    uses: pengjiaxusz/pengj-templates/.github/workflows/release-manual-reusable.yml@main\n    with:\n      delta_enabled: true\n",
        )
        .unwrap();
        let violations = find_violations(&dir).unwrap();
        assert_eq!(violations, vec![".github/workflows/release.yml"]);
        assert_eq!(check(&dir).unwrap(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
