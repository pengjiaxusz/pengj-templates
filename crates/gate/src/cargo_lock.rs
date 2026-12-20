//! 离线 `Cargo.lock` 一致性门禁（零第三方依赖、零 `cargo` 调用）。
//!
//! 用于在受限环境（如 2 核云端沙盒 `PENGJ_CLOUD_SANDBOX=1`）或未启用远程 CI 的私有仓库中，
//! 在 `pre-commit` / `pre-push` / `gate check-cargo-lock` 阶段秒级拦截会击穿 `cargo build --locked`
//! 的锁文件漂移：
//! - workspace 成员缺失或版本不一致；
//! - workspace 成员的 `dependencies` / `dev-dependencies` / `build-dependencies`（含 `target.*`）
//!   在 `Cargo.lock` 中缺失或残留多余项；
//! - 非 `[patch]` 覆盖的 `git` + `rev` 依赖在 `Cargo.lock` 中未指向目标提交；
//! - 非 workspace 本地 `path` 依赖（如子模块 crate）的非可选 `dependencies` / `build-dependencies`
//!   在 `Cargo.lock` 中缺失或版本不一致。

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// 单条 `Cargo.lock` 漂移诊断。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriftIssue {
    pub crate_name: String,
    pub message: String,
}

impl std::fmt::Display for DriftIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.crate_name, self.message)
    }
}

/// 判断给定变更路径集合是否触及可能影响 `Cargo.lock` 的清单或子模块文件。
pub fn touches_cargo_files(files: &[String]) -> bool {
    files.iter().any(|path| is_cargo_manifest_or_lock(path))
}

/// 判断单条相对路径是否属于 `Cargo.toml`、`Cargo.lock` 或 `submodules/` 路径。
pub fn is_cargo_manifest_or_lock(path: &str) -> bool {
    let norm = path.replace('\\', "/");
    let trimmed = norm.trim().trim_start_matches("./");
    trimmed == "Cargo.toml"
        || trimmed == "Cargo.lock"
        || trimmed.ends_with("/Cargo.toml")
        || trimmed.starts_with("submodules/")
        || trimmed == "submodules"
}

/// 在 `dir` 根目录执行离线 `Cargo.lock` 一致性检查，返回 CLI 退出码（0 通过，1 拦截）。
///
/// 若根目录不存在 `Cargo.toml` 或 `Cargo.lock`，静默放行返回 0。
pub fn check(dir: &Path) -> Result<u8, String> {
    let root_manifest = dir.join("Cargo.toml");
    let lock_path = dir.join("Cargo.lock");
    if !root_manifest.is_file() || !lock_path.is_file() {
        return Ok(0);
    }

    let issues = evaluate(dir)?;
    if issues.is_empty() {
        return Ok(0);
    }

    eprintln!(
        "[gate] Cargo.lock 一致性检查失败：检测到 {} 处漂移（会导致 `cargo build --locked` 失败）：",
        issues.len()
    );
    for issue in &issues {
        eprintln!("  - {issue}");
    }
    eprintln!(
        "[gate] 修复建议：执行 `cargo update --workspace`（云端沙盒执行 `devbox lock-sync`）后重新提交。"
    );
    Ok(1)
}

