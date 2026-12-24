//! 三层视觉防漏门禁（`pengj-templates-cli gate check-visual`）。
//!
//! 依据 ADR 0016 对 `.github/visual-manifest.toml` 执行机械防漏校验：
//! 1. **第 1 层（零空壳脚本）**：兼容旧扁平 `[[scenes]]` 与新三级
//!    `[[visual_boards]]` -> `[[surfaces]]` -> `states` / `flows` 结构，
//!    硬拦截任何空字符串 `script = ""` 或缺失可执行驱动入口的条目，并校验相对路径存在且未越界。
//! 2. **第 2 层（界面覆盖对账钩子）**：若清单声明 `coverage_check_script` 或
//!    `coverage_check_cmd`，严格限制其为仓库内安全相对路径（禁止绝对路径、`..` 与符号链接逃逸）
//!    后执行；非零退出即阻断。
//! 3. **第 3 层（PR `ui_paths` 变更联动）**：当传入 `--base <ref>` 时，比对变更文件是否命中
//!    `ui_paths`；命中但未同步修改 `.github/visual-manifest.toml` 或采图脚本时，要求 PR 正文存在
//!    `[visual-scenes-unchanged: <理由>]` 声明；检测到新增页面/模块文件时**不可豁免**。
//!
//! 本模块保持零第三方依赖，仅使用 Rust 标准库与仓库内部 `config` / `git` 模块。

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use crate::config::Config;
use crate::git;

/// 视觉清单默认相对路径。
pub const MANIFEST_FILE: &str = ".github/visual-manifest.toml";

/// `check-visual` 子命令选项。
#[derive(Debug, Default, Clone)]
pub struct CheckOptions {
    /// 对比基线 git ref（传入时启用第 3 层 PR `ui_paths` 变更联动）。
    pub base: Option<String>,
    /// 对比目标 git ref（缺省为 `HEAD`）。
    pub head: Option<String>,
    /// PR 正文内容（用于解析 `[visual-scenes-unchanged: <理由>]`）。
    pub pr_body: Option<String>,
}

/// 解析后的 `.github/visual-manifest.toml` 结构。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VisualManifest {
    pub ui_paths: Vec<String>,
    pub coverage_check_cmd: Option<String>,
    pub coverage_check_script: Option<String>,
    pub scenes: Vec<LegacyScene>,
    pub boards: Vec<VisualBoard>,
    pub surfaces: Vec<VisualSurface>,
}

/// 旧版扁平 `[[scenes]]` 条目。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LegacyScene {
    pub id: String,
    pub script: String,
}

/// 新版 `[[visual_boards]]` 条目。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VisualBoard {
    pub id: String,
    pub surfaces: Vec<VisualSurface>,
}

/// 新版 `[[surfaces]]`（或 `[[visual_boards.surfaces]]`）条目。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VisualSurface {
    pub id: String,
    pub script: Option<String>,
    pub states: Vec<CaptureEntry>,
    pub flows: Vec<CaptureEntry>,
}

/// 单个状态截图或交互录屏条目。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct CaptureEntry {
    pub id: String,
    pub script: String,
}

/// 单个变更文件（来自 `git diff --name-status`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// git 状态码首字符（如 `A`、`M`、`D`）。
    pub status: char,
    /// 仓库内 POSIX 相对路径。
    pub path: String,
}

/// 视觉防漏门禁检查报告。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VisualReport {
    /// 是否因清单缺失或开关关闭而跳过。
    pub skipped: bool,
    /// 第 1 层（零空壳脚本）违规列表。
    pub shell_violations: Vec<String>,
    /// 第 2 层（覆盖对账钩子）违规列表。
    pub coverage_violations: Vec<String>,
    /// 第 3 层（PR `ui_paths` 联动）违规列表。
    pub linkage_violations: Vec<String>,
    /// 第 4 层（PR 视觉交付证据 `user-attachments` / `[skip-visual: ...]`）违规列表。
    pub evidence_violations: Vec<String>,
    /// 命中第 3 层豁免时记录的理由。
    pub exemption_reason: Option<String>,
    /// 命中第 4 层 `[skip-visual: ...]` 豁免时记录的理由。
    pub skip_visual_reason: Option<String>,
    /// 收集到的合法采图脚本相对路径（POSIX 风格）。
    pub script_paths: BTreeSet<String>,
}

impl VisualReport {
    /// 是否存在任意阻断性违规。
    pub fn has_failures(&self) -> bool {
        !self.shell_violations.is_empty()
            || !self.coverage_violations.is_empty()
            || !self.linkage_violations.is_empty()
            || !self.evidence_violations.is_empty()
    }
}

/// 入口：在 `repo_root` 执行第 1、2 层静态检查（供 `pre-commit` / `pre-push` / `audit` 复用）。
pub fn check_static(repo_root: &Path, config: &Config) -> Result<u8, String> {
    if config.is_disabled("visual") {
        return Ok(0);
    }
    let options = CheckOptions::default();
    let report = evaluate_in(repo_root, config, &options)?;
    if report.skipped {
        return Ok(0);
    }
    Ok(report_and_exit_code(&report))
}

/// 入口：在 `repo_root` 按完整选项评估三层视觉防漏门禁。
pub fn evaluate_in(
    repo_root: &Path,
    config: &Config,
    options: &CheckOptions,
) -> Result<VisualReport, String> {
    if config.is_disabled("visual") {
        return Ok(VisualReport {
            skipped: true,
            ..VisualReport::default()
        });
    }
    let manifest_path = repo_root.join(MANIFEST_FILE);
    if !manifest_path.is_file() {
        return Ok(VisualReport {
            skipped: true,
            ..VisualReport::default()
        });
    }
    let raw = std::fs::read_to_string(&manifest_path)
        .map_err(|err| format!("cannot read {MANIFEST_FILE}: {err}"))?;
    let manifest = parse_manifest(&raw).map_err(|err| format!("{MANIFEST_FILE}: {err}"))?;

    let mut report = VisualReport::default();

    // 第 1 层：零空壳脚本与入口存在性校验。
    check_layer1_scripts(repo_root, &manifest, &mut report);

    // 第 2 层：界面覆盖对账钩子校验与执行。
    check_layer2_coverage(repo_root, &manifest, &mut report);

    // 第 3 层：当提供有效 `--base` 时执行 PR `ui_paths` 变更联动校验。
    if let Some(base) = options
        .base
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty() && !is_all_zeros(value))
    {
        let head = options
            .head
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("HEAD");
        let range = format!("{base}..{head}");
        let output = git::run_in(
            repo_root,
            &["diff", "--name-status", "--no-renames", &range],
        )?;
        let changed = parse_name_status(&output);
        let pr_body = options
            .pr_body
            .clone()
            .or_else(|| std::env::var("PENGJ_GATE_PR_BODY").ok())
            .unwrap_or_default();
        let script_paths = report.script_paths.clone();
        check_layer3_ui_linkage(&manifest, &changed, &script_paths, &pr_body, &mut report);
        check_layer4_visual_evidence(&manifest, &changed, &pr_body, &mut report);
    }

    Ok(report)
}

