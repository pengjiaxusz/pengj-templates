//! ADR 4-digit prefix uniqueness gate.
//!
//! Scans `<repo_root>/docs/adr/` direct child files matching `^\d{4}-.+\.md$`
//! (ignoring `README.md`, non-4-digit files, and subdirectories) and fails
//! whenever two or more ADR files share the same 4-digit numeric prefix.

use std::collections::BTreeMap;
use std::path::Path;

/// Extract the 4-digit ASCII prefix if `name` matches `^\d{4}-.+\.md$`.
fn adr_prefix(name: &str) -> Option<&str> {
    if !name.ends_with(".md") {
        return None;
    }
    let bytes = name.as_bytes();
    // 4 digits + '-' + at least 1 char + ".md" = 9 bytes minimum.
    if bytes.len() < 9 || bytes[4] != b'-' {
        return None;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(&name[..4])
}

/// Scan `<repo_root>/docs/adr/` and return all 4-digit prefixes that appear
/// more than once, mapped to their sorted conflicting filenames.
pub fn find_duplicates(repo_root: &Path) -> Result<BTreeMap<String, Vec<String>>, String> {
    let adr_dir = repo_root.join("docs").join("adr");
    if !adr_dir.is_dir() {
        return Ok(BTreeMap::new());
    }

    let entries = std::fs::read_dir(&adr_dir)
        .map_err(|err| format!("failed to read {}: {err}", adr_dir.display()))?;

    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in entries {
        let entry =
            entry.map_err(|err| format!("failed to read entry in {}: {err}", adr_dir.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|err| format!("failed to inspect {}: {err}", entry.path().display()))?;
        if !file_type.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if let Some(prefix) = adr_prefix(&name) {
            groups.entry(prefix.to_string()).or_default().push(name);
        }
    }

    let mut duplicates = BTreeMap::new();
    for (prefix, mut files) in groups {
        if files.len() > 1 {
            files.sort();
            duplicates.insert(prefix, files);
        }
    }
    Ok(duplicates)
}

/// Check `<repo_root>/docs/adr/` for duplicate 4-digit ADR prefixes.
///
/// Returns `Ok(0)` when `docs/adr/` does not exist or has no conflicts, and
/// `Ok(1)` after printing all conflicting filenames to stderr when duplicates
/// are found.
pub fn check(repo_root: &Path) -> Result<u8, String> {
    let duplicates = find_duplicates(repo_root)?;
    if duplicates.is_empty() {
        return Ok(0);
    }

    eprintln!("[gate] duplicate ADR 4-digit number(s) found under docs/adr/:");
    for (prefix, files) in &duplicates {
        eprintln!("  - ADR-{prefix}: {}", files.join(", "));
    }
    eprintln!(
        "[gate] {} duplicate ADR prefix(es) detected; renumber conflicting files so every 4-digit prefix is globally unique",
        duplicates.len()
    );
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_repo(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pengj-gate-adr-{tag}-{}-{}",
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
    fn missing_adr_dir_passes() {
        let root = temp_repo("missing");
        assert_eq!(check(&root).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unique_adr_prefixes_pass() {
        let root = temp_repo("unique");
        let adr = root.join("docs/adr");
        std::fs::create_dir_all(&adr).unwrap();
        std::fs::write(adr.join("0001-initial.md"), "# 0001").unwrap();
        std::fs::write(adr.join("0002-architecture.md"), "# 0002").unwrap();
        std::fs::write(adr.join("0063-gate-adr.md"), "# 0063").unwrap();

        assert!(find_duplicates(&root).unwrap().is_empty());
        assert_eq!(check(&root).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn duplicate_0063_prefix_fails_and_lists_all_conflicts() {
        let root = temp_repo("dup-0063");
        let adr = root.join("docs/adr");
        std::fs::create_dir_all(&adr).unwrap();
        std::fs::write(adr.join("0001-initial.md"), "# 0001").unwrap();
        std::fs::write(adr.join("0063-alpha.md"), "# 0063 alpha").unwrap();
        std::fs::write(adr.join("0063-beta.md"), "# 0063 beta").unwrap();

        let dups = find_duplicates(&root).unwrap();
        assert_eq!(dups.len(), 1);
        assert_eq!(
            dups.get("0063").unwrap(),
            &vec!["0063-alpha.md".to_string(), "0063-beta.md".to_string()]
        );
        assert_eq!(check(&root).unwrap(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ignores_readme_non_4_digit_files_and_subdirectories() {
        let root = temp_repo("ignore");
        let adr = root.join("docs/adr");
        std::fs::create_dir_all(adr.join("0063-subdir.md")).unwrap();
        std::fs::write(adr.join("README.md"), "# ADR Index").unwrap();
        std::fs::write(adr.join("001-three-digits.md"), "# short").unwrap();
        std::fs::write(adr.join("001-another-short.md"), "# short 2").unwrap();
        std::fs::write(adr.join("12345-five-digits.md"), "# five").unwrap();
        std::fs::write(adr.join("12345-five-digits-b.md"), "# five b").unwrap();
        std::fs::write(adr.join("0063-.md"), "# empty slug").unwrap();
        std::fs::write(adr.join("0063-valid.md"), "# valid").unwrap();
        std::fs::write(adr.join("0063-notes.txt"), "not markdown").unwrap();

        assert!(find_duplicates(&root).unwrap().is_empty());
        assert_eq!(check(&root).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }
}
