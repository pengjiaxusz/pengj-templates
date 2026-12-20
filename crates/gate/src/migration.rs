//! 跨仓依赖迁移文档与下游水位线双端门禁（纯 Rust，零第三方依赖）。
//!
//! 覆盖两条独立但互补的规则：
//! 1. **上游必写迁移文档**：当 `.pengj-templates/gate.toml` 配置了 `[migration]`
//!    的 `watch_paths` 且本次变更命中监控路径时，强制要求同步新增/修改 `doc_dir`
//!    下的迁移账本条目（`*.md`），或在提交说明 / PR 正文中显式携带
//!    `[skip-migration: <具体理由>]`。未配置 `watch_paths` 时零侵入跳过。
//! 2. **下游水位线同步推进**：当仓库存在 `.pengj-templates/migrations.toml` 且本次
//!    变更修改了已登记的 `submodule`、`cargo-git` 或 `release-pin` 依赖引用时，
//!    强制要求同步推进对应上游的 `last_migrated_ref`。无配置文件时零侵入跳过。

use std::collections::BTreeSet;
use std::path::Path;

use crate::config::Config;
use crate::git;
use crate::prepush::PushRef;

/// 默认上游迁移账本目录。
pub const DEFAULT_DOC_DIR: &str = "docs/migrations";

/// 下游迁移水位线配置文件相对路径。
pub const WATERMARK_FILE: &str = ".pengj-templates/migrations.toml";

/// CI / 外部调用传入 PR 正文的环境变量名（主名称）。
pub const PR_BODY_ENV: &str = "PENGJ_GATE_PR_BODY";

/// CI 兼容传入 PR 正文的回退环境变量名。
pub const FALLBACK_PR_BODY_ENV: &str = "PR_BODY";

/// CI 传入比较基线提交的环境变量名。
pub const GATE_BASE_ENV: &str = "GATE_BASE";

/// 尝试作为默认基线的候选分支引用，与 `commit` 模块保持一致。
const BASE_CANDIDATES: [&str; 5] = ["origin/HEAD", "origin/main", "origin/master", "main", "master"];

/// 迁移门禁检查参数。
#[derive(Debug, Clone, Default)]
pub struct CheckOptions {
    /// 比较基线提交（省略时按环境变量或默认分支自动探测）。
    pub base: Option<String>,
    /// 目标提交（省略时默认 `HEAD`）。
    pub head: Option<String>,
    /// 可选 PR 正文，用于检测 `[skip-migration: <具体理由>]` 豁免标记。
    pub pr_body: Option<String>,
}

/// 下游依赖接入类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamKind {
    Submodule,
    CargoGit,
    ReleasePin,
}

impl UpstreamKind {
    /// 解析 `migrations.toml` 中的 `kind` 字段。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "submodule" => Some(Self::Submodule),
            "cargo-git" => Some(Self::CargoGit),
            "release-pin" => Some(Self::ReleasePin),
            _ => None,
        }
    }

    /// 返回标准字符串表示。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Submodule => "submodule",
            Self::CargoGit => "cargo-git",
            Self::ReleasePin => "release-pin",
        }
    }
}

/// 迁移目录中排除校验与计数判断的辅助文档文件名。
const IGNORED_DOC_FILENAMES: [&str; 3] = ["README.md", "TEMPLATE.md", "INDEX.md"];

/// 允许的迁移文档 `kind` 封闭枚举值。
const VALID_MIGRATION_KINDS: [&str; 3] = ["breaking", "new-system", "deprecation"];

/// `.pengj-templates/migrations.toml` 中的单个 `[[upstream]]` 记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpstreamEntry {
    pub name: String,
    pub repo: String,
    pub kind: UpstreamKind,
    pub path: Option<String>,
    pub manifest_path: Option<String>,
    pub pattern: Option<String>,
    pub last_migrated_ref: String,
    pub applied_ids: Vec<String>,
    pub dismissed_ids: Vec<String>,
}

/// 依赖已变更但未同步推进 `last_migrated_ref` 的上游告警条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleUpstream {
    pub name: String,
    pub repo: String,
    pub kind: UpstreamKind,
    pub locator: String,
    pub old_ref: Option<String>,
    pub new_ref: Option<String>,
    pub last_migrated_ref: String,
}

/// 校验失败的上游迁移文档记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidMigrationDoc {
    pub path: String,
    pub errors: Vec<String>,
}

/// 下游 `applied_ids` 与 `dismissed_ids` 存在重叠 ID 的冲突记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlappingIds {
    pub name: String,
    pub repo: String,
    pub ids: Vec<String>,
}

/// 迁移门禁结构化检查结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MigrationReport {
    /// 是否跳过检查（未配置、已禁用或无有效比较范围）。
    pub skipped: bool,
    /// 检查范围说明（如 `<base>..<head>`）。
    pub range: String,
    /// 上游账本目录。
    pub doc_dir: String,
    /// 若上游通过 `[skip-migration: <理由>]` 豁免，记录其理由。
    pub upstream_exempt_reason: Option<String>,
    /// 命中上游监控路径但缺少迁移文档且无豁免的文件列表。
    pub upstream_missing_files: Vec<String>,
    /// 本次新增/修改但不符合命名或 Frontmatter 契约的上游迁移文档。
    pub upstream_invalid_docs: Vec<InvalidMigrationDoc>,
    /// 依赖引用已变动但未同步推进 `last_migrated_ref` 的下游上游列表。
    pub downstream_stale_upstreams: Vec<StaleUpstream>,
    /// `applied_ids` 与 `dismissed_ids` 存在交集的下游上游列表。
    pub downstream_overlapping_ids: Vec<OverlappingIds>,
}

impl MigrationReport {
    /// 是否存在任何门禁违规。
    pub fn has_violations(&self) -> bool {
        !self.upstream_missing_files.is_empty()
            || !self.upstream_invalid_docs.is_empty()
            || !self.downstream_stale_upstreams.is_empty()
            || !self.downstream_overlapping_ids.is_empty()
    }
}

/// 从任意文本（PR 正文或提交说明）中提取合法的 `[skip-migration: <具体理由>]`。
///
/// 大小写不敏感匹配标记前缀，但理由去除首尾空白后必须非空，空理由一律拒绝。
pub fn extract_skip_reason(text: &str) -> Option<String> {
    const PREFIX: &str = "[skip-migration:";
    let lower = text.to_ascii_lowercase();
    let mut offset = 0usize;
    while let Some(pos) = lower[offset..].find(PREFIX) {
        let start = offset + pos + PREFIX.len();
        let Some(end_rel) = text[start..].find(']') else {
            break;
        };
        let candidate = text[start..start + end_rel].trim();
        if !candidate.is_empty() {
            return Some(candidate.to_string());
        }
        offset = start + end_rel + 1;
    }
    None
}

/// 规范化相对路径：统一斜杠为 `/`，去掉前导 `./`。
fn normalize_path(raw: &str) -> String {
    let replaced = raw.replace('\\', "/");
    let mut s = replaced.trim();
    while let Some(rest) = s.strip_prefix("./") {
        s = rest;
    }
    s.to_string()
}

