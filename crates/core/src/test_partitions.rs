use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

pub const TEST_PARTITIONS_REL: &str = ".pengj-templates/test-partitions.toml";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TestProbe {
    pub package: String,
    pub test: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TestPartition {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub packages: Vec<String>,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub prebuild_packages: Vec<String>,
    #[serde(default)]
    pub probe: Option<TestProbe>,
    #[serde(default)]
    pub apt_packages: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub shards: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ModuleFilterRule {
    pub path_prefix: String,
    pub package: String,
    pub filter: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TestPartitionsConfig {
    #[serde(default)]
    pub fallback_partition: Option<String>,
    #[serde(default)]
    pub exclude_from_tests: Vec<String>,
    #[serde(default = "default_full_run_paths")]
    pub full_run_paths: Vec<String>,
    #[serde(default, rename = "partition")]
    pub partitions: Vec<TestPartition>,
    #[serde(default, rename = "module_filter")]
    pub module_filters: Vec<ModuleFilterRule>,
}

impl Default for TestPartitionsConfig {
    fn default() -> Self {
        Self {
            fallback_partition: None,
            exclude_from_tests: Vec::new(),
            full_run_paths: default_full_run_paths(),
            partitions: Vec::new(),
            module_filters: Vec::new(),
        }
    }
}

pub fn default_full_run_paths() -> Vec<String> {
    vec![
        "Cargo.toml".to_string(),
        "Cargo.lock".to_string(),
        ".cargo/".to_string(),
        ".config/nextest.toml".to_string(),
        TEST_PARTITIONS_REL.to_string(),
        ".github/workflows/ci.yml".to_string(),
    ]
}

impl TestPartitionsConfig {
    pub fn load_or_default(dir: &Path) -> Result<Self> {
        let path = dir.join(TEST_PARTITIONS_REL);
        if !path.is_file() {
            return Ok(Self::default());
        }
        let raw = std::fs::read_to_string(&path)?;
        let cfg: Self = toml::from_str(&raw).map_err(|err| {
            CoreError::TestPartitions(format!("解析 {} 失败: {err}", path.display()))
        })?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<()> {
        let mut seen = BTreeSet::new();
        for part in &self.partitions {
            if part.name.trim().is_empty() {
                return Err(CoreError::TestPartitions("分区名不能为空".to_string()));
            }
            if !seen.insert(part.name.clone()) {
                return Err(CoreError::TestPartitions(format!(
                    "存在重复的分区名: {}",
                    part.name
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct WorkspaceCrate {
    pub name: String,
    pub rel_dir: String,
    pub has_lib: bool,
    pub internal_deps: BTreeSet<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlanMode {
    Full,
    Affected,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PartitionPlan {
    pub mode: PlanMode,
    pub reason: String,
    pub changed_files: Vec<String>,
    pub direct_packages: Vec<String>,
    pub affected_packages: Vec<String>,
    pub partitions: Vec<TestPartition>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub module_filters: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modified_test_filters: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GhaMatrixEntry {
    pub name: String,
    pub partition: String,
    pub shard_arg: String,
    pub apt_packages: String,
    pub crate_count: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GhaMatrix {
    pub include: Vec<GhaMatrixEntry>,
}

#[derive(Debug, Clone)]
pub struct RunPartitionOptions {
    pub profile: String,
    pub with_doc: bool,
    pub use_bque: bool,
    pub dry_run: bool,
    pub extra_args: Vec<String>,
}

pub fn discover_workspace(dir: &Path) -> Result<BTreeMap<String, WorkspaceCrate>> {
    let root_manifest_path = dir.join("Cargo.toml");
    if !root_manifest_path.is_file() {
        return Err(CoreError::TestPartitions(format!(
            "未找到根目录 Cargo.toml: {}",
            root_manifest_path.display()
        )));
    }
    let root_raw = std::fs::read_to_string(&root_manifest_path)?;
    let root_val: toml::Value = toml::from_str(&root_raw)?;

    let mut member_dirs: Vec<String> = Vec::new();
    if let Some(ws) = root_val.get("workspace").and_then(toml::Value::as_table) {
        let excludes: BTreeSet<String> = ws
            .get("exclude")
            .and_then(toml::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(toml::Value::as_str)
                    .map(|s| s.trim_end_matches('/').replace('\\', "/"))
                    .collect()
            })
            .unwrap_or_default();

        if let Some(members) = ws.get("members").and_then(toml::Value::as_array) {
            for item in members.iter().filter_map(toml::Value::as_str) {
                for expanded in expand_member_pattern(dir, item)? {
                    if !excludes.contains(&expanded) {
                        member_dirs.push(expanded);
                    }
                }
            }
        }
        if root_val.get("package").is_some() {
            member_dirs.push(String::new());
        }
    } else if root_val.get("package").is_some() {
        member_dirs.push(String::new());
    }

    let mut parsed_manifests: Vec<(String, String, toml::Value, bool)> = Vec::new();
    let mut all_names: BTreeSet<String> = BTreeSet::new();

    for rel_dir in member_dirs {
        let crate_dir = if rel_dir.is_empty() {
            dir.to_path_buf()
        } else {
            dir.join(&rel_dir)
        };
        let manifest_path = crate_dir.join("Cargo.toml");
        if !manifest_path.is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(&manifest_path)?;
        let val: toml::Value = toml::from_str(&raw)?;
        let Some(pkg_name) = val
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(toml::Value::as_str)
            .map(ToString::to_string)
        else {
            continue;
        };
        let has_lib = crate_dir.join("src").join("lib.rs").is_file() || val.get("lib").is_some();
        all_names.insert(pkg_name.clone());
        parsed_manifests.push((pkg_name, rel_dir, val, has_lib));
    }

    let mut result = BTreeMap::new();
    for (pkg_name, rel_dir, val, has_lib) in parsed_manifests {
        let mut internal_deps = BTreeSet::new();
        collect_internal_deps(&val, &pkg_name, &all_names, &mut internal_deps);
        result.insert(
            pkg_name.clone(),
            WorkspaceCrate {
                name: pkg_name,
                rel_dir,
                has_lib,
                internal_deps,
            },
        );
    }
    Ok(result)
}

fn expand_member_pattern(dir: &Path, pattern: &str) -> Result<Vec<String>> {
    let norm = pattern.trim_end_matches('/').replace('\\', "/");
    if let Some(prefix) = norm.strip_suffix("/*") {
        let parent = dir.join(prefix);
        if !parent.is_dir() {
            return Ok(Vec::new());
        }
        let mut found = Vec::new();
        for entry in std::fs::read_dir(&parent)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir()
                && path.join("Cargo.toml").is_file()
                && let Some(name) = entry.file_name().to_str()
            {
                found.push(format!("{prefix}/{name}"));
            }
        }
        found.sort();
        Ok(found)
    } else {
        Ok(vec![norm])
    }
}

fn collect_internal_deps(
    manifest: &toml::Value,
    self_name: &str,
    workspace_names: &BTreeSet<String>,
    out: &mut BTreeSet<String>,
) {
    let sections = ["dependencies", "dev-dependencies", "build-dependencies"];
    for sec in sections {
        if let Some(tbl) = manifest.get(sec).and_then(toml::Value::as_table) {
            extract_dep_table(tbl, self_name, workspace_names, out);
        }
    }
    if let Some(targets) = manifest.get("target").and_then(toml::Value::as_table) {
        for cfg in targets.values() {
            for sec in sections {
                if let Some(tbl) = cfg.get(sec).and_then(toml::Value::as_table) {
                    extract_dep_table(tbl, self_name, workspace_names, out);
                }
            }
        }
    }
}

fn extract_dep_table(
    tbl: &toml::map::Map<String, toml::Value>,
    self_name: &str,
    workspace_names: &BTreeSet<String>,
    out: &mut BTreeSet<String>,
) {
    for (key, val) in tbl {
        let actual = val
            .as_table()
            .and_then(|t| t.get("package"))
            .and_then(toml::Value::as_str)
            .unwrap_or(key.as_str());
        if actual != self_name && workspace_names.contains(actual) {
            out.insert(actual.to_string());
        }
    }
}

pub fn resolve_partitions(
    config: &TestPartitionsConfig,
    crates: &BTreeMap<String, WorkspaceCrate>,
) -> (Vec<TestPartition>, Vec<String>) {
    let excluded: BTreeSet<&str> = config
        .exclude_from_tests
        .iter()
        .map(String::as_str)
        .collect();

    if config.partitions.is_empty() {
        let packages: Vec<String> = crates
            .keys()
            .filter(|name| !excluded.contains(name.as_str()))
            .cloned()
            .collect();
        let default_part = TestPartition {
            name: "default".to_string(),
            description: "All workspace crates (zero-config default)".to_string(),
            packages,
            features: Vec::new(),
            prebuild_packages: Vec::new(),
            probe: None,
            apt_packages: Vec::new(),
            env: BTreeMap::new(),
            shards: None,
        };
        return (vec![default_part], Vec::new());
    }

    let mut partitions = config.partitions.clone();
    let mut assigned: BTreeSet<String> = BTreeSet::new();
    for part in &partitions {
        for pkg in &part.packages {
            assigned.insert(pkg.clone());
        }
    }

    let mut warnings = Vec::new();
    let missing: Vec<String> = crates
        .keys()
        .filter(|name| !assigned.contains(*name) && !excluded.contains(name.as_str()))
        .cloned()
        .collect();

    if !missing.is_empty() {
        let target_idx = config
            .fallback_partition
            .as_deref()
            .and_then(|fb| partitions.iter().position(|p| p.name == fb))
            .unwrap_or(0);
        let target_name = partitions[target_idx].name.clone();
        partitions[target_idx].packages.extend(missing.clone());
        warnings.push(format!(
            "未在 {} 中登记的 crate 已自动归入分区 '{}': {}",
            TEST_PARTITIONS_REL,
            target_name,
            missing.join(", ")
        ));
    }

    (partitions, warnings)
}

fn matches_full_run(path: &str, patterns: &[String]) -> bool {
    let norm = path.replace('\\', "/");
    for pat in patterns {
        if pat.ends_with('/') {
            if norm.starts_with(pat.as_str()) {
                return true;
            }
        } else if norm == pat.as_str() {
            return true;
        }
    }
    false
}

pub fn compute_plan_from_files(
    config: &TestPartitionsConfig,
    crates: &BTreeMap<String, WorkspaceCrate>,
    changed_files: Option<Vec<String>>,
    force_all: bool,
) -> PartitionPlan {
    let (partitions, warnings) = resolve_partitions(config, crates);
    let all_pkgs: Vec<String> = crates.keys().cloned().collect();

    if force_all {
        return PartitionPlan {
            mode: PlanMode::Full,
            reason: "forced".to_string(),
            changed_files: Vec::new(),
            direct_packages: Vec::new(),
            affected_packages: all_pkgs,
            partitions,
            module_filters: BTreeMap::new(),
            modified_test_filters: Vec::new(),
            warnings,
        };
    }

    let Some(changed_files) = changed_files else {
        return PartitionPlan {
            mode: PlanMode::Full,
            reason: "base_unavailable".to_string(),
            changed_files: Vec::new(),
            direct_packages: Vec::new(),
            affected_packages: all_pkgs,
            partitions,
            module_filters: BTreeMap::new(),
            modified_test_filters: Vec::new(),
            warnings,
        };
    };

    if let Some(trigger) = changed_files
        .iter()
        .find(|f| matches_full_run(f, &config.full_run_paths))
    {
        return PartitionPlan {
            mode: PlanMode::Full,
            reason: format!("global_config_changed:{trigger}"),
            changed_files,
            direct_packages: Vec::new(),
            affected_packages: all_pkgs,
            partitions,
            module_filters: BTreeMap::new(),
            modified_test_filters: Vec::new(),
            warnings,
        };
    }

    let mut rev_deps: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (pkg, info) in crates {
        for dep in &info.internal_deps {
            rev_deps.entry(dep.as_str()).or_default().push(pkg.as_str());
        }
    }

    let mut dir_entries: Vec<(&str, String)> = crates
        .values()
        .map(|c| {
            let prefix = if c.rel_dir.is_empty() {
                String::new()
            } else {
                format!("{}/", c.rel_dir.trim_end_matches('/'))
            };
            (c.name.as_str(), prefix)
        })
        .collect();
    dir_entries.sort_by_key(|entry| std::cmp::Reverse(entry.1.len()));

    let mut direct: BTreeSet<String> = BTreeSet::new();
    for fpath in &changed_files {
        let norm = fpath.replace('\\', "/");
        for (pkg_name, prefix) in &dir_entries {
            if prefix.is_empty() {
                if norm.starts_with("src/")
                    || norm.starts_with("tests/")
                    || norm.starts_with("benches/")
                    || norm.starts_with("examples/")
                    || norm == "build.rs"
                {
                    direct.insert((*pkg_name).to_string());
                    break;
                }
            } else if norm.starts_with(prefix.as_str()) {
                direct.insert((*pkg_name).to_string());
                break;
            }
        }
    }

    let mut affected: BTreeSet<String> = direct.clone();
    let mut stack: Vec<String> = direct.iter().cloned().collect();
    while let Some(curr) = stack.pop() {
        if let Some(dependents) = rev_deps.get(curr.as_str()) {
            for dep_pkg in dependents {
                if affected.insert((*dep_pkg).to_string()) {
                    stack.push((*dep_pkg).to_string());
                }
            }
        }
    }

    let selected: Vec<TestPartition> = partitions
        .into_iter()
        .filter(|part| part.packages.iter().any(|p| affected.contains(p)))
        .collect();

    let module_filters = compute_module_filters(config, &changed_files, crates, &direct);
    let modified_test_filters = extract_modified_test_filters(&changed_files, crates);

    PartitionPlan {
        mode: PlanMode::Affected,
        reason: "dependency_graph".to_string(),
        changed_files,
        direct_packages: direct.into_iter().collect(),
        affected_packages: affected.into_iter().collect(),
        partitions: selected,
        module_filters,
        modified_test_filters,
        warnings,
    }
}

pub fn prune_partition_to_affected(
    part: &TestPartition,
    affected: &BTreeSet<String>,
) -> TestPartition {
    let mut pruned = part.clone();
    pruned.packages.retain(|pkg| affected.contains(pkg));
    pruned
}

fn match_file_to_crate<'a, 'b>(
    norm_path: &'a str,
    crates: &'b BTreeMap<String, WorkspaceCrate>,
) -> Option<(&'b str, &'a str)> {
    let mut entries: Vec<(&str, String)> = crates
        .values()
        .map(|c| {
            let prefix = if c.rel_dir.is_empty() {
                String::new()
            } else {
                format!("{}/", c.rel_dir.trim_end_matches('/'))
            };
            (c.name.as_str(), prefix)
        })
        .collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.1.len()));

    for (pkg_name, prefix) in entries {
        if prefix.is_empty() {
            if norm_path.starts_with("src/")
                || norm_path.starts_with("tests/")
                || norm_path.starts_with("benches/")
                || norm_path.starts_with("examples/")
                || norm_path == "build.rs"
            {
                return Some((pkg_name, norm_path));
            }
        } else if let Some(rest) = norm_path.strip_prefix(prefix.as_str()) {
            return Some((pkg_name, rest));
        }
    }
    None
}

fn compute_module_filters(
    config: &TestPartitionsConfig,
    changed_files: &[String],
    crates: &BTreeMap<String, WorkspaceCrate>,
    direct: &BTreeSet<String>,
) -> BTreeMap<String, Vec<String>> {
    let mut result = BTreeMap::new();
    if config.module_filters.is_empty() {
        return result;
    }

    let mut files_by_pkg: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for f in changed_files {
        let norm = f.replace('\\', "/");
        if let Some((pkg, _)) = match_file_to_crate(&norm, crates)
            && direct.contains(pkg)
        {
            files_by_pkg.entry(pkg).or_default().push(norm);
        }
    }

    for (pkg, pkg_files) in files_by_pkg {
        let pkg_rules: Vec<&ModuleFilterRule> = config
            .module_filters
            .iter()
            .filter(|r| r.package == pkg)
            .collect();
        if pkg_rules.is_empty() {
            continue;
        }
        let mut matched_filters = BTreeSet::new();
        let mut all_matched = true;
        for f in &pkg_files {
            let mut file_hit = false;
            for rule in &pkg_rules {
                let prefix = rule.path_prefix.replace('\\', "/");
                if f.starts_with(prefix.as_str()) {
                    matched_filters.insert(rule.filter.clone());
                    file_hit = true;
                }
            }
            if !file_hit {
                all_matched = false;
                break;
            }
        }
        if all_matched && !matched_filters.is_empty() {
            result.insert(pkg.to_string(), matched_filters.into_iter().collect());
        }
    }
    result
}

fn extract_modified_test_filters(
    changed_files: &[String],
    crates: &BTreeMap<String, WorkspaceCrate>,
) -> Vec<String> {
    let mut filters = BTreeSet::new();
    for f in changed_files {
        let norm = f.replace('\\', "/");
        let Some((pkg, rel)) = match_file_to_crate(&norm, crates) else {
            continue;
        };
        let Some(after_tests) = rel.strip_prefix("tests/") else {
            continue;
        };
        let Some(without_ext) = after_tests.strip_suffix(".rs") else {
            continue;
        };
        let segments: Vec<&str> = without_ext.split('/').collect();
        match segments.as_slice() {
            [stem] if *stem != "common" && *stem != "mod" => {
                filters.insert(format!("(package({pkg}) & binary({stem}))"));
            }
            [entry, rest @ ..] if !rest.is_empty() => {
                let leaf = rest.last().copied().unwrap_or("");
                if leaf == "main" || leaf == "mod" || leaf == "common" {
                    filters.insert(format!("(package({pkg}) & binary({entry}))"));
                } else {
                    filters.insert(format!("(package({pkg}) & binary({entry}) & test({leaf}))"));
                }
            }
            _ => {}
        }
    }
    filters.into_iter().collect()
}

pub fn build_modified_tests_command(filters: &[String], use_bque: bool) -> Option<Vec<String>> {
    if filters.is_empty() {
        return None;
    }
    let expr = filters.join(" | ");
    let mut cmd = Vec::new();
    if use_bque {
        cmd.push("bque".to_string());
        cmd.push("run".to_string());
        cmd.push("--".to_string());
    }
    cmd.extend([
        "cargo".to_string(),
        "nextest".to_string(),
        "run".to_string(),
        "--profile".to_string(),
        "default".to_string(),
        "--workspace".to_string(),
        "-E".to_string(),
        expr,
    ]);
    Some(cmd)
}

pub fn run_modified_tests(
    dir: &Path,
    filters: &[String],
    use_bque: bool,
    dry_run: bool,
) -> Result<()> {
    let Some(cmd) = build_modified_tests_command(filters, use_bque) else {
        return Ok(());
    };
    println!(
        "=== PR modified tests override ({} filter(s)) ===",
        filters.len()
    );
    println!("+ {}", cmd.join(" "));
    if dry_run {
        return Ok(());
    }
    let status = Command::new(&cmd[0])
        .args(&cmd[1..])
        .current_dir(dir)
        .status()?;
    if !status.success() {
        let code = status.code().unwrap_or(1);
        return Err(CoreError::TestPartitions(format!(
            "PR 新增/修改测试显式放行失败（退出码 {code}）: {}",
            cmd.join(" ")
        )));
    }
    Ok(())
}

pub fn plan_partitions(
    dir: &Path,
    base: Option<&str>,
    head: &str,
    include_working_tree: bool,
    force_all: bool,
) -> Result<PartitionPlan> {
    let config = TestPartitionsConfig::load_or_default(dir)?;
    let crates = discover_workspace(dir)?;
    let changed = if force_all {
        None
    } else {
        git_changed_files(dir, base, head, include_working_tree)?
    };
    Ok(compute_plan_from_files(
        &config, &crates, changed, force_all,
    ))
}

pub fn plan_partitions_from_changed_files_file(
    dir: &Path,
    changed_files_file: &Path,
    force_all: bool,
) -> Result<PartitionPlan> {
    let config = TestPartitionsConfig::load_or_default(dir)?;
    let crates = discover_workspace(dir)?;
    let changed = if force_all {
        None
    } else {
        let raw = std::fs::read_to_string(changed_files_file)?;
        let files: Vec<String> = raw
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(ToString::to_string)
            .collect();
        Some(files)
    };
    Ok(compute_plan_from_files(
        &config, &crates, changed, force_all,
    ))
}

pub fn detect_default_base(dir: &Path) -> Option<String> {
    for candidate in ["origin/main", "main", "HEAD~1"] {
        let status = Command::new("git")
            .args([
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{candidate}^{{commit}}"),
            ])
            .current_dir(dir)
            .output();
        if let Ok(out) = status
            && out.status.success()
        {
            return Some(candidate.to_string());
        }
    }
    None
}

fn git_changed_files(
    dir: &Path,
    base: Option<&str>,
    head: &str,
    include_working_tree: bool,
) -> Result<Option<Vec<String>>> {
    let mut files = BTreeSet::new();
    if let Some(base_ref) = base {
        if base_ref.is_empty() || base_ref.chars().all(|c| c == '0') {
            return Ok(None);
        }
        let verify = Command::new("git")
            .args([
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{base_ref}^{{commit}}"),
            ])
            .current_dir(dir)
            .output()?;
        if !verify.status.success() {
            return Ok(None);
        }

        let three_dot = Command::new("git")
            .args(["diff", "--name-only", &format!("{base_ref}...{head}")])
            .current_dir(dir)
            .output()?;
        let out = if three_dot.status.success() {
            three_dot
        } else {
            let two_dot = Command::new("git")
                .args(["diff", "--name-only", base_ref, head])
                .current_dir(dir)
                .output()?;
            if !two_dot.status.success() {
                return Ok(None);
            }
            two_dot
        };
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                files.insert(trimmed.to_string());
            }
        }
    } else if !include_working_tree {
        return Ok(None);
    }

    if include_working_tree {
        for args in [
            &["diff", "--name-only"][..],
            &["diff", "--name-only", "--cached"][..],
            &["ls-files", "--others", "--exclude-standard"][..],
        ] {
            let out = Command::new("git").args(args).current_dir(dir).output()?;
            if !out.status.success() {
                return Err(CoreError::Git(
                    String::from_utf8_lossy(&out.stderr).trim().to_string(),
                ));
            }
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    files.insert(trimmed.to_string());
                }
            }
        }
    }

    Ok(Some(files.into_iter().collect()))
}

pub fn build_gha_matrix(plan: &PartitionPlan) -> GhaMatrix {
    let mut include = Vec::new();
    for p in &plan.partitions {
        let apt_packages = p.apt_packages.join(" ");
        let crate_count = p.packages.len();
        let shards = p.shards.unwrap_or(1);
        if shards >= 2 {
            for idx in 1..=shards {
                include.push(GhaMatrixEntry {
                    name: format!("{} ({idx}/{shards})", p.name),
                    partition: p.name.clone(),
                    shard_arg: format!("--partition slice:{idx}/{shards}"),
                    apt_packages: apt_packages.clone(),
                    crate_count,
                });
            }
        } else {
            include.push(GhaMatrixEntry {
                name: p.name.clone(),
                partition: p.name.clone(),
                shard_arg: String::new(),
                apt_packages,
                crate_count,
            });
        }
    }
    GhaMatrix { include }
}

pub fn build_partition_commands(
    part: &TestPartition,
    crates: &BTreeMap<String, WorkspaceCrate>,
    opts: &RunPartitionOptions,
) -> Vec<Vec<String>> {
    let wrap = |cmd: Vec<String>| -> Vec<String> {
        if opts.use_bque {
            let mut wrapped = vec!["bque".to_string(), "run".to_string(), "--".to_string()];
            wrapped.extend(cmd);
            wrapped
        } else {
            cmd
        }
    };

    let mut commands = Vec::new();

    for pre in &part.prebuild_packages {
        commands.push(wrap(vec![
            "cargo".to_string(),
            "build".to_string(),
            "-p".to_string(),
            pre.clone(),
        ]));
    }

    if let Some(probe) = &part.probe {
        commands.push(wrap(vec![
            "cargo".to_string(),
            "nextest".to_string(),
            "run".to_string(),
            "--profile".to_string(),
            opts.profile.clone(),
            "-p".to_string(),
            probe.package.clone(),
            "--test".to_string(),
            probe.test.clone(),
            "--no-capture".to_string(),
        ]));
    }

    let mut nextest = vec![
        "cargo".to_string(),
        "nextest".to_string(),
        "run".to_string(),
        "--profile".to_string(),
        opts.profile.clone(),
    ];
    for pkg in &part.packages {
        nextest.push("-p".to_string());
        nextest.push(pkg.clone());
    }
    if !part.features.is_empty() {
        nextest.push("--features".to_string());
        nextest.push(part.features.join(","));
    }
    nextest.extend(opts.extra_args.iter().cloned());
    commands.push(wrap(nextest));

    if opts.with_doc {
        let doc_pkgs: Vec<&String> = part
            .packages
            .iter()
            .filter(|pkg| crates.get(pkg.as_str()).is_some_and(|c| c.has_lib))
            .collect();
        if !doc_pkgs.is_empty() {
            let mut doc = vec!["cargo".to_string(), "test".to_string(), "--doc".to_string()];
            for pkg in doc_pkgs {
                doc.push("-p".to_string());
                doc.push(pkg.clone());
            }
            if !part.features.is_empty() {
                doc.push("--features".to_string());
                doc.push(part.features.join(","));
            }
            commands.push(wrap(doc));
        }
    }

    commands
}

pub fn run_partition(
    dir: &Path,
    part: &TestPartition,
    crates: &BTreeMap<String, WorkspaceCrate>,
    opts: &RunPartitionOptions,
) -> Result<()> {
    let commands = build_partition_commands(part, crates, opts);
    println!(
        "=== Partition: {} ({} crates) ===",
        part.name,
        part.packages.len()
    );
    for cmd in commands {
        println!("+ {}", cmd.join(" "));
        if opts.dry_run {
            continue;
        }
        let mut child = Command::new(&cmd[0]);
        child.args(&cmd[1..]).current_dir(dir);
        for (k, v) in &part.env {
            child.env(k, v);
        }
        let status = child.status()?;
        if !status.success() {
            let code = status.code().unwrap_or(1);
            return Err(CoreError::TestPartitions(format!(
                "分区 '{}' 执行失败（退出码 {code}）: {}",
                part.name,
                cmd.join(" ")
            )));
        }
    }
    Ok(())
}

pub fn build_clippy_affected_command(
    packages: &[String],
    use_bque: bool,
    extra_args: &[String],
) -> Option<Vec<String>> {
    if packages.is_empty() {
        return None;
    }
    let mut cmd = Vec::new();
    if use_bque {
        cmd.push("bque".to_string());
        cmd.push("run".to_string());
        cmd.push("--".to_string());
    }
    cmd.extend([
        "cargo".to_string(),
        "clippy".to_string(),
        "--no-deps".to_string(),
    ]);
    for pkg in packages {
        cmd.push("-p".to_string());
        cmd.push(pkg.clone());
    }
    cmd.extend([
        "--all-targets".to_string(),
        "--".to_string(),
        "-D".to_string(),
        "warnings".to_string(),
    ]);
    cmd.extend(extra_args.iter().cloned());
    Some(cmd)
}

pub fn run_clippy_affected(
    dir: &Path,
    packages: &[String],
    use_bque: bool,
    dry_run: bool,
    extra_args: &[String],
) -> Result<()> {
    let Some(cmd) = build_clippy_affected_command(packages, use_bque, extra_args) else {
        println!("No crates affected by current changes; skipping clippy.");
        return Ok(());
    };
    println!(
        "=== Clippy affected ({} crates): {} ===",
        packages.len(),
        packages.join(", ")
    );
    println!("+ {}", cmd.join(" "));
    if dry_run {
        return Ok(());
    }
    let status = Command::new(&cmd[0])
        .args(&cmd[1..])
        .current_dir(dir)
        .status()?;
    if !status.success() {
        let code = status.code().unwrap_or(1);
        return Err(CoreError::TestPartitions(format!(
            "增量 clippy 执行失败（退出码 {code}）: {}",
            cmd.join(" ")
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_crates() -> BTreeMap<String, WorkspaceCrate> {
        let mut map = BTreeMap::new();
        map.insert(
            "core-math".to_string(),
            WorkspaceCrate {
                name: "core-math".to_string(),
                rel_dir: "crates/core-math".to_string(),
                has_lib: true,
                internal_deps: BTreeSet::new(),
            },
        );
        map.insert(
            "ui-widgets".to_string(),
            WorkspaceCrate {
                name: "ui-widgets".to_string(),
                rel_dir: "crates/ui-widgets".to_string(),
                has_lib: true,
                internal_deps: BTreeSet::from(["core-math".to_string()]),
            },
        );
        map.insert(
            "app-bin".to_string(),
            WorkspaceCrate {
                name: "app-bin".to_string(),
                rel_dir: "apps/app-bin".to_string(),
                has_lib: false,
                internal_deps: BTreeSet::from(["ui-widgets".to_string()]),
            },
        );
        map.insert(
            "demo-zero".to_string(),
            WorkspaceCrate {
                name: "demo-zero".to_string(),
                rel_dir: "apps/demo-zero".to_string(),
                has_lib: false,
                internal_deps: BTreeSet::from(["ui-widgets".to_string()]),
            },
        );
        map
    }

    fn sample_config() -> TestPartitionsConfig {
        TestPartitionsConfig {
            fallback_partition: Some("core".to_string()),
            exclude_from_tests: vec!["demo-zero".to_string()],
            full_run_paths: default_full_run_paths(),
            partitions: vec![
                TestPartition {
                    name: "core".to_string(),
                    description: String::new(),
                    packages: vec!["core-math".to_string()],
                    features: Vec::new(),
                    prebuild_packages: Vec::new(),
                    probe: None,
                    apt_packages: Vec::new(),
                    env: BTreeMap::new(),
                    shards: None,
                },
                TestPartition {
                    name: "widgets".to_string(),
                    description: String::new(),
                    packages: vec!["ui-widgets".to_string()],
                    features: Vec::new(),
                    prebuild_packages: Vec::new(),
                    probe: None,
                    apt_packages: Vec::new(),
                    env: BTreeMap::new(),
                    shards: None,
                },
                TestPartition {
                    name: "app".to_string(),
                    description: String::new(),
                    packages: vec!["app-bin".to_string()],
                    features: vec!["offscreen-test".to_string()],
                    prebuild_packages: Vec::new(),
                    probe: None,
                    apt_packages: vec!["mesa-vulkan-drivers".to_string()],
                    env: BTreeMap::new(),
                    shards: None,
                },
            ],
            module_filters: Vec::new(),
        }
    }

    #[test]
    fn leaf_change_selects_only_leaf_partition() {
        let plan = compute_plan_from_files(
            &sample_config(),
            &sample_crates(),
            Some(vec!["apps/app-bin/src/main.rs".to_string()]),
            false,
        );
        assert_eq!(plan.mode, PlanMode::Affected);
        let names: Vec<&str> = plan.partitions.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["app"]);
    }

    #[test]
    fn mid_layer_change_expands_transitive_dependents() {
        let plan = compute_plan_from_files(
            &sample_config(),
            &sample_crates(),
            Some(vec!["crates/ui-widgets/src/button.rs".to_string()]),
            false,
        );
        assert_eq!(plan.mode, PlanMode::Affected);
        let names: Vec<&str> = plan.partitions.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["widgets", "app"]);
    }

    #[test]
    fn global_config_change_forces_full_run() {
        let plan = compute_plan_from_files(
            &sample_config(),
            &sample_crates(),
            Some(vec!["Cargo.lock".to_string()]),
            false,
        );
        assert_eq!(plan.mode, PlanMode::Full);
        assert_eq!(plan.partitions.len(), 3);
    }

    #[test]
    fn zero_config_falls_back_to_single_default_partition() {
        let cfg = TestPartitionsConfig::default();
        let (parts, warnings) = resolve_partitions(&cfg, &sample_crates());
        assert!(warnings.is_empty());
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].name, "default");
        assert_eq!(parts[0].packages.len(), 4);
    }

    #[test]
    fn doc_tests_skip_binary_only_crates() {
        let crates = sample_crates();
        let cfg = sample_config();
        let app_part = &cfg.partitions[2];
        let cmds = build_partition_commands(
            app_part,
            &crates,
            &RunPartitionOptions {
                profile: "ci".to_string(),
                with_doc: true,
                use_bque: false,
                dry_run: true,
                extra_args: Vec::new(),
            },
        );
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0][1], "nextest");
    }

    #[test]
    fn gha_matrix_expands_shards_when_ge_two_and_preserves_unsharded() {
        let mut cfg = sample_config();
        cfg.partitions[0].shards = None;
        cfg.partitions[1].shards = Some(1);
        cfg.partitions[2].shards = Some(3);

        let plan = compute_plan_from_files(&cfg, &sample_crates(), None, true);
        let matrix = build_gha_matrix(&plan);
        assert_eq!(matrix.include.len(), 5);

        assert_eq!(matrix.include[0].name, "core");
        assert_eq!(matrix.include[0].partition, "core");
        assert_eq!(matrix.include[0].shard_arg, "");

        assert_eq!(matrix.include[1].name, "widgets");
        assert_eq!(matrix.include[1].partition, "widgets");
        assert_eq!(matrix.include[1].shard_arg, "");

        for idx in 1..=3u32 {
            let entry = &matrix.include[1 + idx as usize];
            assert_eq!(entry.name, format!("app ({idx}/3)"));
            assert_eq!(entry.partition, "app");
            assert_eq!(entry.shard_arg, format!("--partition slice:{idx}/3"));
            assert_eq!(entry.apt_packages, "mesa-vulkan-drivers");
            assert_eq!(entry.crate_count, 1);
        }
    }

    #[test]
    fn plan_partitions_from_changed_files_file_reads_lines_without_git() {
        let tmp = std::env::temp_dir().join(format!(
            "pengj-test-part-changed-file-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("crates/core-math/src")).unwrap();
        std::fs::create_dir_all(tmp.join("crates/ui-widgets/src")).unwrap();
        std::fs::create_dir_all(tmp.join(".pengj-templates")).unwrap();

        std::fs::write(
            tmp.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\n",
        )
        .unwrap();
        std::fs::write(
            tmp.join("crates/core-math/Cargo.toml"),
            "[package]\nname = \"core-math\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        )
        .unwrap();
        std::fs::write(tmp.join("crates/core-math/src/lib.rs"), "").unwrap();
        std::fs::write(
            tmp.join("crates/ui-widgets/Cargo.toml"),
            "[package]\nname = \"ui-widgets\"\nversion = \"0.1.0\"\nedition = \"2024\"\n[dependencies]\ncore-math = { path = \"../core-math\" }\n",
        )
        .unwrap();
        std::fs::write(tmp.join("crates/ui-widgets/src/lib.rs"), "").unwrap();
        std::fs::write(
            tmp.join(".pengj-templates/test-partitions.toml"),
            "[[partition]]\nname = \"core\"\npackages = [\"core-math\"]\n\n[[partition]]\nname = \"widgets\"\npackages = [\"ui-widgets\"]\nshards = 2\n",
        )
        .unwrap();

        let changed_file = tmp.join("changed.txt");
        std::fs::write(&changed_file, "\n  crates/ui-widgets/src/lib.rs  \n\n").unwrap();

        let plan = plan_partitions_from_changed_files_file(&tmp, &changed_file, false)
            .expect("应无需 git 仓库直接从变更文件计算分区");
        assert_eq!(plan.mode, PlanMode::Affected);
        let names: Vec<&str> = plan.partitions.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, vec!["widgets"]);
        let matrix = build_gha_matrix(&plan);
        assert_eq!(matrix.include.len(), 2);
        assert_eq!(matrix.include[0].name, "widgets (1/2)");
        assert_eq!(matrix.include[0].partition, "widgets");
        assert_eq!(matrix.include[0].shard_arg, "--partition slice:1/2");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn build_clippy_affected_command_uses_no_deps_and_optional_bque() {
        assert!(build_clippy_affected_command(&[], false, &[]).is_none());

        let pkgs = vec!["core-math".to_string(), "ui-widgets".to_string()];
        let cmd = build_clippy_affected_command(&pkgs, false, &[]).unwrap();
        assert_eq!(
            cmd,
            vec![
                "cargo",
                "clippy",
                "--no-deps",
                "-p",
                "core-math",
                "-p",
                "ui-widgets",
                "--all-targets",
                "--",
                "-D",
                "warnings",
            ]
        );

        let bque_cmd = build_clippy_affected_command(
            &pkgs,
            true,
            &["-W".to_string(), "clippy::pedantic".to_string()],
        )
        .unwrap();
        assert_eq!(&bque_cmd[..3], &["bque", "run", "--"]);
        assert_eq!(&bque_cmd[bque_cmd.len() - 2..], &["-W", "clippy::pedantic"]);
    }

    #[test]
    fn prune_partition_keeps_only_affected_crates() {
        let part = TestPartition {
            name: "non-ui".to_string(),
            description: String::new(),
            packages: vec![
                "crate-a".to_string(),
                "crate-b".to_string(),
                "crate-c".to_string(),
            ],
            features: Vec::new(),
            prebuild_packages: Vec::new(),
            probe: None,
            apt_packages: Vec::new(),
            env: BTreeMap::new(),
            shards: None,
        };
        let affected = BTreeSet::from(["crate-b".to_string()]);
        let pruned = prune_partition_to_affected(&part, &affected);
        assert_eq!(pruned.packages, vec!["crate-b"]);
    }

    #[test]
    fn module_filters_apply_when_all_files_match_and_fallback_otherwise() {
        let mut cfg = sample_config();
        cfg.module_filters = vec![
            ModuleFilterRule {
                path_prefix: "crates/ui-widgets/src/button".to_string(),
                package: "ui-widgets".to_string(),
                filter: "test(button)".to_string(),
            },
            ModuleFilterRule {
                path_prefix: "crates/ui-widgets/src/dialog".to_string(),
                package: "ui-widgets".to_string(),
                filter: "test(dialog)".to_string(),
            },
        ];

        let plan_hit = compute_plan_from_files(
            &cfg,
            &sample_crates(),
            Some(vec!["crates/ui-widgets/src/button.rs".to_string()]),
            false,
        );
        assert_eq!(
            plan_hit.module_filters.get("ui-widgets"),
            Some(&vec!["test(button)".to_string()])
        );
        assert!(!plan_hit.module_filters.contains_key("app-bin"));

        let plan_fallback = compute_plan_from_files(
            &cfg,
            &sample_crates(),
            Some(vec![
                "crates/ui-widgets/src/button.rs".to_string(),
                "crates/ui-widgets/src/lib.rs".to_string(),
            ]),
            false,
        );
        assert!(!plan_fallback.module_filters.contains_key("ui-widgets"));
    }

    #[test]
    fn modified_integration_test_files_produce_override_filters() {
        let plan = compute_plan_from_files(
            &sample_config(),
            &sample_crates(),
            Some(vec![
                "apps/app-bin/tests/slow_e2e.rs".to_string(),
                "crates/ui-widgets/tests/integration/button_cases.rs".to_string(),
                "crates/ui-widgets/tests/common.rs".to_string(),
            ]),
            false,
        );
        assert_eq!(
            plan.modified_test_filters,
            vec![
                "(package(app-bin) & binary(slow_e2e))".to_string(),
                "(package(ui-widgets) & binary(integration) & test(button_cases))".to_string(),
            ]
        );
        let cmd = build_modified_tests_command(&plan.modified_test_filters, false).unwrap();
        assert_eq!(
            cmd[0..5],
            ["cargo", "nextest", "run", "--profile", "default"]
        );
        assert!(cmd.iter().any(|a| a == "-E"));
    }
}