/// 核心离线检查逻辑，返回所有检测到的漂移问题（空列表表示一致）。
pub fn evaluate(root: &Path) -> Result<Vec<DriftIssue>, String> {
    let root_manifest_path = root.join("Cargo.toml");
    let lock_path = root.join("Cargo.lock");
    if !root_manifest_path.is_file() || !lock_path.is_file() {
        return Ok(Vec::new());
    }

    let root_text = fs::read_to_string(&root_manifest_path)
        .map_err(|err| format!("无法读取 {}: {err}", root_manifest_path.display()))?;
    let lock_text = fs::read_to_string(&lock_path)
        .map_err(|err| format!("无法读取 {}: {err}", lock_path.display()))?;

    let root_doc = parse_toml(&root_text);
    let lock_packages = parse_cargo_lock(&lock_text);
    let mut lock_by_name: BTreeMap<String, Vec<&LockPackage>> = BTreeMap::new();
    for pkg in &lock_packages {
        lock_by_name.entry(pkg.name.clone()).or_default().push(pkg);
    }

    let workspace_version = root_doc
        .get_table(&["workspace", "package"])
        .and_then(|t| t.get("version"))
        .and_then(TomlValue::as_str)
        .map(str::to_string);

    let workspace_deps = extract_workspace_deps(&root_doc);
    let patched_names = collect_patched_names(&root_doc);
    let member_dirs = resolve_workspace_members(root, &root_doc)?;
    let member_dir_set: BTreeSet<PathBuf> = member_dirs.iter().cloned().collect();

    let root_norm = normalize_path(root);
    let mut ws_cache: BTreeMap<PathBuf, Option<EnclosingWorkspace>> = BTreeMap::new();
    ws_cache.insert(
        root_norm.clone(),
        Some(EnclosingWorkspace {
            dir: root_norm.clone(),
            version: workspace_version.clone(),
            deps: workspace_deps.clone(),
        }),
    );

    let mut issues = Vec::new();
    let mut path_queue: VecDeque<PathBuf> = VecDeque::new();
    let mut visited_path_dirs: BTreeSet<PathBuf> = member_dir_set;
    let mut missing_path_dirs: BTreeSet<PathBuf> = BTreeSet::new();

    for member_dir in &member_dirs {
        let manifest_path = member_dir.join("Cargo.toml");
        if !manifest_path.is_file() {
            continue;
        }
        let text = fs::read_to_string(&manifest_path)
            .map_err(|err| format!("无法读取 {}: {err}", manifest_path.display()))?;
        let doc = parse_toml(&text);
        let Some(pkg_info) = parse_package_info(&doc, workspace_version.as_deref()) else {
            continue;
        };

        let declared = collect_manifest_deps(&doc, &workspace_deps, root, member_dir, true);
        check_workspace_member(
            &pkg_info,
            &declared,
            &lock_by_name,
            &patched_names,
            &mut issues,
        );

        enqueue_path_deps(
            &pkg_info.name,
            &declared,
            &root_norm,
            &mut visited_path_dirs,
            &mut missing_path_dirs,
            &mut path_queue,
            &mut issues,
        );
    }

    // 遍历非 workspace 本地 path 依赖（如子模块 crate）：
    // 按其所属子模块 workspace 解析 `workspace = true` 继承，仅校验非可选 dependencies 与 build-dependencies。
    let empty_deps: BTreeMap<String, RawDepSpec> = BTreeMap::new();
    while let Some(crate_dir) = path_queue.pop_front() {
        let manifest_path = crate_dir.join("Cargo.toml");
        if !manifest_path.is_file() {
            continue;
        }
        let Ok(text) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let doc = parse_toml(&text);
        let enclosing = find_enclosing_workspace(&crate_dir, &root_norm, &mut ws_cache);
        let enclosing_ver = enclosing.as_ref().and_then(|ws| ws.version.as_deref());
        let enclosing_deps = enclosing.as_ref().map_or(&empty_deps, |ws| &ws.deps);
        let enclosing_dir = enclosing
            .as_ref()
            .map_or(crate_dir.as_path(), |ws| ws.dir.as_path());

        let Some(pkg_info) = parse_package_info(&doc, enclosing_ver) else {
            continue;
        };

        let declared =
            collect_manifest_deps(&doc, enclosing_deps, enclosing_dir, &crate_dir, false);
        check_local_path_crate(&pkg_info, &declared, &lock_by_name, &mut issues);

        enqueue_path_deps(
            &pkg_info.name,
            &declared,
            &root_norm,
            &mut visited_path_dirs,
            &mut missing_path_dirs,
            &mut path_queue,
            &mut issues,
        );
    }

    Ok(issues)
}

#[derive(Debug, Clone)]
struct EnclosingWorkspace {
    dir: PathBuf,
    version: Option<String>,
    deps: BTreeMap<String, RawDepSpec>,
}

fn find_enclosing_workspace(
    crate_dir: &Path,
    root_norm: &Path,
    cache: &mut BTreeMap<PathBuf, Option<EnclosingWorkspace>>,
) -> Option<EnclosingWorkspace> {
    let mut cur = normalize_path(crate_dir);
    loop {
        if let Some(entry) = cache.get(&cur) {
            if entry.is_some() {
                return entry.clone();
            }
        } else {
            let manifest = cur.join("Cargo.toml");
            let parsed = if manifest.is_file() {
                fs::read_to_string(&manifest).ok().and_then(|text| {
                    let doc = parse_toml(&text);
                    let has_ws = doc
                        .tables
                        .keys()
                        .any(|k| k.first().map(String::as_str) == Some("workspace"));
                    if !has_ws {
                        return None;
                    }
                    let version = doc
                        .get_table(&["workspace", "package"])
                        .and_then(|t| t.get("version"))
                        .and_then(TomlValue::as_str)
                        .map(str::to_string);
                    let deps = extract_workspace_deps(&doc);
                    Some(EnclosingWorkspace {
                        dir: cur.clone(),
                        version,
                        deps,
                    })
                })
            } else {
                None
            };
            let found = parsed.clone();
            cache.insert(cur.clone(), parsed);
            if found.is_some() {
                return found;
            }
        }
        if cur == root_norm {
            break;
        }
        let Some(parent) = cur.parent() else {
            break;
        };
        if parent == cur {
            break;
        }
        cur = parent.to_path_buf();
    }
    cache.get(root_norm).and_then(Clone::clone)
}

fn enqueue_path_deps(
    owner_crate: &str,
    declared: &[ResolvedDep],
    root_norm: &Path,
    visited_path_dirs: &mut BTreeSet<PathBuf>,
    missing_path_dirs: &mut BTreeSet<PathBuf>,
    path_queue: &mut VecDeque<PathBuf>,
    issues: &mut Vec<DriftIssue>,
) {
    for dep in declared {
        let Some(dep_dir) = &dep.path_dir else {
            continue;
        };
        let dep_norm = normalize_path(dep_dir);
        if dep_norm.join("Cargo.toml").is_file() {
            if visited_path_dirs.insert(dep_norm.clone()) {
                path_queue.push_back(dep_norm);
            }
        } else if missing_path_dirs.insert(dep_norm.clone()) {
            let rel = dep_norm
                .strip_prefix(root_norm)
                .unwrap_or(dep_norm.as_path())
                .to_string_lossy()
                .replace('\\', "/");
            issues.push(DriftIssue {
                crate_name: owner_crate.to_string(),
                message: format!(
                    "本地 path 依赖 `{}`（{rel}/Cargo.toml）缺失，请先初始化子模块（如 `git submodule update --init --recursive`）或修正路径",
                    dep.real_name
                ),
            });
        }
    }
}

