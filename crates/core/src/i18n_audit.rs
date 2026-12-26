use std::collections::BTreeSet;
use std::path::Path;

use crate::error::CoreError;
use crate::manifest::ProjectManifest;
use crate::render::is_text;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    En,
    #[default]
    Zh,
}

impl Lang {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "zh" => Some(Lang::Zh),
            "en" => Some(Lang::En),
            _ => None,
        }
    }

    pub fn from_repo_lang(value: Option<&str>) -> Self {
        match value {
            Some("en") => Lang::En,
            _ => Lang::Zh,
        }
    }

    pub fn from_skill_lang(value: Option<&str>) -> Self {
        Self::from_repo_lang(value)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Zh => "zh",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub path: String,
    pub lang: Lang,
    pub kind: FindingKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindingKind {
    HanInEnglish,
    NoHanInChinese,
}

impl FindingKind {
    pub fn as_str(self) -> &'static str {
        match self {
            FindingKind::HanInEnglish => "en 项目出现汉字",
            FindingKind::NoHanInChinese => "zh 项目文案缺中文",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LangAudit {
    pub lang: Lang,
    pub files_checked: usize,
    pub findings: Vec<Finding>,
}

impl LangAudit {
    pub fn has_violations(&self) -> bool {
        !self.findings.is_empty()
    }
}

pub fn contains_han(text: &str) -> bool {
    text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

pub fn is_machine_owned(path: &str) -> bool {
    let p = path.replace('\\', "/");
    if p.ends_with(".json") {
        return true;
    }
    if p.starts_with(".agents/skills/") && (p.contains("/scripts/") || p.ends_with(".sh")) {
        return true;
    }
    matches!(
        p.as_str(),
        "Cargo.toml" | "rust-toolchain.toml" | "src/main.rs"
    )
}

fn is_exempt_reference_skill(path: &str) -> bool {
    let p = path.replace('\\', "/");
    p.starts_with(".agents/skills/ui-design/") || p.starts_with(".agents/skills/unbound-ui-design/")
}

fn check_file(path: &str, text: &str, lang: Lang) -> Option<Finding> {
    if is_exempt_reference_skill(path) {
        return None;
    }
    let han = contains_han(text);
    let violating = match lang {
        Lang::En => han,
        Lang::Zh => !han && !is_machine_owned(path),
    };
    violating.then(|| Finding {
        path: path.to_string(),
        lang,
        kind: match lang {
            Lang::En => FindingKind::HanInEnglish,
            Lang::Zh => FindingKind::NoHanInChinese,
        },
    })
}

fn collect_files(dir: &Path, root: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if matches!(name.as_ref(), ".git" | "target" | "node_modules") {
                continue;
            }
            collect_files(&path, root, out);
        } else {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push(rel);
        }
    }
}

pub fn audit_generated(dir: &Path, lang: Lang) -> LangAudit {
    let mut paths = Vec::new();
    collect_files(dir, dir, &mut paths);
    let mut report = LangAudit {
        lang,
        ..LangAudit::default()
    };
    for rel in paths {
        let Ok(bytes) = std::fs::read(dir.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR)))
        else {
            continue;
        };
        if !is_text(&bytes) {
            continue;
        }
        report.files_checked += 1;
        let text = String::from_utf8_lossy(&bytes);
        if let Some(finding) = check_file(&rel, &text, lang) {
            report.findings.push(finding);
        }
    }
    report.findings.sort_by(|a, b| a.path.cmp(&b.path));
    report
}

pub fn audit_project_lang(dir: &Path, override_lang: Option<Lang>) -> Result<LangAudit, CoreError> {
    let manifest = ProjectManifest::load(dir)?;
    let lang = override_lang.unwrap_or_else(|| Lang::from_repo_lang(Some(manifest.repo_lang())));

    let mut report = LangAudit {
        lang,
        ..LangAudit::default()
    };
    let mut seen = BTreeSet::new();
    for rel in manifest.files.keys() {
        let normalized = rel.replace('\\', "/");
        if !seen.insert(normalized.clone()) {
            continue;
        }
        let Ok(bytes) = std::fs::read(dir.join(rel)) else {
            continue;
        };
        if !is_text(&bytes) {
            continue;
        }
        report.files_checked += 1;
        let text = String::from_utf8_lossy(&bytes);
        if let Some(finding) = check_file(&normalized, &text, lang) {
            report.findings.push(finding);
        }
    }
    report.findings.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(report)
}