/// 纯 Rust glob 路径匹配器（支持 `**/`、`**`、`*`、`?`）。
///
/// 采用二维动态规划避免回溯爆炸，语义与服务端工作流保持一致：
/// - `**/` 匹配零个或多个路径段；
/// - `**` 匹配任意字符（含 `/`）；
/// - `*` 匹配单个路径段内任意字符（不含 `/`）；
/// - `?` 匹配除 `/` 外的单个字符；
/// - 末尾为 `/` 的模式等价于追加 `**`。
pub fn glob_matches(pattern: &str, path: &str) -> bool {
    let mut pat_str = normalize_path(pattern);
    if pat_str.ends_with('/') {
        pat_str.push_str("**");
    }
    let path_str = normalize_path(path);
    if pat_str.is_empty() {
        return false;
    }

    let p: Vec<char> = pat_str.chars().collect();
    let s: Vec<char> = path_str.chars().collect();
    let m = p.len();
    let n = s.len();

    let mut dp = vec![vec![false; n + 1]; m + 1];
    dp[m][n] = true;

    for i in (0..m).rev() {
        let is_double_star_slash = i + 2 < m && p[i] == '*' && p[i + 1] == '*' && p[i + 2] == '/';
        let is_double_star = !is_double_star_slash && i + 1 < m && p[i] == '*' && p[i + 1] == '*';

        for j in (0..=n).rev() {
            if is_double_star_slash {
                // 零段匹配，或消耗至下一个 `/` 后继续在当前 `**/` 处匹配。
                let zero_seg = dp[i + 3][j];
                let one_or_more = if j < n {
                    s[j..]
                        .iter()
                        .position(|&ch| ch == '/')
                        .map(|slash_offset| dp[i][j + slash_offset + 1])
                        .unwrap_or(false)
                } else {
                    false
                };
                dp[i][j] = zero_seg || one_or_more;
            } else if is_double_star {
                dp[i][j] = dp[i + 2][j] || (j < n && dp[i][j + 1]);
            } else if p[i] == '*' {
                dp[i][j] = dp[i + 1][j] || (j < n && s[j] != '/' && dp[i][j + 1]);
            } else if p[i] == '?' {
                dp[i][j] = j < n && s[j] != '/' && dp[i + 1][j + 1];
            } else {
                dp[i][j] = j < n && s[j] == p[i] && dp[i + 1][j + 1];
            }
        }
    }

    dp[0][0]
}

/// 剥离 TOML 行内注释（保留双引号/单引号字符串内部的 `#`）。
fn strip_toml_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '#' if !in_double && !in_single => return &line[..idx],
            _ => {}
        }
    }
    line
}

/// 解析 TOML 双引号或单引号字符串字面量。
fn parse_toml_string(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if let Some(body) = trimmed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        return Some(body.to_string());
    }
    let body = trimmed.strip_prefix('"')?.strip_suffix('"')?;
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
    Some(out)
}

/// 统计一行（已去注释）中引号外的方括号深度变化，用于跳过多行数组字段。
fn bracket_delta(line: &str) -> i32 {
    let mut delta = 0i32;
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '"' if !in_single => in_double = !in_double,
            '\'' if !in_double => in_single = !in_single,
            '[' if !in_double && !in_single => delta += 1,
            ']' if !in_double && !in_single => delta -= 1,
            _ => {}
        }
    }
    delta
}

#[derive(Default)]
struct RawUpstream {
    name: Option<String>,
    repo: Option<String>,
    kind: Option<String>,
    path: Option<String>,
    manifest_path: Option<String>,
    pattern: Option<String>,
    last_migrated_ref: Option<String>,
    applied_ids: Vec<String>,
    dismissed_ids: Vec<String>,
    header_line: usize,
}

impl RawUpstream {
    fn into_entry(self) -> Result<UpstreamEntry, String> {
        let line = self.header_line;
        let name = self
            .name
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("{WATERMARK_FILE}: line {line}: [[upstream]] missing `name`"))?;
        let repo = self.repo.filter(|s| !s.trim().is_empty()).ok_or_else(|| {
            format!("{WATERMARK_FILE}: line {line}: [[upstream]] `{name}` missing `repo`")
        })?;
        let kind_raw = self.kind.ok_or_else(|| {
            format!("{WATERMARK_FILE}: line {line}: [[upstream]] `{name}` missing `kind`")
        })?;
        let kind = UpstreamKind::parse(&kind_raw).ok_or_else(|| {
            format!(
                "{WATERMARK_FILE}: line {line}: [[upstream]] `{name}` has invalid kind `{kind_raw}` (expected submodule | cargo-git | release-pin)"
            )
        })?;
        Ok(UpstreamEntry {
            name: name.trim().to_string(),
            repo: repo.trim().to_string(),
            kind,
            path: self
                .path
                .map(|s| normalize_path(&s))
                .filter(|s| !s.is_empty()),
            manifest_path: self
                .manifest_path
                .map(|s| normalize_path(&s))
                .filter(|s| !s.is_empty()),
            pattern: self
                .pattern
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            last_migrated_ref: self
                .last_migrated_ref
                .map(|s| s.trim().to_string())
                .unwrap_or_default(),
            applied_ids: normalize_id_vec(self.applied_ids),
            dismissed_ids: normalize_id_vec(self.dismissed_ids),
        })
    }
}