#[derive(Debug, Clone)]
struct PackageInfo {
    name: String,
    version: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct RawDepSpec {
    package: Option<String>,
    workspace: bool,
    optional: bool,
    path: Option<String>,
    git: Option<String>,
    rev: Option<String>,
}

#[derive(Debug, Clone)]
struct ResolvedDep {
    real_name: String,
    git_rev: Option<String>,
    path_dir: Option<PathBuf>,
}

#[derive(Debug, Clone)]
struct LockPackage {
    name: String,
    version: String,
    source: Option<String>,
    dependencies: BTreeSet<String>,
}

fn check_workspace_member(
    pkg: &PackageInfo,
    declared: &[ResolvedDep],
    lock_by_name: &BTreeMap<String, Vec<&LockPackage>>,
    patched_names: &BTreeSet<String>,
    issues: &mut Vec<DriftIssue>,
) {
    let local_pkg = lock_by_name
        .get(&pkg.name)
        .and_then(|entries| entries.iter().find(|entry| entry.source.is_none()).copied());

    let Some(lock_pkg) = local_pkg else {
        issues.push(DriftIssue {
            crate_name: pkg.name.clone(),
            message: "workspace 成员未出现在 Cargo.lock 中".to_string(),
        });
        return;
    };

    if let Some(expected_ver) = &pkg.version
        && lock_pkg.version != *expected_ver
    {
        issues.push(DriftIssue {
            crate_name: pkg.name.clone(),
            message: format!(
                "版本不一致：Cargo.toml 为 {}，Cargo.lock 为 {}",
                expected_ver, lock_pkg.version
            ),
        });
    }

    let declared_names: BTreeSet<String> = declared
        .iter()
        .filter(|dep| dep.real_name != pkg.name)
        .map(|dep| dep.real_name.clone())
        .collect();

    for missing in declared_names.difference(&lock_pkg.dependencies) {
        issues.push(DriftIssue {
            crate_name: pkg.name.clone(),
            message: format!("Cargo.toml 声明了依赖 `{missing}`，但 Cargo.lock 中缺失"),
        });
    }
    for extra in lock_pkg.dependencies.difference(&declared_names) {
        issues.push(DriftIssue {
            crate_name: pkg.name.clone(),
            message: format!("Cargo.lock 残留了未声明的依赖 `{extra}`"),
        });
    }

    for dep in declared {
        let Some(rev) = &dep.git_rev else {
            continue;
        };
        if patched_names.contains(&dep.real_name) {
            continue;
        }
        let matched = lock_by_name
            .get(&dep.real_name)
            .map(|entries| {
                entries.iter().any(|entry| {
                    entry
                        .source
                        .as_deref()
                        .map(|src| source_matches_rev(src, rev))
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);
        if !matched {
            issues.push(DriftIssue {
                crate_name: pkg.name.clone(),
                message: format!(
                    "git 依赖 `{}` 固定 rev `{}` 与 Cargo.lock source 不匹配",
                    dep.real_name, rev
                ),
            });
        }
    }
}

fn check_local_path_crate(
    pkg: &PackageInfo,
    declared: &[ResolvedDep],
    lock_by_name: &BTreeMap<String, Vec<&LockPackage>>,
    issues: &mut Vec<DriftIssue>,
) {
    let local_pkg = lock_by_name
        .get(&pkg.name)
        .and_then(|entries| entries.iter().find(|entry| entry.source.is_none()).copied());

    let Some(lock_pkg) = local_pkg else {
        issues.push(DriftIssue {
            crate_name: pkg.name.clone(),
            message: "本地 path 依赖未出现在 Cargo.lock 中".to_string(),
        });
        return;
    };

    if let Some(expected_ver) = &pkg.version
        && lock_pkg.version != *expected_ver
    {
        issues.push(DriftIssue {
            crate_name: pkg.name.clone(),
            message: format!(
                "本地 path 依赖版本不一致：Cargo.toml 为 {}，Cargo.lock 为 {}",
                expected_ver, lock_pkg.version
            ),
        });
    }

    let declared_names: BTreeSet<String> = declared
        .iter()
        .filter(|dep| dep.real_name != pkg.name)
        .map(|dep| dep.real_name.clone())
        .collect();

    for missing in declared_names.difference(&lock_pkg.dependencies) {
        issues.push(DriftIssue {
            crate_name: pkg.name.clone(),
            message: format!("本地 path 依赖声明了 `{missing}`，但 Cargo.lock 中缺失"),
        });
    }
}

fn source_matches_rev(source: &str, rev: &str) -> bool {
    let rev_lower = rev.to_ascii_lowercase();
    let src_lower = source.to_ascii_lowercase();
    if let Some((_, hash)) = src_lower.rsplit_once('#') {
        return hash.starts_with(&rev_lower) || rev_lower.starts_with(hash);
    }
    src_lower.contains(&rev_lower)
}

fn parse_package_info(doc: &TomlDoc, workspace_version: Option<&str>) -> Option<PackageInfo> {
    let pkg = doc.get_table(&["package"])?;
    let name = pkg.get("name")?.as_str()?.to_string();
    let version = match pkg.get("version") {
        Some(TomlValue::Str(s)) => Some(s.clone()),
        Some(TomlValue::Table(map)) => {
            if map.get("workspace").and_then(TomlValue::as_bool) == Some(true) {
                workspace_version.map(str::to_string)
            } else {
                None
            }
        }
        _ => None,
    };
    Some(PackageInfo { name, version })
}

fn resolve_workspace_members(root: &Path, root_doc: &TomlDoc) -> Result<Vec<PathBuf>, String> {
    let mut members: Vec<PathBuf> = Vec::new();
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();

    if root_doc.get_table(&["package"]).is_some() {
        let norm = normalize_path(root);
        seen.insert(norm.clone());
        members.push(norm);
    }

    let Some(ws) = root_doc.get_table(&["workspace"]) else {
        return Ok(members);
    };

    let exclude_patterns = ws
        .get("exclude")
        .and_then(TomlValue::as_str_list)
        .unwrap_or_default();
    let mut excluded: BTreeSet<PathBuf> = BTreeSet::new();
    for pat in &exclude_patterns {
        for expanded in expand_member_pattern(root, pat) {
            excluded.insert(normalize_path(&expanded));
        }
    }

    let member_patterns = ws
        .get("members")
        .and_then(TomlValue::as_str_list)
        .unwrap_or_default();
    for pat in &member_patterns {
        for expanded in expand_member_pattern(root, pat) {
            let norm = normalize_path(&expanded);
            if !excluded.contains(&norm) && seen.insert(norm.clone()) {
                members.push(norm);
            }
        }
    }

    Ok(members)
}

fn expand_member_pattern(root: &Path, pattern: &str) -> Vec<PathBuf> {
    let trimmed = pattern.trim().trim_end_matches('/');
    if !trimmed.contains('*') {
        let path = root.join(trimmed);
        return if path.join("Cargo.toml").is_file() {
            vec![path]
        } else {
            Vec::new()
        };
    }

    let mut current = vec![root.to_path_buf()];
    for seg in trimmed.split('/') {
        let mut next = Vec::new();
        for base in &current {
            if seg == "*" {
                if let Ok(entries) = fs::read_dir(base) {
                    let mut children: Vec<PathBuf> = entries
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.is_dir())
                        .collect();
                    children.sort();
                    next.extend(children);
                }
            } else if seg.contains('*') {
                if let Ok(entries) = fs::read_dir(base) {
                    let mut children: Vec<PathBuf> = entries
                        .flatten()
                        .filter_map(|e| {
                            let name = e.file_name();
                            let name_str = name.to_str()?;
                            let path = e.path();
                            if path.is_dir() && wildcard_match(seg, name_str) {
                                Some(path)
                            } else {
                                None
                            }
                        })
                        .collect();
                    children.sort();
                    next.extend(children);
                }
            } else {
                let candidate = base.join(seg);
                if candidate.is_dir() {
                    next.push(candidate);
                }
            }
        }
        current = next;
    }

    current
        .into_iter()
        .filter(|p| p.join("Cargo.toml").is_file())
        .collect()
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star_idx, mut match_idx) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(s) = star_idx {
            pi = s + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn collect_patched_names(root_doc: &TomlDoc) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for (section, table) in &root_doc.tables {
        if section.len() == 2 && section[0] == "patch" {
            for (key, val) in table {
                let spec = parse_raw_dep_spec(val);
                names.insert(spec.package.unwrap_or_else(|| key.clone()));
            }
        } else if section.len() == 3 && section[0] == "patch" {
            let spec = parse_raw_dep_spec(&TomlValue::Table(table.clone()));
            names.insert(spec.package.unwrap_or_else(|| section[2].clone()));
        }
    }
    names
}

fn extract_workspace_deps(root_doc: &TomlDoc) -> BTreeMap<String, RawDepSpec> {
    let mut out = BTreeMap::new();
    if let Some(table) = root_doc.get_table(&["workspace", "dependencies"]) {
        for (key, val) in table {
            out.insert(key.clone(), parse_raw_dep_spec(val));
        }
    }
    for (section, table) in &root_doc.tables {
        if section.len() == 3 && section[0] == "workspace" && section[1] == "dependencies" {
            out.insert(
                section[2].clone(),
                parse_raw_dep_spec(&TomlValue::Table(table.clone())),
            );
        }
    }
    out
}

fn collect_manifest_deps(
    doc: &TomlDoc,
    workspace_deps: &BTreeMap<String, RawDepSpec>,
    workspace_root: &Path,
    manifest_dir: &Path,
    is_workspace_member: bool,
) -> Vec<ResolvedDep> {
    let mut out = Vec::new();
    for (section, table) in &doc.tables {
        let kind = classify_dep_section(section);
        let include = match kind {
            Some(DepSectionKind::Normal | DepSectionKind::Build) => true,
            Some(DepSectionKind::Dev) => is_workspace_member,
            None => false,
        };
        if !include {
            continue;
        }

        // `[dependencies.<key>]` 或 `[target.<cfg>.dependencies.<key>]` 子表形式
        if let Some(sub_key) = subtable_dep_key(section) {
            let spec = parse_raw_dep_spec(&TomlValue::Table(table.clone()));
            if let Some(dep) = resolve_dep(
                sub_key,
                &spec,
                workspace_deps,
                workspace_root,
                manifest_dir,
                is_workspace_member,
            ) {
                out.push(dep);
            }
            continue;
        }

        for (key, val) in table {
            let spec = parse_raw_dep_spec(val);
            if let Some(dep) = resolve_dep(
                key,
                &spec,
                workspace_deps,
                workspace_root,
                manifest_dir,
                is_workspace_member,
            ) {
                out.push(dep);
            }
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DepSectionKind {
    Normal,
    Dev,
    Build,
}

fn classify_dep_section(section: &[String]) -> Option<DepSectionKind> {
    match section {
        [s] | [s, _] if s == "dependencies" => Some(DepSectionKind::Normal),
        [s] | [s, _] if s == "dev-dependencies" => Some(DepSectionKind::Dev),
        [s] | [s, _] if s == "build-dependencies" => Some(DepSectionKind::Build),
        [t, _, s] | [t, _, s, _] if t == "target" && s == "dependencies" => {
            Some(DepSectionKind::Normal)
        }
        [t, _, s] | [t, _, s, _] if t == "target" && s == "dev-dependencies" => {
            Some(DepSectionKind::Dev)
        }
        [t, _, s] | [t, _, s, _] if t == "target" && s == "build-dependencies" => {
            Some(DepSectionKind::Build)
        }
        _ => None,
    }
}

fn subtable_dep_key(section: &[String]) -> Option<&str> {
    match section {
        [s, key]
            if matches!(
                s.as_str(),
                "dependencies" | "dev-dependencies" | "build-dependencies"
            ) =>
        {
            Some(key.as_str())
        }
        [t, _, s, key]
            if t == "target"
                && matches!(
                    s.as_str(),
                    "dependencies" | "dev-dependencies" | "build-dependencies"
                ) =>
        {
            Some(key.as_str())
        }
        _ => None,
    }
}

fn resolve_dep(
    key: &str,
    spec: &RawDepSpec,
    workspace_deps: &BTreeMap<String, RawDepSpec>,
    workspace_root: &Path,
    manifest_dir: &Path,
    is_workspace_member: bool,
) -> Option<ResolvedDep> {
    if !is_workspace_member && spec.optional {
        return None;
    }

    let inherited = if spec.workspace {
        workspace_deps.get(key)
    } else {
        None
    };

    let real_name = spec
        .package
        .clone()
        .or_else(|| inherited.and_then(|w| w.package.clone()))
        .unwrap_or_else(|| key.to_string());

    let git = spec
        .git
        .as_deref()
        .or_else(|| inherited.and_then(|w| w.git.as_deref()));
    let rev = spec
        .rev
        .as_deref()
        .or_else(|| inherited.and_then(|w| w.rev.as_deref()));
    let git_rev = if git.is_some() {
        rev.map(str::to_string)
    } else {
        None
    };

    let path_dir = if let Some(rel) = &spec.path {
        Some(normalize_path(&manifest_dir.join(rel)))
    } else {
        inherited
            .and_then(|w| w.path.as_deref())
            .map(|rel| normalize_path(&workspace_root.join(rel)))
    };

    Some(ResolvedDep {
        real_name,
        git_rev,
        path_dir,
    })
}

fn parse_raw_dep_spec(val: &TomlValue) -> RawDepSpec {
    let mut spec = RawDepSpec::default();
    if let TomlValue::Table(map) = val {
        spec.package = map
            .get("package")
            .and_then(TomlValue::as_str)
            .map(str::to_string);
        spec.workspace = map
            .get("workspace")
            .and_then(TomlValue::as_bool)
            .unwrap_or(false);
        spec.optional = map
            .get("optional")
            .and_then(TomlValue::as_bool)
            .unwrap_or(false);
        spec.path = map
            .get("path")
            .and_then(TomlValue::as_str)
            .map(str::to_string);
        spec.git = map
            .get("git")
            .and_then(TomlValue::as_str)
            .map(str::to_string);
        spec.rev = map
            .get("rev")
            .and_then(TomlValue::as_str)
            .map(str::to_string);
    }
    spec
}

// ---------------------------------------------------------------------------
// 轻量零依赖 TOML 子集解析器（覆盖 Cargo.toml 与 Cargo.lock）
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum TomlValue {
    Str(String),
    Bool(bool),
    Array(Vec<TomlValue>),
    Table(BTreeMap<String, TomlValue>),
}

impl TomlValue {
    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_str_list(&self) -> Option<Vec<String>> {
        match self {
            Self::Array(items) => Some(
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect(),
            ),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
struct TomlDoc {
    tables: BTreeMap<Vec<String>, BTreeMap<String, TomlValue>>,
}

impl TomlDoc {
    fn get_table(&self, path: &[&str]) -> Option<&BTreeMap<String, TomlValue>> {
        let key: Vec<String> = path.iter().map(|s| (*s).to_string()).collect();
        self.tables.get(&key)
    }
}

fn parse_cargo_lock(text: &str) -> Vec<LockPackage> {
    let mut packages = Vec::new();
    let mut current: Option<BTreeMap<String, TomlValue>> = None;
    let mut in_package = false;

    for stmt in logical_lines(text) {
        let line = stmt.trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[package]]" {
            if let Some(map) = current.take()
                && let Some(pkg) = build_lock_package(&map)
            {
                packages.push(pkg);
            }
            current = Some(BTreeMap::new());
            in_package = true;
            continue;
        }
        if line.starts_with('[') {
            if let Some(map) = current.take()
                && let Some(pkg) = build_lock_package(&map)
            {
                packages.push(pkg);
            }
            in_package = false;
            continue;
        }
        if !in_package {
            continue;
        }
        if let Some((raw_key, raw_val)) = split_key_value(line)
            && let Some(map) = current.as_mut()
            && let Some(val) = parse_value(raw_val)
        {
            let key = unquote_key(raw_key.trim());
            map.insert(key, val);
        }
    }

    if let Some(map) = current
        && let Some(pkg) = build_lock_package(&map)
    {
        packages.push(pkg);
    }

    packages
}

fn build_lock_package(map: &BTreeMap<String, TomlValue>) -> Option<LockPackage> {
    let name = map.get("name")?.as_str()?.to_string();
    let version = map.get("version")?.as_str()?.to_string();
    let source = map
        .get("source")
        .and_then(TomlValue::as_str)
        .map(str::to_string);
    let mut dependencies = BTreeSet::new();
    if let Some(list) = map.get("dependencies").and_then(TomlValue::as_str_list) {
        for item in list {
            if let Some(dep_name) = item.split_whitespace().next() {
                dependencies.insert(dep_name.to_string());
            }
        }
    }
    Some(LockPackage {
        name,
        version,
        source,
        dependencies,
    })
}

fn parse_toml(text: &str) -> TomlDoc {
    let mut doc = TomlDoc::default();
    let mut current_section: Vec<String> = Vec::new();

    for stmt in logical_lines(text) {
        let line = stmt.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("[[") && line.ends_with("]]") {
            let inner = &line[2..line.len() - 2];
            current_section = parse_dotted_keys(inner);
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let inner = &line[1..line.len() - 1];
            current_section = parse_dotted_keys(inner);
            doc.tables.entry(current_section.clone()).or_default();
            continue;
        }
        let Some((raw_key, raw_val)) = split_key_value(line) else {
            continue;
        };
        let Some(val) = parse_value(raw_val) else {
            continue;
        };
        let keys = parse_dotted_keys(raw_key);
        if keys.is_empty() {
            continue;
        }
        let table = doc.tables.entry(current_section.clone()).or_default();
        insert_dotted_key(table, &keys, val);
    }

    doc
}

fn insert_dotted_key(table: &mut BTreeMap<String, TomlValue>, keys: &[String], val: TomlValue) {
    if keys.len() == 1 {
        table.insert(keys[0].clone(), val);
        return;
    }
    let entry = table
        .entry(keys[0].clone())
        .or_insert_with(|| TomlValue::Table(BTreeMap::new()));
    if !matches!(entry, TomlValue::Table(_)) {
        *entry = TomlValue::Table(BTreeMap::new());
    }
    if let TomlValue::Table(sub) = entry {
        insert_dotted_key(sub, &keys[1..], val);
    }
}

/// 将原始文本合并为逻辑行：自动剥离注释并拼接多行数组/内联表。
fn logical_lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut bracket_depth: i32 = 0;
    let mut brace_depth: i32 = 0;

    for raw_line in text.lines() {
        let stripped = strip_comment(raw_line);
        let trimmed = stripped.trim();
        if trimmed.is_empty() && buf.is_empty() {
            continue;
        }
        if !buf.is_empty() {
            buf.push(' ');
        }
        buf.push_str(trimmed);
        update_delimiters(trimmed, &mut bracket_depth, &mut brace_depth);
        if bracket_depth <= 0 && brace_depth <= 0 {
            out.push(std::mem::take(&mut buf));
            bracket_depth = 0;
            brace_depth = 0;
        }
    }
    if !buf.is_empty() {
        out.push(buf);
    }
    out
}

fn strip_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '#' => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn update_delimiters(line: &str, bracket_depth: &mut i32, brace_depth: &mut i32) {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '[' => *bracket_depth += 1,
            ']' => *bracket_depth -= 1,
            '{' => *brace_depth += 1,
            '}' => *brace_depth -= 1,
            _ => {}
        }
    }
}

fn split_key_value(line: &str) -> Option<(&str, &str)> {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '=' => return Some((&line[..idx], &line[idx + 1..])),
            _ => {}
        }
    }
    None
}

fn parse_dotted_keys(raw: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut cur = String::new();
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;

    for ch in raw.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if in_double {
            cur.push(ch);
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            cur.push(ch);
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_double = true;
                cur.push(ch);
            }
            '\'' => {
                in_single = true;
                cur.push(ch);
            }
            '.' => {
                let item = unquote_key(cur.trim());
                if !item.is_empty() {
                    parts.push(item);
                }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    let last = unquote_key(cur.trim());
    if !last.is_empty() {
        parts.push(last);
    }
    parts
}

fn unquote_key(raw: &str) -> String {
    if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        unescape_double_quoted(&raw[1..raw.len() - 1])
    } else if raw.len() >= 2 && raw.starts_with('\'') && raw.ends_with('\'') {
        raw[1..raw.len() - 1].to_string()
    } else {
        raw.to_string()
    }
}

fn unescape_double_quoted(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse_value(raw: &str) -> Option<TomlValue> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if s == "true" {
        return Some(TomlValue::Bool(true));
    }
    if s == "false" {
        return Some(TomlValue::Bool(false));
    }
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        return Some(TomlValue::Str(unescape_double_quoted(&s[1..s.len() - 1])));
    }
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        return Some(TomlValue::Str(s[1..s.len() - 1].to_string()));
    }
    if s.starts_with('[') && s.ends_with(']') {
        let inner = &s[1..s.len() - 1];
        let mut items = Vec::new();
        for elem in split_top_level(inner, ',') {
            let trimmed = elem.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(v) = parse_value(trimmed) {
                items.push(v);
            }
        }
        return Some(TomlValue::Array(items));
    }
    if s.starts_with('{') && s.ends_with('}') {
        let inner = &s[1..s.len() - 1];
        let mut map = BTreeMap::new();
        for elem in split_top_level(inner, ',') {
            let trimmed = elem.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some((k, v)) = split_key_value(trimmed)
                && let Some(parsed) = parse_value(v)
            {
                let keys = parse_dotted_keys(k);
                if !keys.is_empty() {
                    insert_dotted_key(&mut map, &keys, parsed);
                }
            }
        }
        return Some(TomlValue::Table(map));
    }
    // 其他字面量（数字等）保留为字符串即可
    Some(TomlValue::Str(s.to_string()))
}

