//! 面向用户的 UI 文案开发态内部信息泄露静态门禁。
//!
//! 扫描 `.pengj-templates/gate.toml` 中 `ui_copy.scan_paths` 指定的 Rust / JSON
//! 源码与文案文件，仅检查字符串字面量，自动跳过注释、`#[cfg(test)]` 测试块、
//! 日志/断言/panic 行、SVG path 路径串以及携带行内 `ui-copy-ok:` 豁免注释的行。
//!
//! 零第三方依赖，随 `pengj-templates-cli gate check-ui-copy` 与 `gate check` 暴露。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::config::Config;

/// 行内豁免标记：`// ui-copy-ok: <理由>`。
pub const MARKER_LINE_OK: &str = "ui-copy-ok:";

/// 单条内置禁用词条或规则命中结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub file: String,
    pub line: usize,
    pub rule_id: String,
    pub matched: String,
    pub text: String,
}

#[derive(Debug, Clone, Copy)]
struct RuleSet {
    id: &'static str,
    literals: &'static [&'static str],
}

const INTERNAL_PATH_LITERALS: &[&str] = &[
    "data/config/",
    "settings.toml",
    "hotkeys.json",
    "sources.json",
    "rules.toml",
    "submodules/",
    "crates/",
];

const STORAGE_ENGINE_LITERALS: &[&str] = &[
    "PostgreSQL",
    "SQLite",
    "unbound-ui",
    "unbound-app",
    "I18nBundle",
    "WidgetCatalogId",
    "PerfStatsSnapshot",
    "LocalIpc",
    "app_data.",
    "IS NOT NULL",
];

const DEV_JARGON_LITERALS: &[&str] = &[
    "数据面",
    "控制面",
    "单真相源",
    "单一事实源",
    "双基线",
    "契约红线",
    "覆盖率门禁",
    "性能门禁",
    "落盘",
    "回写",
    "热路径",
    "功能域",
    "已登记",
    "按设置项粒度",
    "演进槽位",
    "就地挂载",
    "redline contract",
    "dogfooded",
    "mock widgets",
    "Default Schema",
    "DB 挂",
];

const DEV_PLACEHOLDER_LITERALS: &[&str] = &["TODO:", "FIXME:", "WIP:", "TBD:"];

const LITERAL_RULES: &[RuleSet] = &[
    RuleSet {
        id: "internal-path",
        literals: INTERNAL_PATH_LITERALS,
    },
    RuleSet {
        id: "storage-engine",
        literals: STORAGE_ENGINE_LITERALS,
    },
    RuleSet {
        id: "dev-jargon",
        literals: DEV_JARGON_LITERALS,
    },
    RuleSet {
        id: "dev-placeholder",
        literals: DEV_PLACEHOLDER_LITERALS,
    },
];

/// 提取的单个字符串字面量及其起始行号（1-indexed）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct StringLiteral {
    line: usize,
    text: String,
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || (c as u32) >= 0x80
}

fn is_word_boundary_before(bytes: &[u8], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = bytes[idx - 1];
    !(prev.is_ascii_alphanumeric() || prev == b'_')
}

/// 匹配 `ADR-dddd`、`RFC-dddd`、`Issue #d+`、`PR #d+`、`EPIC-d+`。
fn find_doc_id(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if is_word_boundary_before(bytes, i) {
            if let Some(m) = match_prefix_digits(text, i, "ADR-", 4, true) {
                return Some(m);
            }
            if let Some(m) = match_prefix_digits(text, i, "RFC-", 4, true) {
                return Some(m);
            }
            if let Some(m) = match_prefix_digits(text, i, "Issue #", 1, false) {
                return Some(m);
            }
            if let Some(m) = match_prefix_digits(text, i, "PR #", 1, false) {
                return Some(m);
            }
            if let Some(m) = match_prefix_digits(text, i, "EPIC-", 1, false) {
                return Some(m);
            }
        }
        i += 1;
    }
    None
}

