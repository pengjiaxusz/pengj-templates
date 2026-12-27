use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use crate::archetype::Archetype;
use crate::manifest::ProjectManifest;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CargoBaselineValue {
    Int(i64),
    Bool(bool),
    Str(&'static str),
}

impl CargoBaselineValue {
    pub fn to_toml_literal(self) -> String {
        match self {
            Self::Int(n) => n.to_string(),
            Self::Bool(b) => b.to_string(),
            Self::Str(s) => format!("\"{s}\""),
        }
    }

    fn matches_toml_value(self, key: &str, actual: &toml::Value) -> bool {
        match (self, actual) {
            (Self::Int(e), toml::Value::Integer(a)) => e == *a,
            (Self::Bool(e), toml::Value::Boolean(a)) => e == *a,
            (Self::Str(e), toml::Value::String(a)) => e == a.as_str(),
            (Self::Int(0), toml::Value::Boolean(false)) if key == "debug" => true,
            (Self::Str("off"), toml::Value::Boolean(false)) if key == "lto" => true,
            (Self::Bool(false), toml::Value::String(a))
                if key == "strip" && a.as_str() == "none" =>
            {
                true
            }
            (Self::Bool(true), toml::Value::String(a))
                if key == "strip" && a.as_str() == "symbols" =>
            {
                true
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BaselineEntry {
    table_path: &'static [&'static str],
    table_header: &'static str,
    key: &'static str,
    expected: CargoBaselineValue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CargoBaselineDriftKind {
    Missing { expected: String },
    Drifted { current: String, expected: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CargoBaselineDrift {
    pub table: String,
    pub key: String,
    #[serde(flatten)]
    pub kind: CargoBaselineDriftKind,
}

impl CargoBaselineDrift {
    pub fn full_key(&self) -> String {
        format!("[{}].{}", self.table, self.key)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CargoBaselineReport {
    pub is_workspace: bool,
    pub dist_line_tables: bool,
    pub missing: Vec<CargoBaselineDrift>,
    pub drifted: Vec<CargoBaselineDrift>,
}

impl CargoBaselineReport {
    pub fn is_aligned(&self) -> bool {
        self.missing.is_empty() && self.drifted.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CargoBaselineFixResult {
    pub applied: Vec<CargoBaselineDrift>,
    pub skipped: Vec<CargoBaselineDrift>,
    pub drifted: Vec<CargoBaselineDrift>,
    pub changed: bool,
}

fn has_layer(manifest: &ProjectManifest, name: &str) -> bool {
    manifest.layers.iter().any(|l| l == name)
}

fn resolve_profile_mode(manifest: &ProjectManifest, parsed: &toml::Value) -> (bool, bool) {
    let is_workspace = has_layer(manifest, "rust-workspace")
        || matches!(
            manifest.archetype_preset(),
            Some(Archetype::RustLibWorkspace | Archetype::RustDesktopApp)
        )
        || parsed.get("workspace").is_some();
    let is_desktop = manifest
        .options
        .get("desktop_app")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        || matches!(manifest.archetype_preset(), Some(Archetype::RustDesktopApp))
        || has_layer(manifest, "visual-delivery")
        || has_layer(manifest, "unbound-ui");
    let dist_line_tables = manifest
        .options
        .get("dist_debug")
        .and_then(|v| v.as_bool())
        .unwrap_or(is_desktop);
    (is_workspace, dist_line_tables)
}

fn expected_entries(is_workspace: bool, dist_line_tables: bool) -> Vec<BaselineEntry> {
    let mut entries = vec![
        BaselineEntry {
            table_path: &["profile", "dev"],
            table_header: "profile.dev",
            key: "debug",
            expected: CargoBaselineValue::Str("line-tables-only"),
        },
        BaselineEntry {
            table_path: &["profile", "dev"],
            table_header: "profile.dev",
            key: "opt-level",
            expected: CargoBaselineValue::Int(0),
        },
        BaselineEntry {
            table_path: &["profile", "dev", "package", "*"],
            table_header: "profile.dev.package.\"*\"",
            key: "opt-level",
            expected: CargoBaselineValue::Int(2),
        },
        BaselineEntry {
            table_path: &["profile", "dev", "package", "*"],
            table_header: "profile.dev.package.\"*\"",
            key: "debug",
            expected: CargoBaselineValue::Int(0),
        },
        BaselineEntry {
            table_path: &["profile", "test"],
            table_header: "profile.test",
            key: "debug",
            expected: if is_workspace {
                CargoBaselineValue::Int(0)
            } else {
                CargoBaselineValue::Str("line-tables-only")
            },
        },
        BaselineEntry {
            table_path: &["profile", "test"],
            table_header: "profile.test",
            key: "opt-level",
            expected: CargoBaselineValue::Int(0),
        },
        BaselineEntry {
            table_path: &["profile", "test", "package", "*"],
            table_header: "profile.test.package.\"*\"",
            key: "opt-level",
            expected: CargoBaselineValue::Int(2),
        },
        BaselineEntry {
            table_path: &["profile", "test", "package", "*"],
            table_header: "profile.test.package.\"*\"",
            key: "debug",
            expected: CargoBaselineValue::Int(0),
        },
    ];

    if is_workspace {
        entries.push(BaselineEntry {
            table_path: &["profile", "release"],
            table_header: "profile.release",
            key: "opt-level",
            expected: CargoBaselineValue::Int(1),
        });
    }
    entries.extend([
        BaselineEntry {
            table_path: &["profile", "release"],
            table_header: "profile.release",
            key: "lto",
            expected: CargoBaselineValue::Str("off"),
        },
        BaselineEntry {
            table_path: &["profile", "release"],
            table_header: "profile.release",
            key: "codegen-units",
            expected: CargoBaselineValue::Int(if is_workspace { 32 } else { 16 }),
        },
        BaselineEntry {
            table_path: &["profile", "release"],
            table_header: "profile.release",
            key: "incremental",
            expected: CargoBaselineValue::Bool(true),
        },
        BaselineEntry {
            table_path: &["profile", "release"],
            table_header: "profile.release",
            key: "debug",
            expected: CargoBaselineValue::Int(0),
        },
        BaselineEntry {
            table_path: &["profile", "release"],
            table_header: "profile.release",
            key: "panic",
            expected: CargoBaselineValue::Str("unwind"),
        },
        BaselineEntry {
            table_path: &["profile", "release"],
            table_header: "profile.release",
            key: "strip",
            expected: CargoBaselineValue::Bool(false),
        },
    ]);

    if is_workspace {
        entries.push(BaselineEntry {
            table_path: &["profile", "release", "package", "*"],
            table_header: "profile.release.package.\"*\"",
            key: "opt-level",
            expected: CargoBaselineValue::Int(3),
        });
    }

    entries.extend([
        BaselineEntry {
            table_path: &["profile", "rel-diag"],
            table_header: "profile.rel-diag",
            key: "inherits",
            expected: CargoBaselineValue::Str("release"),
        },
        BaselineEntry {
            table_path: &["profile", "rel-diag"],
            table_header: "profile.rel-diag",
            key: "debug",
            expected: CargoBaselineValue::Str("line-tables-only"),
        },
        BaselineEntry {
            table_path: &["profile", "dist"],
            table_header: "profile.dist",
            key: "inherits",
            expected: CargoBaselineValue::Str("release"),
        },
        BaselineEntry {
            table_path: &["profile", "dist"],
            table_header: "profile.dist",
            key: "opt-level",
            expected: CargoBaselineValue::Int(3),
        },
        BaselineEntry {
            table_path: &["profile", "dist"],
            table_header: "profile.dist",
            key: "lto",
            expected: CargoBaselineValue::Str("thin"),
        },
        BaselineEntry {
            table_path: &["profile", "dist"],
            table_header: "profile.dist",
            key: "codegen-units",
            expected: CargoBaselineValue::Int(16),
        },
        BaselineEntry {
            table_path: &["profile", "dist"],
            table_header: "profile.dist",
            key: "incremental",
            expected: CargoBaselineValue::Bool(false),
        },
        BaselineEntry {
            table_path: &["profile", "dist"],
            table_header: "profile.dist",
            key: "debug",
            expected: if dist_line_tables {
                CargoBaselineValue::Str("line-tables-only")
            } else {
                CargoBaselineValue::Int(0)
            },
        },
        BaselineEntry {
            table_path: &["profile", "dist"],
            table_header: "profile.dist",
            key: "strip",
            expected: CargoBaselineValue::Bool(!dist_line_tables),
        },
    ]);

    entries
}

fn lookup_table<'a>(
    root: &'a toml::Value,
    path: &[&str],
) -> Option<&'a toml::map::Map<String, toml::Value>> {
    let mut cur = root;
    for seg in path {
        cur = cur.as_table()?.get(*seg)?;
    }
    cur.as_table()
}

fn format_toml_value(val: &toml::Value) -> String {
    match val {
        toml::Value::String(s) => format!("\"{s}\""),
        toml::Value::Integer(n) => n.to_string(),
        toml::Value::Float(f) => f.to_string(),
        toml::Value::Boolean(b) => b.to_string(),
        other => other.to_string(),
    }
}

pub fn inspect_cargo_toml_str(
    content: &str,
    manifest: &ProjectManifest,
) -> std::result::Result<CargoBaselineReport, String> {
    let parsed: toml::Value = toml::from_str(content).map_err(|e| e.to_string())?;
    let (is_workspace, dist_line_tables) = resolve_profile_mode(manifest, &parsed);
    let entries = expected_entries(is_workspace, dist_line_tables);

    let mut missing = Vec::new();
    let mut drifted = Vec::new();

    for entry in entries {
        let actual = lookup_table(&parsed, entry.table_path).and_then(|t| t.get(entry.key));
        match actual {
            None => missing.push(CargoBaselineDrift {
                table: entry.table_header.to_string(),
                key: entry.key.to_string(),
                kind: CargoBaselineDriftKind::Missing {
                    expected: entry.expected.to_toml_literal(),
                },
            }),
            Some(val) if !entry.expected.matches_toml_value(entry.key, val) => {
                drifted.push(CargoBaselineDrift {
                    table: entry.table_header.to_string(),
                    key: entry.key.to_string(),
                    kind: CargoBaselineDriftKind::Drifted {
                        current: format_toml_value(val),
                        expected: entry.expected.to_toml_literal(),
                    },
                });
            }
            Some(_) => {}
        }
    }

    Ok(CargoBaselineReport {
        is_workspace,
        dist_line_tables,
        missing,
        drifted,
    })
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '#' => return line[..idx].trim_end(),
                _ => {}
            }
        }
    }
    line.trim_end()
}

fn parse_table_header_path(line: &str) -> Option<Vec<String>> {
    let stripped = strip_toml_comment(line).trim();
    if !stripped.starts_with('[') || stripped.starts_with("[[") || !stripped.ends_with(']') {
        return None;
    }
    let val: toml::Value = toml::from_str(&format!("{stripped}\n")).ok()?;
    let mut path = Vec::new();
    let mut cur = &val;
    loop {
        let table = cur.as_table()?;
        if table.len() != 1 {
            break;
        }
        let Some((k, v)) = table.iter().next() else {
            break;
        };
        path.push(k.clone());
        if v.is_table() {
            cur = v;
        } else {
            break;
        }
    }
    if path.is_empty() { None } else { Some(path) }
}

fn update_multiline_state(line: &str, state: &mut Option<&'static str>) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match *state {
            Some(delim) => {
                let d = delim.as_bytes();
                if delim == "\"\"\"" && bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if i + 3 <= bytes.len() && &bytes[i..i + 3] == d {
                    *state = None;
                    i += 3;
                } else {
                    i += 1;
                }
            }
            None => {
                if bytes[i] == b'#' {
                    break;
                }
                if i + 3 <= bytes.len() && &bytes[i..i + 3] == b"\"\"\"" {
                    *state = Some("\"\"\"");
                    i += 3;
                } else if i + 3 <= bytes.len() && &bytes[i..i + 3] == b"'''" {
                    *state = Some("'''");
                    i += 3;
                } else if bytes[i] == b'"' {
                    i += 1;
                    while i < bytes.len() {
                        if bytes[i] == b'\\' {
                            i += 2;
                        } else if bytes[i] == b'"' {
                            i += 1;
                            break;
                        } else {
                            i += 1;
                        }
                    }
                } else if bytes[i] == b'\'' {
                    i += 1;
                    while i < bytes.len() {
                        if bytes[i] == b'\'' {
                            i += 1;
                            break;
                        }
                        i += 1;
                    }
                } else {
                    i += 1;
                }
            }
        }
    }
}

struct TableSection {
    path: Vec<String>,
    header_line: usize,
    end_line: usize,
}

fn scan_table_sections(lines: &[&str]) -> Vec<TableSection> {
    let mut headers: Vec<(Vec<String>, usize)> = Vec::new();
    let mut multiline: Option<&'static str> = None;

    for (idx, line) in lines.iter().enumerate() {
        let was_multiline = multiline.is_some();
        if !was_multiline && let Some(path) = parse_table_header_path(line) {
            headers.push((path, idx));
        }
        update_multiline_state(line, &mut multiline);
    }

    let mut sections = Vec::with_capacity(headers.len());
    for (i, (path, start)) in headers.iter().enumerate() {
        let end = headers
            .get(i + 1)
            .map(|(_, next)| *next)
            .unwrap_or(lines.len());
        sections.push(TableSection {
            path: path.clone(),
            header_line: *start,
            end_line: end,
        });
    }
    sections
}

fn insertion_line_for_section(lines: &[&str], section: &TableSection) -> usize {
    let mut pos = section.end_line;
    while pos > section.header_line + 1 {
        let trimmed = lines[pos - 1].trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            pos -= 1;
        } else {
            break;
        }
    }
    pos
}

pub fn patch_cargo_toml_str(
    content: &str,
    manifest: &ProjectManifest,
) -> std::result::Result<(String, CargoBaselineFixResult), String> {
    let parsed: toml::Value = toml::from_str(content).map_err(|e| e.to_string())?;
    let (is_workspace, dist_line_tables) = resolve_profile_mode(manifest, &parsed);
    let entries = expected_entries(is_workspace, dist_line_tables);

    let mut missing_entries: Vec<BaselineEntry> = Vec::new();
    let mut drifted: Vec<CargoBaselineDrift> = Vec::new();

    for entry in entries {
        let actual = lookup_table(&parsed, entry.table_path).and_then(|t| t.get(entry.key));
        match actual {
            None => missing_entries.push(entry),
            Some(val) if !entry.expected.matches_toml_value(entry.key, val) => {
                drifted.push(CargoBaselineDrift {
                    table: entry.table_header.to_string(),
                    key: entry.key.to_string(),
                    kind: CargoBaselineDriftKind::Drifted {
                        current: format_toml_value(val),
                        expected: entry.expected.to_toml_literal(),
                    },
                });
            }
            Some(_) => {}
        }
    }

    if missing_entries.is_empty() {
        return Ok((
            content.to_string(),
            CargoBaselineFixResult {
                applied: Vec::new(),
                skipped: Vec::new(),
                drifted,
                changed: false,
            },
        ));
    }

    let line_ending = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let raw_lines: Vec<&str> = content
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let has_trailing_newline = content.ends_with('\n');
    let effective_lines: Vec<&str> = if has_trailing_newline && raw_lines.last() == Some(&"") {
        raw_lines[..raw_lines.len() - 1].to_vec()
    } else {
        raw_lines
    };

    let sections = scan_table_sections(&effective_lines);
    let mut section_by_path: BTreeMap<Vec<String>, usize> = BTreeMap::new();
    for (idx, sec) in sections.iter().enumerate() {
        section_by_path.insert(sec.path.clone(), idx);
    }

    let mut grouped_order: Vec<(Vec<String>, &'static str)> = Vec::new();
    let mut grouped_entries: BTreeMap<Vec<String>, Vec<BaselineEntry>> = BTreeMap::new();
    for entry in missing_entries {
        let path: Vec<String> = entry.table_path.iter().map(|s| (*s).to_string()).collect();
        if !grouped_entries.contains_key(&path) {
            grouped_order.push((path.clone(), entry.table_header));
        }
        grouped_entries.entry(path).or_default().push(entry);
    }

    let mut insert_before: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut append_blocks: Vec<Vec<String>> = Vec::new();
    let mut applied: Vec<CargoBaselineDrift> = Vec::new();
    let mut skipped: Vec<CargoBaselineDrift> = Vec::new();

    for (path, header) in grouped_order {
        let Some(group) = grouped_entries.remove(&path) else {
            continue;
        };
        if let Some(&sec_idx) = section_by_path.get(&path) {
            let pos = insertion_line_for_section(&effective_lines, &sections[sec_idx]);
            let target = insert_before.entry(pos).or_default();
            for entry in group {
                let lit = entry.expected.to_toml_literal();
                target.push(format!("{} = {lit}", entry.key));
                applied.push(CargoBaselineDrift {
                    table: entry.table_header.to_string(),
                    key: entry.key.to_string(),
                    kind: CargoBaselineDriftKind::Missing { expected: lit },
                });
            }
        } else {
            let path_refs: Vec<&str> = path.iter().map(String::as_str).collect();
            if lookup_table(&parsed, &path_refs).is_some() {
                for entry in group {
                    skipped.push(CargoBaselineDrift {
                        table: entry.table_header.to_string(),
                        key: entry.key.to_string(),
                        kind: CargoBaselineDriftKind::Missing {
                            expected: entry.expected.to_toml_literal(),
                        },
                    });
                }
            } else {
                let mut block = Vec::with_capacity(group.len() + 1);
                block.push(format!("[{header}]"));
                for entry in group {
                    let lit = entry.expected.to_toml_literal();
                    block.push(format!("{} = {lit}", entry.key));
                    applied.push(CargoBaselineDrift {
                        table: entry.table_header.to_string(),
                        key: entry.key.to_string(),
                        kind: CargoBaselineDriftKind::Missing { expected: lit },
                    });
                }
                append_blocks.push(block);
            }
        }
    }

    if applied.is_empty() {
        return Ok((
            content.to_string(),
            CargoBaselineFixResult {
                applied,
                skipped,
                drifted,
                changed: false,
            },
        ));
    }

    let mut out_lines: Vec<String> = Vec::with_capacity(effective_lines.len() + applied.len() + 8);
    for (idx, line) in effective_lines.iter().enumerate() {
        if let Some(to_insert) = insert_before.remove(&idx) {
            out_lines.extend(to_insert);
        }
        out_lines.push((*line).to_string());
    }
    if let Some(to_insert) = insert_before.remove(&effective_lines.len()) {
        out_lines.extend(to_insert);
    }

    for block in append_blocks {
        if !out_lines.is_empty() && !out_lines.last().is_some_and(|l| l.trim().is_empty()) {
            out_lines.push(String::new());
        }
        out_lines.extend(block);
    }

    let mut patched = out_lines.join(line_ending);
    if has_trailing_newline || !patched.ends_with(line_ending) {
        patched.push_str(line_ending);
    }

    let _: toml::Value =
        toml::from_str(&patched).map_err(|e| format!("补齐后 TOML 校验失败: {e}"))?;

    Ok((
        patched,
        CargoBaselineFixResult {
            applied,
            skipped,
            drifted,
            changed: true,
        },
    ))
}

pub fn inspect_cargo_baseline(
    root: &Path,
    manifest: &ProjectManifest,
) -> Option<std::result::Result<CargoBaselineReport, String>> {
    let cargo_toml = root.join("Cargo.toml");
    if !cargo_toml.is_file() {
        return None;
    }
    let content = match std::fs::read_to_string(&cargo_toml) {
        Ok(c) => c,
        Err(e) => return Some(Err(e.to_string())),
    };
    Some(inspect_cargo_toml_str(&content, manifest))
}

pub fn apply_cargo_baseline_fix(
    root: &Path,
    manifest: &ProjectManifest,
) -> Option<std::result::Result<CargoBaselineFixResult, String>> {
    let cargo_toml = root.join("Cargo.toml");
    if !cargo_toml.is_file() {
        return None;
    }
    let content = match std::fs::read_to_string(&cargo_toml) {
        Ok(c) => c,
        Err(e) => return Some(Err(e.to_string())),
    };
    match patch_cargo_toml_str(&content, manifest) {
        Ok((patched, result)) => {
            if result.changed
                && let Err(e) = std::fs::write(&cargo_toml, patched)
            {
                return Some(Err(e.to_string()));
            }
            Some(Ok(result))
        }
        Err(e) => Some(Err(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_manifest(
        archetype: Option<&str>,
        visibility: Option<&str>,
        layers: &[&str],
        options: BTreeMap<String, serde_json::Value>,
    ) -> ProjectManifest {
        ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: "0.1.0".to_string(),
            project_name: "demo".to_string(),
            archetype: archetype.map(String::from),
            visibility: visibility.map(String::from),
            layers: layers.iter().map(|s| (*s).to_string()).collect(),
            options,
            generated_at: "2026-01-01T00:00:00Z".to_string(),
            files: BTreeMap::new(),
        }
    }

    #[test]
    fn workspace_desktop_baseline_patch_adds_missing_keys_idempotently_and_preserves_custom_hot_deps()
     {
        let manifest = make_manifest(
            Some("rust-desktop-app"),
            Some("public"),
            &["common", "rust-workspace", "visual-delivery"],
            BTreeMap::new(),
        );
        let original = r#"[workspace]
resolver = "3"
members = ["crates/*"]

# 用户自定义 dev 配置与热点依赖优化档
[profile.dev]
opt-level = 1

[profile.dev.package.image]
opt-level = 3

[profile.dev.package."*"]
opt-level = 2
overflow-checks = false
"#;

        let report_before = inspect_cargo_toml_str(original, &manifest).expect("解析应成功");
        assert!(!report_before.missing.is_empty());
        assert_eq!(report_before.drifted.len(), 1);
        assert_eq!(
            report_before.drifted[0].full_key(),
            "[profile.dev].opt-level"
        );

        let (patched, first_fix) = patch_cargo_toml_str(original, &manifest).expect("补齐应成功");
        assert!(first_fix.changed);
        assert!(first_fix.skipped.is_empty());
        assert_eq!(first_fix.drifted.len(), 1);

        let parsed: toml::Value = toml::from_str(&patched).expect("补齐结果必须是合法 TOML");
        assert_eq!(
            parsed["profile"]["dev"]["opt-level"].as_integer(),
            Some(1),
            "已有用户自定义 opt-level 绝不能被覆盖"
        );
        assert_eq!(
            parsed["profile"]["dev"]["debug"].as_str(),
            Some("line-tables-only")
        );
        assert_eq!(
            parsed["profile"]["dev"]["package"]["image"]["opt-level"].as_integer(),
            Some(3),
            "用户自定义热点依赖优化档绝不能被覆盖"
        );
        assert_eq!(
            parsed["profile"]["dev"]["package"]["*"]["overflow-checks"].as_bool(),
            Some(false)
        );
        assert_eq!(
            parsed["profile"]["dev"]["package"]["*"]["debug"].as_integer(),
            Some(0)
        );
        assert_eq!(parsed["profile"]["test"]["debug"].as_integer(), Some(0));
        assert_eq!(
            parsed["profile"]["release"]["opt-level"].as_integer(),
            Some(1)
        );
        assert_eq!(
            parsed["profile"]["release"]["codegen-units"].as_integer(),
            Some(32)
        );
        assert_eq!(
            parsed["profile"]["release"]["package"]["*"]["opt-level"].as_integer(),
            Some(3)
        );
        assert_eq!(
            parsed["profile"]["dist"]["debug"].as_str(),
            Some("line-tables-only")
        );
        assert_eq!(parsed["profile"]["dist"]["strip"].as_bool(), Some(false));
        assert!(patched.contains("# 用户自定义 dev 配置与热点依赖优化档"));

        let (patched_twice, second_fix) =
            patch_cargo_toml_str(&patched, &manifest).expect("二次补齐应成功");
        assert!(!second_fix.changed, "重复补齐必须完全幂等");
        assert!(second_fix.applied.is_empty());
        assert_eq!(patched_twice, patched);
    }

    #[test]
    fn single_crate_cli_baseline_uses_line_tables_in_test_and_strip_in_dist() {
        let manifest = make_manifest(
            Some("rust-cli"),
            Some("public"),
            &["common", "rust"],
            BTreeMap::new(),
        );
        let original = "[package]\nname = \"demo-cli\"\nversion = \"0.1.0\"\nedition = \"2024\"\n";
        let (patched, fix) = patch_cargo_toml_str(original, &manifest).expect("补齐应成功");
        assert!(fix.changed);
        assert!(fix.drifted.is_empty());

        let parsed: toml::Value = toml::from_str(&patched).expect("合法 TOML");
        assert_eq!(
            parsed["profile"]["test"]["debug"].as_str(),
            Some("line-tables-only")
        );
        assert_eq!(
            parsed["profile"]["release"]["codegen-units"].as_integer(),
            Some(16)
        );
        assert!(parsed["profile"]["release"].get("opt-level").is_none());
        assert!(parsed["profile"]["release"].get("package").is_none());
        assert_eq!(parsed["profile"]["dist"]["debug"].as_integer(), Some(0));
        assert_eq!(parsed["profile"]["dist"]["strip"].as_bool(), Some(true));

        let after = inspect_cargo_toml_str(&patched, &manifest).expect("补齐后巡检应成功");
        assert!(after.is_aligned());
    }

    #[test]
    fn semantic_equivalents_do_not_report_false_drift() {
        let manifest = make_manifest(
            Some("rust-cli"),
            Some("public"),
            &["common", "rust"],
            BTreeMap::new(),
        );
        let content = r#"[package]
name = "demo"
version = "0.1.0"
edition = "2024"

[profile.dev]
debug = "line-tables-only"
opt-level = 0

[profile.dev.package."*"]
opt-level = 2
debug = false

[profile.test]
debug = "line-tables-only"
opt-level = 0

[profile.test.package."*"]
opt-level = 2
debug = false

[profile.release]
lto = false
codegen-units = 16
incremental = true
debug = false
panic = "unwind"
strip = "none"

[profile.rel-diag]
inherits = "release"
debug = "line-tables-only"

[profile.dist]
inherits = "release"
opt-level = 3
lto = "thin"
codegen-units = 16
incremental = false
debug = false
strip = "symbols"
"#;
        let report = inspect_cargo_toml_str(content, &manifest).expect("解析应成功");
        assert!(
            report.is_aligned(),
            "语义等价配置不应误报漂移: missing={:?}, drifted={:?}",
            report.missing,
            report.drifted
        );
    }
}