/// 输出门禁诊断信息并返回进程退出码（0 表示通过，1 表示阻断）。
pub fn report_and_exit_code(report: &VisualReport) -> u8 {
    for msg in &report.shell_violations {
        eprintln!("[gate] visual layer-1: {msg}");
    }
    for msg in &report.coverage_violations {
        eprintln!("[gate] visual layer-2: {msg}");
    }
    for msg in &report.linkage_violations {
        eprintln!("[gate] visual layer-3: {msg}");
    }
    for msg in &report.evidence_violations {
        eprintln!("[gate] visual layer-4: {msg}");
    }
    if report.has_failures() {
        1
    } else {
        if let Some(reason) = &report.exemption_reason {
            println!("[gate] visual layer-3 exempted via [visual-scenes-unchanged: {reason}]");
        }
        if let Some(reason) = &report.skip_visual_reason {
            println!("[gate] visual layer-4 exempted via [skip-visual: {reason}]");
        }
        0
    }
}

/// 校验并规范化仓库内安全相对路径：禁止绝对路径、`..` 遍历与符号链接逃逸。
pub fn validate_repo_relative_path(
    repo_root: &Path,
    raw: &str,
    label: &str,
) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{label}: path must not be empty"));
    }
    if trimmed.contains('\0') {
        return Err(format!("{label}: path contains null byte: `{trimmed}`"));
    }
    if is_absolute_like(trimmed) {
        return Err(format!("{label}: absolute path is forbidden: `{trimmed}`"));
    }
    let normalized = trimmed.replace('\\', "/");
    let rel = Path::new(&normalized);
    for component in rel.components() {
        match component {
            Component::ParentDir => {
                return Err(format!(
                    "{label}: path traversal `..` is forbidden: `{trimmed}`"
                ));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!("{label}: absolute path is forbidden: `{trimmed}`"));
            }
            Component::Normal(_) | Component::CurDir => {}
        }
    }

    let candidate = repo_root.join(rel);
    // 先逐段检查符号链接（含目标本身），防止通过符号链接逃逸到仓库之外。
    let mut cursor = repo_root.to_path_buf();
    for component in rel.components() {
        if let Component::Normal(part) = component {
            cursor.push(part);
            if let Ok(meta) = std::fs::symlink_metadata(&cursor)
                && meta.file_type().is_symlink()
            {
                return Err(format!("{label}: symlink path is forbidden: `{trimmed}`"));
            }
        }
    }

    let meta = std::fs::symlink_metadata(&candidate)
        .map_err(|_| format!("{label}: script path does not exist: `{trimmed}`"))?;
    if meta.file_type().is_symlink() {
        return Err(format!("{label}: symlink path is forbidden: `{trimmed}`"));
    }
    if !meta.is_file() {
        return Err(format!("{label}: path is not a regular file: `{trimmed}`"));
    }

    let canon_root = std::fs::canonicalize(repo_root)
        .map_err(|err| format!("{label}: cannot canonicalize repo root: {err}"))?;
    let canon_target = std::fs::canonicalize(&candidate)
        .map_err(|err| format!("{label}: cannot canonicalize `{trimmed}`: {err}"))?;
    if !canon_target.starts_with(&canon_root) {
        return Err(format!(
            "{label}: resolved path escapes repository root: `{trimmed}`"
        ));
    }
    Ok(candidate)
}

fn is_absolute_like(path: &str) -> bool {
    if path.starts_with('/') || path.starts_with('\\') {
        return true;
    }
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn is_all_zeros(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte == b'0')
}

fn is_interpreter(token: &str) -> bool {
    matches!(
        token,
        "python" | "python3" | "bash" | "sh" | "node" | "pwsh" | "powershell"
    )
}

fn has_shell_metachar(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(
            ch,
            ';' | '|' | '&' | '`' | '$' | '(' | ')' | '<' | '>' | '\n' | '\r'
        )
    })
}

