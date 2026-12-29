use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;

use crate::archetype::{Archetype, Visibility};
use crate::cargo_baseline::{
    CargoBaselineDriftKind, apply_cargo_baseline_fix, inspect_cargo_baseline,
};
use crate::ci_worker::validate_ci_worker_file;
use crate::error::{CoreError, Result};
use crate::i18n_audit::{Lang, contains_han};
use crate::manifest::ProjectManifest;
use crate::migration_watermark::{MIGRATION_WATERMARK_REL, check_migration_watermarks_with_lang};
use crate::repo::{RepoItem, RepoStatus, default_links, repo_init, repo_status};
use crate::setup::{
    NO_BUILD_AVAIL_MEM_THRESHOLD_BYTES, NO_BUILD_TOTAL_MEM_THRESHOLD_BYTES, probe_system_memory,
};
use crate::subrepo_check::{CheckLevel, check_project_with_lang, sync_exposed_skills};
use crate::worktree::{
    SharedTargetState, check_shared_target, conflicting_override, ensure_shared_target,
};

#[derive(Debug, Clone, Default)]
pub struct DoctorOptions {
    pub fix: bool,
    pub lang: Option<Lang>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DoctorLevel {
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DoctorDetail {
    pub level: DoctorLevel,
    pub name: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remedy: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DoctorItem {
    pub id: String,
    pub category: String,
    pub level: DoctorLevel,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub details: Vec<DoctorDetail>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DoctorReport {
    pub root: String,
    pub lang: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archetype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
    pub layers: Vec<String>,
    pub ok: bool,
    pub checks: usize,
    pub errors: usize,
    pub warnings: usize,
    pub custom_count: usize,
    pub items: Vec<DoctorItem>,
}

impl DoctorReport {
    pub fn exit_code(&self) -> i32 {
        if self.errors > 0 { 1 } else { 0 }
    }
}

pub fn run_doctor(project_dir: &Path, opts: &DoctorOptions) -> Result<DoctorReport> {
    let root = absolute(project_dir)?;
    let manifest = ProjectManifest::load(&root)?;
    let lang = resolve_lang(&manifest, opts.lang);

    let mut items = Vec::new();

    items.push(DoctorItem {
        id: "cli".to_string(),
        category: "tool".to_string(),
        level: DoctorLevel::Ok,
        summary: format!("pengj-templates-cli {}", env!("CARGO_PKG_VERSION")),
        details: Vec::new(),
        output: None,
    });

    items.push(check_git_tool(lang));

    if let Some(item) = check_archetype_layers(&manifest, lang) {
        items.push(item);
    }

    if let Some(item) = check_auto_release_layer(&manifest, lang) {
        items.push(item);
    }

    if let Some(item) = check_desktop_installer(&root, &manifest, lang) {
        items.push(item);
    }

    if has_layer(&manifest, "just") {
        items.push(check_just_tool(lang));
        #[cfg(windows)]
        items.push(check_pwsh_tool(lang));
    }

    let is_rust_project = has_layer(&manifest, "rust")
        || has_layer(&manifest, "rust-workspace")
        || manifest.archetype_preset().is_some();
    let mut checked_hakari = false;

    if has_layer(&manifest, "rust") || has_layer(&manifest, "rust-workspace") {
        let no_build = is_no_build_env();
        items.push(check_cargo_tool(no_build, lang));
        items.push(check_rustc_tool(no_build, lang));
        items.push(check_nextest_tool(no_build, lang));
        if should_check_hakari(&root, &manifest) {
            items.push(check_hakari_tool(no_build, lang));
            checked_hakari = true;
        }
        #[cfg(target_os = "linux")]
        if uses_lld(&manifest) {
            items.push(check_lld_tool(no_build, lang));
        }
        if let Some(item) = check_bare_cargo_test(&root, lang) {
            items.push(item);
        }
        if let Some(item) = check_target_prune(&root, opts.fix, lang) {
            items.push(item);
        }
        if let Some(item) = check_memory_env(lang) {
            items.push(item);
        }
        #[cfg(target_os = "windows")]
        if let Some(item) = check_windows_defender(&root, lang) {
            items.push(item);
        }
    }

    if !checked_hakari && should_check_hakari(&root, &manifest) {
        items.push(check_hakari_tool(is_no_build_env(), lang));
    }

    if is_rust_project && let Some(item) = check_cargo_baseline(&root, &manifest, opts.fix, lang) {
        items.push(item);
    }

    if has_layer(&manifest, "bque") {
        items.push(check_bque_tool(lang));
    }

    if has_skill(&manifest, "mcp-bootstrap") {
        items.push(check_node_tool(lang));
    }

    if has_layer(&manifest, "gate") {
        items.push(check_gate(&root, opts.fix, lang));
    }

    if has_layer(&manifest, "agent") && root.join(".agents").is_dir() {
        items.push(check_agent_repo(&root, opts.fix, lang));
    }

    if has_layer(&manifest, "subrepo") {
        items.push(check_subrepo(&root, opts.fix, lang));
    }

    if has_layer(&manifest, "worktree") {
        items.push(check_worktree(&root, opts.fix, lang));
    }

    if has_layer(&manifest, "ci")
        && let Some(item) = check_ci_workflows(&root, lang)
    {
        items.push(item);
    }

    if has_layer(&manifest, "ci-worker") {
        items.push(validate_ci_worker_file(&root, lang));
    }

    if root.join(MIGRATION_WATERMARK_REL).is_file() {
        items.push(check_migration_watermark(&root, lang));
    }

    let custom_items = run_custom_scripts(&root, opts.fix, lang);
    let custom_count = custom_items.len();
    items.extend(custom_items);

    let checks = items.len();
    let errors = items
        .iter()
        .filter(|i| i.level == DoctorLevel::Error)
        .count();
    let warnings = items
        .iter()
        .filter(|i| i.level == DoctorLevel::Warn)
        .count();

    Ok(DoctorReport {
        root: display_path(&root),
        lang: lang.as_str().to_string(),
        archetype: manifest.archetype,
        visibility: manifest.visibility,
        layers: manifest.layers,
        ok: errors == 0,
        checks,
        errors,
        warnings,
        custom_count,
        items,
    })
}

pub fn format_doctor_report(report: &DoctorReport, lang: Lang) -> String {
    let mut out = String::new();

    for item in &report.items {
        if item.category == "custom" {
            if let Some(script_output) = &item.output
                && !script_output.is_empty()
            {
                out.push_str(script_output);
                if !script_output.ends_with('\n') {
                    out.push('\n');
                }
            }
            let tag = match item.level {
                DoctorLevel::Ok => "ok   ",
                DoctorLevel::Warn => "warn ",
                DoctorLevel::Error => "error",
            };
            let _ = writeln!(out, "[doctor] custom {tag} {}", item.summary);
            continue;
        }

        let tag = match item.level {
            DoctorLevel::Ok => "ok   ",
            DoctorLevel::Warn => "warn ",
            DoctorLevel::Error => "error",
        };
        let _ = writeln!(out, "[doctor] {tag} {}", item.summary);

        if item.level != DoctorLevel::Ok && !item.details.is_empty() {
            let mut shown_any = false;
            for detail in &item.details {
                if detail.level == DoctorLevel::Ok {
                    continue;
                }
                shown_any = true;
                write_detail(&mut out, detail, lang);
            }
            if !shown_any {
                for detail in &item.details {
                    write_detail(&mut out, detail, lang);
                }
            }
        }
    }

    if report.custom_count == 0 {
        let ext = custom_script_glob();
        match lang {
            Lang::Zh => {
                let _ = writeln!(
                    out,
                    "[doctor] 自定义检查：无（在 .pengj-templates/scripts/doctor.d/ 下添加 {ext} 脚本即可扩展本检查）"
                );
            }
            Lang::En => {
                let _ = writeln!(
                    out,
                    "[doctor] custom: none (add {ext} scripts to .pengj-templates/scripts/doctor.d/ to extend this check)"
                );
            }
        }
    }

    match lang {
        Lang::Zh => {
            let _ = writeln!(
                out,
                "[doctor] 共 {} 项检查：{} 个错误，{} 个警告",
                report.checks, report.errors, report.warnings
            );
        }
        Lang::En => {
            let _ = writeln!(
                out,
                "[doctor] {} checks: {} errors, {} warnings",
                report.checks, report.errors, report.warnings
            );
        }
    }

    out
}

fn write_detail(out: &mut String, detail: &DoctorDetail, lang: Lang) {
    let label = match (lang, detail.level) {
        (Lang::Zh, DoctorLevel::Ok) => "通过",
        (Lang::Zh, DoctorLevel::Warn) => "警告",
        (Lang::Zh, DoctorLevel::Error) => "错误",
        (Lang::En, DoctorLevel::Ok) => "ok",
        (Lang::En, DoctorLevel::Warn) => "warn",
        (Lang::En, DoctorLevel::Error) => "error",
    };
    let _ = writeln!(out, "  - [{label}] {}: {}", detail.name, detail.message);
    if let Some(remedy) = &detail.remedy {
        let _ = writeln!(out, "      -> {remedy}");
    }
}

fn custom_script_glob() -> &'static str {
    #[cfg(windows)]
    {
        "*.ps1"
    }
    #[cfg(not(windows))]
    {
        "*.sh"
    }
}

pub(crate) fn resolve_lang(manifest: &ProjectManifest, override_lang: Option<Lang>) -> Lang {
    override_lang.unwrap_or_else(|| Lang::from_repo_lang(Some(manifest.repo_lang())))
}

pub(crate) fn has_layer(manifest: &ProjectManifest, name: &str) -> bool {
    manifest.layers.iter().any(|l| l == name)
}

pub(crate) fn has_skill(manifest: &ProjectManifest, name: &str) -> bool {
    manifest
        .options
        .get("skills")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().any(|item| item.as_str() == Some(name)))
        .unwrap_or(false)
}

pub(crate) fn uses_lld(manifest: &ProjectManifest) -> bool {
    manifest
        .options
        .get("use_lld")
        .and_then(|v| v.as_bool())
        .unwrap_or(true)
}

fn probe_tool_version(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.lines().next().unwrap_or("").trim();
    if !line.is_empty() {
        return Some(line.to_string());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let err_line = stderr.lines().next().unwrap_or("").trim();
    Some(err_line.to_string())
}

fn check_git_tool(lang: Lang) -> DoctorItem {
    match probe_tool_version("git", &["--version"]) {
        Some(ver) => {
            let trimmed = ver.strip_prefix("git version ").unwrap_or(&ver).trim();
            DoctorItem {
                id: "git".to_string(),
                category: "tool".to_string(),
                level: DoctorLevel::Ok,
                summary: format!("git {trimmed}"),
                details: Vec::new(),
                output: None,
            }
        }
        None => DoctorItem {
            id: "git".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Error,
            summary: match lang {
                Lang::Zh => "未找到 git".to_string(),
                Lang::En => "git not found".to_string(),
            },
            details: Vec::new(),
            output: None,
        },
    }
}

pub(crate) const MIN_JUST_VERSION: (u64, u64, u64) = (1, 56, 0);
pub(crate) const MIN_JUST_VERSION_STR: &str = "1.56.0";

pub(crate) fn parse_semver_triple(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.strip_prefix("just ").unwrap_or(raw).trim();
    let token = trimmed.split_whitespace().next()?;
    let core = token.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub(crate) fn is_just_version_supported(raw: &str) -> bool {
    match parse_semver_triple(raw) {
        Some(v) => v >= MIN_JUST_VERSION,
        None => true,
    }
}

fn evaluate_just_version(ver: Option<&str>, lang: Lang) -> DoctorItem {
    match ver {
        Some(raw) => {
            let trimmed = raw.strip_prefix("just ").unwrap_or(raw).trim();
            if is_just_version_supported(trimmed) {
                DoctorItem {
                    id: "just".to_string(),
                    category: "tool".to_string(),
                    level: DoctorLevel::Ok,
                    summary: format!("just {trimmed}"),
                    details: Vec::new(),
                    output: None,
                }
            } else {
                DoctorItem {
                    id: "just".to_string(),
                    category: "tool".to_string(),
                    level: DoctorLevel::Error,
                    summary: match lang {
                        Lang::Zh => format!(
                            "just {trimmed} 版本过旧（模板需要 >= {MIN_JUST_VERSION_STR}）；请卸载旧版（如 apt install just）并改用官方安装脚本（curl --proto '=https' --tlsv1.2 -sSf https://just.systems/install.sh | sh -s -- --to ~/.local/bin）或 cargo install just"
                        ),
                        Lang::En => format!(
                            "just {trimmed} is too old (template requires >= {MIN_JUST_VERSION_STR}); remove outdated distro packages (e.g. apt) and install via the official script (curl --proto '=https' --tlsv1.2 -sSf https://just.systems/install.sh | sh -s -- --to ~/.local/bin) or cargo install just"
                        ),
                    },
                    details: Vec::new(),
                    output: None,
                }
            }
        }
        None => DoctorItem {
            id: "just".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Error,
            summary: match lang {
                Lang::Zh => format!(
                    "未找到 just（需 >= {MIN_JUST_VERSION_STR}，约 3–5 MB；常见安装位置：~/.local/bin 或 ~/.cargo/bin，Ubuntu/Debian 请勿使用旧版 apt）；推荐安装：curl --proto '=https' --tlsv1.2 -sSf https://just.systems/install.sh | sh -s -- --to ~/.local/bin 或 https://github.com/casey/just#installation"
                ),
                Lang::En => format!(
                    "just not found (requires >= {MIN_JUST_VERSION_STR}, ~3-5 MB; typical install path: ~/.local/bin or ~/.cargo/bin; avoid outdated apt packages); install: curl --proto '=https' --tlsv1.2 -sSf https://just.systems/install.sh | sh -s -- --to ~/.local/bin or https://github.com/casey/just#installation"
                ),
            },
            details: Vec::new(),
            output: None,
        },
    }
}

fn check_just_tool(lang: Lang) -> DoctorItem {
    let ver = probe_tool_version("just", &["--version"]);
    evaluate_just_version(ver.as_deref(), lang)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn pwsh_missing_summary(lang: Lang) -> &'static str {
    match lang {
        Lang::Zh => {
            "未找到 pwsh（PowerShell 7，约 100 MB；Windows 上的 just 配方需要）；安装命令：winget install Microsoft.PowerShell"
        }
        Lang::En => {
            "pwsh not found (PowerShell 7, ~100 MB; required by just recipes on Windows); install: winget install Microsoft.PowerShell"
        }
    }
}

#[cfg(windows)]
fn check_pwsh_tool(lang: Lang) -> DoctorItem {
    match probe_tool_version("pwsh", &["--version"]) {
        Some(ver) => DoctorItem {
            id: "pwsh".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Ok,
            summary: format!("pwsh {}", ver.trim()),
            details: Vec::new(),
            output: None,
        },
        None => DoctorItem {
            id: "pwsh".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Error,
            summary: pwsh_missing_summary(lang).to_string(),
            details: Vec::new(),
            output: None,
        },
    }
}

fn is_no_build_env() -> bool {
    let is_ci = ["CI", "GITHUB_ACTIONS"].iter().any(|k| {
        std::env::var(k)
            .ok()
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"))
            .unwrap_or(false)
    });
    if is_ci {
        return false;
    }
    probe_system_memory()
        .map(|mem| {
            mem.total_bytes <= NO_BUILD_TOTAL_MEM_THRESHOLD_BYTES
                || mem.available_bytes < NO_BUILD_AVAIL_MEM_THRESHOLD_BYTES
        })
        .unwrap_or(false)
}

fn check_cargo_tool(no_build: bool, lang: Lang) -> DoctorItem {
    cargo_item_from_version(probe_tool_version("cargo", &["--version"]), no_build, lang)
}

fn cargo_item_from_version(version: Option<String>, no_build: bool, lang: Lang) -> DoctorItem {
    match version {
        Some(ver) => {
            let trimmed = ver.strip_prefix("cargo ").unwrap_or(&ver).trim();
            DoctorItem {
                id: "cargo".to_string(),
                category: "tool".to_string(),
                level: DoctorLevel::Ok,
                summary: format!("cargo {trimmed}"),
                details: Vec::new(),
                output: None,
            }
        }
        None if no_build => DoctorItem {
            id: "cargo".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => "未找到 cargo（免编译环境已降级忽略，编译与测试由远程 Dagu/CI 执行）"
                    .to_string(),
                Lang::En => {
                    "cargo not found (downgraded in no-build environment; builds/tests run on remote Dagu/CI)"
                        .to_string()
                }
            },
            details: Vec::new(),
            output: None,
        },
        None => DoctorItem {
            id: "cargo".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Error,
            summary: match lang {
                Lang::Zh => "未找到 cargo；请安装 Rust 工具链".to_string(),
                Lang::En => "cargo not found; install a Rust toolchain".to_string(),
            },
            details: Vec::new(),
            output: None,
        },
    }
}

fn check_rustc_tool(no_build: bool, lang: Lang) -> DoctorItem {
    rustc_item_from_version(probe_tool_version("rustc", &["--version"]), no_build, lang)
}

fn rustc_item_from_version(version: Option<String>, no_build: bool, lang: Lang) -> DoctorItem {
    match version {
        Some(ver) => {
            let trimmed = ver.strip_prefix("rustc ").unwrap_or(&ver).trim();
            DoctorItem {
                id: "rustc".to_string(),
                category: "tool".to_string(),
                level: DoctorLevel::Ok,
                summary: format!("rustc {trimmed}"),
                details: Vec::new(),
                output: None,
            }
        }
        None if no_build => DoctorItem {
            id: "rustc".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => "未找到 rustc（免编译环境已降级忽略，编译与测试由远程 Dagu/CI 执行）"
                    .to_string(),
                Lang::En => {
                    "rustc not found (downgraded in no-build environment; builds/tests run on remote Dagu/CI)"
                        .to_string()
                }
            },
            details: Vec::new(),
            output: None,
        },
        None => DoctorItem {
            id: "rustc".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Error,
            summary: match lang {
                Lang::Zh => "未找到 rustc；请安装 Rust 工具链".to_string(),
                Lang::En => "rustc not found; install a Rust toolchain".to_string(),
            },
            details: Vec::new(),
            output: None,
        },
    }
}

fn check_nextest_tool(no_build: bool, lang: Lang) -> DoctorItem {
    nextest_item_from_version_with_no_build(
        probe_tool_version("cargo-nextest", &["--version"]),
        no_build,
        lang,
    )
}

#[cfg(test)]
fn nextest_item_from_version(version: Option<String>, lang: Lang) -> DoctorItem {
    nextest_item_from_version_with_no_build(version, false, lang)
}

fn nextest_item_from_version_with_no_build(
    version: Option<String>,
    no_build: bool,
    lang: Lang,
) -> DoctorItem {
    match version {
        Some(ver) => {
            let trimmed = ver.strip_prefix("cargo-nextest ").unwrap_or(&ver).trim();
            DoctorItem {
                id: "nextest".to_string(),
                category: "tool".to_string(),
                level: DoctorLevel::Ok,
                summary: format!("cargo-nextest {trimmed}"),
                details: Vec::new(),
                output: None,
            }
        }
        None if no_build => DoctorItem {
            id: "nextest".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => {
                    "未找到 cargo-nextest（免编译环境已降级忽略，测试由远程 Dagu/CI 执行）"
                        .to_string()
                }
                Lang::En => {
                    "cargo-nextest not found (downgraded in no-build environment; tests run on remote Dagu/CI)"
                        .to_string()
                }
            },
            details: Vec::new(),
            output: None,
        },
        None => DoctorItem {
            id: "nextest".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Error,
            summary: match lang {
                Lang::Zh => {
                    "未找到 cargo-nextest（Rust 层强制测试运行器，零回退）；请运行 pengj-templates-cli setup 自动安装，或下载官方 0.9 预编译包（https://get.nexte.st/0.9/linux、https://get.nexte.st/0.9/linux-arm、https://get.nexte.st/0.9/mac 或 https://get.nexte.st/0.9/windows）"
                        .to_string()
                }
                Lang::En => {
                    "cargo-nextest not found (mandatory test runner for Rust layers, no fallback); run `pengj-templates-cli setup` to install automatically, or download the official 0.9 prebuilt archive (https://get.nexte.st/0.9/linux, https://get.nexte.st/0.9/linux-arm, https://get.nexte.st/0.9/mac, or https://get.nexte.st/0.9/windows)"
                        .to_string()
                }
            },
            details: Vec::new(),
            output: None,
        },
    }
}

fn check_hakari_tool(no_build: bool, lang: Lang) -> DoctorItem {
    hakari_item_from_version_with_no_build(
        probe_tool_version("cargo-hakari", &["--version"]),
        no_build,
        lang,
    )
}

fn hakari_item_from_version_with_no_build(
    version: Option<String>,
    no_build: bool,
    lang: Lang,
) -> DoctorItem {
    match version {
        Some(ver) => {
            let trimmed = ver.strip_prefix("cargo-hakari ").unwrap_or(&ver).trim();
            DoctorItem {
                id: "hakari".to_string(),
                category: "tool".to_string(),
                level: DoctorLevel::Ok,
                summary: format!("cargo-hakari {trimmed}"),
                details: Vec::new(),
                output: None,
            }
        }
        None if no_build => DoctorItem {
            id: "hakari".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => {
                    "未找到 cargo-hakari（免编译环境已降级忽略，依赖同步由远程热机/CI 执行）"
                        .to_string()
                }
                Lang::En => {
                    "cargo-hakari not found (downgraded in no-build environment; sync runs on remote devbox/CI)"
                        .to_string()
                }
            },
            details: Vec::new(),
            output: None,
        },
        None => DoctorItem {
            id: "hakari".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Error,
            summary: match lang {
                Lang::Zh => {
                    "未找到 cargo-hakari（多 Crate 工作区/桌面原型或 .config/hakari.toml 需要依赖特性统一工具）；请运行 pengj-templates-cli setup 自动安装预编译包，或执行 cargo binstall cargo-hakari / cargo install cargo-hakari --locked"
                        .to_string()
                }
                Lang::En => {
                    "cargo-hakari not found (required by workspace/desktop archetype or .config/hakari.toml); run `pengj-templates-cli setup` to install the prebuilt binary, or run `cargo binstall cargo-hakari` / `cargo install cargo-hakari --locked`"
                        .to_string()
                }
            },
            details: Vec::new(),
            output: None,
        },
    }
}