fn match_prefix_digits<'a>(
    text: &'a str,
    start: usize,
    prefix: &str,
    min_digits: usize,
    exact_digits: bool,
) -> Option<&'a str> {
    let rest = text.get(start..)?;
    if !rest.starts_with(prefix) {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut end = prefix.len();
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    let digit_count = end - prefix.len();
    if exact_digits {
        if digit_count != min_digits {
            return None;
        }
    } else if digit_count < min_digits {
        return None;
    }
    if end < bytes.len() && bytes[end].is_ascii_alphanumeric() {
        return None;
    }
    Some(&rest[..end])
}

fn is_svg_path_data(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.len() < 4 {
        return false;
    }
    let first = trimmed.as_bytes()[0];
    if first != b'M' && first != b'm' {
        return false;
    }
    let mut has_digit = false;
    for b in trimmed.bytes() {
        if b.is_ascii_digit() {
            has_digit = true;
        } else if !matches!(
            b,
            b'M' | b'm'
                | b'L'
                | b'l'
                | b'H'
                | b'h'
                | b'V'
                | b'v'
                | b'C'
                | b'c'
                | b'S'
                | b's'
                | b'Q'
                | b'q'
                | b'T'
                | b't'
                | b'A'
                | b'a'
                | b'Z'
                | b'z'
                | b'.'
                | b'+'
                | b'-'
                | b'e'
                | b'E'
                | b','
                | b' '
                | b'\t'
                | b'\r'
                | b'\n'
        ) {
            return false;
        }
    }
    has_digit
}

fn is_ignored_rust_line(line: &str) -> bool {
    const IGNORED_LOG_PREFIXES: &[&str] = &["tracing::", "log::", "eprintln!", "panic!"];
    if IGNORED_LOG_PREFIXES.iter().any(|p| line.contains(p)) {
        return true;
    }
    contains_assert_macro(line)
}

fn contains_assert_macro(line: &str) -> bool {
    let bytes = line.as_bytes();
    for needle in ["debug_assert", "assert"] {
        let mut search_from = 0;
        while let Some(rel) = line[search_from..].find(needle) {
            let start = search_from + rel;
            let after_needle = start + needle.len();
            if is_word_boundary_before(bytes, start) {
                let mut end = after_needle;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                {
                    end += 1;
                }
                if bytes.get(end) == Some(&b'!') {
                    return true;
                }
            }
            search_from = after_needle;
        }
    }
    false
}

/// 匹配原始字符串开头：`r"..."`、`r#"..."#`、`br#"..."#`、`cr#"..."#`。
fn match_raw_string(chars: &[char], i: usize) -> Option<(usize, usize)> {
    if i > 0 && is_ident_char(chars[i - 1]) {
        return None;
    }
    let mut j = i;
    if matches!(chars.get(j), Some(&'b') | Some(&'c')) {
        j += 1;
    }
    if chars.get(j) != Some(&'r') {
        return None;
    }
    j += 1;
    let mut hashes = 0usize;
    while chars.get(j) == Some(&'#') {
        hashes += 1;
        j += 1;
    }
    if chars.get(j) != Some(&'"') {
        return None;
    }
    Some((j + 1, hashes + 1))
}

fn match_char_literal(chars: &[char], i: usize) -> Option<usize> {
    let next = *chars.get(i + 1)?;
    if next == '\\' {
        chars.get(i + 2)?;
        if chars.get(i + 3) == Some(&'\'') {
            return Some(4);
        }
        return None;
    }
    if next == '\'' {
        return None;
    }
    if chars.get(i + 2) == Some(&'\'') {
        return Some(3);
    }
    None
}