fn split_command_tokens(raw: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else if ch == '\\' && q == '"' {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            } else {
                current.push(ch);
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            c if c.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if quote.is_some() {
        return Err(format!("unclosed quote in command: `{raw}`"));
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    Ok(tokens)
}

fn normalize_rel_posix(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    replaced.strip_prefix("./").unwrap_or(&replaced).to_string()
}

/// 提取命令字符串中的主脚本路径 token（若首个 token 为解释器，则取首个非选项参数）。
fn extract_script_token(tokens: &[String]) -> Option<&str> {
    let first = tokens.first()?.as_str();
    if is_interpreter(first) {
        tokens
            .iter()
            .skip(1)
            .map(String::as_str)
            .find(|tok| !tok.starts_with('-'))
    } else {
        Some(first)
    }
}

fn check_layer1_entry(repo_root: &Path, label: &str, raw_script: &str, report: &mut VisualReport) {
    let trimmed = raw_script.trim();
    if trimmed.is_empty() {
        report
            .shell_violations
            .push(format!("{label}: empty `script` (no driver entry bound)"));
        return;
    }
    if has_shell_metachar(trimmed) {
        report.shell_violations.push(format!(
            "{label}: forbidden shell metacharacter in `script`: `{trimmed}`"
        ));
        return;
    }
    let tokens = match split_command_tokens(trimmed) {
        Ok(tokens) if !tokens.is_empty() => tokens,
        Ok(_) => {
            report
                .shell_violations
                .push(format!("{label}: empty `script` (no driver entry bound)"));
            return;
        }
        Err(err) => {
            report.shell_violations.push(format!("{label}: {err}"));
            return;
        }
    };
    let Some(script_token) = extract_script_token(&tokens) else {
        report.shell_violations.push(format!(
            "{label}: interpreter `{}` missing script path",
            tokens[0]
        ));
        return;
    };
    match validate_repo_relative_path(repo_root, script_token, label) {
        Ok(_) => {
            report
                .script_paths
                .insert(normalize_rel_posix(script_token));
        }
        Err(err) => report.shell_violations.push(err),
    }
}

fn check_layer1_scripts(repo_root: &Path, manifest: &VisualManifest, report: &mut VisualReport) {
    for (idx, scene) in manifest.scenes.iter().enumerate() {
        let id = if scene.id.is_empty() {
            format!("#{idx}")
        } else {
            scene.id.clone()
        };
        let label = format!("[[scenes]] `{id}`");
        check_layer1_entry(repo_root, &label, &scene.script, report);
    }

    let check_surface = |scope: &str, surface: &VisualSurface, report: &mut VisualReport| {
        let sid = if surface.id.is_empty() {
            "unnamed"
        } else {
            surface.id.as_str()
        };
        let surface_script = surface.script.as_deref().unwrap_or("").trim();
        if surface.states.is_empty() && surface.flows.is_empty() {
            let label = format!("{scope} `{sid}`");
            check_layer1_entry(repo_root, &label, surface_script, report);
            return;
        }
        for state in &surface.states {
            let eid = if state.id.is_empty() {
                "unnamed"
            } else {
                state.id.as_str()
            };
            let effective = if !state.script.trim().is_empty() {
                state.script.as_str()
            } else {
                surface_script
            };
            let label = format!("{scope} `{sid}` state `{eid}`");
            check_layer1_entry(repo_root, &label, effective, report);
        }
        for flow in &surface.flows {
            let eid = if flow.id.is_empty() {
                "unnamed"
            } else {
                flow.id.as_str()
            };
            let effective = if !flow.script.trim().is_empty() {
                flow.script.as_str()
            } else {
                surface_script
            };
            let label = format!("{scope} `{sid}` flow `{eid}`");
            check_layer1_entry(repo_root, &label, effective, report);
        }
    };

    for surface in &manifest.surfaces {
        check_surface("[[surfaces]]", surface, report);
    }
    for board in &manifest.boards {
        let bid = if board.id.is_empty() {
            "unnamed"
        } else {
            board.id.as_str()
        };
        let scope = format!("[[visual_boards]] `{bid}` surface");
        for surface in &board.surfaces {
            check_surface(&scope, surface, report);
        }
    }
}

fn check_layer2_coverage(repo_root: &Path, manifest: &VisualManifest, report: &mut VisualReport) {
    if let Some(raw_script) = manifest
        .coverage_check_script
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if has_shell_metachar(raw_script) {
            report.coverage_violations.push(format!(
                "coverage_check_script: forbidden shell metacharacter in `{raw_script}`"
            ));
        } else {
            match validate_repo_relative_path(repo_root, raw_script, "coverage_check_script") {
                Ok(abs_path) => {
                    run_coverage_script(repo_root, raw_script, &abs_path, report);
                }
                Err(err) => report.coverage_violations.push(err),
            }
        }
    }

    if let Some(raw_cmd) = manifest
        .coverage_check_cmd
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if has_shell_metachar(raw_cmd) {
            report.coverage_violations.push(format!(
                "coverage_check_cmd: forbidden shell metacharacter in `{raw_cmd}`"
            ));
            return;
        }
        let tokens = match split_command_tokens(raw_cmd) {
            Ok(tokens) if !tokens.is_empty() => tokens,
            Ok(_) => return,
            Err(err) => {
                report
                    .coverage_violations
                    .push(format!("coverage_check_cmd: {err}"));
                return;
            }
        };
        let Some(script_token) = extract_script_token(&tokens) else {
            report.coverage_violations.push(format!(
                "coverage_check_cmd: interpreter `{}` missing script path",
                tokens[0]
            ));
            return;
        };
        let abs_script =
            match validate_repo_relative_path(repo_root, script_token, "coverage_check_cmd") {
                Ok(path) => path,
                Err(err) => {
                    report.coverage_violations.push(err);
                    return;
                }
            };
        let mut cmd = if is_interpreter(&tokens[0]) {
            let mut command = Command::new(&tokens[0]);
            for tok in &tokens[1..] {
                command.arg(tok);
            }
            command
        } else {
            let mut command = Command::new(&abs_script);
            for tok in &tokens[1..] {
                command.arg(tok);
            }
            command
        };
        cmd.current_dir(repo_root);
        execute_coverage_command(cmd, raw_cmd, report);
    }
}

fn run_coverage_script(
    repo_root: &Path,
    raw_script: &str,
    abs_path: &Path,
    report: &mut VisualReport,
) {
    let mut cmd = if raw_script.ends_with(".py") {
        let mut command = Command::new("python3");
        command.arg(abs_path);
        command
    } else if raw_script.ends_with(".sh") {
        let mut command = Command::new("bash");
        command.arg(abs_path);
        command
    } else if raw_script.ends_with(".mjs") || raw_script.ends_with(".js") {
        let mut command = Command::new("node");
        command.arg(abs_path);
        command
    } else {
        Command::new(abs_path)
    };
    cmd.current_dir(repo_root);
    execute_coverage_command(cmd, raw_script, report);
}

fn execute_coverage_command(mut cmd: Command, label: &str, report: &mut VisualReport) {
    match cmd.output() {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            let code = output.status.code().unwrap_or(-1);
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let detail = if !stderr.is_empty() {
                stderr
            } else if !stdout.is_empty() {
                stdout
            } else {
                "no output".to_string()
            };
            report.coverage_violations.push(format!(
                "coverage reconciliation hook `{label}` exited with code {code}: {detail}"
            ));
        }
        Err(err) => {
            report.coverage_violations.push(format!(
                "failed to execute coverage reconciliation hook `{label}`: {err}"
            ));
        }
    }
}

/// 解析 `git diff --name-status --no-renames` 输出。
pub fn parse_name_status(output: &str) -> Vec<ChangedFile> {
    let mut files = Vec::new();
    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((status_str, path_str)) = line.split_once('\t') else {
            continue;
        };
        let Some(status) = status_str.trim().chars().next() else {
            continue;
        };
        let path = normalize_rel_posix(path_str);
        if !path.is_empty() {
            files.push(ChangedFile { status, path });
        }
    }
    files
}

/// 判断新增文件是否属于页面/模块源码文件（此类新增文件不可使用 `[visual-scenes-unchanged: ...]` 豁免）。
fn is_new_page_or_module(file: &ChangedFile) -> bool {
    if file.status != 'A' {
        return false;
    }
    let lower = file.path.to_ascii_lowercase();
    // 排除测试与纯文档文件。
    if lower.contains("/tests/")
        || lower.starts_with("tests/")
        || lower.ends_with("_test.rs")
        || lower.ends_with(".test.ts")
        || lower.ends_with(".test.tsx")
        || lower.ends_with(".spec.ts")
        || lower.ends_with(".spec.tsx")
        || lower.ends_with(".md")
    {
        return false;
    }
    let exts = [
        ".rs", ".tsx", ".jsx", ".ts", ".js", ".vue", ".svelte", ".qml", ".xaml", ".html", ".css",
        ".scss", ".py",
    ];
    exts.iter().any(|ext| lower.ends_with(ext))
}