#[cfg(target_os = "linux")]
fn check_lld_tool(no_build: bool, lang: Lang) -> DoctorItem {
    lld_item_from_version_with_no_build(
        probe_tool_version("ld.lld", &["--version"]),
        no_build,
        lang,
    )
}

#[cfg(test)]
fn lld_item_from_version(version: Option<String>, lang: Lang) -> DoctorItem {
    lld_item_from_version_with_no_build(version, false, lang)
}

#[cfg(any(target_os = "linux", test))]
fn lld_item_from_version_with_no_build(
    version: Option<String>,
    no_build: bool,
    lang: Lang,
) -> DoctorItem {
    match version {
        Some(ver) => DoctorItem {
            id: "lld".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Ok,
            summary: format!("lld ({})", ver.trim()),
            details: Vec::new(),
            output: None,
        },
        None if no_build => DoctorItem {
            id: "lld".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => "未找到 ld.lld（免编译环境已降级忽略，链接由远程 Dagu/CI 执行）"
                    .to_string(),
                Lang::En => {
                    "ld.lld not found (downgraded in no-build environment; linking runs on remote Dagu/CI)"
                        .to_string()
                }
            },
            details: Vec::new(),
            output: None,
        },
        None => DoctorItem {
            id: "lld".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Error,
            summary: match lang {
                Lang::Zh => {
                    "未找到 ld.lld（lld，约 20–50 MB，默认由系统包管理器安装至 /usr/bin/ld.lld）；Linux 上 .cargo/config.toml 启用了 -fuse-ld=lld，请安装：sudo apt install lld（Debian/Ubuntu）、sudo dnf install lld（Fedora/RHEL）或 sudo pacman -S lld（Arch）"
                        .to_string()
                }
                Lang::En => {
                    "ld.lld (lld) not found (~20-50 MB, installed by system package manager to /usr/bin/ld.lld); .cargo/config.toml enables -fuse-ld=lld on Linux — install via: sudo apt install lld (Debian/Ubuntu), sudo dnf install lld (Fedora/RHEL), or sudo pacman -S lld (Arch)"
                        .to_string()
                }
            },
            details: Vec::new(),
            output: None,
        },
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct BqueProbeInfo {
    tier: String,
    logical_cores: Option<u64>,
    total_ram_mb: Option<u64>,
    recommended_build_jobs: Option<u64>,
}

fn parse_bque_probe_json(raw: &str) -> Option<BqueProbeInfo> {
    let val: serde_json::Value = serde_json::from_str(raw.trim()).ok()?;
    let tier = val
        .get("tier")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let logical_cores = val.get("logical_cores").and_then(|v| v.as_u64());
    let total_ram_mb = val.get("total_ram_mb").and_then(|v| v.as_u64());
    let recommended_build_jobs = val.get("recommended_build_jobs").and_then(|v| v.as_u64());
    Some(BqueProbeInfo {
        tier,
        logical_cores,
        total_ram_mb,
        recommended_build_jobs,
    })
}

fn probe_bque_resources() -> Option<BqueProbeInfo> {
    let out = Command::new("bque")
        .args(["probe", "--json"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_bque_probe_json(&stdout)
}

fn bque_item_from_probe(
    version: Option<String>,
    probe: Option<&BqueProbeInfo>,
    is_windows: bool,
    lang: Lang,
) -> DoctorItem {
    match version {
        Some(ver) => {
            let trimmed = ver.trim();
            let base = if trimmed.starts_with("bque ") {
                trimmed.to_string()
            } else {
                format!("bque {trimmed}")
            };
            let summary = match probe {
                Some(info) => {
                    let mut extras = Vec::new();
                    match (info.logical_cores, info.total_ram_mb) {
                        (Some(cores), Some(ram)) => match lang {
                            Lang::Zh => extras.push(format!("{cores} 核 / {ram} MB")),
                            Lang::En => extras.push(format!("{cores} cores / {ram} MB")),
                        },
                        (Some(cores), None) => match lang {
                            Lang::Zh => extras.push(format!("{cores} 核")),
                            Lang::En => extras.push(format!("{cores} cores")),
                        },
                        (None, Some(ram)) => extras.push(format!("{ram} MB")),
                        (None, None) => {}
                    }
                    if let Some(jobs) = info.recommended_build_jobs {
                        match lang {
                            Lang::Zh => extras.push(format!("建议并发：{jobs}")),
                            Lang::En => extras.push(format!("recommended jobs: {jobs}")),
                        }
                    }
                    match lang {
                        Lang::Zh => {
                            if extras.is_empty() {
                                format!("{base}（资源档位：{}）", info.tier)
                            } else {
                                format!("{base}（资源档位：{}，{}）", info.tier, extras.join("，"))
                            }
                        }
                        Lang::En => {
                            if extras.is_empty() {
                                format!("{base} (tier: {})", info.tier)
                            } else {
                                format!("{base} (tier: {}, {})", info.tier, extras.join(", "))
                            }
                        }
                    }
                }
                None => base,
            };
            DoctorItem {
                id: "bque".to_string(),
                category: "tool".to_string(),
                level: DoctorLevel::Ok,
                summary,
                details: Vec::new(),
                output: None,
            }
        }
        None if is_windows => DoctorItem {
            id: "bque".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => {
                    "未找到 bque（约 3–5 MB；默认安装位置：%LOCALAPPDATA%\\bque\\bin）；安装命令：irm https://github.com/pengjiaxusz/bque/releases/latest/download/install.ps1 | iex"
                        .to_string()
                }
                Lang::En => {
                    "bque not found (~3-5 MB; default install path: %LOCALAPPDATA%\\bque\\bin); install: irm https://github.com/pengjiaxusz/bque/releases/latest/download/install.ps1 | iex"
                        .to_string()
                }
            },
            details: Vec::new(),
            output: None,
        },
        None => DoctorItem {
            id: "bque".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => {
                    "未找到 bque（可选，Linux/WSL2 同样支持；安装命令：curl -fsSL https://github.com/pengjiaxusz/bque/releases/latest/download/install.sh | sh）"
                        .to_string()
                }
                Lang::En => {
                    "bque not found (optional on Linux/WSL2; install: curl -fsSL https://github.com/pengjiaxusz/bque/releases/latest/download/install.sh | sh)"
                        .to_string()
                }
            },
            details: Vec::new(),
            output: None,
        },
    }
}

fn check_bque_tool(lang: Lang) -> DoctorItem {
    let version = probe_tool_version("bque", &["--version"]);
    let probe = version.as_ref().and_then(|_| probe_bque_resources());
    bque_item_from_probe(version, probe.as_ref(), cfg!(windows), lang)
}

fn check_node_tool(lang: Lang) -> DoctorItem {
    match probe_tool_version("node", &["--version"]) {
        Some(ver) => DoctorItem {
            id: "node".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Ok,
            summary: format!("node {}", ver.trim()),
            details: Vec::new(),
            output: None,
        },
        None => DoctorItem {
            id: "node".to_string(),
            category: "tool".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => {
                    "未找到 node；mcp-bootstrap 技能需要它（请安装 Node.js，或从 options.skills 中移除该技能）"
                        .to_string()
                }
                Lang::En => {
                    "node not found; required by the mcp-bootstrap skill (install Node.js or drop that skill from options.skills)"
                        .to_string()
                }
            },
            details: Vec::new(),
            output: None,
        },
    }
}

fn check_gate(root: &Path, fix: bool, lang: Lang) -> DoctorItem {
    if !pengj_gate::git::in_work_tree_in(root) {
        return DoctorItem {
            id: "gate".to_string(),
            category: "gate".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => "当前不是 git 工作树；跳过提交钩子检查".to_string(),
                Lang::En => "not a git work tree; skipping commit hook check".to_string(),
            },
            details: Vec::new(),
            output: None,
        };
    }

    if fix {
        return fix_gate(root, lang);
    }

    let mut details = Vec::new();
    let hooks_dir = root.join(".githooks");

    for hook in ["pre-commit", "commit-msg"] {
        let path = hooks_dir.join(hook);
        if !path.is_file() {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: format!(".githooks/{hook}"),
                message: match lang {
                    Lang::Zh => "必需的提交钩子文件缺失".to_string(),
                    Lang::En => "required commit hook file is missing".to_string(),
                },
                remedy: Some(match lang {
                    Lang::Zh => "运行 pengj-templates-cli update 补齐 .githooks 目录".to_string(),
                    Lang::En => "run `pengj-templates-cli update` to restore .githooks".to_string(),
                }),
            });
        } else {
            details.push(DoctorDetail {
                level: DoctorLevel::Ok,
                name: format!(".githooks/{hook}"),
                message: match lang {
                    Lang::Zh => "钩子文件存在".to_string(),
                    Lang::En => "hook file present".to_string(),
                },
                remedy: None,
            });
        }
    }

    let local_hooks =
        pengj_gate::git::probe_in(root, &["config", "--local", "--get", "core.hooksPath"])
            .unwrap_or_default();
    if local_hooks == ".githooks" {
        details.push(DoctorDetail {
            level: DoctorLevel::Ok,
            name: "core.hooksPath".to_string(),
            message: ".githooks".to_string(),
            remedy: None,
        });
    } else if !local_hooks.is_empty() {
        details.push(DoctorDetail {
            level: DoctorLevel::Warn,
            name: "core.hooksPath".to_string(),
            message: match lang {
                Lang::Zh => format!("当前值为 '{local_hooks}'，并非 .githooks；提交门禁未生效"),
                Lang::En => {
                    format!("set to '{local_hooks}', expected .githooks; commit gate is inactive")
                }
            },
            remedy: Some(match lang {
                Lang::Zh => {
                    "运行 just doctor --fix 或 pengj-templates-cli gate hooks install".to_string()
                }
                Lang::En => "run `just doctor --fix` or `pengj-templates-cli gate hooks install`"
                    .to_string(),
            }),
        });
    } else {
        details.push(DoctorDetail {
            level: DoctorLevel::Warn,
            name: "core.hooksPath".to_string(),
            message: match lang {
                Lang::Zh => "提交钩子未激活（未设置 core.hooksPath）".to_string(),
                Lang::En => "commit hooks are not active (core.hooksPath is unset)".to_string(),
            },
            remedy: Some(match lang {
                Lang::Zh => {
                    "运行 just doctor --fix 或 pengj-templates-cli doctor --fix".to_string()
                }
                Lang::En => {
                    "run `just doctor --fix` or `pengj-templates-cli doctor --fix`".to_string()
                }
            }),
        });
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for hook in ["pre-commit", "commit-msg", "pre-push"] {
            let path = hooks_dir.join(hook);
            if !path.is_file() {
                continue;
            }
            if let Ok(meta) = std::fs::metadata(&path)
                && meta.permissions().mode() & 0o111 == 0
            {
                details.push(DoctorDetail {
                    level: DoctorLevel::Warn,
                    name: format!(".githooks/{hook}"),
                    message: match lang {
                        Lang::Zh => "文件缺少可执行权限（Unix 上 git 会静默跳过）".to_string(),
                        Lang::En => {
                            "file is not executable (git silently skips hooks without +x on Unix)"
                                .to_string()
                        }
                    },
                    remedy: Some(match lang {
                        Lang::Zh => "带 --fix 运行 doctor 自动补齐权限".to_string(),
                        Lang::En => {
                            "run doctor with --fix to set executable permissions".to_string()
                        }
                    }),
                });
            }
        }
    }

    for rival in pengj_gate::hooks::detect_rivals(root) {
        details.push(rival_detail(&rival, lang));
    }

    let level = max_detail_level(&details);
    let summary = match (lang, level) {
        (Lang::Zh, DoctorLevel::Ok) => "提交钩子已激活（core.hooksPath=.githooks）".to_string(),
        (Lang::Zh, DoctorLevel::Warn) => "提交钩子存在告警（未激活或需修正）".to_string(),
        (Lang::Zh, DoctorLevel::Error) => {
            ".githooks 不完整；应包含 pre-commit 与 commit-msg".to_string()
        }
        (Lang::En, DoctorLevel::Ok) => "commit hooks active (core.hooksPath=.githooks)".to_string(),
        (Lang::En, DoctorLevel::Warn) => {
            "commit hooks need attention (inactive or requires fix)".to_string()
        }
        (Lang::En, DoctorLevel::Error) => {
            ".githooks is incomplete; expected pre-commit and commit-msg".to_string()
        }
    };

    DoctorItem {
        id: "gate".to_string(),
        category: "gate".to_string(),
        level,
        summary,
        details,
        output: None,
    }
}

