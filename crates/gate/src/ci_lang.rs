//! CI 工作流语言门禁（`.github/workflows/*.yml` / `*.yaml`）。
//!
//! 依据 `.pengj-templates/gate.toml` 的顶层 `repo_lang`（缺省回退 `commit.subject_lang`，
//! 两者均缺省时默认 `zh`）校验工作流面向用户的元信息语言：
//! - `repo_lang = "zh"`：每个非纯内部 `workflow_call` 的用户可见工作流，其顶层 `name:`
//!   必须存在且包含至少 1 个汉字（job ID 与 required status check 名称保持 ASCII，不受限）。
//! - `repo_lang = "en"`：顶层 `name:`、step `name:` 与输入 `description:` 均不得包含任何汉字。

use std::path::Path;

use crate::config::{Config, SubjectLang};

/// 单条 CI 工作流语言违规记录。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub path: String,
    pub line: usize,
    pub reason: String,
}

fn contains_han(text: &str) -> bool {
    text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

/// 剥离 YAML 值尾部非引号内的 `#` 注释，并去掉成对单/双引号。
fn clean_yaml_scalar(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut end = trimmed.len();
    for (idx, ch) in trimmed.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_double => escaped = true,
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' if !in_single && !in_double => {
                // YAML 要求行内注释前有空白或位于开头
                if idx == 0 || trimmed[..idx].ends_with(char::is_whitespace) {
                    end = idx;
                    break;
                }
            }
            _ => {}
        }
    }
    let body = trimmed[..end].trim();
    if body.len() >= 2
        && ((body.starts_with('"') && body.ends_with('"'))
            || (body.starts_with('\'') && body.ends_with('\'')))
    {
        body[1..body.len() - 1].to_string()
    } else {
        body.to_string()
    }
}

fn indent_of(line: &str) -> usize {
    line.bytes().take_while(|b| *b == b' ').count()
}

fn starts_block_scalar(val_after_colon: &str) -> bool {
    let trimmed = val_after_colon.trim();
    let without_comment = trimmed.split('#').next().unwrap_or("").trim();
    matches!(
        without_comment,
        "|" | "|-" | "|+" | ">" | ">-" | ">+" | "|2" | ">2"
    )
}

/// 判断工作流是否仅包含 `workflow_call` 触发器（纯内部可复用工作流）。
fn is_pure_workflow_call(content: &str) -> bool {
    let mut in_on = false;
    let mut trigger_indent: Option<usize> = None;
    let mut triggers: Vec<String> = Vec::new();

    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = indent_of(raw_line);

        if indent == 0 {
            if let Some(rest) = trimmed
                .strip_prefix("on:")
                .or_else(|| trimmed.strip_prefix("\"on\":"))
                .or_else(|| trimmed.strip_prefix("'on':"))
            {
                let rest = clean_yaml_scalar(rest);
                if !rest.is_empty() {
                    // 行内形式：`on: workflow_call` 或 `on: [workflow_call]`
                    let inner = rest
                        .strip_prefix('[')
                        .and_then(|s| s.strip_suffix(']'))
                        .unwrap_or(&rest);
                    for item in inner.split(',') {
                        let key = clean_yaml_scalar(item);
                        if !key.is_empty() {
                            triggers.push(key);
                        }
                    }
                    in_on = false;
                } else {
                    in_on = true;
                    trigger_indent = None;
                }
                continue;
            } else if in_on {
                break;
            }
            continue;
        }

        if in_on {
            let expected = match trigger_indent {
                Some(i) => i,
                None => {
                    trigger_indent = Some(indent);
                    indent
                }
            };
            if indent == expected {
                if let Some(item) = trimmed.strip_prefix('-') {
                    let key = clean_yaml_scalar(item);
                    if !key.is_empty() {
                        triggers.push(key);
                    }
                } else if let Some((k, _)) = trimmed.split_once(':') {
                    let key = clean_yaml_scalar(k);
                    if !key.is_empty() {
                        triggers.push(key);
                    }
                }
            }
        }
    }

    !triggers.is_empty() && triggers.iter().all(|t| t == "workflow_call")
}