/// 去空白、保序去重 ID 列表。
fn normalize_id_vec(ids: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for raw in ids {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

/// 计算 `applied_ids` 与 `dismissed_ids` 的排序交集。
pub fn overlapping_ids(applied_ids: &[String], dismissed_ids: &[String]) -> Vec<String> {
    let applied: BTreeSet<&str> = applied_ids
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let dismissed: BTreeSet<&str> = dismissed_ids
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    applied
        .intersection(&dismissed)
        .map(|s| (*s).to_string())
        .collect()
}

/// 解析 TOML 字符串数组字面量 `[ "a", "b", ]`（允许跨行注释已剥离后的拼接文本）。
fn parse_toml_string_array(raw: &str) -> Result<Vec<String>, String> {
    let trimmed = raw.trim();
    let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
        return Err("expected a TOML array".to_string());
    };
    let inner = inner.trim();
    if inner.is_empty() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    let mut current = String::new();
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for ch in inner.chars() {
        if escaped {
            escaped = false;
            current.push(ch);
            continue;
        }
        match ch {
            '\\' if in_double => {
                escaped = true;
                current.push(ch);
            }
            '"' if !in_single => {
                in_double = !in_double;
                current.push(ch);
            }
            '\'' if !in_double => {
                in_single = !in_single;
                current.push(ch);
            }
            ',' if !in_double && !in_single => {
                let elem = current.trim();
                if !elem.is_empty() {
                    let parsed = parse_toml_string(elem)
                        .ok_or_else(|| format!("array element must be a quoted string: `{elem}`"))?;
                    items.push(parsed);
                }
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    let tail = current.trim();
    if !tail.is_empty() {
        let parsed = parse_toml_string(tail)
            .ok_or_else(|| format!("array element must be a quoted string: `{tail}`"))?;
        items.push(parsed);
    }
    Ok(items)
}

/// 解析 `.pengj-templates/migrations.toml` 中的全部 `[[upstream]]` 表项。
///
/// 仅依赖标准库，解析 `applied_ids`、`dismissed_ids`（兼容单行与多行数组）并跳过未知数组字段。
pub fn parse_migrations_toml(text: &str) -> Result<Vec<UpstreamEntry>, String> {
    let mut entries = Vec::new();
    let mut current: Option<RawUpstream> = None;
    let mut in_upstream = false;
    let mut array_depth = 0i32;
    let mut pending_array_key: Option<(String, usize)> = None;
    let mut pending_array_buf = String::new();

    for (idx, raw_line) in text.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if array_depth > 0 {
            array_depth = (array_depth + bracket_delta(line)).max(0);
            if pending_array_key.is_some() {
                pending_array_buf.push(' ');
                pending_array_buf.push_str(line);
                if array_depth == 0
                    && let Some((key, start_line)) = pending_array_key.take()
                {
                    let parsed = parse_toml_string_array(&pending_array_buf).map_err(|err| {
                        format!("{WATERMARK_FILE}: line {start_line}: invalid `{key}`: {err}")
                    })?;
                    pending_array_buf.clear();
                    if let Some(entry) = current.as_mut() {
                        match key.as_str() {
                            "applied_ids" => entry.applied_ids = parsed,
                            "dismissed_ids" => entry.dismissed_ids = parsed,
                            _ => {}
                        }
                    }
                }
            }
            continue;
        }
        if line == "[[upstream]]" {
            if let Some(prev) = current.take() {
                entries.push(prev.into_entry()?);
            }
            current = Some(RawUpstream {
                header_line: line_no,
                ..RawUpstream::default()
            });
            in_upstream = true;
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            if let Some(prev) = current.take() {
                entries.push(prev.into_entry()?);
            }
            in_upstream = false;
            continue;
        }
        if !in_upstream {
            continue;
        }
        let Some((key_raw, val_raw)) = line.split_once('=') else {
            continue;
        };
        let key = key_raw.trim();
        let val = val_raw.trim();
        if val.starts_with('[') {
            let delta = bracket_delta(val).max(0);
            if key == "applied_ids" || key == "dismissed_ids" {
                if delta == 0 {
                    let parsed = parse_toml_string_array(val).map_err(|err| {
                        format!("{WATERMARK_FILE}: line {line_no}: invalid `{key}`: {err}")
                    })?;
                    if let Some(entry) = current.as_mut() {
                        match key {
                            "applied_ids" => entry.applied_ids = parsed,
                            "dismissed_ids" => entry.dismissed_ids = parsed,
                            _ => {}
                        }
                    }
                } else {
                    array_depth = delta;
                    pending_array_key = Some((key.to_string(), line_no));
                    pending_array_buf = val.to_string();
                }
            } else {
                array_depth = delta;
            }
            continue;
        }
        let Some(entry) = current.as_mut() else {
            continue;
        };
        match key {
            "name" | "repo" | "kind" | "path" | "manifest_path" | "pattern"
            | "last_migrated_ref" => {
                let parsed = parse_toml_string(val).ok_or_else(|| {
                    format!("{WATERMARK_FILE}: line {line_no}: `{key}` must be a quoted string")
                })?;
                match key {
                    "name" => entry.name = Some(parsed),
                    "repo" => entry.repo = Some(parsed),
                    "kind" => entry.kind = Some(parsed),
                    "path" => entry.path = Some(parsed),
                    "manifest_path" => entry.manifest_path = Some(parsed),
                    "pattern" => entry.pattern = Some(parsed),
                    "last_migrated_ref" => entry.last_migrated_ref = Some(parsed),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    if let Some((key, start_line)) = pending_array_key {
        return Err(format!(
            "{WATERMARK_FILE}: line {start_line}: unclosed array `{key}`"
        ));
    }

    if let Some(last) = current.take() {
        entries.push(last.into_entry()?);
    }

    Ok(entries)
}

/// 判断给定相对路径是否为 `doc_dir` 下的有效迁移文档（排除 README/TEMPLATE/INDEX）。
pub fn is_migration_doc_path(file: &str, doc_prefix: &str) -> bool {
    let norm = normalize_path(file);
    if !norm.starts_with(doc_prefix) {
        return false;
    }
    let name = Path::new(&norm)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&norm);
    name.ends_with(".md") && !IGNORED_DOC_FILENAMES.contains(&name)
}

/// 判断文件名是否符合 `YYYY-MM-DD-<lowercase-slug>.md`。
pub fn is_valid_migration_filename(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".md") else {
        return false;
    };
    let bytes = stem.as_bytes();
    // 最短形如 `2026-12-20-a`（12 字节）
    if bytes.len() < 12 {
        return false;
    }
    let is_date = bytes[0..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == b'-'
        && bytes[8..10].iter().all(u8::is_ascii_digit)
        && bytes[10] == b'-';
    if !is_date {
        return false;
    }
    let slug = &bytes[11..];
    if slug.is_empty() || !matches!(slug[0], b'a'..=b'z' | b'0'..=b'9') {
        return false;
    }
    slug.iter()
        .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FrontmatterValue {
    Scalar(String),
    List(Vec<String>),
}

fn unquote_yaml(raw: &str) -> String {
    let s = raw.trim();
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        return s[1..s.len() - 1].to_string();
    }
    s.to_string()
}

fn parse_yaml_inline_list(raw: &str) -> Vec<String> {
    let inner = raw
        .trim()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or("")
        .trim();
    if inner.is_empty() {
        return Vec::new();
    }
    let mut items = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in inner.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            cur.push(ch);
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            cur.push(ch);
        } else if ch == ',' {
            let trimmed = cur.trim();
            if !trimmed.is_empty() {
                items.push(unquote_yaml(trimmed));
            }
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    let tail = cur.trim();
    if !tail.is_empty() {
        items.push(unquote_yaml(tail));
    }
    items
}

/// 拆分 YAML 键值行（仅支持顶层 `key: value`）。
fn split_yaml_kv(line: &str) -> Option<(&str, &str)> {
    if line.starts_with(' ') || line.starts_with('\t') {
        return None;
    }
    let (k, v) = line.split_once(':')?;
    let key = k.trim();
    if key.is_empty()
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return None;
    }
    Some((key, v.trim()))
}

/// 纯 Rust 解析 Markdown 开头的 `---` YAML Frontmatter 块。
fn parse_yaml_frontmatter(markdown: &str) -> Option<Vec<(String, FrontmatterValue)>> {
    let normalized = markdown.replace("\r\n", "\n");
    let rest = normalized.strip_prefix("---\n")?;
    let end_idx = rest.find("\n---")?;
    let after_end = &rest[end_idx + 4..];
    if !after_end.is_empty() && !after_end.starts_with('\n') {
        return None;
    }
    let block = &rest[..end_idx];
    let lines: Vec<&str> = block.lines().collect();
    let mut fields = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            i += 1;
            continue;
        }
        let Some((key, val)) = split_yaml_kv(line) else {
            i += 1;
            continue;
        };

        if matches!(val, "|" | ">" | "|-" | ">-") {
            let fold = val.starts_with('>');
            let mut block_lines = Vec::new();
            let mut base_indent: Option<usize> = None;
            i += 1;
            while i < lines.len() {
                let next = lines[i];
                if next.trim().is_empty() {
                    block_lines.push(String::new());
                    i += 1;
                    continue;
                }
                let indent = next.chars().take_while(|c| c.is_whitespace()).count();
                if indent == 0 {
                    break;
                }
                let base = *base_indent.get_or_insert(indent);
                let skip = indent.min(base);
                block_lines.push(next.chars().skip(skip).collect());
                i += 1;
            }
            let scalar = if fold {
                block_lines
                    .join(" ")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                block_lines.join("\n").trim().to_string()
            };
            fields.push((key.to_string(), FrontmatterValue::Scalar(scalar)));
            continue;
        }

        if val.is_empty() {
            let mut list = Vec::new();
            let mut j = i + 1;
            while j < lines.len() {
                let next = lines[j];
                if next.trim().is_empty() {
                    j += 1;
                    continue;
                }
                let is_indented = next.starts_with(' ') || next.starts_with('\t');
                let next_trimmed = next.trim_start();
                if is_indented && let Some(item) = next_trimmed.strip_prefix("- ") {
                    list.push(unquote_yaml(item));
                    j += 1;
                } else {
                    break;
                }
            }
            if !list.is_empty() {
                fields.push((key.to_string(), FrontmatterValue::List(list)));
                i = j;
            } else {
                fields.push((key.to_string(), FrontmatterValue::Scalar(String::new())));
                i += 1;
            }
            continue;
        }

        if val.starts_with('[') && val.ends_with(']') {
            fields.push((
                key.to_string(),
                FrontmatterValue::List(parse_yaml_inline_list(val)),
            ));
        } else {
            fields.push((key.to_string(), FrontmatterValue::Scalar(unquote_yaml(val))));
        }
        i += 1;
    }

    Some(fields)
}

fn find_frontmatter_field<'a>(
    fields: &'a [(String, FrontmatterValue)],
    name: &str,
) -> Option<&'a FrontmatterValue> {
    fields.iter().find(|(k, _)| k == name).map(|(_, v)| v)
}

/// 校验单个上游迁移文档的文件名与 YAML Frontmatter 强契约。
pub fn validate_migration_doc(path: &str, content: &str) -> Vec<String> {
    let mut errors = Vec::new();
    let norm = normalize_path(path);
    let file_name = Path::new(&norm)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&norm);

    if !is_valid_migration_filename(file_name) {
        errors.push(format!(
            "filename `{file_name}` must match `YYYY-MM-DD-<lowercase-slug>.md`"
        ));
    }

    let Some(fields) = parse_yaml_frontmatter(content) else {
        errors.push("missing or unclosed YAML frontmatter block delimited by `---`".to_string());
        return errors;
    };

    let expected_id = file_name.strip_suffix(".md").unwrap_or(file_name);
    match find_frontmatter_field(&fields, "id") {
        Some(FrontmatterValue::Scalar(id)) if !id.trim().is_empty() => {
            if id.trim() != expected_id {
                errors.push(format!(
                    "frontmatter `id` (`{}`) must match filename stem (`{expected_id}`)",
                    id.trim()
                ));
            }
        }
        _ => errors.push("frontmatter field `id` is required and must be a non-empty string".to_string()),
    }

    match find_frontmatter_field(&fields, "kind") {
        Some(FrontmatterValue::Scalar(kind))
            if VALID_MIGRATION_KINDS.contains(&kind.trim()) => {}
        _ => errors.push(format!(
            "frontmatter field `kind` must be one of: {}",
            VALID_MIGRATION_KINDS.join(" | ")
        )),
    }

    match find_frontmatter_field(&fields, "crates") {
        Some(FrontmatterValue::List(items))
            if !items.is_empty() && items.iter().all(|s| !s.trim().is_empty()) => {}
        _ => errors.push("frontmatter field `crates` is required and must be a non-empty list".to_string()),
    }

    match find_frontmatter_field(&fields, "summary") {
        Some(FrontmatterValue::Scalar(s)) if !s.trim().is_empty() => {}
        _ => errors.push("frontmatter field `summary` is required and must be a non-empty string".to_string()),
    }

    match find_frontmatter_field(&fields, "verification") {
        Some(FrontmatterValue::List(items))
            if !items.is_empty() && items.iter().all(|s| !s.trim().is_empty()) => {}
        _ => errors.push(
            "frontmatter field `verification` is required and must be a non-empty list".to_string(),
        ),
    }

    errors
}