fn fix_gate(root: &Path, lang: Lang) -> DoctorItem {
    match pengj_gate::hooks::install_in(root) {
        Ok(outcome) => {
            if outcome.skipped_not_git {
                return DoctorItem {
                    id: "gate".to_string(),
                    category: "gate".to_string(),
                    level: DoctorLevel::Warn,
                    summary: match lang {
                        Lang::Zh => "当前不是 git 工作树；跳过提交钩子检查".to_string(),
                        Lang::En => "not a git work tree; skipping commit hook check".to_string(),
                    },
                    details: Vec::new(),
                    output: None,
                };
            }

            let mut details: Vec<DoctorDetail> = outcome
                .hooks
                .iter()
                .map(|hook| DoctorDetail {
                    level: DoctorLevel::Ok,
                    name: format!(".githooks/{hook}"),
                    message: match lang {
                        Lang::Zh => "已激活".to_string(),
                        Lang::En => "activated".to_string(),
                    },
                    remedy: None,
                })
                .collect();

            for rival in &outcome.rival_warnings {
                details.push(rival_detail(rival, lang));
            }

            let has_rivals = !outcome.rival_warnings.is_empty();
            let level = if has_rivals {
                DoctorLevel::Warn
            } else {
                DoctorLevel::Ok
            };
            let summary = match (lang, has_rivals) {
                (Lang::Zh, false) => "提交钩子已激活（core.hooksPath=.githooks）".to_string(),
                (Lang::Zh, true) => {
                    "提交钩子已激活（core.hooksPath=.githooks），但检测到竞品残留".to_string()
                }
                (Lang::En, false) => {
                    "commit hooks activated (core.hooksPath=.githooks)".to_string()
                }
                (Lang::En, true) => {
                    "commit hooks activated (core.hooksPath=.githooks), but rival hook leftovers were detected"
                        .to_string()
                }
            };

            DoctorItem {
                id: "gate".to_string(),
                category: "gate".to_string(),
                level,
                summary,
                details,
                output: None,
            }
        }
        Err(err) => {
            let message = if lang == Lang::En && contains_han(&err) {
                "hook installation failed; inspect .githooks".to_string()
            } else {
                err
            };
            DoctorItem {
                id: "gate".to_string(),
                category: "gate".to_string(),
                level: DoctorLevel::Error,
                summary: match lang {
                    Lang::Zh => "无法激活提交钩子".to_string(),
                    Lang::En => "could not activate commit hooks".to_string(),
                },
                details: vec![DoctorDetail {
                    level: DoctorLevel::Error,
                    name: "gate".to_string(),
                    message,
                    remedy: Some(match lang {
                        Lang::Zh => {
                            "检查 .githooks 目录后重跑 pengj-templates-cli doctor --fix".to_string()
                        }
                        Lang::En => {
                            "inspect .githooks and re-run `pengj-templates-cli doctor --fix`"
                                .to_string()
                        }
                    }),
                }],
                output: None,
            }
        }
    }
}

fn rival_detail(rival: &pengj_gate::hooks::HookRivalWarning, lang: Lang) -> DoctorDetail {
    let joined = rival.leftovers.join(", ");
    DoctorDetail {
        level: DoctorLevel::Warn,
        name: rival.tool.clone(),
        message: match lang {
            Lang::Zh => format!("检测到竞品钩子残留（{joined}），可能与提交门禁冲突"),
            Lang::En => format!(
                "detected leftover hooks ({joined}) from {}, which may conflict with the commit gate",
                rival.tool
            ),
        },
        remedy: Some(match lang {
            Lang::Zh => "移除 .githooks/*.old 残留文件后重跑 just doctor --fix".to_string(),
            Lang::En => {
                "remove the .githooks/*.old leftovers and re-run `just doctor --fix`".to_string()
            }
        }),
    }
}

fn check_agent_repo(root: &Path, fix: bool, lang: Lang) -> DoctorItem {
    let links = default_links(root);
    let init_err = if fix {
        repo_init(root, &links, true).err()
    } else {
        None
    };

    let report = match repo_status(root, &links) {
        Ok(report) => report,
        Err(err) => {
            let msg = match lang {
                Lang::Zh => format!("检查工作区链接失败: {err}"),
                Lang::En => "failed to inspect agent workspace links".to_string(),
            };
            return DoctorItem {
                id: "repo".to_string(),
                category: "agent".to_string(),
                level: DoctorLevel::Error,
                summary: match lang {
                    Lang::Zh => "工作区链接检查失败".to_string(),
                    Lang::En => "workspace link check failed".to_string(),
                },
                details: vec![DoctorDetail {
                    level: DoctorLevel::Error,
                    name: "repo".to_string(),
                    message: msg,
                    remedy: Some(match lang {
                        Lang::Zh => "运行 pengj-templates-cli repo status --dir . 排查".to_string(),
                        Lang::En => {
                            "run `pengj-templates-cli repo status --dir .` to diagnose".to_string()
                        }
                    }),
                }],
                output: None,
            };
        }
    };

    let mut details: Vec<DoctorDetail> = report
        .items
        .iter()
        .map(|item| map_repo_item(item, lang))
        .collect();

    if let Some(err) = init_err {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "repo-init".to_string(),
            message: match lang {
                Lang::Zh => format!("自动初始化失败: {err}"),
                Lang::En => "automatic workspace initialization failed".to_string(),
            },
            remedy: Some(match lang {
                Lang::Zh => "运行 pengj-templates-cli repo init --dir . 查看详情".to_string(),
                Lang::En => "run `pengj-templates-cli repo init --dir .` for details".to_string(),
            }),
        });
    }

    let ok = report.ok && !details.iter().any(|d| d.level == DoctorLevel::Error);
    let level = if ok {
        DoctorLevel::Ok
    } else {
        DoctorLevel::Error
    };
    let summary = match (lang, ok, fix) {
        (Lang::Zh, true, _) => "工作区链接已就绪（agent 客户端）".to_string(),
        (Lang::Zh, false, true) => "无法完成工作区链接修复（agent 客户端）".to_string(),
        (Lang::Zh, false, false) => "工作区链接未就绪（agent 客户端）".to_string(),
        (Lang::En, true, _) => "workspace links ready (agent clients)".to_string(),
        (Lang::En, false, true) => "could not fix workspace links (agent clients)".to_string(),
        (Lang::En, false, false) => "workspace links are not ready (agent clients)".to_string(),
    };

    DoctorItem {
        id: "repo".to_string(),
        category: "agent".to_string(),
        level,
        summary,
        details,
        output: None,
    }
}

fn map_repo_item(item: &RepoItem, lang: Lang) -> DoctorDetail {
    let level = match item.status {
        RepoStatus::Ok | RepoStatus::Created | RepoStatus::Skipped => DoctorLevel::Ok,
        RepoStatus::Missing | RepoStatus::Conflict => DoctorLevel::Error,
    };

    let (message, remedy) = match lang {
        Lang::Zh => {
            let remedy = match item.status {
                RepoStatus::Missing => Some(
                    "运行 just doctor --fix 或 pengj-templates-cli repo init --dir .".to_string(),
                ),
                RepoStatus::Conflict => {
                    Some("手动处理冲突路径后重跑 just doctor --fix".to_string())
                }
                _ => None,
            };
            (item.detail.clone(), remedy)
        }
        Lang::En => {
            let (msg, rem) = match item.status {
                RepoStatus::Ok => ("ready".to_string(), None),
                RepoStatus::Created => ("created".to_string(), None),
                RepoStatus::Skipped => (
                    "skipped (not a git work tree or not applicable)".to_string(),
                    None,
                ),
                RepoStatus::Missing => (
                    "missing workspace link or repository configuration".to_string(),
                    Some(
                        "run `just doctor --fix` or `pengj-templates-cli repo init --dir .`"
                            .to_string(),
                    ),
                ),
                RepoStatus::Conflict => (
                    "conflict: path already exists and points elsewhere".to_string(),
                    Some(
                        "resolve the conflicting path manually, then re-run `just doctor --fix`"
                            .to_string(),
                    ),
                ),
            };
            (msg, rem)
        }
    };

    DoctorDetail {
        level,
        name: item.name.clone(),
        message,
        remedy,
    }
}

fn check_subrepo(root: &Path, fix: bool, lang: Lang) -> DoctorItem {
    if fix {
        let _ = sync_exposed_skills(root);
    }
    match check_project_with_lang(root, lang) {
        Ok(report) => {
            let details: Vec<DoctorDetail> = report
                .items
                .into_iter()
                .map(|item| DoctorDetail {
                    level: match item.level {
                        CheckLevel::Pass => DoctorLevel::Ok,
                        CheckLevel::Warn => DoctorLevel::Warn,
                        CheckLevel::Fail => DoctorLevel::Error,
                    },
                    name: item.name,
                    message: item.detail,
                    remedy: item.remedy,
                })
                .collect();

            let level = max_detail_level(&details);
            let summary = match (lang, level) {
                (Lang::Zh, DoctorLevel::Ok) => "子仓库体检通过".to_string(),
                (Lang::Zh, DoctorLevel::Warn) => "子仓库体检有警告".to_string(),
                (Lang::Zh, DoctorLevel::Error) => "子仓库体检未通过".to_string(),
                (Lang::En, DoctorLevel::Ok) => "sub-repository health check passed".to_string(),
                (Lang::En, DoctorLevel::Warn) => {
                    "sub-repository health check reported warnings".to_string()
                }
                (Lang::En, DoctorLevel::Error) => "sub-repository health check failed".to_string(),
            };

            DoctorItem {
                id: "subrepo".to_string(),
                category: "subrepo".to_string(),
                level,
                summary,
                details,
                output: None,
            }
        }
        Err(err) => {
            let err_text = err.to_string();
            let message = if lang == Lang::En && contains_han(&err_text) {
                format!(
                    "failed to load or parse {}",
                    crate::subrepo::SUBREPO_REGISTRY_REL
                )
            } else {
                err_text
            };
            let remedy = match lang {
                Lang::Zh => format!(
                    "确认 {} 存在且为合法 TOML，再运行 pengj-templates-cli subrepo check --dir .",
                    crate::subrepo::SUBREPO_REGISTRY_REL
                ),
                Lang::En => format!(
                    "ensure {} exists and is valid TOML, then run `pengj-templates-cli subrepo check --dir .`",
                    crate::subrepo::SUBREPO_REGISTRY_REL
                ),
            };
            DoctorItem {
                id: "subrepo".to_string(),
                category: "subrepo".to_string(),
                level: DoctorLevel::Error,
                summary: match lang {
                    Lang::Zh => "子仓库体检未通过（登记表缺失或无效）".to_string(),
                    Lang::En => "sub-repository health check failed (missing or invalid registry)"
                        .to_string(),
                },
                details: vec![DoctorDetail {
                    level: DoctorLevel::Error,
                    name: crate::subrepo::SUBREPO_REGISTRY_REL.to_string(),
                    message,
                    remedy: Some(remedy),
                }],
                output: None,
            }
        }
    }
}

fn check_migration_watermark(root: &Path, lang: Lang) -> DoctorItem {
    match check_migration_watermarks_with_lang(root, lang) {
        Ok(report) => {
            let details: Vec<DoctorDetail> = report
                .items
                .into_iter()
                .map(|item| DoctorDetail {
                    level: match item.level {
                        CheckLevel::Pass => DoctorLevel::Ok,
                        CheckLevel::Warn => DoctorLevel::Warn,
                        CheckLevel::Fail => DoctorLevel::Error,
                    },
                    name: item.name,
                    message: item.detail,
                    remedy: item.remedy,
                })
                .collect();

            let level = max_detail_level(&details);
            let summary = match (lang, level) {
                (Lang::Zh, DoctorLevel::Ok) => "依赖迁移水位线已对齐".to_string(),
                (Lang::Zh, DoctorLevel::Warn) => "检测到未消费的上游迁移漂移".to_string(),
                (Lang::Zh, DoctorLevel::Error) => "依赖迁移水位线检查未通过".to_string(),
                (Lang::En, DoctorLevel::Ok) => {
                    "dependency migration watermarks aligned".to_string()
                }
                (Lang::En, DoctorLevel::Warn) => {
                    "unconsumed upstream migration drift detected".to_string()
                }
                (Lang::En, DoctorLevel::Error) => {
                    "dependency migration watermark check failed".to_string()
                }
            };

            DoctorItem {
                id: "migration-watermark".to_string(),
                category: "migration".to_string(),
                level,
                summary,
                details,
                output: None,
            }
        }
        Err(err) => {
            let err_text = err.to_string();
            let message = if lang == Lang::En && contains_han(&err_text) {
                format!("failed to load or parse {MIGRATION_WATERMARK_REL}")
            } else {
                err_text
            };
            let remedy = match lang {
                Lang::Zh => format!(
                    "确认 {MIGRATION_WATERMARK_REL} 语法及字段合法，再运行 pengj-templates-cli migration check --dir ."
                ),
                Lang::En => format!(
                    "ensure {MIGRATION_WATERMARK_REL} is valid TOML with required fields, then run `pengj-templates-cli migration check --dir .`"
                ),
            };
            DoctorItem {
                id: "migration-watermark".to_string(),
                category: "migration".to_string(),
                level: DoctorLevel::Error,
                summary: match lang {
                    Lang::Zh => "依赖迁移水位线配置无效".to_string(),
                    Lang::En => "invalid dependency migration watermark config".to_string(),
                },
                details: vec![DoctorDetail {
                    level: DoctorLevel::Error,
                    name: MIGRATION_WATERMARK_REL.to_string(),
                    message,
                    remedy: Some(remedy),
                }],
                output: None,
            }
        }
    }
}