/// 校验单个工作流文件的内容。
pub fn inspect_workflow(rel_path: &str, content: &str, lang: SubjectLang) -> Vec<Violation> {
    let mut violations = Vec::new();
    let pure_reusable = is_pure_workflow_call(content);

    let mut top_name: Option<(usize, String)> = None;
    let mut block_scalar_parent_indent: Option<usize> = None;
    let mut steps_indent: Option<usize> = None;

    for (idx, raw_line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = indent_of(raw_line);

        // 跳过多行块标量（如 `run: |`）正文
        if let Some(parent_indent) = block_scalar_parent_indent {
            if indent > parent_indent {
                continue;
            }
            block_scalar_parent_indent = None;
        }

        if trimmed.starts_with('#') {
            continue;
        }

        // 退出 steps 作用域
        if let Some(s_indent) = steps_indent
            && indent <= s_indent
        {
            steps_indent = None;
        }

        // 识别顶层 `name:`
        if indent == 0
            && let Some(rest) = trimmed.strip_prefix("name:")
        {
            let value = clean_yaml_scalar(rest);
            top_name = Some((line_no, value));
        }

        // 识别 `steps:` 起始缩进
        if trimmed == "steps:" || trimmed.starts_with("steps: #") {
            steps_indent = Some(indent);
        }

        if lang == SubjectLang::En {
            // 校验 step `name:`（位于 `steps:` 块下）
            if steps_indent.is_some() {
                let step_name_val = trimmed
                    .strip_prefix("- name:")
                    .or_else(|| trimmed.strip_prefix("name:"));
                if let Some(rest) = step_name_val {
                    let value = clean_yaml_scalar(rest);
                    if contains_han(&value) {
                        violations.push(Violation {
                            path: rel_path.to_string(),
                            line: line_no,
                            reason: format!(
                                "repo_lang=en forbids Han characters in step `name:` (`{value}`)"
                            ),
                        });
                    }
                }
            }

            // 校验输入 `description:`
            if let Some(rest) = trimmed.strip_prefix("description:") {
                let value = clean_yaml_scalar(rest);
                if contains_han(&value) {
                    violations.push(Violation {
                        path: rel_path.to_string(),
                        line: line_no,
                        reason: format!(
                            "repo_lang=en forbids Han characters in `description:` (`{value}`)"
                        ),
                    });
                }
            }
        }

        // 若本行开启了多行块标量，记录其父缩进以便跳过后续脚本正文
        if let Some((_, after_colon)) = trimmed.split_once(':')
            && starts_block_scalar(after_colon)
        {
            block_scalar_parent_indent = Some(indent);
        }
    }

    match lang {
        SubjectLang::Zh => {
            if !pure_reusable {
                match top_name {
                    Some((line_no, value)) if !contains_han(&value) => {
                        violations.push(Violation {
                            path: rel_path.to_string(),
                            line: line_no,
                            reason: format!(
                                "repo_lang=zh requires at least 1 Han character in top-level `name:` (found `{value}`)"
                            ),
                        });
                    }
                    None => {
                        violations.push(Violation {
                            path: rel_path.to_string(),
                            line: 1,
                            reason: "repo_lang=zh requires a top-level `name:` with at least 1 Han character"
                                .to_string(),
                        });
                    }
                    Some(_) => {}
                }
            }
        }
        SubjectLang::En => {
            if let Some((line_no, value)) = top_name
                && contains_han(&value)
            {
                violations.push(Violation {
                    path: rel_path.to_string(),
                    line: line_no,
                    reason: format!(
                        "repo_lang=en forbids Han characters in top-level `name:` (`{value}`)"
                    ),
                });
            }
        }
    }

    violations
}