/// 从 PR 正文中提取 `[visual-scenes-unchanged: <理由>]` 声明。
pub fn parse_unchanged_exemption(text: &str) -> Option<String> {
    let needle = "[visual-scenes-unchanged:";
    let lower = text.to_ascii_lowercase();
    let start = lower.find(needle)?;
    let after = &text[start + needle.len()..];
    let end = after.find(']')?;
    let reason = after[..end].trim();
    if reason.is_empty() {
        return None;
    }
    Some(reason.to_string())
}

/// 执行第 3 层 `ui_paths` 变更联动检查（纯函数，便于单元测试）。
pub fn check_layer3_ui_linkage(
    manifest: &VisualManifest,
    changed: &[ChangedFile],
    script_paths: &BTreeSet<String>,
    pr_body: &str,
    report: &mut VisualReport,
) {
    if manifest.ui_paths.is_empty() || changed.is_empty() {
        return;
    }
    let matched_ui: Vec<&ChangedFile> = changed
        .iter()
        .filter(|file| {
            manifest
                .ui_paths
                .iter()
                .any(|pattern| glob_matches(pattern, &file.path))
        })
        .collect();
    if matched_ui.is_empty() {
        return;
    }

    // 若同时修改了视觉清单本身或任一已登记采图脚本，直接通过。
    let manifest_touched = changed.iter().any(|file| file.path == MANIFEST_FILE);
    let script_touched = changed.iter().any(|file| script_paths.contains(&file.path));
    if manifest_touched || script_touched {
        return;
    }

    // 新增页面/模块文件禁止豁免。
    let added_pages: Vec<&str> = matched_ui
        .iter()
        .filter(|file| is_new_page_or_module(file))
        .map(|file| file.path.as_str())
        .collect();
    if !added_pages.is_empty() {
        report.linkage_violations.push(format!(
            "added UI page/module file(s) cannot be exempted with [visual-scenes-unchanged: ...]; update {MANIFEST_FILE} and capture script(s): {}",
            added_pages.join(", ")
        ));
        return;
    }

    if let Some(reason) = parse_unchanged_exemption(pr_body) {
        report.exemption_reason = Some(reason);
        return;
    }

    let list: Vec<&str> = matched_ui
        .iter()
        .take(10)
        .map(|file| file.path.as_str())
        .collect();
    report.linkage_violations.push(format!(
        "changed file(s) matched ui_paths without updating {MANIFEST_FILE} or capture script(s), and PR body lacks [visual-scenes-unchanged: <reason>]: {}",
        list.join(", ")
    ));
}

/// 从 PR 正文或合并后的 PR 评论文本中提取 `[skip-visual: <理由>]` 声明。
pub fn parse_skip_visual_exemption(text: &str) -> Option<String> {
    let needle = "[skip-visual:";
    let lower = text.to_ascii_lowercase();
    let start = lower.find(needle)?;
    let after = &text[start + needle.len()..];
    let end = after.find(']')?;
    let reason = after[..end].trim();
    if reason.is_empty() {
        return None;
    }
    Some(reason.to_string())
}

/// 检查文本中是否包含有效的 GitHub 原生 `user-attachments` 图片/视频链接。
///
/// 裸 Issue 引用（如 `#618`）与原型预览链接（如 `static-previews`）一律不算数。
pub fn has_user_attachments_evidence(text: &str) -> bool {
    let prefix = "https://github.com/user-attachments/";
    let mut rest = text;
    while let Some(pos) = rest.find(prefix) {
        let after = &rest[pos + prefix.len()..];
        if let Some(asset) = after.strip_prefix("assets/") {
            let id_len = asset
                .bytes()
                .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
                .count();
            if id_len > 0 {
                return true;
            }
        } else if let Some(files) = after.strip_prefix("files/") {
            let digits_len = files.bytes().take_while(u8::is_ascii_digit).count();
            if digits_len > 0 && files.as_bytes().get(digits_len) == Some(&b'/') {
                let name = &files[digits_len + 1..];
                let name_len = name
                    .bytes()
                    .take_while(|b| {
                        !b.is_ascii_whitespace()
                            && !matches!(*b, b')' | b'"' | b'\'' | b'>' | b']')
                    })
                    .count();
                if name_len > 0 {
                    return true;
                }
            }
        }
        rest = after;
    }
    false
}

/// 执行第 4 层 `ui_paths` 视觉交付证据硬门禁（纯函数，便于单元测试）。
///
/// 只要改动命中 `ui_paths`，必须存在真实 `https://github.com/user-attachments/...` 附件链接
/// 或显式 `[skip-visual: <理由>]`；仅引用旧 Issue（如 `#618`）或 HTML 原型链接会被拦截。
pub fn check_layer4_visual_evidence(
    manifest: &VisualManifest,
    changed: &[ChangedFile],
    pr_text: &str,
    report: &mut VisualReport,
) {
    if manifest.ui_paths.is_empty() || changed.is_empty() {
        return;
    }
    let matched_ui: Vec<&str> = changed
        .iter()
        .filter(|file| {
            manifest
                .ui_paths
                .iter()
                .any(|pattern| glob_matches(pattern, &file.path))
        })
        .map(|file| file.path.as_str())
        .collect();
    if matched_ui.is_empty() {
        return;
    }

    if let Some(reason) = parse_skip_visual_exemption(pr_text) {
        report.skip_visual_reason = Some(reason);
        return;
    }

    if has_user_attachments_evidence(pr_text) {
        return;
    }

    let list: Vec<&str> = matched_ui.into_iter().take(10).collect();
    report.evidence_violations.push(format!(
        "changed file(s) matched ui_paths without valid GitHub user-attachments evidence or [skip-visual: <reason>] (bare Issue or prototype links do not count): {}",
        list.join(", ")
    ));
}

/// POSIX glob 匹配（支持 `**/`、`**`、`*`、`?`）。
pub fn glob_matches(pattern: &str, path: &str) -> bool {
    let pat = normalize_rel_posix(pattern);
    let text = normalize_rel_posix(path);
    glob_match_bytes(pat.as_bytes(), text.as_bytes())
}