fn check_worktree(root: &Path, fix: bool, lang: Lang) -> DoctorItem {
    let checked = if fix {
        ensure_shared_target(root)
    } else {
        Ok(check_shared_target(root))
    };

    let (target, state) = match checked {
        Ok(pair) => pair,
        Err(err) => {
            let err_text = err.to_string();
            let message = if lang == Lang::En && contains_han(&err_text) {
                "failed to create shared build directory".to_string()
            } else {
                err_text
            };
            return DoctorItem {
                id: "worktree".to_string(),
                category: "worktree".to_string(),
                level: DoctorLevel::Error,
                summary: match lang {
                    Lang::Zh => "无法创建共享编译目录".to_string(),
                    Lang::En => "could not create shared build directory".to_string(),
                },
                details: vec![DoctorDetail {
                    level: DoctorLevel::Error,
                    name: "shared-target".to_string(),
                    message,
                    remedy: Some(match lang {
                        Lang::Zh => "检查主工作树目录权限后重跑 just doctor --fix".to_string(),
                        Lang::En => {
                            "check main worktree directory permissions and re-run `just doctor --fix`"
                                .to_string()
                        }
                    }),
                }],
                output: None,
            };
        }
    };

    let override_path = conflicting_override(&target);
    let target_display = display_path(&target.path);
    let mut details = Vec::new();

    match state {
        SharedTargetState::Ready => {
            details.push(DoctorDetail {
                level: DoctorLevel::Ok,
                name: "shared-target".to_string(),
                message: match lang {
                    Lang::Zh => format!("共享编译目录就绪：{target_display}"),
                    Lang::En => format!("shared build directory ready: {target_display}"),
                },
                remedy: None,
            });
        }
        SharedTargetState::Missing => {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: "shared-target".to_string(),
                message: match lang {
                    Lang::Zh => format!("共享编译目录不存在：{target_display}"),
                    Lang::En => format!("shared build directory is missing: {target_display}"),
                },
                remedy: Some(match lang {
                    Lang::Zh => {
                        "运行 just doctor --fix 或 pengj-templates-cli worktree check --dir . --fix"
                            .to_string()
                    }
                    Lang::En => {
                        "run `just doctor --fix` or `pengj-templates-cli worktree check --dir . --fix`"
                            .to_string()
                    }
                }),
            });
        }
        SharedTargetState::NotWritable => {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: "shared-target".to_string(),
                message: match lang {
                    Lang::Zh => format!("共享编译目录存在但不可写：{target_display}"),
                    Lang::En => format!("shared build directory is not writable: {target_display}"),
                },
                remedy: Some(match lang {
                    Lang::Zh => format!("检查目录权限：{target_display}"),
                    Lang::En => format!("check directory permissions for: {target_display}"),
                }),
            });
        }
    }

    if let Some(other) = &override_path {
        details.push(DoctorDetail {
            level: DoctorLevel::Warn,
            name: "CARGO_TARGET_DIR".to_string(),
            message: match lang {
                Lang::Zh => format!(
                    "环境变量 CARGO_TARGET_DIR 指向 {other}，与共享编译目录 {target_display} 不一致"
                ),
                Lang::En => format!(
                    "CARGO_TARGET_DIR points to {other}, which differs from the shared build directory {target_display}"
                ),
            },
            remedy: Some(match lang {
                Lang::Zh => "请经由 just 配方构建，或清除外部 CARGO_TARGET_DIR 环境变量".to_string(),
                Lang::En => {
                    "build via `just` recipes or unset the external CARGO_TARGET_DIR override"
                        .to_string()
                }
            }),
        });
    }

    let level = max_detail_level(&details);
    let summary = match (lang, level) {
        (Lang::Zh, DoctorLevel::Ok) => "共享编译目录就绪（各工作树复用同一份编译目录）".to_string(),
        (Lang::Zh, DoctorLevel::Warn) => {
            "共享编译目录就绪，但环境变量 CARGO_TARGET_DIR 指向别处".to_string()
        }
        (Lang::Zh, DoctorLevel::Error) => "共享编译目录缺失或不可写".to_string(),
        (Lang::En, DoctorLevel::Ok) => {
            "shared build directory ready (worktrees reuse one build directory)".to_string()
        }
        (Lang::En, DoctorLevel::Warn) => {
            "shared build directory is ready, but CARGO_TARGET_DIR points elsewhere".to_string()
        }
        (Lang::En, DoctorLevel::Error) => {
            "shared build directory is missing or not writable".to_string()
        }
    };

    DoctorItem {
        id: "worktree".to_string(),
        category: "worktree".to_string(),
        level,
        summary,
        details,
        output: None,
    }
}

fn check_memory_env(lang: Lang) -> Option<DoctorItem> {
    let is_ci = ["CI", "GITHUB_ACTIONS"].iter().any(|k| {
        std::env::var(k)
            .ok()
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"))
            .unwrap_or(false)
    });
    if is_ci {
        return None;
    }

    let mem = probe_system_memory()?;
    let total_gib = mem.total_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    let avail_gib = mem.available_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    let no_build = mem.total_bytes <= NO_BUILD_TOTAL_MEM_THRESHOLD_BYTES
        || mem.available_bytes < NO_BUILD_AVAIL_MEM_THRESHOLD_BYTES;

    if no_build {
        Some(DoctorItem {
            id: "memory".to_string(),
            category: "env".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => format!(
                    "免编译环境（可用 {avail_gib:.1} GiB / 总计 {total_gib:.1} GiB）：禁止本地 cargo check/clippy/test，改走远程 CI"
                ),
                Lang::En => format!(
                    "no-build environment ({avail_gib:.1} GiB avail / {total_gib:.1} GiB total): skip local cargo check/clippy/test and use remote CI"
                ),
            },
            details: vec![DoctorDetail {
                level: DoctorLevel::Warn,
                name: "memory".to_string(),
                message: match lang {
                    Lang::Zh => "总内存 <= 4 GiB 或可用内存 < 3 GiB，仅允许本地运行 fmt / gate-check 等非编译门禁".to_string(),
                    Lang::En => "total RAM <= 4 GiB or avail < 3 GiB; run only non-compiling gates (fmt / gate-check) locally".to_string(),
                },
                remedy: Some(match lang {
                    Lang::Zh => "公开库推送后走自身 GitHub Actions CI；私有库走同组织 ci-worker 代理仓（见 verify-routing 技能）".to_string(),
                    Lang::En => "push to trigger native GitHub Actions CI (public) or same-org ci-worker (private); see verify-routing skill".to_string(),
                }),
            }],
            output: None,
        })
    } else {
        Some(DoctorItem {
            id: "memory".to_string(),
            category: "env".to_string(),
            level: DoctorLevel::Ok,
            summary: match lang {
                Lang::Zh => {
                    format!("系统内存充裕（可用 {avail_gib:.1} GiB / 总计 {total_gib:.1} GiB）")
                }
                Lang::En => format!(
                    "sufficient system memory ({avail_gib:.1} GiB avail / {total_gib:.1} GiB total)"
                ),
            },
            details: Vec::new(),
            output: None,
        })
    }
}

fn run_custom_scripts(root: &Path, fix: bool, lang: Lang) -> Vec<DoctorItem> {
    let dir = root.join(".pengj-templates/scripts/doctor.d");
    if !dir.is_dir() {
        return Vec::new();
    }

    #[cfg(windows)]
    let ext = "ps1";
    #[cfg(not(windows))]
    let ext = "sh";

    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };

    let mut scripts: Vec<(String, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            let file_ext = path.extension()?.to_str()?;
            if !file_ext.eq_ignore_ascii_case(ext) {
                return None;
            }
            let name = path.file_name()?.to_str()?.to_string();
            Some((name, path))
        })
        .collect();

    scripts.sort_by(|a, b| a.0.cmp(&b.0));

    let root_str = display_path(root);
    let mut results = Vec::with_capacity(scripts.len());

    for (name, script_path) in scripts {
        #[cfg(windows)]
        let mut cmd = {
            let mut c = Command::new("pwsh");
            c.args(["-NoProfile", "-File"]).arg(&script_path);
            c
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut c = Command::new("sh");
            c.arg(&script_path);
            c
        };

        cmd.current_dir(root).env("DOCTOR_ROOT", &root_str);
        if fix {
            cmd.env("DOCTOR_FIX", "1");
        } else {
            cmd.env_remove("DOCTOR_FIX");
        }

        match cmd.output() {
            Ok(out) => {
                let mut combined = String::new();
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                combined.push_str(&stdout);
                if !stderr.is_empty() {
                    if !combined.is_empty() && !combined.ends_with('\n') {
                        combined.push('\n');
                    }
                    combined.push_str(&stderr);
                }
                let output = if combined.is_empty() {
                    None
                } else {
                    Some(combined)
                };
                let level = if out.status.success() {
                    DoctorLevel::Ok
                } else {
                    DoctorLevel::Error
                };
                results.push(DoctorItem {
                    id: format!("custom:{name}"),
                    category: "custom".to_string(),
                    level,
                    summary: name,
                    details: Vec::new(),
                    output,
                });
            }
            Err(err) => {
                let msg = match lang {
                    Lang::Zh => format!("无法启动自定义脚本 {name}: {err}"),
                    Lang::En => format!("failed to launch custom script {name}: {err}"),
                };
                results.push(DoctorItem {
                    id: format!("custom:{name}"),
                    category: "custom".to_string(),
                    level: DoctorLevel::Error,
                    summary: name.clone(),
                    details: vec![DoctorDetail {
                        level: DoctorLevel::Error,
                        name,
                        message: msg,
                        remedy: None,
                    }],
                    output: None,
                });
            }
        }
    }

    results
}

fn max_detail_level(details: &[DoctorDetail]) -> DoctorLevel {
    if details.iter().any(|d| d.level == DoctorLevel::Error) {
        DoctorLevel::Error
    } else if details.iter().any(|d| d.level == DoctorLevel::Warn) {
        DoctorLevel::Warn
    } else {
        DoctorLevel::Ok
    }
}

pub(crate) fn absolute(root: &Path) -> Result<PathBuf> {
    let canonical = root
        .canonicalize()
        .map_err(|error| CoreError::Git(format!("无法访问目录 {}: {error}", root.display())))?;
    Ok(crate::worktree::strip_verbatim(&canonical))
}

pub(crate) fn display_path(path: &Path) -> String {
    let text = path.display().to_string();
    #[cfg(windows)]
    {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
    }
    #[cfg(not(windows))]
    {
        text
    }
}

fn check_ci_workflows(root: &Path, lang: Lang) -> Option<DoctorItem> {
    let wf_dir = root.join(".github").join("workflows");
    let entries = std::fs::read_dir(&wf_dir).ok()?;

    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file() && matches!(p.extension().and_then(|s| s.to_str()), Some("yml" | "yaml"))
        })
        .collect();
    files.sort();

    let mut checked = 0usize;
    let mut details = Vec::new();

    for path in files {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if matches!(
            name,
            "gate.yml"
                | "gate.yaml"
                | "release.yml"
                | "release.yaml"
                | "scheduled-auto-release.yml"
                | "scheduled-auto-release.yaml"
                | "detect-changes.yml"
                | "detect-changes.yaml"
        ) {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let active_content: String = content
            .lines()
            .filter(|line| !line.trim_start().starts_with('#'))
            .collect::<Vec<_>>()
            .join("\n");
        let triggers_on_code_events = active_content.contains("pull_request")
            || (active_content.contains("push:") && !active_content.contains("tags:"));
        if !triggers_on_code_events {
            continue;
        }
        checked += 1;

        let has_path_filter = active_content.contains("paths-ignore:")
            || active_content.contains("paths:")
            || active_content.contains("paths-filter")
            || active_content.contains("detect-changes.yml");
        let has_concurrency = active_content.contains("concurrency:");

        if !has_path_filter {
            let (msg, remedy) = match lang {
                Lang::Zh => (
                    "缺少路径过滤，纯文档改动也会触发全量构建测试".to_string(),
                    "在 on.push / on.pull_request 添加 paths-ignore（*.md、docs/**、.agents/**）"
                        .to_string(),
                ),
                Lang::En => (
                    "missing path filter; docs-only changes trigger full build and test jobs"
                        .to_string(),
                    "add paths-ignore (*.md, docs/**, .agents/**) under on.push/on.pull_request"
                        .to_string(),
                ),
            };
            details.push(DoctorDetail {
                level: DoctorLevel::Warn,
                name: name.to_string(),
                message: msg,
                remedy: Some(remedy),
            });
        }
        if !has_concurrency {
            let (msg, remedy) = match lang {
                Lang::Zh => (
                    "缺少 concurrency 并发取消配置，连续推送会浪费 Runner 额度".to_string(),
                    "添加 concurrency: { group: ${{ github.workflow }}-${{ github.ref }}, cancel-in-progress: true }".to_string(),
                ),
                Lang::En => (
                    "missing concurrency group; rapid pushes waste runner minutes".to_string(),
                    "add concurrency with cancel-in-progress: true".to_string(),
                ),
            };
            details.push(DoctorDetail {
                level: DoctorLevel::Warn,
                name: name.to_string(),
                message: msg,
                remedy: Some(remedy),
            });
        }
    }

    if checked == 0 {
        return None;
    }

    if details.is_empty() {
        let summary = match lang {
            Lang::Zh => {
                format!("CI 工作流：已检查 {checked} 个业务工作流，均配置了路径过滤与并发取消")
            }
            Lang::En => format!(
                "CI workflows: {checked} workflow(s) checked, all have path filters and concurrency"
            ),
        };
        Some(DoctorItem {
            id: "ci-workflows".to_string(),
            category: "ci".to_string(),
            level: DoctorLevel::Ok,
            summary,
            details: Vec::new(),
            output: None,
        })
    } else {
        let warn_count = details.len();
        let summary = match lang {
            Lang::Zh => format!("CI 工作流：{warn_count} 项建议优化（路径过滤 / 并发取消）"),
            Lang::En => {
                format!("CI workflows: {warn_count} suggestion(s) (path filter / concurrency)")
            }
        };
        Some(DoctorItem {
            id: "ci-workflows".to_string(),
            category: "ci".to_string(),
            level: DoctorLevel::Warn,
            summary,
            details,
            output: None,
        })
    }
}

fn check_bare_cargo_test(root: &Path, lang: Lang) -> Option<DoctorItem> {
    let mut targets: Vec<(String, PathBuf)> = Vec::new();

    let root_justfile = root.join("justfile");
    if root_justfile.is_file() {
        targets.push(("justfile".to_string(), root_justfile));
    }

    let just_dir = root.join(".pengj-templates").join("just");
    if let Ok(entries) = std::fs::read_dir(&just_dir) {
        let mut just_files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("just"))
            .collect();
        just_files.sort();
        for p in just_files {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                targets.push((format!(".pengj-templates/just/{name}"), p));
            }
        }
    }

    let wf_dir = root.join(".github").join("workflows");
    if let Ok(entries) = std::fs::read_dir(&wf_dir) {
        let mut wf_files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && matches!(p.extension().and_then(|s| s.to_str()), Some("yml" | "yaml"))
            })
            .collect();
        wf_files.sort();
        for p in wf_files {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                targets.push((format!(".github/workflows/{name}"), p));
            }
        }
    }

    if targets.is_empty() {
        return None;
    }

    let mut checked = 0usize;
    let mut total_hits = 0usize;
    let mut details = Vec::new();

    for (rel, path) in targets {
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        checked += 1;
        let hit_lines: Vec<usize> = content
            .lines()
            .enumerate()
            .filter_map(|(idx, line)| line_has_bare_cargo_test(line).then_some(idx + 1))
            .collect();
        if hit_lines.is_empty() {
            continue;
        }
        total_hits += hit_lines.len();
        let line_list = hit_lines
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let (message, remedy) = match lang {
            Lang::Zh => (
                format!(
                    "第 {line_list} 行发现裸 `cargo test`（Rust 层强制使用 `cargo nextest run`，仅 `--doc` 允许保留 `cargo test`）"
                ),
                "改用 `cargo nextest run`（文档测试保留 `cargo test --doc`）".to_string(),
            ),
            Lang::En => (
                format!(
                    "bare `cargo test` found at line(s) {line_list} (Rust layers require `cargo nextest run`; only `--doc` may keep `cargo test`)"
                ),
                "switch to `cargo nextest run` (keep `cargo test --doc` for doc tests only)"
                    .to_string(),
            ),
        };
        details.push(DoctorDetail {
            level: DoctorLevel::Warn,
            name: rel,
            message,
            remedy: Some(remedy),
        });
    }

    if checked == 0 {
        return None;
    }

    if details.is_empty() {
        Some(DoctorItem {
            id: "bare-cargo-test".to_string(),
            category: "rust".to_string(),
            level: DoctorLevel::Ok,
            summary: match lang {
                Lang::Zh => {
                    format!("裸 cargo test 扫描：已检查 {checked} 个文件，未发现裸 `cargo test`")
                }
                Lang::En => {
                    format!(
                        "bare cargo test scan: {checked} file(s) checked, no bare `cargo test` found"
                    )
                }
            },
            details: Vec::new(),
            output: None,
        })
    } else {
        let file_count = details.len();
        Some(DoctorItem {
            id: "bare-cargo-test".to_string(),
            category: "rust".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => format!(
                    "裸 cargo test 扫描：在 {file_count} 个文件中发现 {total_hits} 处裸 `cargo test`（建议改用 `cargo nextest run`）"
                ),
                Lang::En => format!(
                    "bare cargo test scan: found {total_hits} bare `cargo test` occurrence(s) across {file_count} file(s) (prefer `cargo nextest run`)"
                ),
            },
            details,
            output: None,
        })
    }
}