fn split_top_level(input: &str, sep: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    let mut bracket_depth: i32 = 0;
    let mut brace_depth: i32 = 0;

    for (idx, ch) in input.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '[' => bracket_depth += 1,
            ']' => bracket_depth -= 1,
            '{' => brace_depth += 1,
            '}' => brace_depth -= 1,
            c if c == sep && bracket_depth == 0 && brace_depth == 0 => {
                parts.push(&input[start..idx]);
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&input[start..]);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_workspace(name: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "pengj-gate-cargo-lock-{name}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp workspace");
        dir
    }

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent dirs");
        }
        fs::write(path, content).expect("write test file");
    }

    #[test]
    fn skips_silently_when_cargo_lock_missing() {
        let dir = temp_workspace("no-lock");
        write_file(
            &dir.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        );
        assert_eq!(check(&dir).expect("check"), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn passes_for_aligned_workspace_with_renamed_and_target_deps() {
        let dir = temp_workspace("aligned");
        write_file(
            &dir.join("Cargo.toml"),
            r#"
[workspace]
members = ["crates/*"]

[workspace.package]
version = "0.2.0"

[workspace.dependencies]
unbound-input = { path = "submodules/unbound-input" }
my-alias = { package = "real-crate", git = "https://example.com/real.git", rev = "abcdef123456" }
"#,
        );
        write_file(
            &dir.join("crates/app/Cargo.toml"),
            r#"
[package]
name = "demo-app"
version.workspace = true

[dependencies]
unbound-input.workspace = true
my-alias.workspace = true

[target.'cfg(windows)'.dependencies]
winapi = "0.3"
"#,
        );
        write_file(
            &dir.join("submodules/unbound-input/Cargo.toml"),
            r#"
[package]
name = "unbound-input"
version = "0.1.0"

[dependencies]
core-lib = "1.0"
opt-lib = { version = "1.0", optional = true }

[dev-dependencies]
dev-only = "1.0"
"#,
        );
        write_file(
            &dir.join("Cargo.lock"),
            r#"
version = 4

[[package]]
name = "demo-app"
version = "0.2.0"
dependencies = [
 "real-crate",
 "unbound-input",
 "winapi 0.3.9",
]

[[package]]
name = "unbound-input"
version = "0.1.0"
dependencies = [
 "core-lib",
]

[[package]]
name = "real-crate"
version = "0.1.0"
source = "git+https://example.com/real.git?rev=abcdef123456#abcdef1234567890"

[[package]]
name = "winapi"
version = "0.3.9"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "core-lib"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
"#,
        );

        let issues = evaluate(&dir).expect("evaluate");
        assert!(issues.is_empty(), "unexpected issues: {issues:?}");
        assert_eq!(check(&dir).expect("check"), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn catches_missing_workspace_member_dependency() {
        let dir = temp_workspace("missing-dep");
        write_file(
            &dir.join("Cargo.toml"),
            r#"
[workspace]
members = ["crates/viewer"]

[workspace.dependencies]
unbound-input = "0.1"
"#,
        );
        write_file(
            &dir.join("crates/viewer/Cargo.toml"),
            r#"
[package]
name = "dunting-ui-viewer"
version = "0.1.0"

[dependencies]
unbound-input.workspace = true
"#,
        );
        write_file(
            &dir.join("Cargo.lock"),
            r#"
version = 4

[[package]]
name = "dunting-ui-viewer"
version = "0.1.0"
dependencies = []
"#,
        );

        let issues = evaluate(&dir).expect("evaluate");
        assert_eq!(issues.len(), 1, "issues: {issues:?}");
        assert_eq!(issues[0].crate_name, "dunting-ui-viewer");
        assert!(issues[0].message.contains("unbound-input"));
        assert_eq!(check(&dir).expect("check"), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn catches_stale_extra_dep_version_mismatch_and_git_rev_drift() {
        let dir = temp_workspace("multi-drift");
        write_file(
            &dir.join("Cargo.toml"),
            r#"
[package]
name = "root-app"
version = "0.3.0"

[dependencies]
upstream = { git = "https://example.com/up.git", rev = "11112222" }
"#,
        );
        write_file(
            &dir.join("Cargo.lock"),
            r#"
version = 4

[[package]]
name = "root-app"
version = "0.2.0"
dependencies = [
 "stale-dep",
 "upstream",
]

[[package]]
name = "upstream"
version = "0.1.0"
source = "git+https://example.com/up.git?rev=99998888#999988887777"
"#,
        );

        let issues = evaluate(&dir).expect("evaluate");
        assert_eq!(issues.len(), 3, "issues: {issues:?}");
        assert!(issues.iter().any(|i| i.message.contains("版本不一致")));
        assert!(issues.iter().any(|i| i.message.contains("stale-dep")));
        assert!(issues.iter().any(|i| i.message.contains("11112222")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn catches_transitive_submodule_workspace_inherited_target_dep_drift() {
        let dir = temp_workspace("submodule-ws-inherit");
        write_file(
            &dir.join("Cargo.toml"),
            r#"
[workspace]
members = ["."]

[package]
name = "host-app"
version = "0.1.0"

[dependencies]
sub-ui = { path = "submodules/subws/crates/sub-ui" }
"#,
        );
        write_file(
            &dir.join("submodules/subws/Cargo.toml"),
            r#"
[workspace]
members = ["crates/sub-ui", "crates/sub-gpu"]

[workspace.package]
version = "0.3.0"

[workspace.dependencies]
sub-gpu = { path = "crates/sub-gpu" }
windows = "0.60"
"#,
        );
        write_file(
            &dir.join("submodules/subws/crates/sub-ui/Cargo.toml"),
            r#"
[package]
name = "sub-ui"
version.workspace = true

[dependencies]
sub-gpu.workspace = true
"#,
        );
        write_file(
            &dir.join("submodules/subws/crates/sub-gpu/Cargo.toml"),
            r#"
[package]
name = "sub-gpu"
version.workspace = true

[target.'cfg(windows)'.dependencies]
windows = { workspace = true, features = ["Win32_Foundation"] }
"#,
        );
        write_file(
            &dir.join("Cargo.lock"),
            r#"
version = 4

[[package]]
name = "host-app"
version = "0.1.0"
dependencies = ["sub-ui"]

[[package]]
name = "sub-ui"
version = "0.3.0"
dependencies = ["sub-gpu"]

[[package]]
name = "sub-gpu"
version = "0.3.0"
dependencies = []
"#,
        );

        let issues = evaluate(&dir).expect("evaluate");
        assert!(
            issues
                .iter()
                .any(|i| i.crate_name == "sub-gpu" && i.message.contains("windows")),
            "应拦截子模块传递依赖 sub-gpu 缺失的 windows 条目，实际: {issues:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn catches_uninitialized_submodule_path_dependency() {
        let dir = temp_workspace("missing-submodule");
        write_file(
            &dir.join("Cargo.toml"),
            r#"
[workspace]
members = ["."]

[package]
name = "host-app"
version = "0.1.0"

[dependencies]
sub-ui = { path = "submodules/unbound-ui/crates/unbound-ui" }
"#,
        );
        write_file(
            &dir.join("Cargo.lock"),
            r#"
version = 4

[[package]]
name = "host-app"
version = "0.1.0"
dependencies = ["sub-ui"]

[[package]]
name = "sub-ui"
version = "0.1.0"
"#,
        );

        let issues = evaluate(&dir).expect("evaluate");
        assert!(
            issues
                .iter()
                .any(|i| i.crate_name == "host-app" && i.message.contains("初始化子模块")),
            "应拦截未初始化子模块的缺失路径依赖，实际: {issues:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_cargo_file_paths() {
        assert!(touches_cargo_files(&["Cargo.toml".to_string()]));
        assert!(touches_cargo_files(&["crates/foo/Cargo.toml".to_string()]));
        assert!(touches_cargo_files(&["Cargo.lock".to_string()]));
        assert!(touches_cargo_files(&[
            "submodules/unbound-ui/Cargo.toml".to_string()
        ]));
        assert!(!touches_cargo_files(&[
            "src/lib.rs".to_string(),
            "README.md".to_string()
        ]));
    }
}