/// 规范化 `owner/repo` 标识（小写，去前后斜杠与 `.git` 后缀）。
fn normalize_repo_slug(repo: &str) -> String {
    let trimmed = repo.trim().trim_matches('/');
    let without_git = trimmed.strip_suffix(".git").unwrap_or(trimmed);
    without_git.to_ascii_lowercase()
}

/// 判断给定 Git URL 是否指向目标 `owner/repo`。
fn git_url_matches_repo(url: &str, repo_slug: &str) -> bool {
    if repo_slug.is_empty() {
        return false;
    }
    let lower = url.trim().to_ascii_lowercase();
    let lower = lower.trim_end_matches('/');
    let lower = lower.strip_suffix(".git").unwrap_or(lower);
    if let Some(prefix) = lower.strip_suffix(repo_slug) {
        prefix.is_empty() || prefix.ends_with('/') || prefix.ends_with(':')
    } else {
        false
    }
}

/// 从内联表 `{ key = "val", ... }` 中提取指定字符串键值。
fn extract_inline_string_field(body: &str, field: &str) -> Option<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    let mut brace_depth = 0usize;

    for ch in body.chars() {
        if escaped {
            escaped = false;
            current.push(ch);
            continue;
        }
        match ch {
            '\\' if in_double => {
                escaped = true;
                current.push(ch);
            }
            '"' if !in_single => {
                in_double = !in_double;
                current.push(ch);
            }
            '\'' if !in_double => {
                in_single = !in_single;
                current.push(ch);
            }
            '{' if !in_double && !in_single => {
                brace_depth += 1;
                current.push(ch);
            }
            '}' if !in_double && !in_single => {
                brace_depth = brace_depth.saturating_sub(1);
                current.push(ch);
            }
            ',' if !in_double && !in_single && brace_depth == 0 => {
                parts.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        parts.push(current);
    }

    for part in parts {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        if k.trim() == field {
            return parse_toml_string(v);
        }
    }
    None
}

/// 从 `Cargo.toml` 文本中提取指向目标 `repo` 的全部 git 引用（优先 `rev`，其次 `tag`、`branch`）。
///
/// 同时兼容内联表（`foo = { git = "...", rev = "..." }`）与标准子表（`[dependencies.foo]`）。
pub fn extract_cargo_git_refs(cargo_toml: &str, repo: &str) -> Vec<String> {
    let slug = normalize_repo_slug(repo);
    let mut refs = BTreeSet::new();

    // 1. 扫描所有非注释内联表 `{ ... }`（支持跨行内联表）。
    let mut cleaned = String::with_capacity(cargo_toml.len());
    for line in cargo_toml.lines() {
        cleaned.push_str(strip_toml_comment(line));
        cleaned.push('\n');
    }
    let bytes = cleaned.as_bytes();
    let mut i = 0usize;
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if b == b'\\' && in_double {
            escaped = true;
            i += 1;
            continue;
        }
        if b == b'"' && !in_single {
            in_double = !in_double;
            i += 1;
            continue;
        }
        if b == b'\'' && !in_double {
            in_single = !in_single;
            i += 1;
            continue;
        }
        if b == b'{' && !in_double && !in_single {
            let start = i + 1;
            let mut depth = 1usize;
            let mut j = start;
            let mut d_in = false;
            let mut s_in = false;
            let mut esc = false;
            while j < bytes.len() && depth > 0 {
                let c = bytes[j];
                if esc {
                    esc = false;
                } else if c == b'\\' && d_in {
                    esc = true;
                } else if c == b'"' && !s_in {
                    d_in = !d_in;
                } else if c == b'\'' && !d_in {
                    s_in = !s_in;
                } else if !d_in && !s_in {
                    if c == b'{' {
                        depth += 1;
                    } else if c == b'}' {
                        depth -= 1;
                    }
                }
                j += 1;
            }
            if depth == 0 {
                let body = &cleaned[start..j - 1];
                if let Some(git_url) = extract_inline_string_field(body, "git")
                    && git_url_matches_repo(&git_url, &slug)
                    && let Some(git_ref) = extract_inline_string_field(body, "rev")
                        .or_else(|| extract_inline_string_field(body, "tag"))
                        .or_else(|| extract_inline_string_field(body, "branch"))
                {
                    refs.insert(git_ref);
                }
            }
            i = j;
            continue;
        }
        i += 1;
    }

    // 2. 扫描标准 `[...dependencies.*]` 子表形式。
    let mut section_git: Option<String> = None;
    let mut section_rev: Option<String> = None;
    let mut section_tag: Option<String> = None;
    let mut section_branch: Option<String> = None;
    let flush_section = |git_opt: &mut Option<String>,
                         rev_opt: &mut Option<String>,
                         tag_opt: &mut Option<String>,
                         branch_opt: &mut Option<String>,
                         out: &mut BTreeSet<String>| {
        if let Some(url) = git_opt.take()
            && git_url_matches_repo(&url, &slug)
            && let Some(r) = rev_opt
                .take()
                .or_else(|| tag_opt.take())
                .or_else(|| branch_opt.take())
        {
            out.insert(r);
        }
        *rev_opt = None;
        *tag_opt = None;
        *branch_opt = None;
    };

    for raw_line in cargo_toml.lines() {
        let line = strip_toml_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            flush_section(
                &mut section_git,
                &mut section_rev,
                &mut section_tag,
                &mut section_branch,
                &mut refs,
            );
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        match k.trim() {
            "git" => section_git = parse_toml_string(v),
            "rev" => section_rev = parse_toml_string(v),
            "tag" => section_tag = parse_toml_string(v),
            "branch" => section_branch = parse_toml_string(v),
            _ => {}
        }
    }
    flush_section(
        &mut section_git,
        &mut section_rev,
        &mut section_tag,
        &mut section_branch,
        &mut refs,
    );

    refs.into_iter().collect()
}