fn is_cli_word_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

fn line_has_doc_flag(line: &str) -> bool {
    let bytes = line.as_bytes();
    let needle = b"--doc";
    let mut start = 0usize;
    while let Some(pos) = line[start..].find("--doc") {
        let abs = start + pos;
        let before_ok = abs == 0 || !is_cli_word_char(bytes[abs - 1]);
        let after = abs + needle.len();
        let after_ok = after == bytes.len() || !is_cli_word_char(bytes[after]);
        if before_ok && after_ok {
            return true;
        }
        start = abs + 1;
    }
    false
}

fn line_has_bare_cargo_test(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return false;
    }
    if line_has_doc_flag(trimmed) {
        return false;
    }
    let bytes = trimmed.as_bytes();
    let mut start = 0usize;
    while let Some(pos) = trimmed[start..].find("cargo") {
        let abs = start + pos;
        let before_ok = abs == 0 || !is_cli_word_char(bytes[abs - 1]);
        if before_ok {
            let mut idx = abs + "cargo".len();
            let ws_start = idx;
            while idx < bytes.len() && matches!(bytes[idx], b' ' | b'\t') {
                idx += 1;
            }
            if idx > ws_start && trimmed[idx..].starts_with("test") {
                let after = idx + "test".len();
                let after_ok = after == bytes.len() || !is_cli_word_char(bytes[after]);
                if after_ok {
                    return true;
                }
            }
        }
        start = abs + 1;
    }
    false
}

fn check_target_prune(root: &Path, fix: bool, lang: Lang) -> Option<DoctorItem> {
    let snap = crate::target_prune::inspect_target_health(root);
    if !snap.exists || (!snap.exceeds_max_size && !snap.disk_under_pressure) {
        return None;
    }

    if fix {
        let opts = crate::target_prune::TargetPruneOptions {
            lang: Some(lang),
            ..Default::default()
        };
        if let Ok(rep) = crate::target_prune::prune_target(root, &opts) {
            let level = match rep.outcome {
                crate::target_prune::PruneOutcome::LockBusy => DoctorLevel::Warn,
                _ => DoctorLevel::Ok,
            };
            return Some(DoctorItem {
                id: "target-prune".to_string(),
                category: "target".to_string(),
                level,
                summary: crate::target_prune::format_prune_report(&rep, lang),
                details: Vec::new(),
                output: None,
            });
        }
    }

    let size_str = crate::target_prune::format_bytes(snap.target_size_bytes);
    let cap_str = crate::target_prune::format_bytes(snap.max_size_bytes);
    let summary = match lang {
        Lang::En => format!(
            "target/ is {size_str} (cap {cap_str}) or volume is low on space; run `just clean-stale` (or `pengj-templates-cli target prune`) to reclaim stale artifacts without wiping active deps"
        ),
        Lang::Zh => format!(
            "target/ 当前体积 {size_str}（水位线 {cap_str}）或所在卷余量紧张；建议运行 `just clean-stale`（或 `pengj-templates-cli target prune`）按龄修剪陈旧产物，保留近期已编译依赖"
        ),
    };
    Some(DoctorItem {
        id: "target-prune".to_string(),
        category: "target".to_string(),
        level: DoctorLevel::Warn,
        summary,
        details: Vec::new(),
        output: None,
    })
}

#[cfg(any(target_os = "windows", test))]
fn normalize_win_path_for_prefix(raw: &str) -> String {
    let trimmed = raw.trim().replace('/', "\\");
    let stripped = trimmed.trim_end_matches('\\');
    if stripped.ends_with(':') {
        format!("{stripped}\\").to_ascii_lowercase()
    } else {
        stripped.to_ascii_lowercase()
    }
}

#[cfg(any(target_os = "windows", test))]
fn evaluate_defender_exclusions(exclusions: &[String], targets: &[String]) -> Vec<String> {
    let norm_exclusions: Vec<String> = exclusions
        .iter()
        .map(|s| normalize_win_path_for_prefix(s))
        .filter(|s| !s.is_empty())
        .collect();

    let mut missing = Vec::new();
    for target in targets {
        let norm_t = normalize_win_path_for_prefix(target);
        if norm_t.is_empty() {
            continue;
        }
        let covered = norm_exclusions.iter().any(|ex| {
            norm_t == *ex
                || (ex.ends_with('\\') && norm_t.starts_with(ex))
                || norm_t
                    .strip_prefix(ex)
                    .is_some_and(|rest| rest.starts_with('\\'))
        });
        if !covered {
            missing.push(target.clone());
        }
    }
    missing
}

#[cfg(target_os = "windows")]
fn check_windows_defender(root: &Path, lang: Lang) -> Option<DoctorItem> {
    let is_ci = ["CI", "GITHUB_ACTIONS"].iter().any(|k| {
        std::env::var(k)
            .ok()
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"))
            .unwrap_or(false)
    });
    if is_ci {
        return None;
    }

    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            r#"(Get-MpPreference).ExclusionPath -join "`n""#,
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let exclusions: Vec<String> = stdout
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();

    let mut targets = vec![display_path(root)];
    if let Some(cargo_home) = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".cargo")))
    {
        targets.push(display_path(&cargo_home));
    }

    let missing = evaluate_defender_exclusions(&exclusions, &targets);
    if missing.is_empty() {
        return Some(DoctorItem {
            id: "defender".to_string(),
            category: "env".to_string(),
            level: DoctorLevel::Ok,
            summary: match lang {
                Lang::Zh => "Windows Defender 已排除项目与 Cargo 缓存目录".to_string(),
                Lang::En => "Windows Defender excludes workspace and Cargo cache".to_string(),
            },
            details: Vec::new(),
            output: None,
        });
    }

    let add_cmds: Vec<String> = missing
        .iter()
        .map(|p| format!("Add-MpPreference -ExclusionPath '{p}'"))
        .collect();
    Some(DoctorItem {
        id: "defender".to_string(),
        category: "env".to_string(),
        level: DoctorLevel::Warn,
        summary: match lang {
            Lang::Zh => format!(
                "Windows Defender 未排除 {} 个 Rust 构建路径，实时扫描会拖慢编译/测试 30–100%",
                missing.len()
            ),
            Lang::En => format!(
                "Windows Defender does not exclude {} Rust build path(s); real-time scanning slows builds/tests by 30-100%",
                missing.len()
            ),
        },
        details: vec![DoctorDetail {
            level: DoctorLevel::Warn,
            name: "defender".to_string(),
            message: missing.join(", "),
            remedy: Some(match lang {
                Lang::Zh => format!("在管理员 PowerShell 中执行：{}", add_cmds.join("; ")),
                Lang::En => format!("Run in elevated PowerShell: {}", add_cmds.join("; ")),
            }),
        }],
        output: None,
    })
}

fn should_check_hakari(root: &Path, manifest: &ProjectManifest) -> bool {
    root.join(".config").join("hakari.toml").is_file()
        || matches!(
            manifest.archetype_preset(),
            Some(Archetype::RustLibWorkspace | Archetype::RustDesktopApp)
        )
}

fn check_archetype_layers(manifest: &ProjectManifest, lang: Lang) -> Option<DoctorItem> {
    let raw_archetype = manifest.archetype.as_deref()?;
    let archetype = match Archetype::parse(raw_archetype) {
        Ok(a) => a,
        Err(_) => {
            return Some(DoctorItem {
                id: "archetype-layers".to_string(),
                category: "archetype".to_string(),
                level: DoctorLevel::Error,
                summary: match lang {
                    Lang::Zh => format!(
                        "manifest.json 中声明了未知原型：{raw_archetype}（可选 rust-cli / rust-lib-workspace / rust-desktop-app）"
                    ),
                    Lang::En => format!(
                        "unknown archetype in manifest.json: {raw_archetype} (expected rust-cli / rust-lib-workspace / rust-desktop-app)"
                    ),
                },
                details: Vec::new(),
                output: None,
            });
        }
    };

    let Some(raw_visibility) = manifest.visibility.as_deref() else {
        let arch_id = archetype.id();
        return Some(DoctorItem {
            id: "archetype-layers".to_string(),
            category: "archetype".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => format!(
                    "原型 {arch_id} 缺少 visibility 声明（public / private），无法核对双轨标配层；可执行：pengj-templates-cli adopt --archetype {arch_id} --visibility <public|private> --force"
                ),
                Lang::En => format!(
                    "archetype {arch_id} is missing visibility (public / private), cannot verify dual-track layers; run: pengj-templates-cli adopt --archetype {arch_id} --visibility <public|private> --force"
                ),
            },
            details: Vec::new(),
            output: None,
        });
    };

    let visibility = match Visibility::parse(raw_visibility) {
        Ok(v) => v,
        Err(_) => {
            return Some(DoctorItem {
                id: "archetype-layers".to_string(),
                category: "archetype".to_string(),
                level: DoctorLevel::Error,
                summary: match lang {
                    Lang::Zh => format!(
                        "manifest.json 中声明了未知可见性轨道：{raw_visibility}（可选 public / private）"
                    ),
                    Lang::En => format!(
                        "unknown visibility track in manifest.json: {raw_visibility} (expected public / private)"
                    ),
                },
                details: Vec::new(),
                output: None,
            });
        }
    };

    let expected = archetype.layers(visibility);
    let missing: Vec<String> = expected
        .iter()
        .filter(|layer| !has_layer(manifest, layer))
        .cloned()
        .collect();

    if missing.is_empty() {
        return Some(DoctorItem {
            id: "archetype-layers".to_string(),
            category: "archetype".to_string(),
            level: DoctorLevel::Ok,
            summary: match lang {
                Lang::Zh => format!(
                    "原型 {}（{}）标配层齐全（共 {} 层）",
                    archetype.id(),
                    visibility.id(),
                    expected.len()
                ),
                Lang::En => format!(
                    "archetype {} ({}) has all {} standard layers",
                    archetype.id(),
                    visibility.id(),
                    expected.len()
                ),
            },
            details: Vec::new(),
            output: None,
        });
    }

    let joined = missing.join(",");
    let add_cmd = format!("pengj-templates-cli add-layer --layers {joined}");
    let details = missing
        .iter()
        .map(|layer| DoctorDetail {
            level: DoctorLevel::Warn,
            name: layer.clone(),
            message: match lang {
                Lang::Zh => format!(
                    "缺少原型 {}（{}）标配层 {layer}",
                    archetype.id(),
                    visibility.id()
                ),
                Lang::En => format!(
                    "missing standard layer {layer} for archetype {} ({})",
                    archetype.id(),
                    visibility.id()
                ),
            },
            remedy: Some(add_cmd.clone()),
        })
        .collect();

    Some(DoctorItem {
        id: "archetype-layers".to_string(),
        category: "archetype".to_string(),
        level: DoctorLevel::Warn,
        summary: match lang {
            Lang::Zh => format!(
                "原型 {}（{}）缺少 {} 个标配层：{}；一键补层：{add_cmd}",
                archetype.id(),
                visibility.id(),
                missing.len(),
                missing.join(", ")
            ),
            Lang::En => format!(
                "archetype {} ({}) is missing {} standard layer(s): {}; run: {add_cmd}",
                archetype.id(),
                visibility.id(),
                missing.len(),
                missing.join(", ")
            ),
        },
        details,
        output: None,
    })
}

fn check_auto_release_layer(manifest: &ProjectManifest, lang: Lang) -> Option<DoctorItem> {
    if manifest.archetype.is_some() {
        return None;
    }
    let has_release_track = has_layer(manifest, "release")
        || (has_layer(manifest, "ci-worker")
            && (has_layer(manifest, "rust") || has_layer(manifest, "rust-workspace")));
    if !has_release_track {
        return None;
    }
    if has_layer(manifest, "auto-release") {
        return None;
    }
    let add_cmd = "pengj-templates-cli add-layer --layers auto-release".to_string();
    Some(DoctorItem {
        id: "auto-release-layer".to_string(),
        category: "release".to_string(),
        level: DoctorLevel::Warn,
        summary: match lang {
            Lang::Zh => {
                format!("仓库已接入发版/CI 轨道但缺少 auto-release 层；一键补层：{add_cmd}")
            }
            Lang::En => format!(
                "repository has release/CI track but is missing the auto-release layer; run: {add_cmd}"
            ),
        },
        details: vec![DoctorDetail {
            level: DoctorLevel::Warn,
            name: "auto-release".to_string(),
            message: match lang {
                Lang::Zh => "缺少 auto-release 层（定时自动发版配置）".to_string(),
                Lang::En => {
                    "missing auto-release layer (scheduled auto-release config)".to_string()
                }
            },
            remedy: Some(add_cmd),
        }],
        output: None,
    })
}