fn is_cfg_test_attr(chars: &[char], start: usize) -> Option<usize> {
    if chars.get(start) != Some(&'#') || chars.get(start + 1) != Some(&'[') {
        return None;
    }
    let mut j = start + 2;
    let mut depth = 1usize;
    while j < chars.len() && depth > 0 {
        match chars[j] {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
        j += 1;
    }
    let inner: String = chars[start + 2..j.saturating_sub(1)].iter().collect();
    let compact: String = inner.chars().filter(|c| !c.is_whitespace()).collect();
    if compact == "cfg(test)" {
        Some(j)
    } else {
        None
    }
}

/// 跳过 `#[cfg(test)]` 修饰的整个块（`mod tests { ... }` / `fn ... { ... }`）或单语句。
fn skip_cfg_test_item(chars: &[char], mut i: usize, line: &mut usize) -> usize {
    let n = chars.len();
    let mut brace_depth = 0usize;
    let mut entered_brace = false;

    while i < n {
        let c = chars[i];
        let next = if i + 1 < n { chars[i + 1] } else { '\0' };

        if c == '\n' {
            *line += 1;
            i += 1;
            continue;
        }
        if c == '/' && next == '/' {
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == '*' {
            i += 2;
            let mut depth = 1usize;
            while i < n && depth > 0 {
                if chars[i] == '\n' {
                    *line += 1;
                }
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                    continue;
                }
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    continue;
                }
                i += 1;
            }
            continue;
        }
        if let Some((body_start, closer_len)) = match_raw_string(chars, i) {
            let hashes = closer_len - 1;
            i = body_start;
            while i < n {
                if chars[i] == '\n' {
                    *line += 1;
                }
                if chars[i] == '"' && (0..hashes).all(|k| chars.get(i + 1 + k) == Some(&'#')) {
                    i += closer_len;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if c == '"' {
            i += 1;
            while i < n {
                if chars[i] == '\n' {
                    *line += 1;
                }
                if chars[i] == '\\' {
                    i += 2;
                    continue;
                }
                if chars[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if c == '\''
            && let Some(len) = match_char_literal(chars, i)
        {
            i += len;
            continue;
        }
        if c == '{' {
            entered_brace = true;
            brace_depth += 1;
            i += 1;
            continue;
        }
        if c == '}' {
            if entered_brace {
                brace_depth = brace_depth.saturating_sub(1);
                i += 1;
                if brace_depth == 0 {
                    return i;
                }
                continue;
            }
            return i;
        }
        if c == ';' && !entered_brace {
            return i + 1;
        }
        i += 1;
    }
    i
}

/// 从 Rust 源码中提取字符串字面量（跳过注释和 `#[cfg(test)]` 块）。
fn extract_rust_strings(source: &str) -> Vec<StringLiteral> {
    let chars: Vec<char> = source.chars().collect();
    let n = chars.len();
    let mut out = Vec::new();
    let mut line = 1usize;
    let mut i = 0usize;

    while i < n {
        let c = chars[i];
        let next = if i + 1 < n { chars[i + 1] } else { '\0' };

        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c == '/' && next == '/' {
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == '*' {
            i += 2;
            let mut depth = 1usize;
            while i < n && depth > 0 {
                if chars[i] == '\n' {
                    line += 1;
                }
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                    continue;
                }
                if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    continue;
                }
                i += 1;
            }
            continue;
        }
        if c == '#'
            && let Some(attr_end) = is_cfg_test_attr(&chars, i)
        {
            for &ch in &chars[i..attr_end] {
                if ch == '\n' {
                    line += 1;
                }
            }
            i = skip_cfg_test_item(&chars, attr_end, &mut line);
            continue;
        }
        if let Some((body_start, closer_len)) = match_raw_string(&chars, i) {
            let start_line = line;
            let hashes = closer_len - 1;
            let mut j = body_start;
            let mut text = String::new();
            while j < n {
                if chars[j] == '\n' {
                    line += 1;
                }
                if chars[j] == '"' && (0..hashes).all(|k| chars.get(j + 1 + k) == Some(&'#')) {
                    j += closer_len;
                    break;
                }
                text.push(chars[j]);
                j += 1;
            }
            out.push(StringLiteral {
                line: start_line,
                text,
            });
            i = j;
            continue;
        }
        if c == '"' {
            let start_line = line;
            let mut j = i + 1;
            let mut text = String::new();
            while j < n {
                let ch = chars[j];
                if ch == '\n' {
                    line += 1;
                }
                if ch == '\\' {
                    if let Some(&esc) = chars.get(j + 1) {
                        if esc == '\n' {
                            line += 1;
                        }
                        match esc {
                            'n' => text.push('\n'),
                            'r' => text.push('\r'),
                            't' => text.push('\t'),
                            other => text.push(other),
                        }
                        j += 2;
                        continue;
                    }
                    j += 1;
                    continue;
                }
                if ch == '"' {
                    j += 1;
                    break;
                }
                text.push(ch);
                j += 1;
            }
            out.push(StringLiteral {
                line: start_line,
                text,
            });
            i = j;
            continue;
        }
        if c == '\''
            && let Some(len) = match_char_literal(&chars, i)
        {
            i += len;
            continue;
        }
        i += 1;
    }

    out
}

/// 从 JSON 文件中提取所有双引号字符串字面量（允许简单的 `//` 行注释）。
fn extract_json_strings(source: &str) -> Vec<StringLiteral> {
    let chars: Vec<char> = source.chars().collect();
    let n = chars.len();
    let mut out = Vec::new();
    let mut line = 1usize;
    let mut i = 0usize;

    while i < n {
        let c = chars[i];
        let next = if i + 1 < n { chars[i + 1] } else { '\0' };

        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c == '/' && next == '/' {
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '"' {
            let start_line = line;
            let mut j = i + 1;
            let mut text = String::new();
            while j < n {
                let ch = chars[j];
                if ch == '\n' {
                    line += 1;
                }
                if ch == '\\' {
                    if let Some(&esc) = chars.get(j + 1) {
                        match esc {
                            'n' => text.push('\n'),
                            'r' => text.push('\r'),
                            't' => text.push('\t'),
                            other => text.push(other),
                        }
                        j += 2;
                        continue;
                    }
                    j += 1;
                    continue;
                }
                if ch == '"' {
                    j += 1;
                    break;
                }
                text.push(ch);
                j += 1;
            }
            out.push(StringLiteral {
                line: start_line,
                text,
            });
            i = j;
            continue;
        }
        i += 1;
    }

    out
}

fn is_allowed_file(rel_path: &str, allow_files: &[String]) -> bool {
    let norm = rel_path.replace('\\', "/");
    allow_files.iter().any(|entry| {
        let needle = entry.trim().replace('\\', "/");
        if needle.is_empty() {
            return false;
        }
        norm.starts_with(&needle) || norm.contains(&needle)
    })
}

fn is_allowed_by_pattern(line_text: &str, lit_text: &str, allow_patterns: &[String]) -> bool {
    allow_patterns.iter().any(|pat| {
        let needle = pat.trim();
        !needle.is_empty() && (line_text.contains(needle) || lit_text.contains(needle))
    })
}

fn is_supported_file(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|ext| ext.to_str()),
        Some("rs") | Some("json")
    )
}

fn collect_files(target: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if target.is_file() {
        if is_supported_file(target) {
            out.push(target.to_path_buf());
        }
        return Ok(());
    }
    if !target.is_dir() {
        return Ok(());
    }
    let entries = std::fs::read_dir(target)
        .map_err(|err| format!("failed to read {}: {err}", target.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|err| format!("failed to read entry in {}: {err}", target.display()))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|err| format!("failed to inspect {}: {err}", path.display()))?;
        if file_type.is_dir() {
            let name = entry.file_name();
            if matches!(
                name.to_str(),
                Some("target") | Some(".git") | Some("node_modules") | Some("submodules")
            ) {
                continue;
            }
            collect_files(&path, out)?;
        } else if file_type.is_file() && is_supported_file(&path) {
            out.push(path);
        }
    }
    Ok(())
}

/// 扫描单个文件的内容并返回命中违规项。
pub fn scan_content(
    rel_path: &str,
    content: &str,
    extra_forbidden: &[String],
    allow_patterns: &[String],
    disabled_rules: &BTreeSet<&str>,
) -> Vec<Violation> {
    let is_rust = rel_path.ends_with(".rs");
    let lines: Vec<&str> = content.lines().collect();
    let literals = if is_rust {
        extract_rust_strings(content)
    } else if rel_path.ends_with(".json") {
        extract_json_strings(content)
    } else {
        return Vec::new();
    };

    let mut violations = Vec::new();
    for lit in literals {
        let line_text = lines.get(lit.line.saturating_sub(1)).copied().unwrap_or("");
        if line_text.contains(MARKER_LINE_OK) {
            continue;
        }
        if is_rust && is_ignored_rust_line(line_text) {
            continue;
        }
        if is_svg_path_data(&lit.text) {
            continue;
        }
        if is_allowed_by_pattern(line_text, &lit.text, allow_patterns) {
            continue;
        }

        if !disabled_rules.contains("doc-id")
            && let Some(matched) = find_doc_id(&lit.text)
        {
            violations.push(Violation {
                file: rel_path.to_string(),
                line: lit.line,
                rule_id: "doc-id".to_string(),
                matched: matched.to_string(),
                text: lit.text.clone(),
            });
            continue;
        }

        let mut hit = false;
        for rule in LITERAL_RULES {
            if disabled_rules.contains(rule.id) {
                continue;
            }
            if let Some(matched) = rule.literals.iter().find(|&&m| lit.text.contains(m)) {
                violations.push(Violation {
                    file: rel_path.to_string(),
                    line: lit.line,
                    rule_id: rule.id.to_string(),
                    matched: (*matched).to_string(),
                    text: lit.text.clone(),
                });
                hit = true;
                break;
            }
        }
        if hit {
            continue;
        }

        if !disabled_rules.contains("extra-forbidden")
            && let Some(matched) = extra_forbidden
                .iter()
                .map(String::as_str)
                .filter(|s| !s.is_empty())
                .find(|&m| lit.text.contains(m))
        {
            violations.push(Violation {
                file: rel_path.to_string(),
                line: lit.line,
                rule_id: "extra-forbidden".to_string(),
                matched: matched.to_string(),
                text: lit.text,
            });
        }
    }

    violations
}

/// 扫描配置的 `ui_copy.scan_paths` 并返回全部违规项（按文件与行号排序）。
pub fn find_violations(repo_root: &Path, config: &Config) -> Result<Vec<Violation>, String> {
    let Some(scan_paths) = config.list("ui_copy.scan_paths") else {
        return Ok(Vec::new());
    };
    if scan_paths.is_empty() {
        return Ok(Vec::new());
    }

    let extra_forbidden = config.list("ui_copy.extra_forbidden").unwrap_or(&[]);
    let allow_patterns = config.list("ui_copy.allow_patterns").unwrap_or(&[]);
    let allow_files = config.list("ui_copy.allow_files").unwrap_or(&[]);
    let disabled_rules: BTreeSet<&str> = config
        .list("ui_copy.disabled_rules")
        .unwrap_or(&[])
        .iter()
        .map(String::as_str)
        .collect();

    let mut files = Vec::new();
    for rel in scan_paths {
        let trimmed = rel.trim().trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        collect_files(&repo_root.join(trimmed), &mut files)?;
    }
    files.sort();
    files.dedup();

    let mut violations = Vec::new();
    for abs_path in files {
        let rel_path = abs_path
            .strip_prefix(repo_root)
            .unwrap_or(&abs_path)
            .to_string_lossy()
            .replace('\\', "/");
        if is_allowed_file(&rel_path, allow_files) {
            continue;
        }
        let content = std::fs::read_to_string(&abs_path)
            .map_err(|err| format!("failed to read {}: {err}", abs_path.display()))?;
        violations.extend(scan_content(
            &rel_path,
            &content,
            extra_forbidden,
            allow_patterns,
            &disabled_rules,
        ));
    }

    violations.sort_by(|a, b| a.file.cmp(&b.file).then_with(|| a.line.cmp(&b.line)));
    Ok(violations)
}

/// 执行 UI 文案内部开发信息泄露静态校验。
///
/// 未配置 `ui_copy.scan_paths`、或已在 `[project] disabled` 中禁用 `"ui-copy-leak"`、
/// 或无违规项时返回 `Ok(0)`；否则打印违规列表并返回 `Ok(1)`。
pub fn check(repo_root: &Path, config: &Config) -> Result<u8, String> {
    if config.is_disabled("ui-copy-leak") {
        return Ok(0);
    }
    let violations = find_violations(repo_root, config)?;
    if violations.is_empty() {
        return Ok(0);
    }

    eprintln!("[gate] UI copy leak(s) detected (internal dev info exposed in user-facing copy):");
    for v in &violations {
        let snippet: String = v.text.chars().take(80).collect();
        eprintln!(
            "  - {}:{} [{}] matched `{}` in {:?}",
            v.file, v.line, v.rule_id, v.matched, snippet
        );
    }
    eprintln!(
        "[gate] {} UI copy leak(s) found; rewrite for end users or exempt intentionally with `// {MARKER_LINE_OK} <reason>`",
        violations.len()
    );
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parse;

    fn temp_repo(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pengj-gate-ui-copy-{tag}-{}-{}",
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
    fn detects_all_builtin_rule_categories() {
        let src = r#"
fn labels() -> Vec<&'static str> {
    vec![
        "参见 ADR-0007 说明",
        "遵循 RFC-1234 规范",
        "关联 Issue #42",
        "修复 PR #108",
        "所属 EPIC-9",
        "请编辑 data/config/settings.toml",
        "快捷键位于 hotkeys.json",
        "数据源配置 sources.json 和 rules.toml",
        "路径 submodules/ui 和 crates/app",
        "PostgreSQL 数据面已断开",
        "SQLite 缓存不可用",
        "来自 unbound-ui / unbound-app",
        "缺少 I18nBundle 与 WidgetCatalogId",
        "导出 PerfStatsSnapshot / LocalIpc",
        "查询 app_data.items WHERE id IS NOT NULL",
        "控制面单真相源与单一事实源",
        "双基线契约红线与覆盖率门禁性能门禁",
        "落盘回写热路径功能域已登记",
        "按设置项粒度演进槽位就地挂载",
        "redline contract dogfooded mock widgets",
        "Default Schema DB 挂了",
        "TODO: 补充文案",
        "FIXME: 修正翻译",
        "WIP: 开发中",
        "TBD: 待定",
    ]
}
"#;
        let disabled = BTreeSet::new();
        let hits = scan_content("src/ui.rs", src, &[], &[], &disabled);
        let rules: BTreeSet<&str> = hits.iter().map(|v| v.rule_id.as_str()).collect();
        assert!(rules.contains("doc-id"), "expected doc-id hit");
        assert!(
            rules.contains("internal-path"),
            "expected internal-path hit"
        );
        assert!(
            rules.contains("storage-engine"),
            "expected storage-engine hit"
        );
        assert!(rules.contains("dev-jargon"), "expected dev-jargon hit");
        assert!(
            rules.contains("dev-placeholder"),
            "expected dev-placeholder hit"
        );
        assert_eq!(hits.len(), 25);

        // “防误触”是面向最终用户的常见产品词，不应作为开发黑话误报。
        let ux_copy = r#"const LABEL: &str = "开启防误触保护";"#;
        assert!(
            scan_content("src/ui.rs", ux_copy, &[], &[], &disabled).is_empty(),
            "normal user-facing UX copy should not trigger dev-jargon"
        );
    }

    #[test]
    fn skips_comments_logs_asserts_cfg_test_svg_and_inline_exemption() {
        let src = r#"
// ADR-0007 数据面 PostgreSQL
/* RFC-0001 settings.toml TODO: ignore */
fn demo() {
    tracing::info!("ADR-0007 PostgreSQL 数据面");
    log::warn!("SQLite 落盘失败");
    eprintln!("crates/demo/src/main.rs");
    panic!("TODO: fatal");
    assert!(true, "Issue #12");
    assert_eq!(1, 1, "PR #34");
    debug_assert!(true, "EPIC-7");
    let icon = "M10 20 L30 40 C50 60 70 80 90 100 Z";
    let ok = "PostgreSQL 导出说明"; // ui-copy-ok: 面向 DBA 的高级连接对话框
    let clean = "保存设置成功，请重启应用生效。";
    let _ = (icon, ok, clean);
}

#[cfg(test)]
mod tests {
    #[test]
    fn internal_fixture() {
        let _ = "ADR-0099 SQLite data/config/settings.toml TODO: test";
    }
}
"#;
        let disabled = BTreeSet::new();
        let hits = scan_content("src/ui.rs", src, &[], &[], &disabled);
        assert!(hits.is_empty(), "expected no violations, got: {hits:?}");
    }

    #[test]
    fn scans_json_i18n_and_respects_allow_patterns_and_disabled_rules() {
        let json = r#"{
  "title": "控制面设置",
  "hint": "TODO: 待完善",
  "about": "支持 PostgreSQL 连接",
  "brand": "内部代号 Phoenix"
}"#;
        let extra = vec!["Phoenix".to_string()];
        let allow = vec!["支持 PostgreSQL".to_string()];
        let mut disabled = BTreeSet::new();
        disabled.insert("dev-placeholder");

        let hits = scan_content("i18n/zh.json", json, &extra, &allow, &disabled);
        assert_eq!(hits.len(), 2, "got: {hits:?}");
        assert_eq!(hits[0].rule_id, "dev-jargon");
        assert_eq!(hits[1].rule_id, "extra-forbidden");
    }

    #[test]
    fn respects_config_scan_paths_allow_files_and_disabled_flag() {
        let root = temp_repo("config");
        let ui_dir = root.join("crates/ui/src");
        let debug_dir = ui_dir.join("debug");
        std::fs::create_dir_all(&debug_dir).unwrap();
        std::fs::write(ui_dir.join("view.rs"), r#"let s = "ADR-0007";"#).unwrap();
        std::fs::write(debug_dir.join("panel.rs"), r#"let s = "SQLite";"#).unwrap();

        // 默认空 scan_paths = 不启用
        let empty_cfg = parse("mode = \"chinese\"\n").unwrap();
        assert_eq!(check(&root, &empty_cfg).unwrap(), 0);

        // 配置扫描路径并豁免 debug 目录
        let cfg = parse(
            r#"
[ui_copy]
scan_paths = ["crates/ui/src"]
allow_files = ["crates/ui/src/debug/"]
"#,
        )
        .unwrap();
        let found = find_violations(&root, &cfg).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].file, "crates/ui/src/view.rs");
        assert_eq!(check(&root, &cfg).unwrap(), 1);

        // disabled = ["ui-copy-leak"] 关闭门禁
        let disabled_cfg = parse(
            r#"
[project]
disabled = ["ui-copy-leak"]

[ui_copy]
scan_paths = ["crates/ui/src"]
"#,
        )
        .unwrap();
        assert_eq!(check(&root, &disabled_cfg).unwrap(), 0);

        let _ = std::fs::remove_dir_all(&root);
    }
}
