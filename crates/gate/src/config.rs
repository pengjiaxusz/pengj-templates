//! `.pengj-templates/gate.toml` reader.
//!
//! The gate is copied verbatim into every generated project, so it must not
//! depend on the manifest format (`options.chinese_programming` and friends).
//! Instead the template renders the switches into a dedicated config file at
//! generation time; the gate only ever reads that file. The manifest can then
//! evolve without breaking old gates.
//!
//! The accepted syntax is a flat TOML subset: `[section]` headers, `key = value`
//! with a string, number, boolean or array-of-strings value, and `#` comments.
//! Unknown keys are ignored so an older binary keeps working against a newer
//! config, but malformed values are hard errors: a typo must never silently
//! disable a check.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const CONFIG_FILE: &str = ".pengj-templates/gate.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    English,
    Chinese,
}

impl Mode {
    pub fn parse(raw: &str) -> Option<Mode> {
        match raw {
            "english" => Some(Mode::English),
            "chinese" => Some(Mode::Chinese),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::English => "english",
            Mode::Chinese => "chinese",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubjectLang {
    Zh,
    En,
}

impl SubjectLang {
    pub fn parse(raw: &str) -> Option<SubjectLang> {
        match raw {
            "zh" => Some(SubjectLang::Zh),
            "en" => Some(SubjectLang::En),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SubjectLang::Zh => "zh",
            SubjectLang::En => "en",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    Num(f64),
    Bool(bool),
    List(Vec<String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    Str,
    Num,
    List,
}

impl std::fmt::Display for ValueKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            ValueKind::Str => "a string",
            ValueKind::Num => "a number",
            ValueKind::List => "an array of strings",
        };
        formatter.write_str(text)
    }
}

impl Value {
    fn has_kind(&self, kind: ValueKind) -> bool {
        matches!(
            (self, kind),
            (Value::Str(_), ValueKind::Str)
                | (Value::Num(_), ValueKind::Num)
                | (Value::List(_), ValueKind::List)
        )
    }

    fn kind_name(&self) -> &'static str {
        match self {
            Value::Str(_) => "a string",
            Value::Num(_) => "a number",
            Value::Bool(_) => "a boolean",
            Value::List(_) => "an array of strings",
        }
    }
}

/// 代码格式检查范围：`all`（默认，全仓 `cargo fmt --check`）或 `diff`（仅本次变更的 `.rs` 文件）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FmtScope {
    All,
    Diff,
}

impl FmtScope {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "all" => Some(Self::All),
            "diff" => Some(Self::Diff),
            _ => None,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Config {
    values: BTreeMap<String, Value>,
}

impl Config {
    pub fn mode(&self) -> Option<Mode> {
        self.values.get("mode").and_then(|value| match value {
            Value::Str(raw) => Mode::parse(raw),
            _ => None,
        })
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        match self.values.get(key) {
            Some(Value::Num(raw)) => Some(*raw),
            _ => None,
        }
    }

    pub fn string(&self, key: &str) -> Option<&str> {
        match self.values.get(key) {
            Some(Value::Str(raw)) => Some(raw),
            _ => None,
        }
    }

    pub fn list(&self, key: &str) -> Option<&[String]> {
        match self.values.get(key) {
            Some(Value::List(items)) => Some(items),
            _ => None,
        }
    }

    /// 仓库主语言：优先读顶层 `repo_lang`，缺省回退读旧 `commit.subject_lang`，均缺省默认 `zh`。
    pub fn repo_lang(&self) -> Result<SubjectLang, String> {
        if let Some(raw) = self.string("repo_lang") {
            return SubjectLang::parse(raw).ok_or_else(|| {
                format!("invalid repo_lang value `{raw}` in {CONFIG_FILE}: expected `zh` or `en`")
            });
        }
        if let Some(raw) = self.string("commit.subject_lang") {
            return SubjectLang::parse(raw).ok_or_else(|| {
                format!(
                    "invalid commit.subject_lang value `{raw}` in {CONFIG_FILE}: expected `zh` or `en`"
                )
            });
        }
        Ok(SubjectLang::Zh)
    }