fn check_desktop_installer(
    root: &Path,
    manifest: &ProjectManifest,
    lang: Lang,
) -> Option<DoctorItem> {
    let release_toml_path = root.join(".pengj-templates").join("release.toml");
    let parsed_release: Option<toml::Value> = std::fs::read_to_string(&release_toml_path)
        .ok()
        .and_then(|raw| toml::from_str(&raw).ok());

    let mode_is_desktop = parsed_release
        .as_ref()
        .and_then(|doc| doc.get("mode").and_then(|v| v.as_str()))
        .is_some_and(|m| m.eq_ignore_ascii_case("desktop"));

    let option_is_desktop = manifest
        .options
        .get("release_mode")
        .and_then(|v| v.as_str())
        .is_some_and(|m| m.eq_ignore_ascii_case("desktop"))
        || manifest
            .options
            .get("desktop_app")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

    let is_desktop = matches!(manifest.archetype_preset(), Some(Archetype::RustDesktopApp))
        || mode_is_desktop
        || option_is_desktop;

    if !is_desktop {
        return None;
    }

    let has_packaging_dir = root.join("packaging").is_dir();

    if let Some(doc) = parsed_release.as_ref() {
        let release_tbl = doc.get("release").and_then(|v| v.as_table());
        let has_package_cmd = release_tbl
            .and_then(|t| t.get("package_cmd").and_then(|v| v.as_str()))
            .is_some_and(|s| !s.trim().is_empty())
            || release_tbl
                .and_then(|t| t.get("parallel_commands").and_then(|v| v.as_array()))
                .is_some_and(|a| !a.is_empty());

        let installer_tbl = release_tbl.and_then(|t| t.get("installer").and_then(|v| v.as_table()));
        let explicit_enabled =
            installer_tbl.and_then(|t| t.get("enabled").and_then(|v| v.as_bool()));

        if explicit_enabled == Some(false) && !has_package_cmd && !has_packaging_dir {
            return Some(DoctorItem {
                id: "desktop-installer".to_string(),
                category: "release".to_string(),
                level: DoctorLevel::Error,
                summary: match lang {
                    Lang::Zh => "桌面应用显式禁用了 [release.installer] 且未配置自定义 package_cmd 或 packaging/ 目录，发版将缺少安装包".to_string(),
                    Lang::En => "desktop app explicitly disabled [release.installer] with no custom package_cmd or packaging/ directory; releases will lack installers".to_string(),
                },
                details: vec![DoctorDetail {
                    level: DoctorLevel::Error,
                    name: ".pengj-templates/release.toml".to_string(),
                    message: match lang {
                        Lang::Zh => "请启用 [release.installer].enabled = true 或配置自定义安装包打包脚本".to_string(),
                        Lang::En => "set [release.installer].enabled = true or configure a custom installer packaging script".to_string(),
                    },
                    remedy: Some(match lang {
                        Lang::Zh => "在 .pengj-templates/release.toml 中启用 [release.installer]".to_string(),
                        Lang::En => "enable [release.installer] in .pengj-templates/release.toml".to_string(),
                    }),
                }],
                output: None,
            });
        }

        if explicit_enabled == Some(true) || has_package_cmd || has_packaging_dir {
            return Some(DoctorItem {
                id: "desktop-installer".to_string(),
                category: "release".to_string(),
                level: DoctorLevel::Ok,
                summary: match lang {
                    Lang::Zh => "桌面应用安装包构建已就绪（[release.installer] 或自定义打包脚本）".to_string(),
                    Lang::En => "desktop app installer packaging is configured ([release.installer] or custom packaging)".to_string(),
                },
                details: Vec::new(),
                output: None,
            });
        }

        return Some(DoctorItem {
            id: "desktop-installer".to_string(),
            category: "release".to_string(),
            level: DoctorLevel::Warn,
            summary: match lang {
                Lang::Zh => "桌面应用 .pengj-templates/release.toml 尚未显式声明 [release.installer] 元数据（将回退默认应用名与 ID）".to_string(),
                Lang::En => "desktop app .pengj-templates/release.toml does not declare [release.installer] metadata (falling back to defaults)".to_string(),
            },
            details: vec![DoctorDetail {
                level: DoctorLevel::Warn,
                name: ".pengj-templates/release.toml".to_string(),
                message: match lang {
                    Lang::Zh => "建议补充 [release.installer] 段落（app_id、app_name、publisher、description）".to_string(),
                    Lang::En => "add a [release.installer] section (app_id, app_name, publisher, description)".to_string(),
                },
                remedy: Some("pengj-templates-cli update --sync-skills".to_string()),
            }],
            output: None,
        });
    }

    if has_packaging_dir {
        return Some(DoctorItem {
            id: "desktop-installer".to_string(),
            category: "release".to_string(),
            level: DoctorLevel::Ok,
            summary: match lang {
                Lang::Zh => "桌面应用已配置 packaging/ 安装包构建目录".to_string(),
                Lang::En => "desktop app has packaging/ installer directory configured".to_string(),
            },
            details: Vec::new(),
            output: None,
        });
    }

    Some(DoctorItem {
        id: "desktop-installer".to_string(),
        category: "release".to_string(),
        level: DoctorLevel::Warn,
        summary: match lang {
            Lang::Zh => "桌面应用缺少 .pengj-templates/release.toml 与 packaging/ 目录，无法确认安装包构建链路".to_string(),
            Lang::En => "desktop app is missing .pengj-templates/release.toml and packaging/ directory; installer packaging unverified".to_string(),
        },
        details: Vec::new(),
        output: None,
    })
}