/// 扫描 `<repo_root>/.github/workflows/*.{yml,yaml}` 并返回所有语言违规。
pub fn find_violations(repo_root: &Path, lang: SubjectLang) -> Result<Vec<Violation>, String> {
    let wf_dir = repo_root.join(".github").join("workflows");
    if !wf_dir.is_dir() {
        return Ok(Vec::new());
    }

    let entries = std::fs::read_dir(&wf_dir)
        .map_err(|err| format!("failed to read {}: {err}", wf_dir.display()))?;

    let mut files = Vec::new();
    for entry in entries {
        let entry =
            entry.map_err(|err| format!("failed to read entry in {}: {err}", wf_dir.display()))?;
        let file_type = entry
            .file_type()
            .map_err(|err| format!("failed to inspect {}: {err}", entry.path().display()))?;
        if !file_type.is_file() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if name.ends_with(".yml") || name.ends_with(".yaml") {
            files.push((name, entry.path()));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut violations = Vec::new();
    for (name, path) in files {
        let content = std::fs::read_to_string(&path)
            .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
        let rel_path = format!(".github/workflows/{name}");
        violations.extend(inspect_workflow(&rel_path, &content, lang));
    }

    Ok(violations)
}

/// 执行 CI 工作流语言门禁。返回 `0` 表示通过，`1` 表示存在违规。
pub fn check(repo_root: &Path, config: &Config) -> Result<u8, String> {
    let lang = config.repo_lang()?;
    let violations = find_violations(repo_root, lang)?;
    if violations.is_empty() {
        return Ok(0);
    }

    eprintln!(
        "[gate] CI workflow language check failed (repo_lang = \"{}\"):",
        lang.as_str()
    );
    for v in &violations {
        eprintln!("  - {}:{} {}", v.path, v.line, v.reason);
    }
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "pengj-gate-ci-lang-{label}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn zh_accepts_chinese_top_name_and_ascii_job_names() {
        let yaml = r#"
name: Rust 工作区 CI

on:
  pull_request:
  push:
    branches: [main]

jobs:
  linux-test:
    name: linux-test
    runs-on: ubuntu-latest
    steps:
      - name: Run cargo nextest
        run: echo "ok"
"#;
        let violations = inspect_workflow(".github/workflows/ci.yml", yaml, SubjectLang::Zh);
        assert!(violations.is_empty(), "{violations:?}");
    }

    #[test]
    fn zh_rejects_ascii_only_or_missing_top_name_for_visible_workflows() {
        let ascii_yaml = "name: Rust Workspace CI\non:\n  push:\njobs:\n  ci:\n    runs-on: ubuntu-latest\n";
        let v1 = inspect_workflow(".github/workflows/ci.yml", ascii_yaml, SubjectLang::Zh);
        assert_eq!(v1.len(), 1);
        assert_eq!(v1[0].line, 1);

        let missing_yaml = "on:\n  workflow_dispatch:\njobs:\n  ci:\n    runs-on: ubuntu-latest\n";
        let v2 = inspect_workflow(".github/workflows/ci.yml", missing_yaml, SubjectLang::Zh);
        assert_eq!(v2.len(), 1);
    }

    #[test]
    fn zh_exempts_pure_workflow_call_reusable_workflows() {
        let yaml = r#"
name: rust-ci-reusable

on:
  workflow_call:
    inputs:
      tag:
        description: "Release tag"
        type: string

jobs:
  plan:
    runs-on: ubuntu-latest
"#;
        let violations = inspect_workflow(
            ".github/workflows/rust-ci-reusable.yml",
            yaml,
            SubjectLang::Zh,
        );
        assert!(violations.is_empty(), "{violations:?}");
    }

    #[test]
    fn en_rejects_han_in_top_name_step_name_and_description_but_ignores_run_scripts() {
        let bad_yaml = r#"
name: 提交门禁

on:
  workflow_dispatch:
    inputs:
      tag:
        description: "版本号"
        type: string

jobs:
  gate:
    runs-on: ubuntu-latest
    steps:
      - name: 校验提交
        run: |
          name: 中文脚本行不应误报
          description: 也不应误报
          echo "ok"
"#;
        let violations = inspect_workflow(".github/workflows/gate.yml", bad_yaml, SubjectLang::En);
        assert_eq!(violations.len(), 3, "{violations:?}");
        assert!(violations.iter().any(|v| v.reason.contains("top-level")));
        assert!(violations.iter().any(|v| v.reason.contains("step `name:`")));
        assert!(violations.iter().any(|v| v.reason.contains("`description:`")));
    }

    #[test]
    fn en_accepts_clean_english_workflow() {
        let ok_yaml = r#"
name: Rust Workspace CI

on:
  workflow_dispatch:
    inputs:
      tag:
        description: "Release tag"
        type: string

jobs:
  ci:
    runs-on: ubuntu-latest
    steps:
      - name: Run tests
        run: echo "ok"
"#;
        let violations = inspect_workflow(".github/workflows/ci.yml", ok_yaml, SubjectLang::En);
        assert!(violations.is_empty(), "{violations:?}");
    }

    #[test]
    fn check_reads_repo_lang_from_config_and_scans_dir() {
        let dir = make_temp_dir("scan");
        let wf_dir = dir.join(".github").join("workflows");
        std::fs::create_dir_all(&wf_dir).unwrap();
        std::fs::write(
            wf_dir.join("ci.yml"),
            "name: Rust Workspace CI\non:\n  push:\njobs: {}\n",
        )
        .unwrap();

        let cfg_zh = crate::config::parse("repo_lang = \"zh\"\n").unwrap();
        assert_eq!(check(&dir, &cfg_zh).unwrap(), 1);

        let cfg_en = crate::config::parse("repo_lang = \"en\"\n").unwrap();
        assert_eq!(check(&dir, &cfg_en).unwrap(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