fn glob_match_bytes(pat: &[u8], text: &[u8]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    while pi < pat.len() {
        if pat[pi] == b'*' {
            if pi + 1 < pat.len() && pat[pi + 1] == b'*' {
                if pi + 2 < pat.len() && pat[pi + 2] == b'/' {
                    // `**/` 匹配零个或多个目录前缀。
                    let rest = &pat[pi + 3..];
                    if glob_match_bytes(rest, &text[ti..]) {
                        return true;
                    }
                    let mut scan = ti;
                    while scan < text.len() {
                        if text[scan] == b'/' && glob_match_bytes(rest, &text[scan + 1..]) {
                            return true;
                        }
                        scan += 1;
                    }
                    return false;
                }
                // `**` 匹配任意字符序列（含 `/`）。
                let rest = &pat[pi + 2..];
                for scan in ti..=text.len() {
                    if glob_match_bytes(rest, &text[scan..]) {
                        return true;
                    }
                }
                return false;
            }
            // 单个 `*` 匹配除 `/` 外的任意字符。
            let rest = &pat[pi + 1..];
            let mut scan = ti;
            loop {
                if glob_match_bytes(rest, &text[scan..]) {
                    return true;
                }
                if scan == text.len() || text[scan] == b'/' {
                    break;
                }
                scan += 1;
            }
            return false;
        }
        if ti == text.len() {
            return false;
        }
        if pat[pi] == b'?' {
            if text[ti] == b'/' {
                return false;
            }
            pi += 1;
            ti += 1;
            continue;
        }
        if pat[pi] != text[ti] {
            return false;
        }
        pi += 1;
        ti += 1;
    }
    ti == text.len()
}

// ---------- 零依赖轻量 TOML 子集解析器（支持多行数组与三级表） ----------

#[derive(Debug, Clone, PartialEq, Eq)]
enum Section {
    Root,
    Table(String),
    Scene(usize),
    Board(usize),
    BoardSurface(usize, usize),
    BoardSurfaceState(usize, usize, usize),
    BoardSurfaceFlow(usize, usize, usize),
    Surface(usize),
    SurfaceState(usize, usize),
    SurfaceFlow(usize, usize),
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            match ch {
                '\\' => escaped = true,
                '"' => in_double = false,
                _ => {}
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '#' => return &line[..idx],
                _ => {}
            }
        }
    }
    line
}

fn bracket_balance(text: &str) -> i32 {
    let mut balance = 0i32;
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for ch in text.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_double {
            match ch {
                '\\' => escaped = true,
                '"' => in_double = false,
                _ => {}
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '[' => balance += 1,
                ']' => balance -= 1,
                _ => {}
            }
        }
    }
    balance
}

fn parse_toml_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Some(body) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::with_capacity(body.len());
        let mut chars = body.chars();
        while let Some(ch) = chars.next() {
            if ch != '\\' {
                out.push(ch);
                continue;
            }
            match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                other => out.push(other),
            }
        }
        return Some(out);
    }
    if let Some(body) = trimmed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        return Some(body.to_string());
    }
    None
}