    pub fn fmt_scope(&self) -> Result<FmtScope, String> {
        match self.string("fmt.scope") {
            None => Ok(FmtScope::All),
            Some(raw) => FmtScope::parse(raw).ok_or_else(|| {
                format!(
                    "invalid fmt.scope value `{raw}` in {CONFIG_FILE}: expected `all` or `diff`"
                )
            }),
        }
    }

    pub fn is_disabled(&self, check: &str) -> bool {
        ["disabled", "project.disabled"].iter().any(|key| {
            self.list(key)
                .map(|items| items.iter().any(|item| item == check))
                .unwrap_or(false)
        })
    }
}

fn strip_comment(line: &str) -> &str {
    let mut in_string = false;
    let mut escaped = false;
    for (index, c) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '#' if !in_string => return &line[..index],
            _ => {}
        }
    }
    line
}

fn parse_string(raw: &str) -> Option<String> {
    let body = raw.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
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

fn parse_list(raw: &str, line: usize) -> Result<Vec<String>, String> {
    let body = raw
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .ok_or_else(|| format!("line {line}: array value must be closed with `]`"))?;
    let mut items = Vec::new();
    let mut current = String::new();
    let mut depth_quote = false;
    for c in body.chars() {
        match c {
            '"' => {
                depth_quote = !depth_quote;
                current.push(c);
            }
            ',' if !depth_quote => {
                let item = current.trim();
                if !item.is_empty() {
                    items.push(
                        parse_string(item)
                            .ok_or_else(|| format!("line {line}: array items must be quoted"))?,
                    );
                }
                current.clear();
            }
            _ => current.push(c),
        }
    }
    let tail = current.trim();
    if !tail.is_empty() {
        items.push(
            parse_string(tail).ok_or_else(|| format!("line {line}: array items must be quoted"))?,
        );
    }
    Ok(items)
}

pub fn parse(text: &str) -> Result<Config, String> {
    let mut config = Config::default();
    let mut section = String::new();

    for (offset, raw_line) in text.lines().enumerate() {
        let line_no = offset + 1;
        let line = strip_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            let name = line
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
                .ok_or_else(|| format!("line {line_no}: malformed section header"))?;
            section = name.trim().to_string();
            continue;
        }
        let (key, raw_value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {line_no}: expected `key = value`"))?;
        let key = key.trim();
        let raw_value = raw_value.trim();
        let full_key = if section.is_empty() {
            key.to_string()
        } else {
            format!("{section}.{key}")
        };

        let value =
            if raw_value.starts_with('"') {
                Value::Str(parse_string(raw_value).ok_or_else(|| {
                    format!("line {line_no}: string value must be closed with `\"`")
                })?)
            } else if raw_value.starts_with('[') {
                Value::List(parse_list(raw_value, line_no)?)
            } else if raw_value == "true" || raw_value == "false" {
                Value::Bool(raw_value == "true")
            } else {
                Value::Num(
                    raw_value
                        .parse::<f64>()
                        .map_err(|_| format!("line {line_no}: `{raw_value}` is not a number"))?,
                )
            };
        if let Some(expected) = expected_kind(&full_key)
            && !value.has_kind(expected)
        {
            return Err(format!(
                "line {line_no}: `{full_key}` expects {expected}, found {}",
                value.kind_name()
            ));
        }
        config.values.insert(full_key, value);
    }

    Ok(config)
}

/// The value type each known key must have.
///
/// A key whose type is wrong is a hard error rather than a silent fallback:
/// `max_ratio = "high"` used to be swallowed and the default ratio applied,
/// which quietly loosened the language guard instead of failing loudly.
fn expected_kind(key: &str) -> Option<ValueKind> {
    match key {
        "mode" | "repo_lang" | "commit.subject_lang" | "fmt.scope" | "migration.doc_dir" => {
            Some(ValueKind::Str)
        }
        "lang.max_ratio"
        | "lang.max_ident_ratio"
        | "max_ratio"
        | "max_ident_ratio"
        | "commit.subject_min_han"
        | "commit.max_header"
        | "commit.max_footer_line" => Some(ValueKind::Num),
        "commit.types"
        | "commit.scopes"
        | "project.disabled"
        | "disabled"
        | "prepush.commands"
        | "test_layout.forbid_scattered_dirs"
        | "test_layout.allowed_top_level_files"
        | "migration.watch_paths"
        | "ui_copy.scan_paths"
        | "ui_copy.extra_forbidden"
        | "ui_copy.allow_patterns"
        | "ui_copy.allow_files"
        | "ui_copy.disabled_rules" => Some(ValueKind::List),
        _ => None,
    }
}

/// Walk up from `start` looking for `.pengj-templates/gate.toml`, stopping at the repository
/// root marker. Returns the config and the path it was read from.
pub fn load(start: &Path) -> Result<(Config, Option<PathBuf>), String> {
    let mut dir = start.to_path_buf();
    for _ in 0..8 {
        let candidate = dir.join(CONFIG_FILE);
        if candidate.is_file() {
            let text = std::fs::read_to_string(&candidate)
                .map_err(|error| format!("cannot read {}: {error}", candidate.display()))?;
            let config =
                parse(&text).map_err(|error| format!("{}: {error}", candidate.display()))?;
            return Ok((config, Some(candidate)));
        }
        if !dir.pop() {
            break;
        }
    }
    Ok((Config::default(), None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sections_and_values() {
        let config = parse(
            r#"
# comment
mode = "chinese"

[lang]
max_ratio = 0.005

[commit]
types = ["feat", "fix"]
"#,
        )
        .unwrap();
        assert_eq!(config.mode(), Some(Mode::Chinese));
        assert_eq!(config.number("lang.max_ratio"), Some(0.005));
        assert_eq!(config.list("commit.types").unwrap(), ["feat", "fix"]);
    }

    #[test]
    fn trailing_comment_does_not_eat_quoted_hash() {
        let config = parse("mode = \"chinese\" # 中文项目\n").unwrap();
        assert_eq!(config.mode(), Some(Mode::Chinese));
    }

    #[test]
    fn hash_inside_string_is_preserved() {
        let config = parse("commit_types = [\"a#b\"]").unwrap();
        assert_eq!(config.list("commit_types").unwrap(), ["a#b"]);
    }

    #[test]
    fn unknown_keys_are_tolerated() {
        let config = parse("future_switch = true").unwrap();
        assert_eq!(config.number("nope"), None);
    }

    #[test]
    fn malformed_value_is_an_error() {
        assert!(parse("max_ratio = \"high\"").is_err());
        assert!(parse("max_ratio").is_err());
    }

    #[test]
    fn disabled_reads_project_section() {
        let config = parse("[project]\ndisabled = [\"lang-guard\"]").unwrap();
        assert!(config.is_disabled("lang-guard"));
        assert!(!config.is_disabled("commit"));
    }

    #[test]
    fn prepush_commands_accepts_list_and_rejects_non_list() {
        let empty = parse("prepush.commands = []\n").unwrap();
        assert_eq!(empty.list("prepush.commands"), Some(&[][..]));

        let populated = parse("prepush.commands = [\"just gate-lang\"]\n").unwrap();
        assert_eq!(
            populated.list("prepush.commands").unwrap(),
            ["just gate-lang"]
        );

        assert!(parse("prepush.commands = \"just check\"\n").is_err());
    }

    #[test]
    fn fmt_scope_defaults_to_all_and_validates_values() {
        let default_cfg = parse("").unwrap();
        assert_eq!(default_cfg.fmt_scope().unwrap(), FmtScope::All);

        let all_cfg = parse(r#"fmt.scope = "all""#).unwrap();
        assert_eq!(all_cfg.fmt_scope().unwrap(), FmtScope::All);

        let diff_cfg = parse(r#"fmt.scope = "diff""#).unwrap();
        assert_eq!(diff_cfg.fmt_scope().unwrap(), FmtScope::Diff);

        let bad_cfg = parse(r#"fmt.scope = "crate""#).unwrap();
        assert!(bad_cfg.fmt_scope().is_err());

        assert!(parse(r#"fmt.scope = ["diff"]"#).is_err());
    }

    #[test]
    fn migration_section_parses_watch_paths_and_doc_dir() {
        let cfg = parse(
            r#"
[migration]
watch_paths = ["crates/core/src/**", "crates/ui/src/**"]
doc_dir = "docs/migrations"
"#,
        )
        .unwrap();
        assert_eq!(
            cfg.list("migration.watch_paths").unwrap(),
            ["crates/core/src/**", "crates/ui/src/**"]
        );
        assert_eq!(cfg.string("migration.doc_dir"), Some("docs/migrations"));

        assert!(parse("[migration]\nwatch_paths = \"crates/core/src/**\"\n").is_err());
        assert!(parse("[migration]\ndoc_dir = [\"docs/migrations\"]\n").is_err());
    }

    #[test]
    fn repo_lang_prefers_top_level_and_falls_back_to_commit_subject_lang() {
        assert_eq!(parse("").unwrap().repo_lang().unwrap(), SubjectLang::Zh);
        assert_eq!(
            parse("commit.subject_lang = \"en\"\n")
                .unwrap()
                .repo_lang()
                .unwrap(),
            SubjectLang::En
        );
        assert_eq!(
            parse("repo_lang = \"en\"\ncommit.subject_lang = \"zh\"\n")
                .unwrap()
                .repo_lang()
                .unwrap(),
            SubjectLang::En
        );
        assert_eq!(
            parse("repo_lang = \"zh\"\n").unwrap().repo_lang().unwrap(),
            SubjectLang::Zh
        );
        assert!(parse("repo_lang = \"jp\"\n").unwrap().repo_lang().is_err());
        assert!(parse("repo_lang = [\"zh\"]\n").is_err());
    }

    #[test]
    fn ui_copy_section_parses_lists_and_rejects_non_list() {
        let cfg = parse(
            r#"
[ui_copy]
scan_paths = ["crates/ui/src", "crates/ui/i18n"]
extra_forbidden = ["InternalCode"]
allow_patterns = ["PostgreSQL 16"]
allow_files = ["crates/ui/src/debug/"]
disabled_rules = ["dev-placeholder"]
"#,
        )
        .unwrap();
        assert_eq!(
            cfg.list("ui_copy.scan_paths").unwrap(),
            ["crates/ui/src", "crates/ui/i18n"]
        );
        assert_eq!(
            cfg.list("ui_copy.extra_forbidden").unwrap(),
            ["InternalCode"]
        );
        assert_eq!(
            cfg.list("ui_copy.allow_patterns").unwrap(),
            ["PostgreSQL 16"]
        );
        assert_eq!(
            cfg.list("ui_copy.allow_files").unwrap(),
            ["crates/ui/src/debug/"]
        );
        assert_eq!(
            cfg.list("ui_copy.disabled_rules").unwrap(),
            ["dev-placeholder"]
        );

        assert!(parse("[ui_copy]\nscan_paths = \"crates/ui/src\"\n").is_err());
        assert!(parse("[ui_copy]\nextra_forbidden = \"foo\"\n").is_err());
        assert!(parse("[ui_copy]\nallow_patterns = true\n").is_err());
        assert!(parse("[ui_copy]\nallow_files = 42\n").is_err());
        assert!(parse("[ui_copy]\ndisabled_rules = \"doc-id\"\n").is_err());
    }
}