fn check_cargo_baseline(
    root: &Path,
    manifest: &ProjectManifest,
    fix: bool,
    lang: Lang,
) -> Option<DoctorItem> {
    if fix {
        let outcome = apply_cargo_baseline_fix(root, manifest)?;
        return Some(match outcome {
            Err(err) => DoctorItem {
                id: "cargo-baseline".to_string(),
                category: "rust".to_string(),
                level: DoctorLevel::Error,
                summary: match lang {
                    Lang::Zh => format!("Cargo.toml 编译基线补齐失败：{err}"),
                    Lang::En => format!("Cargo.toml compile baseline patch failed: {err}"),
                },
                details: Vec::new(),
                output: None,
            },
            Ok(result) => {
                let mut details = Vec::new();
                for item in &result.applied {
                    if let CargoBaselineDriftKind::Missing { expected } = &item.kind {
                        details.push(DoctorDetail {
                            level: DoctorLevel::Ok,
                            name: item.full_key(),
                            message: match lang {
                                Lang::Zh => format!("已安全补齐缺失基线键值 = {expected}"),
                                Lang::En => {
                                    format!("safely added missing baseline key = {expected}")
                                }
                            },
                            remedy: None,
                        });
                    }
                }
                for item in &result.skipped {
                    if let CargoBaselineDriftKind::Missing { expected } = &item.kind {
                        details.push(DoctorDetail {
                            level: DoctorLevel::Warn,
                            name: item.full_key(),
                            message: match lang {
                                Lang::Zh => format!(
                                    "目标表使用了内联/点分写法，已跳过自动写入以保护原格式（建议补充 = {expected}）"
                                ),
                                Lang::En => format!(
                                    "table uses inline/dotted syntax; skipped auto-insert to preserve formatting (recommended = {expected})"
                                ),
                            },
                            remedy: None,
                        });
                    }
                }
                for item in &result.drifted {
                    if let CargoBaselineDriftKind::Drifted { current, expected } = &item.kind {
                        details.push(DoctorDetail {
                            level: DoctorLevel::Warn,
                            name: item.full_key(),
                            message: match lang {
                                Lang::Zh => format!(
                                    "当前值 {current} 与模板基线 {expected} 不同（只增不改模式已保留原配置）"
                                ),
                                Lang::En => format!(
                                    "current value {current} differs from baseline {expected} (kept untouched in additive-only mode)"
                                ),
                            },
                            remedy: None,
                        });
                    }
                }

                let has_warn = !result.skipped.is_empty() || !result.drifted.is_empty();
                let level = if has_warn {
                    DoctorLevel::Warn
                } else {
                    DoctorLevel::Ok
                };
                let summary = if result.changed && !has_warn {
                    match lang {
                        Lang::Zh => format!(
                            "Cargo.toml 四档编译基线已安全补齐 {} 项缺失键值（零覆盖已有自定义配置）",
                            result.applied.len()
                        ),
                        Lang::En => format!(
                            "Cargo.toml compile baseline safely added {} missing key(s) (existing custom settings untouched)",
                            result.applied.len()
                        ),
                    }
                } else if result.changed {
                    match lang {
                        Lang::Zh => format!(
                            "Cargo.toml 已安全补齐 {} 项缺失基线，另有 {} 项差异/跳过配置保持原样未覆盖",
                            result.applied.len(),
                            result.drifted.len() + result.skipped.len()
                        ),
                        Lang::En => format!(
                            "Cargo.toml safely added {} missing baseline key(s); {} drifted/skipped item(s) kept untouched",
                            result.applied.len(),
                            result.drifted.len() + result.skipped.len()
                        ),
                    }
                } else if !has_warn {
                    match lang {
                        Lang::Zh => "Cargo.toml 四档编译基线已对齐".to_string(),
                        Lang::En => "Cargo.toml compile profile baseline is aligned".to_string(),
                    }
                } else {
                    match lang {
                        Lang::Zh => format!(
                            "Cargo.toml 无缺失基线键，但存在 {} 项与模板基线不同的配置（只增不改模式未覆盖）",
                            result.drifted.len() + result.skipped.len()
                        ),
                        Lang::En => format!(
                            "Cargo.toml has no missing baseline keys, but {} item(s) differ from template baseline (kept untouched)",
                            result.drifted.len() + result.skipped.len()
                        ),
                    }
                };

                DoctorItem {
                    id: "cargo-baseline".to_string(),
                    category: "rust".to_string(),
                    level,
                    summary,
                    details,
                    output: None,
                }
            }
        });
    }

    let outcome = inspect_cargo_baseline(root, manifest)?;
    Some(match outcome {
        Err(err) => DoctorItem {
            id: "cargo-baseline".to_string(),
            category: "rust".to_string(),
            level: DoctorLevel::Error,
            summary: match lang {
                Lang::Zh => format!("Cargo.toml 解析失败，无法校验编译基线：{err}"),
                Lang::En => format!("failed to parse Cargo.toml for compile baseline check: {err}"),
            },
            details: Vec::new(),
            output: None,
        },
        Ok(report) if report.is_aligned() => DoctorItem {
            id: "cargo-baseline".to_string(),
            category: "rust".to_string(),
            level: DoctorLevel::Ok,
            summary: match lang {
                Lang::Zh => "Cargo.toml 四档编译基线已对齐".to_string(),
                Lang::En => "Cargo.toml compile profile baseline is aligned".to_string(),
            },
            details: Vec::new(),
            output: None,
        },
        Ok(report) => {
            let mut details = Vec::new();
            for item in &report.missing {
                if let CargoBaselineDriftKind::Missing { expected } = &item.kind {
                    details.push(DoctorDetail {
                        level: DoctorLevel::Warn,
                        name: item.full_key(),
                        message: match lang {
                            Lang::Zh => format!("缺失模板基线键，推荐值 = {expected}"),
                            Lang::En => format!("missing baseline key, recommended = {expected}"),
                        },
                        remedy: Some(match lang {
                            Lang::Zh => "运行 pengj-templates-cli doctor --fix（只增不改安全补齐）"
                                .to_string(),
                            Lang::En => {
                                "run `pengj-templates-cli doctor --fix` (additive-only safe patch)"
                                    .to_string()
                            }
                        }),
                    });
                }
            }
            for item in &report.drifted {
                if let CargoBaselineDriftKind::Drifted { current, expected } = &item.kind {
                    details.push(DoctorDetail {
                        level: DoctorLevel::Warn,
                        name: item.full_key(),
                        message: match lang {
                            Lang::Zh => format!(
                                "当前值 {current} 与模板基线 {expected} 不同（--fix 不会覆盖已有配置）"
                            ),
                            Lang::En => format!(
                                "current value {current} differs from baseline {expected} (--fix will not overwrite existing values)"
                            ),
                        },
                        remedy: None,
                    });
                }
            }

            let summary = match lang {
                Lang::Zh => {
                    if !report.missing.is_empty() && !report.drifted.is_empty() {
                        format!(
                            "Cargo.toml 编译基线存在漂移：缺少 {} 项基线键、{} 项与基线不同；运行 pengj-templates-cli doctor --fix 可只增不改安全补齐缺失项",
                            report.missing.len(),
                            report.drifted.len()
                        )
                    } else if !report.missing.is_empty() {
                        format!(
                            "Cargo.toml 缺少 {} 项四档编译基线键；运行 pengj-templates-cli doctor --fix 可只增不改安全补齐",
                            report.missing.len()
                        )
                    } else {
                        format!(
                            "Cargo.toml 有 {} 项编译配置与模板基线不同（--fix 不会覆盖已有自定义值）",
                            report.drifted.len()
                        )
                    }
                }
                Lang::En => {
                    if !report.missing.is_empty() && !report.drifted.is_empty() {
                        format!(
                            "Cargo.toml compile baseline drift: {} missing key(s), {} differing value(s); run `pengj-templates-cli doctor --fix` for additive-only patching",
                            report.missing.len(),
                            report.drifted.len()
                        )
                    } else if !report.missing.is_empty() {
                        format!(
                            "Cargo.toml is missing {} compile baseline key(s); run `pengj-templates-cli doctor --fix` for additive-only patching",
                            report.missing.len()
                        )
                    } else {
                        format!(
                            "Cargo.toml has {} compile setting(s) differing from template baseline (--fix preserves custom values)",
                            report.drifted.len()
                        )
                    }
                }
            };

            DoctorItem {
                id: "cargo-baseline".to_string(),
                category: "rust".to_string(),
                level: DoctorLevel::Warn,
                summary,
                details,
                output: None,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pengj-doctor-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建临时目录失败");
        dir
    }

    fn write_manifest(dir: &Path, layers: &[&str], options: BTreeMap<String, serde_json::Value>) {
        let manifest = ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            project_name: "demo".to_string(),
            archetype: None,
            visibility: None,
            layers: layers.iter().map(|s| (*s).to_string()).collect(),
            options,
            generated_at: "2026-01-01T00:00:00Z".to_string(),
            files: BTreeMap::new(),
        };
        manifest.save(dir).expect("写入 manifest 失败");
    }

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("创建父目录失败");
        }
        std::fs::write(path, content).expect("写文件失败");
    }

    fn init_git_repo(dir: &Path) -> bool {
        Command::new("git")
            .arg("-C")
            .arg(dir)
            .arg("init")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    #[test]
    fn 缺失manifest时返回missing_manifest错误() {
        let dir = temp_dir("missing-manifest");
        let err = run_doctor(&dir, &DoctorOptions::default()).expect_err("缺失 manifest 必须报错");
        assert!(
            matches!(err, CoreError::MissingManifest(_)),
            "预期 MissingManifest，实际为: {err:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 按层与技能裁剪检查项() {
        let dir = temp_dir("layer-pruning");
        write_manifest(&dir, &["common"], BTreeMap::new());
        let report = run_doctor(&dir, &DoctorOptions::default()).expect("common 层应可自检");
        let ids: Vec<&str> = report.items.iter().map(|i| i.id.as_str()).collect();
        assert!(ids.contains(&"cli"));
        assert!(ids.contains(&"git"));
        assert!(!ids.contains(&"just"));
        assert!(!ids.contains(&"cargo"));
        assert!(!ids.contains(&"rustc"));
        assert!(!ids.contains(&"nextest"));
        assert!(!ids.contains(&"bare-cargo-test"));
        assert!(!ids.contains(&"bque"));
        assert!(!ids.contains(&"node"));
        assert!(!ids.contains(&"gate"));
        assert!(!ids.contains(&"repo"));
        assert!(!ids.contains(&"subrepo"));
        assert!(!ids.contains(&"worktree"));

        let mut opts = BTreeMap::new();
        opts.insert("skills".to_string(), serde_json::json!(["mcp-bootstrap"]));
        write_manifest(&dir, &["common", "bque"], opts);
        let report2 = run_doctor(&dir, &DoctorOptions::default()).expect("应可自检");
        let ids2: Vec<&str> = report2.items.iter().map(|i| i.id.as_str()).collect();
        assert!(ids2.contains(&"bque"));
        assert!(ids2.contains(&"node"));
        assert!(!ids2.contains(&"cargo"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 语言优先级与英文模式零汉字() {
        let dir = temp_dir("lang-priority");
        let mut opts = BTreeMap::new();
        opts.insert("skill_lang".to_string(), serde_json::json!("en"));
        write_manifest(
            &dir,
            &["common", "gate", "agent", "subrepo", "worktree"],
            opts,
        );
        std::fs::create_dir_all(dir.join(".agents/skills")).expect("创建 .agents 失败");

        let report_en = run_doctor(&dir, &DoctorOptions::default()).expect("应可自检");
        assert_eq!(report_en.lang, "en");
        let rendered_en = format_doctor_report(&report_en, Lang::En);
        assert!(
            !contains_han(&rendered_en),
            "英文模式渲染输出不应含汉字:\n{rendered_en}"
        );
        for item in &report_en.items {
            assert!(
                !contains_han(&item.summary),
                "en summary 含汉字: {}",
                item.summary
            );
            for d in &item.details {
                assert!(!contains_han(&d.name), "en detail.name 含汉字: {}", d.name);
                assert!(
                    !contains_han(&d.message),
                    "en detail.message 含汉字: {}",
                    d.message
                );
                if let Some(r) = &d.remedy {
                    assert!(!contains_han(r), "en detail.remedy 含汉字: {r}");
                }
            }
        }

        let report_zh = run_doctor(
            &dir,
            &DoctorOptions {
                fix: false,
                lang: Some(Lang::Zh),
            },
        )
        .expect("覆盖 zh 应可自检");
        assert_eq!(report_zh.lang, "zh");
        let rendered_zh = format_doctor_report(&report_zh, Lang::Zh);
        assert!(contains_han(&rendered_zh), "中文模式输出应含汉字");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gate层只读告警且fix后激活钩子() {
        let dir = temp_dir("gate-fix");
        if !init_git_repo(&dir) {
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        write_manifest(&dir, &["common", "gate"], BTreeMap::new());
        write_file(
            &dir.join(".githooks/pre-commit"),
            "#!/bin/sh\n# gate hook\nexit 0\n",
        );
        write_file(
            &dir.join(".githooks/commit-msg"),
            "#!/bin/sh\n# gate hook\nexit 0\n",
        );

        let readonly = run_doctor(&dir, &DoctorOptions::default()).expect("只读自检应成功");
        let gate_item = readonly
            .items
            .iter()
            .find(|i| i.id == "gate")
            .expect("应包含 gate 项");
        assert_eq!(gate_item.level, DoctorLevel::Warn);
        assert_eq!(readonly.exit_code(), 0, "仅警告退出码应为 0");

        let fixed = run_doctor(
            &dir,
            &DoctorOptions {
                fix: true,
                lang: None,
            },
        )
        .expect("修复自检应成功");
        let fixed_gate = fixed
            .items
            .iter()
            .find(|i| i.id == "gate")
            .expect("应包含 gate 项");
        assert_eq!(fixed_gate.level, DoctorLevel::Ok);
        let configured =
            pengj_gate::git::probe_in(&dir, &["config", "--local", "--get", "core.hooksPath"]);
        assert_eq!(configured.as_deref(), Some(".githooks"));

        write_file(&dir.join(".githooks/pre-commit.old"), "# old\n");
        let with_rival = run_doctor(&dir, &DoctorOptions::default()).expect("竞品自检应成功");
        let rival_gate = with_rival
            .items
            .iter()
            .find(|i| i.id == "gate")
            .expect("应包含 gate 项");
        assert_eq!(rival_gate.level, DoctorLevel::Warn);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn agent层工作区链接只读报错并支持英文展开() {
        let dir = temp_dir("agent-repo");
        write_manifest(&dir, &["common", "agent"], BTreeMap::new());
        std::fs::create_dir_all(dir.join(".agents/skills")).expect("创建 .agents 失败");

        let report = run_doctor(
            &dir,
            &DoctorOptions {
                fix: false,
                lang: Some(Lang::En),
            },
        )
        .expect("agent 自检应成功");
        let repo_item = report
            .items
            .iter()
            .find(|i| i.id == "repo")
            .expect("存在 .agents 时应包含 repo 项");
        assert_eq!(repo_item.level, DoctorLevel::Error);
        assert!(!repo_item.details.is_empty());
        let text = format_doctor_report(&report, Lang::En);
        assert!(!contains_han(&text), "英文输出不应含汉字:\n{text}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn worktree层缺失报错且fix创建目录() {
        let dir = temp_dir("worktree-fix");
        write_manifest(&dir, &["common", "worktree"], BTreeMap::new());

        let before = run_doctor(&dir, &DoctorOptions::default()).expect("只读自检应成功");
        let wt_before = before
            .items
            .iter()
            .find(|i| i.id == "worktree")
            .expect("应包含 worktree 项");
        assert_eq!(wt_before.level, DoctorLevel::Error);
        assert_eq!(before.exit_code(), 1);

        let after = run_doctor(
            &dir,
            &DoctorOptions {
                fix: true,
                lang: None,
            },
        )
        .expect("修复自检应成功");
        let wt_after = after
            .items
            .iter()
            .find(|i| i.id == "worktree")
            .expect("应包含 worktree 项");
        assert_ne!(
            wt_after.level,
            DoctorLevel::Error,
            "fix 后共享编译目录应已创建: {:?}",
            wt_after
        );
        assert!(dir.join("target").is_dir());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn doctor_d脚本按字典序执行并注入环境变量() {
        let dir = temp_dir("doctor-d");
        write_manifest(&dir, &["common"], BTreeMap::new());
        let scripts_dir = dir.join(".pengj-templates/scripts/doctor.d");
        write_file(
            &scripts_dir.join("02-second.sh"),
            "#!/bin/sh\necho \"second fix=${DOCTOR_FIX:-unset}\"\nexit 1\n",
        );
        write_file(
            &scripts_dir.join("01-first.sh"),
            "#!/bin/sh\necho \"first root=$DOCTOR_ROOT fix=${DOCTOR_FIX:-unset}\"\nexit 0\n",
        );

        let readonly = run_doctor(&dir, &DoctorOptions::default()).expect("只读运行应成功");
        assert_eq!(readonly.custom_count, 2);
        let custom_items: Vec<&DoctorItem> = readonly
            .items
            .iter()
            .filter(|i| i.category == "custom")
            .collect();
        assert_eq!(custom_items.len(), 2);
        assert_eq!(custom_items[0].summary, "01-first.sh");
        assert_eq!(custom_items[0].level, DoctorLevel::Ok);
        assert_eq!(custom_items[1].summary, "02-second.sh");
        assert_eq!(custom_items[1].level, DoctorLevel::Error);
        assert_eq!(readonly.exit_code(), 1);

        let first_out = custom_items[0].output.as_deref().unwrap_or("");
        assert!(first_out.contains(&readonly.root), "应注入 DOCTOR_ROOT");
        assert!(
            first_out.contains("fix=unset"),
            "只读模式不应注入 DOCTOR_FIX"
        );

        let fixed = run_doctor(
            &dir,
            &DoctorOptions {
                fix: true,
                lang: None,
            },
        )
        .expect("fix 运行应成功");
        let first_fixed = fixed
            .items
            .iter()
            .find(|i| i.id == "custom:01-first.sh")
            .expect("应有 01-first.sh");
        assert!(
            first_fixed
                .output
                .as_deref()
                .unwrap_or("")
                .contains("fix=1"),
            "--fix 应注入 DOCTOR_FIX=1"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 退出码规则与json序列化键名全英文() {
        let report_warn = DoctorReport {
            root: "/tmp/demo".to_string(),
            lang: "en".to_string(),
            archetype: None,
            visibility: None,
            layers: vec!["common".to_string()],
            ok: true,
            checks: 2,
            errors: 0,
            warnings: 1,
            custom_count: 0,
            items: vec![DoctorItem {
                id: "node".to_string(),
                category: "tool".to_string(),
                level: DoctorLevel::Warn,
                summary: "node not found".to_string(),
                details: Vec::new(),
                output: None,
            }],
        };
        assert_eq!(report_warn.exit_code(), 0, "仅警告应返回 0");

        let report_err = DoctorReport {
            ok: false,
            errors: 1,
            ..report_warn.clone()
        };
        assert_eq!(report_err.exit_code(), 1, "存在错误应返回 1");

        let json_value = serde_json::to_value(&report_warn).expect("JSON 序列化应成功");
        let obj = json_value.as_object().expect("顶层应为 JSON 对象");
        for key in obj.keys() {
            assert!(!contains_han(key), "JSON 键名不应含汉字: {key}");
        }
        assert_eq!(obj.get("ok").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(obj.get("warnings").and_then(|v| v.as_u64()), Some(1));
    }

    #[test]
    fn linux下lld检查项支持中英双语提示与use_lld开关() {
        let ok_zh = lld_item_from_version(Some("Debian LLD 14.0.6".to_string()), Lang::Zh);
        assert_eq!(ok_zh.id, "lld");
        assert_eq!(ok_zh.level, DoctorLevel::Ok);
        assert!(ok_zh.summary.contains("Debian LLD 14.0.6"));

        let missing_zh = lld_item_from_version(None, Lang::Zh);
        assert_eq!(missing_zh.level, DoctorLevel::Error);
        assert!(contains_han(&missing_zh.summary));
        assert!(missing_zh.summary.contains("sudo apt install lld"));

        let missing_en = lld_item_from_version(None, Lang::En);
        assert_eq!(missing_en.level, DoctorLevel::Error);
        assert!(
            !contains_han(&missing_en.summary),
            "英文模式 lld 缺失提示不应含汉字: {}",
            missing_en.summary
        );
        assert!(missing_en.summary.contains("sudo apt install lld"));

        #[cfg(target_os = "linux")]
        {
            let dir = temp_dir("linux-lld-toggle");
            write_manifest(&dir, &["common", "rust"], BTreeMap::new());
            let report_default = run_doctor(&dir, &DoctorOptions::default()).expect("自检应成功");
            assert!(
                report_default.items.iter().any(|i| i.id == "lld"),
                "Linux 上启用 rust 层且未关闭 use_lld 时应检查 lld"
            );

            let mut opts = BTreeMap::new();
            opts.insert("use_lld".to_string(), serde_json::json!(false));
            write_manifest(&dir, &["common", "rust"], opts);
            let report_disabled = run_doctor(&dir, &DoctorOptions::default()).expect("自检应成功");
            assert!(
                !report_disabled.items.iter().any(|i| i.id == "lld"),
                "use_lld=false 时应跳过 lld 检查"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn pwsh_missing_summary_includes_install_command_and_size_bilingually() {
        let zh = pwsh_missing_summary(Lang::Zh);
        assert!(zh.contains("winget install Microsoft.PowerShell"));
        assert!(zh.contains("100 MB"));
        assert!(crate::i18n_audit::contains_han(zh));

        let en = pwsh_missing_summary(Lang::En);
        assert!(en.contains("winget install Microsoft.PowerShell"));
        assert!(en.contains("100 MB"));
        assert!(!crate::i18n_audit::contains_han(en));
    }

    #[test]
    fn bque_probe_json_解析与旧版优雅降级() {
        let valid =
            r#"{"tier":"light","logical_cores":4,"total_ram_mb":8192,"recommended_build_jobs":2}"#;
        let parsed = parse_bque_probe_json(valid).expect("合法 probe JSON 应解析成功");
        assert_eq!(parsed.tier, "light");
        assert_eq!(parsed.logical_cores, Some(4));
        assert_eq!(parsed.total_ram_mb, Some(8192));
        assert_eq!(parsed.recommended_build_jobs, Some(2));

        let minimal = parse_bque_probe_json(r#"{"tier":"standard"}"#).expect("最小 JSON 应兼容");
        assert_eq!(minimal.tier, "standard");
        assert_eq!(minimal.logical_cores, None);

        assert!(parse_bque_probe_json("error: unrecognized subcommand 'probe'").is_none());
        assert!(parse_bque_probe_json("").is_none());
        assert!(parse_bque_probe_json("{}").is_none());

        let item_zh = bque_item_from_probe(
            Some("bque 0.3.0".to_string()),
            Some(&parsed),
            true,
            Lang::Zh,
        );
        assert_eq!(item_zh.level, DoctorLevel::Ok);
        assert!(item_zh.summary.contains("bque 0.3.0"));
        assert!(item_zh.summary.contains("light"));
        assert!(item_zh.summary.contains("4 核 / 8192 MB"));
        assert!(item_zh.summary.contains("建议并发：2"));

        let item_en =
            bque_item_from_probe(Some("0.3.0".to_string()), Some(&parsed), false, Lang::En);
        assert_eq!(item_en.level, DoctorLevel::Ok);
        assert!(item_en.summary.contains("bque 0.3.0"));
        assert!(item_en.summary.contains("tier: light"));
        assert!(item_en.summary.contains("4 cores / 8192 MB"));
        assert!(item_en.summary.contains("recommended jobs: 2"));
        assert!(
            !contains_han(&item_en.summary),
            "英文模式不应含汉字: {}",
            item_en.summary
        );

        let fallback_zh =
            bque_item_from_probe(Some("bque 0.2.0".to_string()), None, true, Lang::Zh);
        assert_eq!(fallback_zh.level, DoctorLevel::Ok);
        assert_eq!(fallback_zh.summary, "bque 0.2.0");

        let fallback_en =
            bque_item_from_probe(Some("bque 0.2.0".to_string()), None, false, Lang::En);
        assert_eq!(fallback_en.level, DoctorLevel::Ok);
        assert_eq!(fallback_en.summary, "bque 0.2.0");

        let missing_unix_zh = bque_item_from_probe(None, None, false, Lang::Zh);
        assert_eq!(missing_unix_zh.level, DoctorLevel::Warn);
        assert!(missing_unix_zh.summary.contains("install.sh"));

        let missing_unix_en = bque_item_from_probe(None, None, false, Lang::En);
        assert_eq!(missing_unix_en.level, DoctorLevel::Warn);
        assert!(missing_unix_en.summary.contains("install.sh"));
        assert!(
            !contains_han(&missing_unix_en.summary),
            "英文文案不应含汉字: {}",
            missing_unix_en.summary
        );
    }

    #[test]
    fn ci_workflows_忽略注释中的触发词并豁免定时自动发版工作流() {
        let dir = temp_dir("doctor_ci_wf_comments");
        let wf_dir = dir.join(".github").join("workflows");
        std::fs::create_dir_all(&wf_dir).unwrap();

        std::fs::write(
            wf_dir.join("ci.yml"),
            "# 已停用 push / pull_request 自动触发\non:\n  workflow_dispatch:\njobs: {}\n",
        )
        .unwrap();
        std::fs::write(
            wf_dir.join("scheduled-auto-release.yml"),
            "on:\n  push:\n    branches: [main]\n  schedule:\n    - cron: '*/30 * * * *'\njobs: {}\n",
        )
        .unwrap();

        assert!(check_ci_workflows(&dir, Lang::Zh).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ci_workflows_检查识别缺失路径过滤与并发取消且支持双语() {
        let dir = temp_dir("ci-workflows-check");
        let wf_dir = dir.join(".github").join("workflows");
        std::fs::create_dir_all(&wf_dir).expect("mkdir workflows");

        std::fs::write(
            wf_dir.join("gate.yml"),
            "name: gate
on:
  pull_request:
",
        )
        .expect("write");
        assert!(check_ci_workflows(&dir, Lang::Zh).is_none());

        std::fs::write(
            wf_dir.join("ci.yml"),
            "name: CI
on:
  push:
    branches: [main]
  pull_request:
jobs:
  test:
    runs-on: ubuntu-latest
",
        )
        .expect("write");
        let warn_zh = check_ci_workflows(&dir, Lang::Zh).expect("should report");
        assert_eq!(warn_zh.level, DoctorLevel::Warn);
        assert_eq!(warn_zh.details.len(), 2);
        assert!(contains_han(&warn_zh.summary));

        let warn_en = check_ci_workflows(&dir, Lang::En).expect("should report");
        assert_eq!(warn_en.level, DoctorLevel::Warn);
        assert!(!contains_han(&warn_en.summary));
        for d in &warn_en.details {
            assert!(!contains_han(&d.message));
            if let Some(r) = &d.remedy {
                assert!(!contains_han(r));
            }
        }

        std::fs::write(
            wf_dir.join("ci.yml"),
            "name: CI
on:
  push:
    branches: [main]
  pull_request:
concurrency:
  group: ci-${{ github.ref }}
  cancel-in-progress: true
jobs:
  changes:
    uses: pengjiaxusz/pengj-templates/.github/workflows/detect-changes.yml@main
",
        )
        .expect("write");
        let ok_item = check_ci_workflows(&dir, Lang::Zh).expect("should report ok");
        assert_eq!(ok_item.level, DoctorLevel::Ok);
        assert!(ok_item.details.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn just版本校验拒绝低于1_56_0且放行达标版本() {
        assert_eq!(parse_semver_triple("just 1.45.0-1"), Some((1, 45, 0)));
        assert_eq!(parse_semver_triple("just 1.56.0"), Some((1, 56, 0)));
        assert_eq!(parse_semver_triple("1.59.0 (abc123)"), Some((1, 59, 0)));
        assert!(!is_just_version_supported("just 1.45.0-1"));
        assert!(!is_just_version_supported("1.55.1"));
        assert!(is_just_version_supported("just 1.56.0"));
        assert!(is_just_version_supported("just 1.59.0"));
        assert!(is_just_version_supported("just dev"));

        let old_zh = evaluate_just_version(Some("just 1.45.0-1"), Lang::Zh);
        assert_eq!(old_zh.level, DoctorLevel::Error);
        assert!(old_zh.summary.contains("1.56.0"));

        let old_en = evaluate_just_version(Some("just 1.45.0"), Lang::En);
        assert_eq!(old_en.level, DoctorLevel::Error);
        assert!(old_en.summary.contains("1.56.0"));
        assert!(!contains_han(&old_en.summary));

        let ok = evaluate_just_version(Some("just 1.56.0"), Lang::Zh);
        assert_eq!(ok.level, DoctorLevel::Ok);
        assert_eq!(ok.summary, "just 1.56.0");
    }

    #[test]
    fn nextest检查支持存在通过与缺失报错及中英双语零汉字() {
        let ok_zh = nextest_item_from_version(Some("cargo-nextest 0.9.95".to_string()), Lang::Zh);
        assert_eq!(ok_zh.id, "nextest");
        assert_eq!(ok_zh.category, "tool");
        assert_eq!(ok_zh.level, DoctorLevel::Ok);
        assert_eq!(ok_zh.summary, "cargo-nextest 0.9.95");

        let ok_en = nextest_item_from_version(Some("0.9.95".to_string()), Lang::En);
        assert_eq!(ok_en.level, DoctorLevel::Ok);
        assert_eq!(ok_en.summary, "cargo-nextest 0.9.95");
        assert!(!contains_han(&ok_en.summary));

        let missing_zh = nextest_item_from_version(None, Lang::Zh);
        assert_eq!(missing_zh.id, "nextest");
        assert_eq!(missing_zh.level, DoctorLevel::Error);
        assert!(contains_han(&missing_zh.summary));
        assert!(missing_zh.summary.contains("pengj-templates-cli setup"));
        assert!(missing_zh.summary.contains("https://get.nexte.st/0.9/"));

        let missing_en = nextest_item_from_version(None, Lang::En);
        assert_eq!(missing_en.id, "nextest");
        assert_eq!(missing_en.level, DoctorLevel::Error);
        assert!(
            !contains_han(&missing_en.summary),
            "英文模式 nextest 缺失提示不应含汉字: {}",
            missing_en.summary
        );
        assert!(missing_en.summary.contains("pengj-templates-cli setup"));
        assert!(missing_en.summary.contains("https://get.nexte.st/0.9/"));
    }

    #[test]
    fn 裸cargo_test扫描放行注释与doc并告警裸调用及英文零汉字() {
        assert!(!line_has_bare_cargo_test("# cargo test --workspace"));
        assert!(!line_has_bare_cargo_test("    # cargo test"));
        assert!(!line_has_bare_cargo_test("cargo test --doc"));
        assert!(!line_has_bare_cargo_test("cargo test --workspace --doc"));
        assert!(!line_has_bare_cargo_test("cargo nextest run --workspace"));
        assert!(!line_has_bare_cargo_test("cargo testing"));
        assert!(!line_has_bare_cargo_test("cargo test-utils"));
        assert!(!line_has_bare_cargo_test("my-cargo test"));
        assert!(!line_has_bare_cargo_test("echo cargo_test"));

        assert!(line_has_bare_cargo_test("cargo test"));
        assert!(line_has_bare_cargo_test("    cargo test --workspace"));
        assert!(line_has_bare_cargo_test("run: cargo test --all-targets"));
        assert!(line_has_bare_cargo_test("bque run -- cargo   test"));
        assert!(line_has_bare_cargo_test("cargo test --document"));

        let dir = temp_dir("bare-cargo-test");
        assert!(check_bare_cargo_test(&dir, Lang::Zh).is_none());

        write_file(
            &dir.join("justfile"),
            "# cargo test --workspace
test:
    cargo nextest run --workspace
    cargo test --doc
",
        );
        write_file(
            &dir.join(".pengj-templates/just/rust.just"),
            "test-doc:
    cargo test --doc
",
        );
        write_file(
            &dir.join(".github/workflows/ci.yml"),
            "jobs:
  test:
    steps:
      # cargo test
      - run: cargo nextest run
      - run: cargo test --doc
",
        );
        write_file(
            &dir.join("docs/README.md"),
            "cargo test
",
        );

        let clean_zh = check_bare_cargo_test(&dir, Lang::Zh).expect("存在扫描文件应返回 Ok");
        assert_eq!(clean_zh.id, "bare-cargo-test");
        assert_eq!(clean_zh.level, DoctorLevel::Ok);
        assert!(clean_zh.details.is_empty());

        let clean_en = check_bare_cargo_test(&dir, Lang::En).expect("存在扫描文件应返回 Ok");
        assert_eq!(clean_en.level, DoctorLevel::Ok);
        assert!(!contains_han(&clean_en.summary));

        write_file(
            &dir.join("justfile"),
            "# cargo test comment
test:
    cargo test --workspace
    cargo test --doc
",
        );
        write_file(
            &dir.join(".github/workflows/ci.yaml"),
            "jobs:
  test:
    steps:
      - run: cargo test --all-targets
",
        );

        let warn_zh = check_bare_cargo_test(&dir, Lang::Zh).expect("命中裸 cargo test 应返回 Warn");
        assert_eq!(warn_zh.level, DoctorLevel::Warn);
        assert_eq!(warn_zh.details.len(), 2);
        assert!(contains_han(&warn_zh.summary));
        assert!(
            warn_zh
                .details
                .iter()
                .any(|d| d.name == "justfile" && d.message.contains('3'))
        );
        assert!(
            warn_zh
                .details
                .iter()
                .any(|d| d.name == ".github/workflows/ci.yaml" && d.message.contains('4'))
        );

        let warn_en = check_bare_cargo_test(&dir, Lang::En).expect("命中裸 cargo test 应返回 Warn");
        assert_eq!(warn_en.level, DoctorLevel::Warn);
        assert!(
            !contains_han(&warn_en.summary),
            "英文摘要不应含汉字: {}",
            warn_en.summary
        );
        for d in &warn_en.details {
            assert!(!contains_han(&d.name), "en detail.name 含汉字: {}", d.name);
            assert!(
                !contains_han(&d.message),
                "en detail.message 含汉字: {}",
                d.message
            );
            if let Some(r) = &d.remedy {
                assert!(!contains_han(r), "en detail.remedy 含汉字: {r}");
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 免编译环境下缺失rust编译工具降级为警告而非错误() {
        for lang in [Lang::Zh, Lang::En] {
            let cargo = cargo_item_from_version(None, true, lang);
            let rustc = rustc_item_from_version(None, true, lang);
            let nextest = nextest_item_from_version_with_no_build(None, true, lang);
            let lld = lld_item_from_version_with_no_build(None, true, lang);
            for item in [&cargo, &rustc, &nextest, &lld] {
                assert_eq!(item.level, DoctorLevel::Warn, "{} 应降级为 Warn", item.id);
                if lang == Lang::En {
                    assert!(
                        !contains_han(&item.summary),
                        "英文摘要不得含汉字: {}",
                        item.summary
                    );
                }
            }
        }
    }

    #[test]
    fn evaluate_defender_exclusions_matches_parent_and_exact_paths() {
        let exclusions = vec![r"D:\pengj\".to_string(), r"C:\Users\dev\.cargo".to_string()];
        let targets = vec![
            r"D:\pengj\dunting".to_string(),
            r"C:/Users/dev/.cargo".to_string(),
            r"D:\pengj2\other".to_string(),
        ];
        let missing = evaluate_defender_exclusions(&exclusions, &targets);
        assert_eq!(missing, vec![r"D:\pengj2\other".to_string()]);
    }

    #[test]
    fn doctor_skips_migration_watermark_when_config_absent() {
        let dir = temp_dir("migration-absent");
        write_manifest(&dir, &["common"], BTreeMap::new());
        let report = run_doctor(&dir, &DoctorOptions::default()).expect("doctor 应成功");
        assert!(
            report.items.iter().all(|i| i.id != "migration-watermark"),
            "无 migrations.toml 时应静默跳过"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn doctor_checks_migration_watermark_when_present_in_zh_and_en() {
        let dir = temp_dir("migration-present");
        write_manifest(&dir, &["common"], BTreeMap::new());
        write_file(
            &dir.join("packaging/install.ps1"),
            "$Version = \"v0.3.0\"\n",
        );
        write_file(
            &dir.join(MIGRATION_WATERMARK_REL),
            r#"
[[upstream]]
name = "installer"
repo = "unbound-ui/unbound-installer"
kind = "release-pin"
path = "packaging/install.ps1"
pattern = 'Version\s*=\s*"(v[0-9]+\.[0-9]+\.[0-9]+)"'
last_migrated_ref = "v0.2.0"
"#,
        );

        let zh = run_doctor(&dir, &DoctorOptions::default()).expect("zh doctor 应成功");
        let item_zh = zh
            .items
            .iter()
            .find(|i| i.id == "migration-watermark")
            .expect("存在 migrations.toml 时应纳入检查");
        assert_eq!(item_zh.level, DoctorLevel::Warn);
        assert_eq!(zh.exit_code(), 0, "仅警告时 doctor 退出码仍为 0");

        let en = run_doctor(
            &dir,
            &DoctorOptions {
                fix: false,
                lang: Some(Lang::En),
            },
        )
        .expect("en doctor 应成功");
        let item_en = en
            .items
            .iter()
            .find(|i| i.id == "migration-watermark")
            .expect("en 模式也应纳入检查");
        assert_eq!(item_en.level, DoctorLevel::Warn);
        assert!(!contains_han(&item_en.summary));
        for d in &item_en.details {
            assert!(!contains_han(&d.message));
            if let Some(r) = &d.remedy {
                assert!(!contains_han(r));
            }
        }

        write_file(
            &dir.join(MIGRATION_WATERMARK_REL),
            r#"
[[upstream]]
name = "bad"
repo = "o/r"
kind = "unknown"
"#,
        );
        let invalid = run_doctor(&dir, &DoctorOptions::default()).expect("doctor 应返回报告");
        let item_err = invalid
            .items
            .iter()
            .find(|i| i.id == "migration-watermark")
            .expect("非法配置应输出错误项");
        assert_eq!(item_err.level, DoctorLevel::Error);
        assert_eq!(invalid.exit_code(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn doctor_archetype_missing_layers_and_hakari_detection_work_in_zh_and_en() {
        let dir = temp_dir("archetype-missing");
        let manifest = ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            project_name: "demo-desktop".to_string(),
            archetype: Some("rust-desktop-app".to_string()),
            visibility: Some("public".to_string()),
            layers: vec![
                "common".to_string(),
                "just".to_string(),
                "gate".to_string(),
                "ci".to_string(),
                "agent".to_string(),
                "vscode".to_string(),
                "rust-workspace".to_string(),
            ],
            options: BTreeMap::new(),
            generated_at: "2026-01-01T00:00:00Z".to_string(),
            files: BTreeMap::new(),
        };
        manifest.save(&dir).expect("写入 manifest 失败");

        assert!(should_check_hakari(&dir, &manifest));

        let zh = run_doctor(&dir, &DoctorOptions::default()).expect("zh doctor 应成功");
        assert_eq!(zh.archetype.as_deref(), Some("rust-desktop-app"));
        assert_eq!(zh.visibility.as_deref(), Some("public"));
        let arch_zh = zh
            .items
            .iter()
            .find(|i| i.id == "archetype-layers")
            .expect("应包含 archetype-layers 检查项");
        assert_eq!(arch_zh.level, DoctorLevel::Warn);
        assert!(
            arch_zh
                .summary
                .contains("pengj-templates-cli add-layer --layers")
        );
        assert!(arch_zh.summary.contains("worktree"));
        assert!(arch_zh.summary.contains("bque"));
        assert!(arch_zh.summary.contains("visual-delivery"));
        assert!(arch_zh.summary.contains("delta-release"));
        assert!(arch_zh.summary.contains("release"));
        assert!(
            zh.items.iter().any(|i| i.id == "hakari"),
            "桌面原型即使无 .config/hakari.toml 也应检测 cargo-hakari"
        );

        let en = run_doctor(
            &dir,
            &DoctorOptions {
                fix: false,
                lang: Some(Lang::En),
            },
        )
        .expect("en doctor 应成功");
        let arch_en = en
            .items
            .iter()
            .find(|i| i.id == "archetype-layers")
            .expect("en 模式应包含 archetype-layers 检查项");
        assert_eq!(arch_en.level, DoctorLevel::Warn);
        assert!(!contains_han(&arch_en.summary));
        for d in &arch_en.details {
            assert!(!contains_han(&d.message));
            if let Some(r) = &d.remedy {
                assert!(!contains_han(r));
            }
        }

        let hakari_err_en = hakari_item_from_version_with_no_build(None, false, Lang::En);
        assert_eq!(hakari_err_en.level, DoctorLevel::Error);
        assert!(!contains_han(&hakari_err_en.summary));
        assert!(hakari_err_en.summary.contains("cargo-hakari"));

        let cli_manifest = ProjectManifest {
            archetype: Some("rust-cli".to_string()),
            ..manifest
        };
        assert!(!should_check_hakari(&dir, &cli_manifest));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn doctor_cargo_baseline_reports_and_fixes_idempotently_in_zh_and_en() {
        let dir = temp_dir("cargo-baseline");
        let manifest = ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            project_name: "demo-cli".to_string(),
            archetype: Some("rust-cli".to_string()),
            visibility: Some("public".to_string()),
            layers: vec!["common".to_string(), "rust".to_string()],
            options: BTreeMap::new(),
            generated_at: "2026-01-01T00:00:00Z".to_string(),
            files: BTreeMap::new(),
        };
        manifest.save(&dir).expect("写入 manifest 失败");
        write_file(
            &dir.join("Cargo.toml"),
            "[package]\nname = \"demo-cli\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[profile.dev]\nopt-level = 1\n",
        );

        let before_en = run_doctor(
            &dir,
            &DoctorOptions {
                fix: false,
                lang: Some(Lang::En),
            },
        )
        .expect("en doctor 应成功");
        let item_en = before_en
            .items
            .iter()
            .find(|i| i.id == "cargo-baseline")
            .expect("应包含 cargo-baseline 检查项");
        assert_eq!(item_en.level, DoctorLevel::Warn);
        assert!(!contains_han(&item_en.summary));
        for d in &item_en.details {
            assert!(!contains_han(&d.message));
            if let Some(r) = &d.remedy {
                assert!(!contains_han(r));
            }
        }

        let fixed_zh = run_doctor(
            &dir,
            &DoctorOptions {
                fix: true,
                lang: Some(Lang::Zh),
            },
        )
        .expect("fix 模式应成功");
        let item_fixed = fixed_zh
            .items
            .iter()
            .find(|i| i.id == "cargo-baseline")
            .expect("应包含 cargo-baseline 检查项");
        assert_eq!(
            item_fixed.level,
            DoctorLevel::Warn,
            "保留用户自定义 opt-level = 1 时应维持 Warn 而非覆盖"
        );
        let after_first = std::fs::read_to_string(dir.join("Cargo.toml")).expect("读取 Cargo.toml");
        assert!(after_first.contains("opt-level = 1"));
        assert!(after_first.contains("[profile.dist]"));

        let _ = run_doctor(
            &dir,
            &DoctorOptions {
                fix: true,
                lang: Some(Lang::Zh),
            },
        )
        .expect("二次 fix 应成功");
        let after_second =
            std::fs::read_to_string(dir.join("Cargo.toml")).expect("二次读取 Cargo.toml");
        assert_eq!(after_first, after_second, "重复 fix 必须完全幂等");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn doctor_desktop_installer_checks_enabled_disabled_and_missing() {
        let dir = temp_dir("desktop-installer");
        let manifest = ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            project_name: "demo-desktop".to_string(),
            archetype: Some("rust-desktop-app".to_string()),
            visibility: Some("public".to_string()),
            layers: vec![
                "common".to_string(),
                "rust-workspace".to_string(),
                "release".to_string(),
                "auto-release".to_string(),
            ],
            options: BTreeMap::new(),
            generated_at: "2026-01-01T00:00:00Z".to_string(),
            files: BTreeMap::new(),
        };
        manifest.save(&dir).expect("写入 manifest 失败");

        write_file(
            &dir.join(".pengj-templates/release.toml"),
            "version = 1\nmode = \"desktop\"\n\n[release]\npackage_name = \"demo\"\nbinary_name = \"demo\"\n\n[release.installer]\nenabled = false\n",
        );
        let report_disabled = run_doctor(
            &dir,
            &DoctorOptions {
                fix: false,
                lang: Some(Lang::En),
            },
        )
        .expect("doctor 应成功");
        let item_disabled = report_disabled
            .items
            .iter()
            .find(|i| i.id == "desktop-installer")
            .expect("应包含 desktop-installer 检查项");
        assert_eq!(item_disabled.level, DoctorLevel::Error);
        assert!(!contains_han(&item_disabled.summary));

        write_file(
            &dir.join(".pengj-templates/release.toml"),
            "version = 1\nmode = \"desktop\"\n\n[release]\npackage_name = \"demo\"\nbinary_name = \"demo\"\n\n[release.installer]\nenabled = true\napp_name = \"Demo\"\n",
        );
        let report_ok = run_doctor(
            &dir,
            &DoctorOptions {
                fix: false,
                lang: Some(Lang::Zh),
            },
        )
        .expect("doctor 应成功");
        let item_ok = report_ok
            .items
            .iter()
            .find(|i| i.id == "desktop-installer")
            .expect("应包含 desktop-installer 检查项");
        assert_eq!(item_ok.level, DoctorLevel::Ok);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