/// 判断水位线引用与目标引用是否一致（支持 SHA 短前缀匹配）。
fn ref_matches(watermark: &str, actual: &str) -> bool {
    let w = watermark.trim();
    let a = actual.trim();
    if w.is_empty() || a.is_empty() {
        return false;
    }
    if w == a {
        return true;
    }
    let is_hex = |s: &str| s.len() >= 7 && s.bytes().all(|b| b.is_ascii_hexdigit());
    if is_hex(w) && is_hex(a) {
        let wl = w.to_ascii_lowercase();
        let al = a.to_ascii_lowercase();
        return al.starts_with(&wl) || wl.starts_with(&al);
    }
    false
}

/// 查询指定 commit 下子模块路径对应的 gitlink SHA。
fn submodule_sha_at(root: &Path, git_ref: &str, sub_path: &str) -> Option<String> {
    let out = git::probe_in(root, &["ls-tree", git_ref, "--", sub_path])?;
    for line in out.lines() {
        let mut fields = line.split_whitespace();
        let mode = fields.next()?;
        let obj_type = fields.next()?;
        let sha = fields.next()?;
        if mode == "160000" && obj_type == "commit" {
            return Some(sha.to_string());
        }
    }
    None
}

/// 读取指定 commit 下的文件内容（不存在时返回 `None`）。
fn file_content_at(root: &Path, git_ref: &str, rel_path: &str) -> Option<String> {
    let spec = format!("{git_ref}:{rel_path}");
    git::run_in(root, &["show", &spec]).ok()
}

/// 从 `release-pin` 的 `pattern` 提取静态锚点用于零依赖匹配 diff 变更行。
fn static_anchor_from_pattern(pattern: &str) -> String {
    let mut best = String::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in pattern.chars() {
        if escaped {
            escaped = false;
            if matches!(ch, '.' | '-' | '_' | '/' | ':' | '=' | '@' | 'v') {
                cur.push(ch);
            } else {
                if cur.len() > best.len() {
                    best = std::mem::take(&mut cur);
                } else {
                    cur.clear();
                }
            }
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if matches!(
            ch,
            '(' | ')' | '[' | ']' | '{' | '}' | '*' | '+' | '?' | '^' | '$' | '|'
        ) {
            if cur.len() > best.len() {
                best = std::mem::take(&mut cur);
            } else {
                cur.clear();
            }
        } else {
            cur.push(ch);
        }
    }
    if cur.len() > best.len() {
        best = cur;
    }
    best.trim().to_string()
}

/// 判断字符串是否包含类似 `v0.2.0` 或 `1.2.3` 的版本号片段。
fn contains_version_token(line: &str) -> bool {
    let bytes = line.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i].is_ascii_digit() {
            let mut j = i;
            let mut dots = 0usize;
            while j < bytes.len() && (bytes[j].is_ascii_digit() || bytes[j] == b'.') {
                if bytes[j] == b'.' {
                    dots += 1;
                }
                j += 1;
            }
            if dots >= 1 && j > i + 2 && bytes[j - 1].is_ascii_digit() {
                return true;
            }
        }
    }
    false
}

/// 检测 `release-pin` 条目在 `base..head` 中是否发生版本锁定变更。
fn release_pin_changed(
    root: &Path,
    base_ref: &str,
    head_ref: &str,
    changed_files: &[String],
    entry: &UpstreamEntry,
    old_watermark: Option<&str>,
) -> Option<String> {
    let (file_locator, inline_pattern) = if let Some(p) = &entry.path {
        (p.clone(), entry.pattern.as_deref())
    } else if let Some(mp) = &entry.manifest_path {
        (mp.clone(), entry.pattern.as_deref())
    } else if let Some(pat) = &entry.pattern {
        (normalize_path(pat), None)
    } else {
        return None;
    };

    let matched_files: Vec<&String> = changed_files
        .iter()
        .filter(|file| {
            let norm = normalize_path(file);
            if file_locator.contains('*')
                || file_locator.contains('?')
                || file_locator.ends_with('/')
            {
                glob_matches(&file_locator, &norm)
            } else {
                norm == file_locator
            }
        })
        .collect();
    if matched_files.is_empty() {
        return None;
    }

    let range = format!("{base_ref}..{head_ref}");
    for file in matched_files {
        let Ok(diff) = git::run_in(root, &["diff", "-U0", &range, "--", file]) else {
            continue;
        };
        let mut changed_lines = Vec::new();
        for line in diff.lines() {
            if line.starts_with("+++") || line.starts_with("---") {
                continue;
            }
            if let Some(rest) = line.strip_prefix('+').or_else(|| line.strip_prefix('-')) {
                changed_lines.push(rest);
            }
        }
        if changed_lines.is_empty() {
            continue;
        }
        let anchor = inline_pattern
            .map(static_anchor_from_pattern)
            .filter(|a| !a.is_empty());
        let hit = if let Some(anchor_text) = &anchor {
            let anchor_lower = anchor_text.to_ascii_lowercase();
            changed_lines
                .iter()
                .any(|l| l.to_ascii_lowercase().contains(&anchor_lower))
        } else {
            let name_lower = entry.name.to_ascii_lowercase();
            let repo_lower = normalize_repo_slug(&entry.repo);
            let old_wm = old_watermark.unwrap_or("").trim();
            changed_lines.iter().any(|l| {
                let ll = l.to_ascii_lowercase();
                ll.contains(&name_lower)
                    || ll.contains(&repo_lower)
                    || (!old_wm.is_empty() && l.contains(old_wm))
                    || contains_version_token(l)
            })
        };
        if hit {
            return Some(file.clone());
        }
    }
    None
}

/// 环境变量读取非空值。
fn env_non_empty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// 判断 git ref 字符串是否为全零（GitHub Actions 新建/删除分支占位）。
fn is_all_zeros(raw: &str) -> bool {
    !raw.is_empty() && raw.chars().all(|ch| ch == '0')
}

/// 解析比较基线提交。
///
/// 显式 `--base` 不可达时返回硬错误；自动探测失败（如仓库仅有一个初始提交）时返回 `Ok(None)`。
fn resolve_base(root: &Path, explicit: Option<&str>) -> Result<Option<String>, String> {
    if let Some(raw) = explicit
        .map(str::trim)
        .filter(|s| !s.is_empty() && !is_all_zeros(s))
    {
        if git::probe_in(
            root,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{raw}^{{commit}}"),
            ],
        )
        .is_none()
        {
            return Err(format!(
                "the base ref `{raw}` does not exist in this repository.\n  \
                 fetch the full history first (`git fetch --unshallow`) or pass a reachable --base"
            ));
        }
        return Ok(Some(raw.to_string()));
    }

    if let Some(env_base) = env_non_empty(GATE_BASE_ENV)
        && !is_all_zeros(&env_base)
        && git::probe_in(
            root,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{env_base}^{{commit}}"),
            ],
        )
        .is_some()
    {
        return Ok(Some(env_base));
    }

    for candidate in BASE_CANDIDATES {
        if git::probe_in(root, &["rev-parse", "--verify", "--quiet", candidate]).is_some() {
            return Ok(Some(candidate.to_string()));
        }
    }

    if git::probe_in(root, &["rev-parse", "--verify", "--quiet", "HEAD~1"]).is_some() {
        return Ok(Some("HEAD~1".to_string()));
    }

    Ok(None)
}

