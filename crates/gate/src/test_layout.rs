use std::path::Path;

use crate::config::Config;

const DEFAULT_ALLOWED_FILES: &[&str] = &["main.rs", "integration.rs", "common.rs"];

pub fn find_scattered_files(repo_root: &Path, config: &Config) -> Result<Vec<String>, String> {
    let Some(dirs) = config.list("test_layout.forbid_scattered_dirs") else {
        return Ok(Vec::new());
    };
    if dirs.is_empty() {
        return Ok(Vec::new());
    }

    let allowed: Vec<&str> = match config.list("test_layout.allowed_top_level_files") {
        Some(custom) => custom.iter().map(String::as_str).collect(),
        None => DEFAULT_ALLOWED_FILES.to_vec(),
    };

    let mut violations = Vec::new();
    for rel_dir in dirs {
        let trimmed = rel_dir.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        let target_dir = repo_root.join(trimmed);
        if !target_dir.is_dir() {
            continue;
        }
        let entries = std::fs::read_dir(&target_dir)
            .map_err(|err| format!("failed to read {}: {err}", target_dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|err| {
                format!("failed to read entry in {}: {err}", target_dir.display())
            })?;
            let file_type = entry
                .file_type()
                .map_err(|err| format!("failed to inspect {}: {err}", entry.path().display()))?;
            if !file_type.is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if !name.ends_with(".rs") {
                continue;
            }
            if !allowed.iter().any(|ok| *ok == name) {
                violations.push(format!("{trimmed}/{name}"));
            }
        }
    }

    violations.sort();
    violations.dedup();
    Ok(violations)
}

pub fn check(repo_root: &Path, config: &Config) -> Result<u8, String> {
    if config.is_disabled("test-layout") {
        return Ok(0);
    }
    let violations = find_scattered_files(repo_root, config)?;
    if violations.is_empty() {
        return Ok(0);
    }

    eprintln!("[gate] scattered top-level integration test file(s) detected:");
    for path in &violations {
        eprintln!("  - {path}");
    }
    eprintln!(
        "[gate] {} scattered integration test file(s) found; consolidate them under a single test entry module (configured via test_layout.forbid_scattered_dirs)",
        violations.len()
    );
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parse;
    use std::path::PathBuf;

    fn temp_repo(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pengj-gate-test-layout-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp repo dir");
        dir
    }

    #[test]
    fn unconfigured_forbid_dirs_passes() {
        let root = temp_repo("unconfigured");
        let tests_dir = root.join("crates/demo/tests");
        std::fs::create_dir_all(&tests_dir).unwrap();
        std::fs::write(tests_dir.join("scattered_a.rs"), "").unwrap();

        let cfg = parse("mode = \"english\"\n").unwrap();
        assert!(find_scattered_files(&root, &cfg).unwrap().is_empty());
        assert_eq!(check(&root, &cfg).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn allows_whitelisted_entries_and_submodules() {
        let root = temp_repo("allowed");
        let tests_dir = root.join("crates/demo/tests");
        std::fs::create_dir_all(tests_dir.join("integration")).unwrap();
        std::fs::write(tests_dir.join("integration.rs"), "mod integration;\n").unwrap();
        std::fs::write(tests_dir.join("integration/case_a.rs"), "").unwrap();
        std::fs::write(tests_dir.join("README.md"), "# tests").unwrap();

        let cfg = parse(
            r#"
[test_layout]
forbid_scattered_dirs = ["crates/demo/tests"]
allowed_top_level_files = ["integration.rs"]
"#,
        )
        .unwrap();
        assert!(find_scattered_files(&root, &cfg).unwrap().is_empty());
        assert_eq!(check(&root, &cfg).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_scattered_top_level_rs_files() {
        let root = temp_repo("scattered");
        let tests_dir = root.join("crates/demo/tests");
        std::fs::create_dir_all(&tests_dir).unwrap();
        std::fs::write(tests_dir.join("integration.rs"), "").unwrap();
        std::fs::write(tests_dir.join("foo_test.rs"), "").unwrap();
        std::fs::write(tests_dir.join("bar_test.rs"), "").unwrap();

        let cfg = parse(
            r#"
[test_layout]
forbid_scattered_dirs = ["crates/demo/tests"]
allowed_top_level_files = ["integration.rs"]
"#,
        )
        .unwrap();
        let found = find_scattered_files(&root, &cfg).unwrap();
        assert_eq!(
            found,
            vec![
                "crates/demo/tests/bar_test.rs".to_string(),
                "crates/demo/tests/foo_test.rs".to_string(),
            ]
        );
        assert_eq!(check(&root, &cfg).unwrap(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn disabled_check_skips_validation() {
        let root = temp_repo("disabled");
        let tests_dir = root.join("crates/demo/tests");
        std::fs::create_dir_all(&tests_dir).unwrap();
        std::fs::write(tests_dir.join("extra.rs"), "").unwrap();

        let cfg = parse(
            r#"
[test_layout]
forbid_scattered_dirs = ["crates/demo/tests"]

[project]
disabled = ["test-layout"]
"#,
        )
        .unwrap();
        assert_eq!(check(&root, &cfg).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }
}