pub fn format_findings(report: &LangAudit) -> Vec<String> {
    report
        .findings
        .iter()
        .map(|f| format!("  [{}] {}: {}", f.lang.as_str(), f.kind.as_str(), f.path))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_owned_allowlist_is_narrow() {
        for path in [
            ".agents/skills/git-workflow/scripts/sync-branch.ps1",
            ".agents\\skills\\mcp-bootstrap\\scripts\\ensure-mcp.mjs",
            ".vscode/settings.json",
            ".pengj-templates/manifest.json",
            "Cargo.toml",
            ".agents/skills/wizard/template.sh",
            "rust-toolchain.toml",
            "src/main.rs",
        ] {
            assert!(is_machine_owned(path), "{path} 应为机器产物");
        }
        for path in [
            ".pengj-templates/scripts/doctor.d/README.md",
            ".pengj-templates/scripts/doctor.sh",
            ".pengj-templates/scripts/doctor.cmd",
            ".pengj-templates/scripts/setup.sh",
            ".pengj-templates/scripts/setup.cmd",
            ".pengj-templates/gate.toml",
            "AGENTS.md",
            "CONTRIBUTING.md",
            ".pengj-templates/just/rust.just",
        ] {
            assert!(!is_machine_owned(path), "{path} 不应被当成机器产物");
        }
    }

    #[test]
    fn both_directions_are_checked() {
        let doc = "# 自定义环境检查\n使用 sh 执行。";
        assert!(check_file(".pengj-templates/scripts/doctor.d/README.md", doc, Lang::Zh).is_none());
        assert_eq!(
            check_file(".pengj-templates/scripts/doctor.d/README.md", doc, Lang::En),
            Some(Finding {
                path: ".pengj-templates/scripts/doctor.d/README.md".into(),
                lang: Lang::En,
                kind: FindingKind::HanInEnglish,
            })
        );

        let english_only = "# Custom environment checks\nRun with sh.";
        assert!(
            check_file(
                ".pengj-templates/scripts/doctor.d/README.md",
                english_only,
                Lang::En
            )
            .is_none()
        );
        assert_eq!(
            check_file(
                ".pengj-templates/scripts/doctor.d/README.md",
                english_only,
                Lang::Zh
            )
            .map(|f| f.kind),
            Some(FindingKind::NoHanInChinese)
        );

        assert!(check_file(".vscode/settings.json", "{}", Lang::Zh).is_none());
        assert!(check_file("src/main.rs", "fn main() {}", Lang::Zh).is_none());
    }

    #[test]
    fn audit_generated_walks_real_files() {
        let root = std::env::temp_dir().join(format!("pg-i18n-audit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".pengj-templates/scripts/doctor.d")).unwrap();
        std::fs::create_dir_all(root.join(".vscode")).unwrap();
        std::fs::write(
            root.join(".pengj-templates/scripts/doctor.d/README.md"),
            "# 自定义环境检查",
        )
        .unwrap();
        std::fs::write(root.join(".vscode/settings.json"), "{}").unwrap();

        let zh = audit_generated(&root, Lang::Zh);
        assert_eq!(zh.files_checked, 2);
        assert!(!zh.has_violations(), "{:?}", zh.findings);

        std::fs::write(
            root.join(".pengj-templates/scripts/doctor.d/README.md"),
            "# Custom environment checks",
        )
        .unwrap();
        let zh = audit_generated(&root, Lang::Zh);
        assert_eq!(zh.findings.len(), 1);
        assert_eq!(
            zh.findings[0].path,
            ".pengj-templates/scripts/doctor.d/README.md"
        );

        let en = audit_generated(&root, Lang::En);
        assert!(!en.has_violations(), "{:?}", en.findings);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn audit_project_scopes_to_manifest_and_infers_lang() {
        let root = std::env::temp_dir().join(format!("pg-i18n-project-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("AGENTS.md"), "# 编码规范").unwrap();
        std::fs::write(root.join("my-notes.md"), "# My English notes").unwrap();
        let manifest = serde_json::json!({
            "tool": "pengj-templates",
            "version": "0.0.0",
            "project_name": "demo",
            "layers": ["common"],
            "options": { "skill_lang": "zh" },
            "generated_at": "now",
            "files": { "AGENTS.md": "x", "my-notes.md": "y" }
        });
        std::fs::create_dir_all(root.join(crate::manifest::MANIFEST_DIR)).unwrap();
        std::fs::write(
            root.join(crate::manifest::MANIFEST_FILE),
            serde_json::to_string_pretty(&manifest).unwrap(),
        )
        .unwrap();

        let report = audit_project_lang(&root, None).unwrap();
        assert_eq!(report.lang, Lang::Zh);
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].path, "my-notes.md");

        let report = audit_project_lang(&root, Some(Lang::En)).unwrap();
        assert_eq!(report.lang, Lang::En);
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].path, "AGENTS.md");
        let _ = std::fs::remove_dir_all(&root);
    }
}