/// 在指定仓库目录与提交范围内执行迁移门禁（返回结构化报告，不直接写 stderr）。
pub fn evaluate_in(
    dir: &Path,
    config: &Config,
    options: &CheckOptions,
) -> Result<MigrationReport, String> {
    if config.is_disabled("migration") {
        return Ok(MigrationReport {
            skipped: true,
            ..MigrationReport::default()
        });
    }

    let Some(root) = git::repo_root_in(dir) else {
        return Ok(MigrationReport {
            skipped: true,
            ..MigrationReport::default()
        });
    };

    let watch_paths: Vec<String> = config
        .list("migration.watch_paths")
        .map(|items| {
            items
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let doc_dir = config
        .string("migration.doc_dir")
        .map(normalize_path)
        .map(|s| s.trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_DOC_DIR.to_string());

    let head_ref = options
        .head
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("HEAD")
        .to_string();

    let watermark_path = root.join(WATERMARK_FILE);
    let has_watermark_file =
        watermark_path.is_file() || file_content_at(&root, &head_ref, WATERMARK_FILE).is_some();

    // 既未配置上游监控路径，也不存在下游水位线文件：零侵入跳过。
    if watch_paths.is_empty() && !has_watermark_file {
        return Ok(MigrationReport {
            skipped: true,
            doc_dir,
            ..MigrationReport::default()
        });
    }

    let Some(base_ref) = resolve_base(&root, options.base.as_deref())? else {
        return Ok(MigrationReport {
            skipped: true,
            doc_dir,
            ..MigrationReport::default()
        });
    };

    evaluate_range(
        &root,
        &base_ref,
        &head_ref,
        &watch_paths,
        &doc_dir,
        has_watermark_file,
        options.pr_body.as_deref(),
    )
}

/// 针对已确定的 `base_ref..head_ref` 区间执行上游 + 下游双规则评估。
fn evaluate_range(
    root: &Path,
    base_ref: &str,
    head_ref: &str,
    watch_paths: &[String],
    doc_dir: &str,
    has_watermark_file: bool,
    explicit_pr_body: Option<&str>,
) -> Result<MigrationReport, String> {
    // 优先计算共同祖先，避免主干并行提交反向混入 diff 引发无关 PR 误拦截。
    let effective_base = git::probe_in(root, &["merge-base", base_ref, head_ref])
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| base_ref.to_string());
    let range = format!("{effective_base}..{head_ref}");
    let changed_all_raw = git::run_in(
        root,
        &["-c", "core.quotepath=false", "diff", "--name-only", &range],
    )?;
    let changed_all: Vec<String> = changed_all_raw
        .lines()
        .map(normalize_path)
        .filter(|s| !s.is_empty())
        .collect();

    let mut report = MigrationReport {
        skipped: false,
        range: range.clone(),
        doc_dir: doc_dir.to_string(),
        ..MigrationReport::default()
    };

    if changed_all.is_empty() {
        return Ok(report);
    }

    let doc_prefix = format!("{doc_dir}/");
    let changed_acmr_raw = git::run_in(
        root,
        &[
            "-c",
            "core.quotepath=false",
            "diff",
            "--name-only",
            "--diff-filter=ACMR",
            &range,
        ],
    )?;
    let changed_acmr_docs: Vec<String> = changed_acmr_raw
        .lines()
        .map(normalize_path)
        .filter(|file| is_migration_doc_path(file, &doc_prefix))
        .collect();

    // 规则 1a：无论是否命中 `watch_paths`，本次 ACMR 触及的每个迁移文档均须通过命名与 Frontmatter 强校验。
    for doc_path in &changed_acmr_docs {
        let Some(content) = file_content_at(root, head_ref, doc_path) else {
            continue;
        };
        let errors = validate_migration_doc(doc_path, &content);
        if !errors.is_empty() {
            report.upstream_invalid_docs.push(InvalidMigrationDoc {
                path: doc_path.clone(),
                errors,
            });
        }
    }

    // 规则 1b：上游 `[migration]` 必写迁移文档或显式 `[skip-migration: <理由>]`。
    if !watch_paths.is_empty() {
        let matched_watch: Vec<String> = changed_all
            .iter()
            .filter(|file| {
                !file.starts_with(&doc_prefix)
                    && watch_paths.iter().any(|pat| glob_matches(pat, file))
            })
            .cloned()
            .collect();

        if !matched_watch.is_empty() {
            let doc_updated = !changed_acmr_docs.is_empty();

            if !doc_updated {
                let pr_body_owned = explicit_pr_body
                    .map(str::to_string)
                    .or_else(|| env_non_empty(PR_BODY_ENV))
                    .or_else(|| env_non_empty(FALLBACK_PR_BODY_ENV));

                let mut exempt = pr_body_owned.as_deref().and_then(extract_skip_reason);

                if exempt.is_none()
                    && let Ok(commit_messages) = git::run_in(root, &["log", "--format=%B", &range])
                {
                    exempt = extract_skip_reason(&commit_messages);
                }

                if let Some(reason) = exempt {
                    report.upstream_exempt_reason = Some(reason);
                } else {
                    report.upstream_missing_files = matched_watch;
                }
            }
        }
    }

    // 规则 2：下游 `.pengj-templates/migrations.toml` 水位线同步推进与账本互斥检查。
    if has_watermark_file {
        let head_toml = file_content_at(root, head_ref, WATERMARK_FILE)
            .or_else(|| std::fs::read_to_string(root.join(WATERMARK_FILE)).ok());

        if let Some(head_text) = head_toml {
            let head_entries = parse_migrations_toml(&head_text)?;
            let base_entries = match file_content_at(root, &effective_base, WATERMARK_FILE) {
                Some(base_text) => parse_migrations_toml(&base_text)?,
                None => Vec::new(),
            };

            for entry in &head_entries {
                let overlap = overlapping_ids(&entry.applied_ids, &entry.dismissed_ids);
                if !overlap.is_empty() {
                    report.downstream_overlapping_ids.push(OverlappingIds {
                        name: entry.name.clone(),
                        repo: entry.repo.clone(),
                        ids: overlap,
                    });
                }

                let old_entry = base_entries
                    .iter()
                    .find(|b| b.name == entry.name)
                    .or_else(|| {
                        base_entries.iter().find(|b| {
                            b.kind == entry.kind
                                && normalize_repo_slug(&b.repo)
                                    == normalize_repo_slug(&entry.repo)
                        })
                    });
                let old_watermark = old_entry.map(|b| b.last_migrated_ref.as_str());

                match entry.kind {
                    UpstreamKind::Submodule => {
                        let Some(sub_path) = entry.path.as_deref() else {
                            continue;
                        };
                        let base_sha = submodule_sha_at(root, &effective_base, sub_path);
                        let head_sha = submodule_sha_at(root, head_ref, sub_path);
                        if base_sha == head_sha {
                            continue;
                        }
                        let Some(new_sha) = head_sha else {
                            continue;
                        };
                        let watermark_ok = if let Some(old_wm) = old_watermark {
                            (!entry.last_migrated_ref.is_empty()
                                && entry.last_migrated_ref != old_wm)
                                || ref_matches(&entry.last_migrated_ref, &new_sha)
                        } else {
                            !entry.last_migrated_ref.is_empty()
                        };
                        if !watermark_ok {
                            report.downstream_stale_upstreams.push(StaleUpstream {
                                name: entry.name.clone(),
                                repo: entry.repo.clone(),
                                kind: entry.kind,
                                locator: sub_path.to_string(),
                                old_ref: base_sha,
                                new_ref: Some(new_sha),
                                last_migrated_ref: entry.last_migrated_ref.clone(),
                            });
                        }
                    }
                    UpstreamKind::CargoGit => {
                        let manifest = entry
                            .manifest_path
                            .as_deref()
                            .or(entry.path.as_deref())
                            .unwrap_or("Cargo.toml");
                        if !changed_all.iter().any(|f| f == manifest) {
                            continue;
                        }
                        let base_refs = file_content_at(root, &effective_base, manifest)
                            .map(|txt| extract_cargo_git_refs(&txt, &entry.repo))
                            .unwrap_or_default();
                        let head_refs = file_content_at(root, head_ref, manifest)
                            .map(|txt| extract_cargo_git_refs(&txt, &entry.repo))
                            .unwrap_or_default();
                        if base_refs == head_refs || head_refs.is_empty() {
                            continue;
                        }
                        let watermark_ok = if let Some(old_wm) = old_watermark {
                            (!entry.last_migrated_ref.is_empty()
                                && entry.last_migrated_ref != old_wm)
                                || head_refs
                                    .iter()
                                    .all(|r| ref_matches(&entry.last_migrated_ref, r))
                        } else {
                            !entry.last_migrated_ref.is_empty()
                        };
                        if !watermark_ok {
                            report.downstream_stale_upstreams.push(StaleUpstream {
                                name: entry.name.clone(),
                                repo: entry.repo.clone(),
                                kind: entry.kind,
                                locator: manifest.to_string(),
                                old_ref: if base_refs.is_empty() {
                                    None
                                } else {
                                    Some(base_refs.join(", "))
                                },
                                new_ref: Some(head_refs.join(", ")),
                                last_migrated_ref: entry.last_migrated_ref.clone(),
                            });
                        }
                    }
                    UpstreamKind::ReleasePin => {
                        let Some(changed_file) = release_pin_changed(
                            root,
                            &effective_base,
                            head_ref,
                            &changed_all,
                            entry,
                            old_watermark,
                        ) else {
                            continue;
                        };
                        let watermark_ok = if let Some(old_wm) = old_watermark {
                            !entry.last_migrated_ref.is_empty() && entry.last_migrated_ref != old_wm
                        } else {
                            !entry.last_migrated_ref.is_empty()
                        };
                        if !watermark_ok {
                            report.downstream_stale_upstreams.push(StaleUpstream {
                                name: entry.name.clone(),
                                repo: entry.repo.clone(),
                                kind: entry.kind,
                                locator: changed_file,
                                old_ref: old_watermark.map(str::to_string),
                                new_ref: None,
                                last_migrated_ref: entry.last_migrated_ref.clone(),
                            });
                        }
                    }
                }
            }
        }
    }

    Ok(report)
}

/// 将迁移门禁违规输出到 stderr，并返回退出码（`0` 放行，`1` 拦截）。
pub fn report_and_exit_code(report: &MigrationReport) -> u8 {
    if let Some(reason) = &report.upstream_exempt_reason {
        println!("[gate] migration doc check exempted via [skip-migration: {reason}]");
    }
    if !report.has_violations() {
        return 0;
    }

    if !report.upstream_missing_files.is_empty() {
        eprintln!(
            "[gate] migration doc gate failed in {}: watched path(s) changed without updating `{}/` or providing `[skip-migration: <reason>]`:",
            report.range, report.doc_dir
        );
        for file in report.upstream_missing_files.iter().take(20) {
            eprintln!("  - {file}");
        }
        eprintln!(
            "  fix: add/update a migration entry under `{}/YYYY-MM-DD-<slug>.md`, or include `[skip-migration: <reason>]` in a commit message or PR body",
            report.doc_dir
        );
    }

    if !report.upstream_invalid_docs.is_empty() {
        eprintln!(
            "[gate] migration doc frontmatter gate failed in {}: changed migration doc(s) under `{}/` violate naming or YAML frontmatter contract:",
            report.range, report.doc_dir
        );
        for doc in &report.upstream_invalid_docs {
            eprintln!("  - `{}`:", doc.path);
            for err in &doc.errors {
                eprintln!("      * {err}");
            }
        }
        eprintln!(
            "  fix: rename to `{}/YYYY-MM-DD-<lowercase-slug>.md` and include valid YAML frontmatter fields (`id`, `kind`, `crates`, `summary`, `verification`)",
            report.doc_dir
        );
    }

    if !report.downstream_stale_upstreams.is_empty() {
        eprintln!(
            "[gate] downstream migration watermark gate failed in {}: registered dependency reference changed without advancing `last_migrated_ref` in `{}`:",
            report.range, WATERMARK_FILE
        );
        for stale in &report.downstream_stale_upstreams {
            let ref_detail = match (&stale.old_ref, &stale.new_ref) {
                (Some(old), Some(new)) => format!(" ({old} -> {new})"),
                (None, Some(new)) => format!(" (new ref: {new})"),
                _ => String::new(),
            };
            eprintln!(
                "  - upstream `{}` ({}, kind={}, locator=`{}`){ref_detail}: last_migrated_ref=`{}`",
                stale.name,
                stale.repo,
                stale.kind.as_str(),
                stale.locator,
                stale.last_migrated_ref
            );
        }
        eprintln!(
            "  fix: consume upstream migration entries and advance `last_migrated_ref` for the listed upstream(s) in `{}`",
            WATERMARK_FILE
        );
    }

    if !report.downstream_overlapping_ids.is_empty() {
        eprintln!(
            "[gate] downstream migration ledger gate failed in {}: `applied_ids` and `dismissed_ids` must be mutually exclusive in `{}`:",
            report.range, WATERMARK_FILE
        );
        for item in &report.downstream_overlapping_ids {
            eprintln!(
                "  - upstream `{}` ({}): overlapping ID(s): {}",
                item.name,
                item.repo,
                item.ids.join(", ")
            );
        }
        eprintln!(
            "  fix: keep each ID in only one of `applied_ids` or `dismissed_ids` in `{}`",
            WATERMARK_FILE
        );
    }

    1
}

/// 在指定目录执行迁移门禁并输出诊断，供 `gate check-migration` 与 `gate check` 调用。
pub fn check_in(dir: &Path, config: &Config, options: &CheckOptions) -> Result<u8, String> {
    let report = evaluate_in(dir, config, options)?;
    Ok(report_and_exit_code(&report))
}

/// 使用默认参数（自动探测基线与环境变量中的 PR 正文）执行迁移门禁。
pub fn check_default(dir: &Path, config: &Config) -> Result<u8, String> {
    check_in(dir, config, &CheckOptions::default())
}

/// 供 `pre-push` 钩子调用：按推送的 `PushRef` 范围逐一校验迁移门禁。
pub fn check_for_push_refs(dir: &Path, config: &Config, refs: &[PushRef]) -> Result<u8, String> {
    if config.is_disabled("migration") {
        return Ok(0);
    }
    if refs.is_empty() {
        return check_default(dir, config);
    }

    let Some(root) = git::repo_root_in(dir) else {
        return Ok(0);
    };

    let watch_paths: Vec<String> = config
        .list("migration.watch_paths")
        .map(|items| {
            items
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let doc_dir = config
        .string("migration.doc_dir")
        .map(normalize_path)
        .map(|s| s.trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_DOC_DIR.to_string());

    let mut failed = false;
    for item in refs {
        let has_watermark = root.join(WATERMARK_FILE).is_file()
            || file_content_at(&root, &item.local_sha, WATERMARK_FILE).is_some();
        if watch_paths.is_empty() && !has_watermark {
            continue;
        }

        let base_ref = if is_all_zeros(&item.remote_sha) {
            let Some(fallback) = resolve_base(&root, None)? else {
                continue;
            };
            // 新分支取与默认主干的共同祖先，避免混入主干并行提交。
            git::probe_in(&root, &["merge-base", &fallback, &item.local_sha])
                .filter(|s| !s.is_empty())
                .unwrap_or(fallback)
        } else {
            if git::probe_in(
                &root,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{}^{{commit}}", item.remote_sha),
                ],
            )
            .is_none()
            {
                continue;
            }
            item.remote_sha.clone()
        };

        let report = evaluate_range(
            &root,
            &base_ref,
            &item.local_sha,
            &watch_paths,
            &doc_dir,
            has_watermark,
            None,
        )?;
        if report_and_exit_code(&report) != 0 {
            failed = true;
        }
    }

    Ok(if failed { 1 } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matcher_handles_double_star_and_single_star() {
        assert!(glob_matches("crates/core/src/**", "crates/core/src/lib.rs"));
        assert!(glob_matches(
            "crates/core/src/**",
            "crates/core/src/nested/mod.rs"
        ));
        assert!(!glob_matches(
            "crates/core/src/**",
            "crates/cli/src/main.rs"
        ));
        assert!(glob_matches("crates/**/src/*.rs", "crates/src/lib.rs"));
        assert!(glob_matches("crates/**/src/*.rs", "crates/a/b/src/lib.rs"));
        assert!(!glob_matches("crates/**/src/*.rs", "crates/asrc/lib.rs"));
        assert!(glob_matches("crates/core/src/", "crates/core/src/a.rs"));
        assert!(glob_matches("src/?.rs", "src/a.rs"));
        assert!(!glob_matches("src/?.rs", "src/ab.rs"));
    }

    #[test]
    fn skip_migration_extracts_reason_and_rejects_empty() {
        assert_eq!(
            extract_skip_reason("Refactor only\n[skip-migration: internal cleanup]"),
            Some("internal cleanup".to_string())
        );
        assert_eq!(
            extract_skip_reason("[SKIP-MIGRATION: 纯内部重构，无公开 API 变动]"),
            Some("纯内部重构，无公开 API 变动".to_string())
        );
        assert_eq!(extract_skip_reason("[skip-migration:]"), None);
        assert_eq!(extract_skip_reason("[skip-migration:    ]"), None);
        assert_eq!(extract_skip_reason("no tag here"), None);
    }

    #[test]
    fn parses_migrations_toml_with_multiline_arrays() {
        let content = r#"
# PENGJ_TEMPLATE_START
# managed block
# PENGJ_TEMPLATE_END

[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
kind = "submodule"
path = "submodules/unbound-ui"
last_migrated_ref = "97f406cb"
applied_ids = [
  "2026-12-16-motion-policy",
]
dismissed_ids = []

[[upstream]]
name = "unbound-installer"
repo = "unbound-ui/unbound-installer"
kind = "release-pin"
path = "packaging/install.ps1"
pattern = "INSTALLER_VERSION="
last_migrated_ref = "v0.2.0"
"#;
        let entries = parse_migrations_toml(content).expect("parse migrations.toml");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "unbound-ui");
        assert_eq!(entries[0].kind, UpstreamKind::Submodule);
        assert_eq!(entries[0].path.as_deref(), Some("submodules/unbound-ui"));
        assert_eq!(entries[0].last_migrated_ref, "97f406cb");
        assert_eq!(entries[0].applied_ids, vec!["2026-12-16-motion-policy"]);
        assert!(entries[0].dismissed_ids.is_empty());
        assert_eq!(entries[1].name, "unbound-installer");
        assert_eq!(entries[1].kind, UpstreamKind::ReleasePin);
        assert_eq!(entries[1].pattern.as_deref(), Some("INSTALLER_VERSION="));
    }

    #[test]
    fn extracts_cargo_git_refs_inline_and_table() {
        let cargo = r#"
[workspace.dependencies]
unbound-ui = { git = "https://github.com/unbound-ui/unbound-ui", rev = "aaa1111" }
unbound-ui-extra = { git = "https://github.com/unbound-ui/unbound-ui-extra", rev = "zzz9999" }

[dependencies.unbound-3d]
git = "https://github.com/unbound-ui/unbound-3d.git"
tag = "v0.3.0"
"#;
        assert_eq!(
            extract_cargo_git_refs(cargo, "unbound-ui/unbound-ui"),
            vec!["aaa1111".to_string()]
        );
        assert_eq!(
            extract_cargo_git_refs(cargo, "unbound-ui/unbound-3d"),
            vec!["v0.3.0".to_string()]
        );
    }

    #[test]
    fn excludes_index_readme_template_from_migration_docs() {
        assert!(!is_migration_doc_path("docs/migrations/README.md", "docs/migrations/"));
        assert!(!is_migration_doc_path("docs/migrations/TEMPLATE.md", "docs/migrations/"));
        assert!(!is_migration_doc_path("docs/migrations/INDEX.md", "docs/migrations/"));
        assert!(is_migration_doc_path(
            "docs/migrations/2026-12-20-api-change.md",
            "docs/migrations/"
        ));
    }

    #[test]
    fn validates_migration_doc_filename_and_frontmatter_contract() {
        let valid = r#"---
id: 2026-12-20-api-change
kind: breaking
crates:
  - gate
  - core
summary: Enforce strict frontmatter check.
verification:
  - cargo test --workspace
  - cargo clippy --all-targets -- -D warnings
---

## Summary
Details here.
"#;
        assert!(validate_migration_doc("docs/migrations/2026-12-20-api-change.md", valid).is_empty());

        let valid_inline = r#"---
id: 2026-12-20-inline-doc
kind: new-system
crates: [gate]
summary: >
  Introduce a folded
  summary line.
verification: [cargo test]
---
Body
"#;
        assert!(
            validate_migration_doc("docs/migrations/2026-12-20-inline-doc.md", valid_inline)
                .is_empty()
        );

        let bad_name_and_fields = r#"---
id: 2026-12-20-wrong-id
kind: chore
crates: gate
summary: ""
verification: cargo test
---
Body
"#;
        let errs = validate_migration_doc("docs/migrations/Bad_Name.md", bad_name_and_fields);
        assert!(errs.iter().any(|e| e.contains("filename")));
        assert!(errs.iter().any(|e| e.contains("must match filename stem")));
        assert!(errs.iter().any(|e| e.contains("`kind`")));
        assert!(errs.iter().any(|e| e.contains("`crates`")));
        assert!(errs.iter().any(|e| e.contains("`summary`")));
        assert!(errs.iter().any(|e| e.contains("`verification`")));

        let unclosed = "---\nid: 2026-12-20-unclosed\nkind: deprecation\n";
        let unclosed_errs =
            validate_migration_doc("docs/migrations/2026-12-20-unclosed.md", unclosed);
        assert_eq!(unclosed_errs.len(), 1);
        assert!(unclosed_errs[0].contains("missing or unclosed"));
    }

    #[test]
    fn detects_overlapping_applied_and_dismissed_ids() {
        let content = r#"
[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
kind = "submodule"
path = "deps/unbound-ui"
last_migrated_ref = "abcdef1"
applied_ids = ["2026-12-01-a", "2026-12-02-b"]
dismissed_ids = [
  "2026-12-02-b",
  "2026-12-03-c",
]
"#;
        let entries = parse_migrations_toml(content).expect("parse migrations.toml");
        assert_eq!(
            overlapping_ids(&entries[0].applied_ids, &entries[0].dismissed_ids),
            vec!["2026-12-02-b".to_string()]
        );
    }

    #[test]
    fn report_exit_code_blocks_invalid_docs_and_overlapping_ids() {
        let mut invalid_report = MigrationReport {
            range: "a..b".to_string(),
            doc_dir: "docs/migrations".to_string(),
            ..MigrationReport::default()
        };
        assert_eq!(report_and_exit_code(&invalid_report), 0);

        invalid_report.upstream_invalid_docs.push(InvalidMigrationDoc {
            path: "docs/migrations/Bad.md".to_string(),
            errors: vec!["filename invalid".to_string()],
        });
        assert!(invalid_report.has_violations());
        assert_eq!(report_and_exit_code(&invalid_report), 1);

        let overlap_report = MigrationReport {
            range: "a..b".to_string(),
            doc_dir: "docs/migrations".to_string(),
            downstream_overlapping_ids: vec![OverlappingIds {
                name: "ui".to_string(),
                repo: "org/ui".to_string(),
                ids: vec!["2026-12-02-b".to_string()],
            }],
            ..MigrationReport::default()
        };
        assert!(overlap_report.has_violations());
        assert_eq!(report_and_exit_code(&overlap_report), 1);
    }
}