fn split_top_level(body: &str, delim: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    let mut brace_depth = 0usize;
    let mut bracket_depth = 0usize;

    for ch in body.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if in_double {
            current.push(ch);
            match ch {
                '\\' => escaped = true,
                '"' => in_double = false,
                _ => {}
            }
            continue;
        }
        if in_single {
            current.push(ch);
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_double = true;
                current.push(ch);
            }
            '\'' => {
                in_single = true;
                current.push(ch);
            }
            '{' => {
                brace_depth += 1;
                current.push(ch);
            }
            '}' => {
                brace_depth = brace_depth.saturating_sub(1);
                current.push(ch);
            }
            '[' => {
                bracket_depth += 1;
                current.push(ch);
            }
            ']' => {
                bracket_depth = bracket_depth.saturating_sub(1);
                current.push(ch);
            }
            c if c == delim && brace_depth == 0 && bracket_depth == 0 => {
                let item = current.trim();
                if !item.is_empty() {
                    parts.push(item.to_string());
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    let tail = current.trim();
    if !tail.is_empty() {
        parts.push(tail.to_string());
    }
    parts
}

fn parse_string_array(raw: &str) -> Result<Vec<String>, String> {
    let trimmed = raw.trim();
    let body = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or_else(|| format!("expected array literal, got `{trimmed}`"))?;
    let mut items = Vec::new();
    for part in split_top_level(body, ',') {
        let value = parse_toml_string(&part)
            .ok_or_else(|| format!("expected string item, got `{part}`"))?;
        items.push(value);
    }
    Ok(items)
}

fn parse_inline_entries(raw: &str) -> Result<Vec<CaptureEntry>, String> {
    let trimmed = raw.trim();
    let body = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or_else(|| format!("expected array of inline tables, got `{trimmed}`"))?;
    let mut entries = Vec::new();
    for part in split_top_level(body, ',') {
        let inner = part
            .trim()
            .strip_prefix('{')
            .and_then(|s| s.strip_suffix('}'))
            .ok_or_else(|| format!("expected inline table `{{ ... }}`, got `{part}`"))?;
        let mut entry = CaptureEntry::default();
        for kv in split_top_level(inner, ',') {
            let Some((k, v)) = kv.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            match key {
                "id" | "name" => {
                    if let Some(s) = parse_toml_string(val) {
                        entry.id = s;
                    }
                }
                "script" => {
                    entry.script = parse_toml_string(val)
                        .ok_or_else(|| format!("`script` must be a string, got `{val}`"))?;
                }
                _ => {}
            }
        }
        entries.push(entry);
    }
    Ok(entries)
}

/// 解析 `.github/visual-manifest.toml`（同时兼容旧 `[[scenes]]` 与新三级结构）。
pub fn parse_manifest(text: &str) -> Result<VisualManifest, String> {
    let mut manifest = VisualManifest::default();
    let mut section = Section::Root;
    let lines: Vec<&str> = text.lines().collect();
    let mut idx = 0usize;

    while idx < lines.len() {
        let line_no = idx + 1;
        let line = strip_toml_comment(lines[idx]).trim();
        idx += 1;
        if line.is_empty() {
            continue;
        }

        // 数组表头 `[[...]]`
        if let Some(header) = line.strip_prefix("[[").and_then(|s| s.strip_suffix("]]")) {
            match header.trim() {
                "scenes" => {
                    manifest.scenes.push(LegacyScene::default());
                    section = Section::Scene(manifest.scenes.len() - 1);
                }
                "visual_boards" => {
                    manifest.boards.push(VisualBoard::default());
                    section = Section::Board(manifest.boards.len() - 1);
                }
                "visual_boards.surfaces" => {
                    if manifest.boards.is_empty() {
                        manifest.boards.push(VisualBoard::default());
                    }
                    let bi = manifest.boards.len() - 1;
                    manifest.boards[bi].surfaces.push(VisualSurface::default());
                    let si = manifest.boards[bi].surfaces.len() - 1;
                    section = Section::BoardSurface(bi, si);
                }
                "visual_boards.surfaces.states" => {
                    if manifest.boards.is_empty() {
                        manifest.boards.push(VisualBoard::default());
                    }
                    let bi = manifest.boards.len() - 1;
                    if manifest.boards[bi].surfaces.is_empty() {
                        manifest.boards[bi].surfaces.push(VisualSurface::default());
                    }
                    let si = manifest.boards[bi].surfaces.len() - 1;
                    manifest.boards[bi].surfaces[si]
                        .states
                        .push(CaptureEntry::default());
                    let ei = manifest.boards[bi].surfaces[si].states.len() - 1;
                    section = Section::BoardSurfaceState(bi, si, ei);
                }
                "visual_boards.surfaces.flows" => {
                    if manifest.boards.is_empty() {
                        manifest.boards.push(VisualBoard::default());
                    }
                    let bi = manifest.boards.len() - 1;
                    if manifest.boards[bi].surfaces.is_empty() {
                        manifest.boards[bi].surfaces.push(VisualSurface::default());
                    }
                    let si = manifest.boards[bi].surfaces.len() - 1;
                    manifest.boards[bi].surfaces[si]
                        .flows
                        .push(CaptureEntry::default());
                    let ei = manifest.boards[bi].surfaces[si].flows.len() - 1;
                    section = Section::BoardSurfaceFlow(bi, si, ei);
                }
                "surfaces" => {
                    manifest.surfaces.push(VisualSurface::default());
                    section = Section::Surface(manifest.surfaces.len() - 1);
                }
                "surfaces.states" => {
                    if manifest.surfaces.is_empty() {
                        manifest.surfaces.push(VisualSurface::default());
                    }
                    let si = manifest.surfaces.len() - 1;
                    manifest.surfaces[si].states.push(CaptureEntry::default());
                    let ei = manifest.surfaces[si].states.len() - 1;
                    section = Section::SurfaceState(si, ei);
                }
                "surfaces.flows" => {
                    if manifest.surfaces.is_empty() {
                        manifest.surfaces.push(VisualSurface::default());
                    }
                    let si = manifest.surfaces.len() - 1;
                    manifest.surfaces[si].flows.push(CaptureEntry::default());
                    let ei = manifest.surfaces[si].flows.len() - 1;
                    section = Section::SurfaceFlow(si, ei);
                }
                other => {
                    section = Section::Table(other.to_string());
                }
            }
            continue;
        }

        // 普通表头 `[...]`
        if let Some(header) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = Section::Table(header.trim().to_string());
            continue;
        }

        let Some((raw_key, first_val)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        let mut raw_val = first_val.trim().to_string();

        // 若是未闭合的多行数组 `[` ... `]`，继续向后拼接直到括号配平。
        if raw_val.starts_with('[') && bracket_balance(&raw_val) > 0 {
            while bracket_balance(&raw_val) > 0 && idx < lines.len() {
                let next = strip_toml_comment(lines[idx]).trim();
                idx += 1;
                if !next.is_empty() {
                    raw_val.push(' ');
                    raw_val.push_str(next);
                }
            }
            if bracket_balance(&raw_val) != 0 {
                return Err(format!("line {line_no}: unclosed array for `{key}`"));
            }
        }

        match &section {
            Section::Root => match key {
                "ui_paths" => manifest.ui_paths = parse_string_array(&raw_val)?,
                "coverage_check_cmd" => {
                    manifest.coverage_check_cmd =
                        Some(parse_toml_string(&raw_val).ok_or_else(|| {
                            format!("line {line_no}: `coverage_check_cmd` must be a string")
                        })?);
                }
                "coverage_check_script" => {
                    manifest.coverage_check_script =
                        Some(parse_toml_string(&raw_val).ok_or_else(|| {
                            format!("line {line_no}: `coverage_check_script` must be a string")
                        })?);
                }
                _ => {}
            },
            Section::Table(name) => match (name.as_str(), key) {
                ("gate", "ui_paths") if manifest.ui_paths.is_empty() => {
                    manifest.ui_paths = parse_string_array(&raw_val)?;
                }
                ("capture" | "gate" | "defaults" | "coverage", "coverage_check_cmd") => {
                    manifest.coverage_check_cmd =
                        Some(parse_toml_string(&raw_val).ok_or_else(|| {
                            format!("line {line_no}: `coverage_check_cmd` must be a string")
                        })?);
                }
                ("capture" | "gate" | "defaults" | "coverage", "coverage_check_script") => {
                    manifest.coverage_check_script =
                        Some(parse_toml_string(&raw_val).ok_or_else(|| {
                            format!("line {line_no}: `coverage_check_script` must be a string")
                        })?);
                }
                _ => {}
            },
            Section::Scene(i) => match key {
                "id" => {
                    if let Some(s) = parse_toml_string(&raw_val) {
                        manifest.scenes[*i].id = s;
                    }
                }
                "script" => {
                    manifest.scenes[*i].script = parse_toml_string(&raw_val)
                        .ok_or_else(|| format!("line {line_no}: `script` must be a string"))?;
                }
                _ => {}
            },
            Section::Board(bi) => {
                if key == "id"
                    && let Some(s) = parse_toml_string(&raw_val)
                {
                    manifest.boards[*bi].id = s;
                }
            }
            Section::BoardSurface(bi, si) => {
                apply_surface_field(
                    &mut manifest.boards[*bi].surfaces[*si],
                    key,
                    &raw_val,
                    line_no,
                )?;
            }
            Section::BoardSurfaceState(bi, si, ei) => {
                apply_entry_field(
                    &mut manifest.boards[*bi].surfaces[*si].states[*ei],
                    key,
                    &raw_val,
                    line_no,
                )?;
            }
            Section::BoardSurfaceFlow(bi, si, ei) => {
                apply_entry_field(
                    &mut manifest.boards[*bi].surfaces[*si].flows[*ei],
                    key,
                    &raw_val,
                    line_no,
                )?;
            }
            Section::Surface(si) => {
                apply_surface_field(&mut manifest.surfaces[*si], key, &raw_val, line_no)?;
            }
            Section::SurfaceState(si, ei) => {
                apply_entry_field(
                    &mut manifest.surfaces[*si].states[*ei],
                    key,
                    &raw_val,
                    line_no,
                )?;
            }
            Section::SurfaceFlow(si, ei) => {
                apply_entry_field(
                    &mut manifest.surfaces[*si].flows[*ei],
                    key,
                    &raw_val,
                    line_no,
                )?;
            }
        }
    }

    Ok(manifest)
}

fn apply_surface_field(
    surface: &mut VisualSurface,
    key: &str,
    raw_val: &str,
    line_no: usize,
) -> Result<(), String> {
    match key {
        "id" => {
            if let Some(s) = parse_toml_string(raw_val) {
                surface.id = s;
            }
        }
        "script" => {
            surface.script = Some(
                parse_toml_string(raw_val)
                    .ok_or_else(|| format!("line {line_no}: `script` must be a string"))?,
            );
        }
        "states" => {
            surface.states.extend(parse_inline_entries(raw_val)?);
        }
        "flows" => {
            surface.flows.extend(parse_inline_entries(raw_val)?);
        }
        _ => {}
    }
    Ok(())
}

fn apply_entry_field(
    entry: &mut CaptureEntry,
    key: &str,
    raw_val: &str,
    line_no: usize,
) -> Result<(), String> {
    match key {
        "id" | "name" => {
            if let Some(s) = parse_toml_string(raw_val) {
                entry.id = s;
            }
        }
        "script" => {
            entry.script = parse_toml_string(raw_val)
                .ok_or_else(|| format!("line {line_no}: `script` must be a string"))?;
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!(
                "pengj-gate-visual-{tag}-{}-{stamp}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn write(&self, rel: &str, content: &str) {
            let full = self.0.join(rel);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).expect("create parent dir");
            }
            std::fs::write(full, content).expect("write file");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn skips_silently_when_manifest_missing_or_disabled() {
        let dir = TempDir::new("skip");
        let cfg = Config::default();
        let report = evaluate_in(dir.path(), &cfg, &CheckOptions::default()).unwrap();
        assert!(report.skipped);
        assert!(!report.has_failures());

        dir.write(MANIFEST_FILE, "[[scenes]]\nid = \"empty\"\nscript = \"\"\n");
        let disabled = crate::config::parse("[project]\ndisabled = [\"visual\"]\n").unwrap();
        let report2 = evaluate_in(dir.path(), &disabled, &CheckOptions::default()).unwrap();
        assert!(report2.skipped);
    }

    #[test]
    fn layer1_rejects_empty_legacy_scene_script_and_missing_file() {
        let dir = TempDir::new("layer1-legacy");
        dir.write(
            MANIFEST_FILE,
            r#"
ui_paths = [
  "src/ui/**",
]

[[scenes]]
id = "empty-scene"
script = ""

[[scenes]]
id = "missing-scene"
script = "scripts/does_not_exist.py"
"#,
        );
        let report = evaluate_in(dir.path(), &Config::default(), &CheckOptions::default()).unwrap();
        assert_eq!(report.shell_violations.len(), 2);
        assert!(report.shell_violations[0].contains("empty-scene"));
        assert!(report.shell_violations[1].contains("missing-scene"));
    }

    #[test]
    fn layer1_supports_three_level_boards_surfaces_states_and_flows() {
        let dir = TempDir::new("layer1-three-level");
        dir.write("scripts/cap_home.py", "print('ok')\n");
        dir.write("scripts/flow_nav.sh", "exit 0\n");
        dir.write(
            MANIFEST_FILE,
            r#"
ui_paths = ["src/ui/**"]

[[visual_boards]]
id = "core"

[[visual_boards.surfaces]]
id = "home"
states = [
  { id = "default", script = "scripts/cap_home.py" },
  { id = "empty", script = "" },
]
flows = [
  { id = "nav", script = "bash scripts/flow_nav.sh" },
]
"#,
        );
        let report = evaluate_in(dir.path(), &Config::default(), &CheckOptions::default()).unwrap();
        assert_eq!(report.shell_violations.len(), 1);
        assert!(report.shell_violations[0].contains("state `empty`"));
        assert!(report.script_paths.contains("scripts/cap_home.py"));
        assert!(report.script_paths.contains("scripts/flow_nav.sh"));
    }

    #[test]
    fn layer1_surface_with_default_script_allows_state_inheritance() {
        let dir = TempDir::new("layer1-inherit");
        dir.write("scripts/driver.py", "print('ok')\n");
        dir.write(
            MANIFEST_FILE,
            r#"
[[surfaces]]
id = "settings"
script = "python3 scripts/driver.py"

[[surfaces.states]]
id = "default"

[[surfaces.flows]]
id = "toggle"
"#,
        );
        let report = evaluate_in(dir.path(), &Config::default(), &CheckOptions::default()).unwrap();
        assert!(!report.has_failures());
    }

    #[test]
    fn layer2_blocks_absolute_traversal_and_symlink_escape() {
        let dir = TempDir::new("layer2-escape");
        let outside = TempDir::new("layer2-outside");
        outside.write("evil.sh", "exit 0\n");

        // 绝对路径
        let err_abs =
            validate_repo_relative_path(dir.path(), "/etc/passwd", "coverage_check_script")
                .unwrap_err();
        assert!(err_abs.contains("absolute"));

        // 路径穿越
        let err_dotdot =
            validate_repo_relative_path(dir.path(), "../outside/evil.sh", "coverage_check_script")
                .unwrap_err();
        assert!(err_dotdot.contains(".."));

        // 符号链接逃逸
        #[cfg(unix)]
        {
            std::fs::create_dir_all(dir.path().join("scripts")).unwrap();
            std::os::unix::fs::symlink(
                outside.path().join("evil.sh"),
                dir.path().join("scripts/link.sh"),
            )
            .unwrap();
            let err_link =
                validate_repo_relative_path(dir.path(), "scripts/link.sh", "coverage_check_script")
                    .unwrap_err();
            assert!(err_link.contains("symlink"));
        }
    }

    #[test]
    fn layer2_runs_safe_coverage_script_and_blocks_nonzero() {
        let dir = TempDir::new("layer2-run");
        dir.write("scripts/ok.sh", "#!/usr/bin/env bash\nexit 0\n");
        dir.write(
            "scripts/fail.sh",
            "#!/usr/bin/env bash\necho 'missing page foo' >&2\nexit 2\n",
        );
        dir.write(MANIFEST_FILE, "coverage_check_script = \"scripts/ok.sh\"\n");
        let ok_report =
            evaluate_in(dir.path(), &Config::default(), &CheckOptions::default()).unwrap();
        assert!(!ok_report.has_failures());

        dir.write(
            MANIFEST_FILE,
            "coverage_check_cmd = \"bash scripts/fail.sh\"\n",
        );
        let fail_report =
            evaluate_in(dir.path(), &Config::default(), &CheckOptions::default()).unwrap();
        assert_eq!(fail_report.coverage_violations.len(), 1);
        assert!(fail_report.coverage_violations[0].contains("missing page foo"));
    }

    #[test]
    fn layer2_reads_capture_table_coverage_check_cmd() {
        let dir = TempDir::new("layer2-capture-table");
        dir.write("scripts/ok.sh", "#!/usr/bin/env bash\nexit 0\n");
        dir.write(
            "scripts/fail.sh",
            "#!/usr/bin/env bash\necho 'uncovered surface bar' >&2\nexit 1\n",
        );

        dir.write(
            MANIFEST_FILE,
            "[capture]\ncoverage_check_cmd = \"bash scripts/ok.sh\"\n",
        );
        let ok_report =
            evaluate_in(dir.path(), &Config::default(), &CheckOptions::default()).unwrap();
        assert!(!ok_report.has_failures());

        dir.write(
            MANIFEST_FILE,
            "[capture]\ncoverage_check_cmd = \"bash scripts/fail.sh\"\n",
        );
        let fail_report =
            evaluate_in(dir.path(), &Config::default(), &CheckOptions::default()).unwrap();
        assert_eq!(fail_report.coverage_violations.len(), 1);
        assert!(fail_report.coverage_violations[0].contains("uncovered surface bar"));
    }

    #[test]
    fn layer3_ui_paths_linkage_exemption_and_new_page_blocking() {
        let manifest = parse_manifest(
            r#"
ui_paths = ["src/ui/**", "crates/*-ui/**"]
"#,
        )
        .unwrap();
        let scripts: BTreeSet<String> = ["scripts/cap.py".to_string()].into_iter().collect();

        // 修改了 UI 但未改清单/脚本、也无豁免 -> 阻断
        let modified_ui = vec![ChangedFile {
            status: 'M',
            path: "src/ui/button.rs".to_string(),
        }];
        let mut r1 = VisualReport::default();
        check_layer3_ui_linkage(&manifest, &modified_ui, &scripts, "", &mut r1);
        assert_eq!(r1.linkage_violations.len(), 1);

        // 带 [visual-scenes-unchanged: ...] 豁免 -> 通过
        let mut r2 = VisualReport::default();
        check_layer3_ui_linkage(
            &manifest,
            &modified_ui,
            &scripts,
            "pure refactor [visual-scenes-unchanged: layout unchanged]",
            &mut r2,
        );
        assert!(!r2.has_failures());
        assert_eq!(r2.exemption_reason.as_deref(), Some("layout unchanged"));

        // 同步修改了采图脚本 -> 通过
        let with_script = vec![
            ChangedFile {
                status: 'M',
                path: "src/ui/button.rs".to_string(),
            },
            ChangedFile {
                status: 'M',
                path: "scripts/cap.py".to_string(),
            },
        ];
        let mut r3 = VisualReport::default();
        check_layer3_ui_linkage(&manifest, &with_script, &scripts, "", &mut r3);
        assert!(!r3.has_failures());

        // 新增页面/模块文件即使带豁免 -> 依然阻断
        let added_page = vec![ChangedFile {
            status: 'A',
            path: "crates/app-ui/src/pages/export.rs".to_string(),
        }];
        let mut r4 = VisualReport::default();
        check_layer3_ui_linkage(
            &manifest,
            &added_page,
            &scripts,
            "[visual-scenes-unchanged: try to skip]",
            &mut r4,
        );
        assert_eq!(r4.linkage_violations.len(), 1);
        assert!(r4.linkage_violations[0].contains("cannot be exempted"));
    }

    #[test]
    fn glob_matcher_handles_double_star_and_single_star() {
        assert!(glob_matches("src/ui/**", "src/ui/a/b.rs"));
        assert!(glob_matches("crates/*-ui/**", "crates/app-ui/src/main.rs"));
        assert!(!glob_matches("crates/*-ui/**", "crates/core/src/lib.rs"));
        assert!(glob_matches("**/button.rs", "button.rs"));
        assert!(glob_matches("**/button.rs", "a/b/button.rs"));
    }

    #[test]
    fn layer4_blocks_pr633_style_ui_pr_without_user_attachments() {
        let manifest = parse_manifest(
            r#"
ui_paths = ["launcher/src/ui/**"]
"#,
        )
        .unwrap();
        let pr633_files = vec![
            ChangedFile {
                status: 'M',
                path: "launcher/src/ui/全局壳层/mod.rs".to_string(),
            },
            ChangedFile {
                status: 'A',
                path: "launcher/src/ui/全局壳层/页面骨架原语.rs".to_string(),
            },
        ];

        // 回放 PR #633 正文：仅引用 #618 / #632 与原型链接，0 张 user-attachments、无 [skip-visual: ...] -> 必须拦截
        let pr633_body = r#"
### 4. 原型、QA 验收与异步框架缺口说明
- 原型截图与控件映射参考：#618
- Parity QA 实机与语义一致性验收报告：#632
- 在线原型预览：https://pengjiaxusz.github.io/static-previews/p/20261223-abcdef123456/index.html
- 参考链接：https://github.com/ChahuProject/chahu-render-debugger/issues/618
"#;
        let mut r_blocked = VisualReport::default();
        check_layer4_visual_evidence(&manifest, &pr633_files, pr633_body, &mut r_blocked);
        assert!(r_blocked.has_failures());
        assert_eq!(r_blocked.evidence_violations.len(), 1);
        assert!(r_blocked.evidence_violations[0].contains("user-attachments"));

        // 空 [skip-visual: ] 不得放行
        let mut r_empty_skip = VisualReport::default();
        check_layer4_visual_evidence(&manifest, &pr633_files, "[skip-visual:   ]", &mut r_empty_skip);
        assert!(r_empty_skip.has_failures());

        // 有效 [skip-visual: <理由>] -> 放行
        let mut r_skip = VisualReport::default();
        check_layer4_visual_evidence(
            &manifest,
            &pr633_files,
            "[skip-visual: pure refactor without pixel change]",
            &mut r_skip,
        );
        assert!(!r_skip.has_failures());
        assert_eq!(
            r_skip.skip_visual_reason.as_deref(),
            Some("pure refactor without pixel change")
        );

        // 有效 user-attachments/assets/<id> 链接 -> 放行
        let mut r_asset = VisualReport::default();
        check_layer4_visual_evidence(
            &manifest,
            &pr633_files,
            "![shell](https://github.com/user-attachments/assets/abc123-def456-7890)",
            &mut r_asset,
        );
        assert!(!r_asset.has_failures());

        // 有效 user-attachments/files/<id>/<name> 链接 -> 放行
        let mut r_file = VisualReport::default();
        check_layer4_visual_evidence(
            &manifest,
            &pr633_files,
            "https://github.com/user-attachments/files/1234567/shell.webp",
            &mut r_file,
        );
        assert!(!r_file.has_failures());

        // 无效 user-attachments 前缀（无 ID）-> 拦截
        let mut r_bad_url = VisualReport::default();
        check_layer4_visual_evidence(
            &manifest,
            &pr633_files,
            "https://github.com/user-attachments/assets/",
            &mut r_bad_url,
        );
        assert!(r_bad_url.has_failures());

        // 未命中 ui_paths 的纯文档改动 -> 放行
        let doc_only = vec![ChangedFile {
            status: 'M',
            path: "docs/README.md".to_string(),
        }];
        let mut r_doc = VisualReport::default();
        check_layer4_visual_evidence(&manifest, &doc_only, "", &mut r_doc);
        assert!(!r_doc.has_failures());
    }
}
