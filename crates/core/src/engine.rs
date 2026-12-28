use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::context::RenderContext;
use crate::error::{CoreError, Result};
use crate::layer::{LAYER_META_FILE, LayerInfo, LayerMeta, SkillInfo};
use crate::manifest::ProjectManifest;
use crate::render::{is_text, render_text};

#[derive(Debug, Clone)]
pub struct Templates {
    root: PathBuf,
}

impl Templates {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn collect_files(&self, layer: &str) -> Result<Vec<(PathBuf, Vec<u8>)>> {
        let base = self.root.join(layer);
        let mut out = Vec::new();
        read_recursive(&base, &base, &mut out)?;
        Ok(out)
    }

    fn layer_metas(&self) -> Result<BTreeMap<String, LayerMeta>> {
        let mut metas = BTreeMap::new();
        let dir = std::fs::read_dir(&self.root)?;
        for entry in dir {
            let entry = entry?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let meta_path = path.join(LAYER_META_FILE);
            if !meta_path.exists() {
                continue;
            }
            let meta = parse_layer_meta(&std::fs::read(&meta_path)?)?;
            let id = path.file_name().unwrap().to_string_lossy().into_owned();
            metas.insert(id, meta);
        }
        Ok(metas)
    }

    pub fn require_layer_metas(&self) -> Result<BTreeMap<String, LayerMeta>> {
        let metas = self.layer_metas()?;
        if metas.is_empty() {
            return Err(CoreError::EmptyTemplateRoot(
                self.root.display().to_string(),
            ));
        }
        Ok(metas)
    }

    pub fn list_layers(&self) -> Result<Vec<LayerInfo>> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&self.root)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let meta_path = path.join(LAYER_META_FILE);
            if !meta_path.exists() {
                continue;
            }
            let meta = parse_layer_meta(&std::fs::read(&meta_path)?)?;
            let id = path.file_name().unwrap().to_string_lossy().into_owned();
            let files = self.collect_files(&id)?;
            let file_count = files
                .iter()
                .filter(|(p, _)| p != Path::new(LAYER_META_FILE))
                .count();
            out.push(LayerInfo {
                id,
                name: meta.name,
                description: meta.description,
                depends: meta.depends,
                skills: meta.skills,
                file_count,
            });
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(out)
    }

    pub fn list_skills(&self) -> Result<Vec<SkillInfo>> {
        let ctx = dummy_skill_ctx();
        let mut out: BTreeMap<String, String> = BTreeMap::new();
        for entry in std::fs::read_dir(&self.root)? {
            let path = entry?.path();
            if !path.is_dir() {
                continue;
            }
            let skills_root = path.join(SKILLS_ROOT);
            if !skills_root.is_dir() {
                continue;
            }
            for sk in std::fs::read_dir(&skills_root)? {
                let sk_path = sk?.path();
                if !sk_path.is_dir() {
                    continue;
                }
                let Some(name) = sk_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                else {
                    continue;
                };
                let md = sk_path.join("SKILL.md");
                if !md.exists() {
                    continue;
                }
                let desc = std::fs::read_to_string(&md)
                    .ok()
                    .and_then(|text| render_text(&text, &ctx).ok())
                    .map(|rendered| parse_skill_description(&rendered))
                    .unwrap_or_default();
                out.insert(name, desc);
            }
        }
        Ok(out
            .into_iter()
            .map(|(name, description)| SkillInfo { name, description })
            .collect())
    }

    pub fn resolve_layers(&self, selected: &[String]) -> Result<Vec<String>> {
        let metas = self.layer_metas()?;

        let selected: Vec<String> = selected.iter().map(|id| canonical_layer_id(id)).collect();

        for id in &selected {
            if !metas.contains_key(id) {
                return Err(CoreError::UnknownLayer(id.clone()));
            }
        }

        fn visit(
            id: &str,
            metas: &BTreeMap<String, LayerMeta>,
            order: &mut Vec<String>,
            visiting: &mut Vec<String>,
            visited: &mut Vec<String>,
        ) -> Result<()> {
            if visited.iter().any(|v| v == id) {
                return Ok(());
            }
            if visiting.iter().any(|v| v == id) {
                let mut cycle = visiting.clone();
                cycle.push(id.to_string());
                return Err(CoreError::CircularDependency(cycle));
            }
            visiting.push(id.to_string());
            let deps = metas.get(id).map(|m| m.depends.clone()).unwrap_or_default();
            for dep in &deps {
                if !metas.contains_key(dep) {
                    return Err(CoreError::UnknownLayer(dep.clone()));
                }
                visit(dep, metas, order, visiting, visited)?;
            }
            visiting.pop();
            visited.push(id.to_string());
            order.push(id.to_string());
            Ok(())
        }

        let mut order = Vec::new();
        let mut visiting = Vec::new();
        let mut visited = Vec::new();
        for id in &selected {
            visit(id, &metas, &mut order, &mut visiting, &mut visited)?;
        }
        Ok(order)
    }

    pub fn resolve_layers_with_linkage(&self, selected: &[String]) -> Result<Vec<String>> {
        let metas = self.layer_metas()?;
        let mut selected: Vec<String> = selected.to_vec();
        let has_gate = selected.iter().any(|id| canonical_layer_id(id) == "gate");
        let has_ci = selected.iter().any(|id| canonical_layer_id(id) == "ci");
        if has_gate && !has_ci && metas.contains_key("ci") {
            selected.push("ci".to_string());
        }
        self.resolve_layers(&selected)
    }

    fn default_skills_for_layers(
        &self,
        ordered: &[String],
        available: &BTreeSet<String>,
    ) -> Result<Vec<String>> {
        let metas = self.layer_metas()?;
        Ok(default_skills_for_layers(ordered, &metas, available))
    }

    pub fn ensure_layer_skills(
        &self,
        options: &mut BTreeMap<String, serde_json::Value>,
        ordered: &[String],
        available: &BTreeSet<String>,
    ) -> Result<Vec<String>> {
        let metas = self.layer_metas()?;
        Ok(ensure_layer_skills(options, ordered, &metas, available))
    }
}

const LEGACY_LAYER_ALIASES: &[(&str, &str)] = &[("lefthook", "gate")];

fn canonical_layer_id(id: &str) -> String {
    LEGACY_LAYER_ALIASES
        .iter()
        .find(|(old, _)| *old == id)
        .map(|(_, new)| (*new).to_string())
        .unwrap_or_else(|| id.to_string())
}

fn parse_layer_meta(bytes: &[u8]) -> Result<LayerMeta> {
    let text = std::str::from_utf8(bytes).map_err(|e| CoreError::Render(e.to_string()))?;
    Ok(toml::from_str(text)?)
}

fn read_recursive(base: &Path, dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let rel = path.strip_prefix(base).unwrap_or(&path).to_path_buf();
        if path.is_dir() {
            read_recursive(base, &path, out)?;
        } else {
            out.push((rel, std::fs::read(&path)?));
        }
    }
    Ok(())
}

fn resolve_language_variant(rel: &Path, doc_lang: &str, commit_lang: &str) -> Option<PathBuf> {
    let Some(file_name) = rel.file_name().and_then(|s| s.to_str()) else {
        return Some(rel.to_path_buf());
    };
    let Some((stem, ext)) = file_name.rsplit_once('.') else {
        return Some(rel.to_path_buf());
    };
    let Some((head, lang_tag)) = stem.rsplit_once('.') else {
        return Some(rel.to_path_buf());
    };
    if lang_tag != "zh" && lang_tag != "en" {
        return Some(rel.to_path_buf());
    }
    let (base, wanted) = match head.rsplit_once('.') {
        Some((base, "commit")) => (base, commit_lang),
        _ => (head, doc_lang),
    };
    if lang_tag != wanted {
        return None;
    }
    Some(rel.with_file_name(format!("{base}.{ext}")))
}

pub fn default_templates_dir() -> Result<PathBuf> {
    if let Ok(p) = env::var("PENGJ_TEMPLATES") {
        let dir = PathBuf::from(p);
        if dir.is_dir() {
            return Ok(dir);
        }
        return Err(CoreError::TemplateRoot(dir.display().to_string()));
    }
    let cwd_dir = PathBuf::from("templates");
    if cwd_dir.is_dir() {
        return Ok(cwd_dir);
    }
    if let Ok(exe) = env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        let dir = exe_dir.join("templates");
        if dir.is_dir() {
            return Ok(dir);
        }
        if let Some(root) = exe_dir.parent() {
            let dir = root.join("templates");
            if dir.is_dir() {
                return Ok(dir);
            }
        }
    }
    if let Some(dir) = platform_data_templates_dir()
        && dir.is_dir()
    {
        return Ok(dir);
    }
    Err(CoreError::TemplateRoot(
        "（未找到模板目录，可设置 PENGJ_TEMPLATES）".to_string(),
    ))
}

#[cfg(windows)]
pub fn platform_data_dir() -> Option<PathBuf> {
    let base = env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("pengj-templates"))
}

#[cfg(not(windows))]
pub fn platform_data_dir() -> Option<PathBuf> {
    let base = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
        })?;
    Some(base.join("pengj-templates"))
}

fn platform_data_templates_dir() -> Option<PathBuf> {
    platform_data_dir().map(|dir| dir.join("templates"))
}

const ACCUMULATE_FILES: &[&str] = &[".gitignore", ".gitattributes"];

const SKILLS_ROOT: &str = ".agents/skills";

const BASELINE_SKILLS: &[&str] = &[];

fn default_skills_for_layers(
    ordered: &[String],
    metas: &BTreeMap<String, LayerMeta>,
    available: &BTreeSet<String>,
) -> Vec<String> {
    let mut declared = BTreeSet::new();
    let mut any_layer_declared = false;
    for layer in ordered {
        let Some(meta) = metas.get(layer) else {
            continue;
        };
        if !meta.skills.is_empty() {
            any_layer_declared = true;
            for skill in &meta.skills {
                if available.contains(skill) {
                    declared.insert(skill.clone());
                }
            }
        }
    }
    if any_layer_declared {
        declared.into_iter().collect()
    } else {
        available.iter().cloned().collect()
    }
}

fn selected_skills(options: &BTreeMap<String, serde_json::Value>) -> Option<BTreeSet<String>> {
    let arr = options.get("skills")?.as_array()?;
    let mut set: BTreeSet<String> = arr
        .iter()
        .filter_map(|x| x.as_str())
        .map(|s| s.to_string())
        .collect();
    if !set.is_empty() {
        set.extend(BASELINE_SKILLS.iter().map(|s| s.to_string()));
    }
    Some(set)
}

fn ensure_baseline_skills(
    options: &mut BTreeMap<String, serde_json::Value>,
    available: &BTreeSet<String>,
) {
    let Some(arr) = options.get_mut("skills").and_then(|v| v.as_array_mut()) else {
        return;
    };
    if arr.is_empty() {
        return;
    }
    let mut set: BTreeSet<String> = arr
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    for name in BASELINE_SKILLS {
        if available.contains(*name) {
            set.insert((*name).to_string());
        }
    }
    if set.len() != arr.len() {
        *arr = set
            .into_iter()
            .map(serde_json::Value::String)
            .collect::<Vec<_>>();
    }
}

fn ensure_layer_skills(
    options: &mut BTreeMap<String, serde_json::Value>,
    ordered: &[String],
    metas: &BTreeMap<String, LayerMeta>,
    available: &BTreeSet<String>,
) -> Vec<String> {
    let Some(arr) = options.get_mut("skills").and_then(|v| v.as_array_mut()) else {
        return Vec::new();
    };
    if arr.is_empty() {
        return Vec::new();
    }
    let mut set: BTreeSet<String> = arr
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    let mut added = Vec::new();
    for layer in ordered {
        let Some(meta) = metas.get(layer) else {
            continue;
        };
        for skill in &meta.skills {
            if !available.contains(skill) {
                continue;
            }
            if set.insert(skill.clone()) {
                added.push(skill.clone());
            }
        }
    }
    if !added.is_empty() {
        *arr = set
            .into_iter()
            .map(serde_json::Value::String)
            .collect::<Vec<_>>();
    }
    added
}

fn skill_name_of(rel: &Path) -> Option<String> {
    let comps: Vec<Component> = rel
        .components()
        .filter(|c| *c != Component::CurDir)
        .collect();
    let is_skills_root = matches!(
        (comps.first(), comps.get(1)),
        (Some(Component::Normal(a)), Some(Component::Normal(b)))
            if *a == ".agents" && *b == "skills"
    );
    if !is_skills_root {
        return None;
    }
    match comps.get(2) {
        Some(Component::Normal(name)) => Some(name.to_string_lossy().into_owned()),
        _ => None,
    }
}

fn is_skill_doc(rel: &Path) -> bool {
    rel.file_name().is_some_and(|n| n == "SKILL.md") && skill_name_of(rel).is_some()
}

fn split_frontmatter(text: &str) -> (&str, &str) {
    let Some(rest) = text.strip_prefix("---") else {
        return ("", text);
    };
    let Some(rel_close) = rest.find("\n---") else {
        return ("", text);
    };
    let close_nl = 3 + rel_close;
    let body_start = text[close_nl + 1..]
        .find('\n')
        .map(|p| close_nl + 1 + p + 1)
        .unwrap_or(text.len());
    (&text[..body_start], &text[body_start..])
}

fn take_over_legacy_skill(disk_bytes: &[u8], rendered_bytes: &[u8]) -> Vec<u8> {
    let disk = String::from_utf8_lossy(disk_bytes);
    let rendered = String::from_utf8_lossy(rendered_bytes);
    let (_, body) = split_frontmatter(&disk);

    let mut out = String::with_capacity(disk.len() + rendered.len() + 320);
    out.push_str(rendered.trim_end());
    out.push_str(
        "\n\n<!-- ⚠️ 纳管过渡区：以下为接管前的原始技能正文（暂时双流程）。\
         请把其中的领域差异合并进上方「项目专属提交流程与红线」，然后删除本段至文末。 -->\n\n",
    );
    let trimmed = body.trim();
    if !trimmed.is_empty() {
        out.push_str(trimmed);
        out.push('\n');
    }
    out.into_bytes()
}

fn parse_skill_description(text: &str) -> String {
    let Some(rest) = text.strip_prefix("---") else {
        return String::new();
    };
    let Some(end) = rest.find("\n---") else {
        return String::new();
    };
    let fm = &rest[..end];
    let mut lines = fm.lines();
    while let Some(line) = lines.next() {
        let Some(v) = line.trim_start().strip_prefix("description:") else {
            continue;
        };
        let v = v.trim();
        if v.is_empty() || matches!(v, ">" | ">-" | "|" | "|-") {
            let mut parts = Vec::new();
            for l2 in lines.by_ref() {
                if l2.trim().is_empty() {
                    continue;
                }
                if !l2.starts_with(' ') && !l2.starts_with('\t') {
                    break;
                }
                parts.push(l2.trim().to_string());
            }
            return parts.join(" ");
        }
        return v.to_string();
    }
    String::new()
}

fn dummy_skill_ctx() -> RenderContext {
    let mut options = BTreeMap::new();
    for (k, v) in [
        ("repo_lang", serde_json::json!("zh")),
        ("commit_and_push", serde_json::json!(false)),
        ("chinese_programming", serde_json::json!(false)),
        ("edition", serde_json::json!("2024")),
        ("channel", serde_json::json!("nightly-2026-12-15")),
        ("use_sccache", serde_json::json!(false)),
        ("use_lld", serde_json::json!(true)),
    ] {
        options.insert(k.to_string(), v);
    }
    RenderContext::new("project", vec!["agent".to_string()], options)
}

const VSCODE_SETTINGS_REL: &str = ".vscode/settings.json";

pub struct FileMap {
    normal: BTreeMap<PathBuf, Vec<u8>>,
    concat: BTreeMap<PathBuf, Vec<(String, Vec<u8>)>>,
    executable: BTreeSet<PathBuf>,
}

impl Templates {
    fn build_file_map(
        &self,
        ordered: &[String],
        options: &BTreeMap<String, serde_json::Value>,
    ) -> Result<FileMap> {
        let mut fm = FileMap {
            normal: BTreeMap::new(),
            concat: BTreeMap::new(),
            executable: BTreeSet::new(),
        };
        let skills = selected_skills(options);
        let repo_lang = crate::manifest::resolve_repo_lang(options).to_string();
        let doc_lang = repo_lang.clone();
        let commit_lang = repo_lang;
        for layer_id in ordered {
            let base = self.root.join(layer_id);
            if !base.is_dir() {
                return Err(CoreError::UnknownLayer(layer_id.clone()));
            }
            let mut files = Vec::new();
            read_recursive(&base, &base, &mut files)?;
            for (rel, bytes) in files.drain(..) {
                if rel == Path::new(LAYER_META_FILE) {
                    continue;
                }
                let source_rel = rel.clone();
                let Some(rel) = resolve_language_variant(&rel, &doc_lang, &commit_lang) else {
                    continue;
                };
                if let Some(name) = skill_name_of(&rel)
                    && let Some(allowed) = &skills
                    && !allowed.contains(&name)
                {
                    continue;
                }
                let rel_str = rel.to_str().unwrap_or("");
                if ACCUMULATE_FILES.contains(&rel_str) {
                    fm.concat
                        .entry(rel)
                        .or_default()
                        .push((layer_id.clone(), bytes));
                } else {
                    if is_executable(&base.join(&source_rel)) {
                        fm.executable.insert(rel.clone());
                    }
                    fm.normal.insert(rel, bytes);
                }
            }
        }
        Ok(fm)
    }

    fn collect_update_ignores(&self, ordered: &[String]) -> Result<BTreeSet<PathBuf>> {
        let mut set = BTreeSet::new();
        for layer_id in ordered {
            let meta_path = self.root.join(layer_id).join(LAYER_META_FILE);
            let Ok(bytes) = std::fs::read(&meta_path) else {
                continue;
            };
            let meta = parse_layer_meta(&bytes)?;
            for p in meta.update_ignore {
                set.insert(PathBuf::from(p));
            }
        }
        Ok(set)
    }
}

fn render_file_map(fm: &FileMap, ctx: &RenderContext) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut out: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();

    for (rel, bytes) in &fm.normal {
        let rendered = render_bytes(bytes, ctx)?;
        out.insert(rel.clone(), rendered);
    }

    for (rel, parts) in &fm.concat {
        let mut inner = String::new();
        let is_en = crate::manifest::resolve_repo_lang(&ctx.options) == "en";
        for (layer_id, bytes) in parts {
            let rendered = String::from_utf8_lossy(&render_bytes(bytes, ctx)?).into_owned();
            let body = crate::block::extract_managed_block(&rendered)
                .map(|b| b.body.trim().to_string())
                .unwrap_or_else(|| rendered.trim().to_string());
            if body.is_empty() {
                continue;
            }
            if !inner.is_empty() {
                inner.push_str(
                    "

",
                );
            }
            if is_en {
                inner.push_str(&format!(
                    "# --- {} layer ---

{}",
                    layer_id, body
                ));
            } else {
                inner.push_str(&format!(
                    "# --- {} 层 ---

{}",
                    layer_id, body
                ));
            }
        }
        let wrapped = if inner.is_empty() {
            "# PENGJ_TEMPLATE_START
# PENGJ_TEMPLATE_END
"
            .to_string()
        } else {
            format!(
                "# PENGJ_TEMPLATE_START
{}
# PENGJ_TEMPLATE_END
",
                inner.trim()
            )
        };
        out.insert(rel.clone(), wrapped.into_bytes());
    }

    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ManagedTextMergeKind {
    Fresh,
    Replaced,
    Appended,
    Prepended,
}

pub(crate) struct ManagedTextMerge {
    pub bytes: Vec<u8>,
    pub kind: ManagedTextMergeKind,
}

fn is_prepend_file(rel: &Path) -> bool {
    let name = rel
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_uppercase())
        .unwrap_or_default();
    name == "AGENTS.MD" || name == "GEMINI.MD" || name == "CONTRIBUTING.MD"
}

fn merge_managed_block_texts(
    target_text: &str,
    incoming_text: &str,
    placement: crate::block::BlockPlacement,
) -> ManagedTextMerge {
    let Some(incoming) = crate::block::extract_managed_block(incoming_text) else {
        return ManagedTextMerge {
            bytes: incoming_text.as_bytes().to_vec(),
            kind: ManagedTextMergeKind::Fresh,
        };
    };
    let kind = match crate::block::extract_managed_block(target_text) {
        Some(t) if t.style == incoming.style => ManagedTextMergeKind::Replaced,
        _ => match placement {
            crate::block::BlockPlacement::Append => ManagedTextMergeKind::Appended,
            crate::block::BlockPlacement::Prepend => ManagedTextMergeKind::Prepended,
        },
    };
    let out =
        crate::block::replace_managed_block_with_placement(target_text, incoming_text, placement);
    ManagedTextMerge {
        bytes: out.into_bytes(),
        kind,
    }
}

fn merge_managed_block(project_dir: &Path, rel: &Path, rendered: &[u8]) -> ManagedTextMerge {
    let rendered_text = String::from_utf8_lossy(rendered);
    if crate::block::extract_managed_block(&rendered_text).is_none() {
        return ManagedTextMerge {
            bytes: rendered.to_vec(),
            kind: ManagedTextMergeKind::Fresh,
        };
    }
    let path = project_dir.join(rel);
    if !path.is_file() {
        return ManagedTextMerge {
            bytes: rendered.to_vec(),
            kind: ManagedTextMergeKind::Fresh,
        };
    }
    let Ok(disk_bytes) = std::fs::read(&path) else {
        return ManagedTextMerge {
            bytes: rendered.to_vec(),
            kind: ManagedTextMergeKind::Fresh,
        };
    };
    if !is_text(&disk_bytes) {
        return ManagedTextMerge {
            bytes: rendered.to_vec(),
            kind: ManagedTextMergeKind::Fresh,
        };
    }
    let disk_text = String::from_utf8_lossy(&disk_bytes).into_owned();
    let placement = if is_prepend_file(rel) {
        crate::block::BlockPlacement::Prepend
    } else {
        crate::block::BlockPlacement::Append
    };
    if is_skill_doc(rel) {
        let (disk_fm, disk_body) = split_frontmatter(&disk_text);
        let (rend_fm, rend_body) = split_frontmatter(&rendered_text);
        if !rend_fm.is_empty() && !disk_fm.is_empty() {
            let mut merged_body = merge_managed_block_texts(disk_body, rend_body, placement);
            let mut combined = String::with_capacity(rend_fm.len() + merged_body.bytes.len());
            combined.push_str(rend_fm);
            combined.push_str(&String::from_utf8_lossy(&merged_body.bytes));
            merged_body.bytes = combined.into_bytes();
            return merged_body;
        }
    }
    merge_managed_block_texts(&disk_text, &rendered_text, placement)
}

enum IgnoredDocRefresh {
    Frozen,
    Unchanged,
    Replaced(Vec<u8>),
    Injected(Vec<u8>),
}

fn refresh_ignored_doc_block(path: &Path, rendered: &[u8]) -> Result<IgnoredDocRefresh> {
    let rendered_text = String::from_utf8_lossy(rendered);
    let Some(incoming) = crate::block::extract_managed_block(&rendered_text) else {
        return Ok(IgnoredDocRefresh::Frozen);
    };
    let Ok(disk_bytes) = std::fs::read(path) else {
        return Ok(IgnoredDocRefresh::Frozen);
    };
    if !is_text(&disk_bytes) {
        return Ok(IgnoredDocRefresh::Frozen);
    }
    let disk_text = String::from_utf8_lossy(&disk_bytes).into_owned();

    match crate::block::extract_managed_block(&disk_text) {
        Some(existing) if existing.style == incoming.style => {
            let merged =
                crate::block::replace_managed_block(&disk_text, &rendered_text).into_bytes();
            if merged == disk_bytes {
                return Ok(IgnoredDocRefresh::Unchanged);
            }
            write_file(path, &merged)?;
            Ok(IgnoredDocRefresh::Replaced(merged))
        }
        _ => {
            let merged = crate::block::replace_managed_block_with_placement(
                &disk_text,
                &rendered_text,
                crate::block::BlockPlacement::Prepend,
            )
            .into_bytes();
            write_file(path, &merged)?;
            Ok(IgnoredDocRefresh::Injected(merged))
        }
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn render_bytes(bytes: &[u8], ctx: &RenderContext) -> Result<Vec<u8>> {
    if is_text(bytes) {
        Ok(render_text(&String::from_utf8_lossy(bytes), ctx)?.into_bytes())
    } else {
        Ok(bytes.to_vec())
    }
}

fn write_file(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, content)?;
    Ok(())
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|meta| meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    false
}

#[cfg(unix)]
fn set_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)?.permissions();
    if permissions.mode() & 0o111 == 0 {
        permissions.set_mode(permissions.mode() | 0o755);
        std::fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) -> Result<()> {
    Ok(())
}

fn apply_executable_bits(fm: &FileMap, project_dir: &Path) -> Result<()> {
    for rel in &fm.executable {
        let path = project_dir.join(rel);
        if path.is_file() {
            set_executable(&path)?;
        }
    }
    Ok(())
}

fn validate_project_name(name: &str) -> Result<()> {
    if name.trim().is_empty() {
        return Err(CoreError::InvalidProjectName("项目名不能为空".to_string()));
    }
    if name == "." || name == ".." || name.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
    {
        return Err(CoreError::InvalidProjectName(name.to_string()));
    }
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct GenerateReport {
    pub project_dir: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archetype: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
    pub layers: Vec<String>,
    pub files: Vec<String>,
}

pub fn generate(
    templates: &Templates,
    project_name: &str,
    selected: &[String],
    options: BTreeMap<String, serde_json::Value>,
    parent_dir: &Path,
) -> Result<GenerateReport> {
    generate_inner(
        templates,
        project_name,
        selected,
        options,
        parent_dir,
        None,
        None,
    )
}

pub fn generate_with_archetype(
    templates: &Templates,
    project_name: &str,
    archetype: crate::archetype::Archetype,
    visibility: crate::archetype::Visibility,
    extra_layers: &[String],
    options: BTreeMap<String, serde_json::Value>,
    parent_dir: &Path,
) -> Result<GenerateReport> {
    let plan = crate::archetype::expand_archetype(archetype, visibility, extra_layers, options);
    generate_inner(
        templates,
        project_name,
        &plan.layers,
        plan.options,
        parent_dir,
        Some(plan.archetype),
        Some(plan.visibility),
    )
}

fn generate_inner(
    templates: &Templates,
    project_name: &str,
    selected: &[String],
    options: BTreeMap<String, serde_json::Value>,
    parent_dir: &Path,
    archetype: Option<crate::archetype::Archetype>,
    visibility: Option<crate::archetype::Visibility>,
) -> Result<GenerateReport> {
    validate_project_name(project_name)?;
    let ordered = templates.resolve_layers_with_linkage(selected)?;
    let target = parent_dir.join(project_name);

    if target.exists() {
        let non_empty = std::fs::read_dir(&target)?.next().is_some();
        if non_empty {
            return Err(CoreError::DirExists(target.display().to_string()));
        }
    } else {
        std::fs::create_dir_all(&target)?;
    }

    let mut options = options;
    crate::manifest::normalize_language_options(&mut options);
    if ordered.iter().any(|l| l == "agent") {
        let available: BTreeSet<String> = templates
            .list_skills()?
            .into_iter()
            .map(|s| s.name)
            .collect();
        if !options.contains_key("skills") {
            let defaults = templates.default_skills_for_layers(&ordered, &available)?;
            if !defaults.is_empty() {
                options.insert("skills".to_string(), serde_json::json!(defaults));
            }
        }
        migrate_skills_option(&mut options, &available);
        ensure_baseline_skills(&mut options, &available);
        templates.ensure_layer_skills(&mut options, &ordered, &available)?;
    }

    let ctx =
        RenderContext::with_project_dir(project_name, ordered.clone(), options.clone(), &target);
    let fm = templates.build_file_map(&ordered, &options)?;
    let bytes_map = render_file_map(&fm, &ctx)?;
    let archetype_id = archetype.map(|a| a.id().to_string());
    let visibility_id = visibility.map(|v| v.id().to_string());
    let mut manifest = ProjectManifest {
        tool: "pengj-templates".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        project_name: project_name.to_string(),
        archetype: archetype_id.clone(),
        visibility: visibility_id.clone(),
        layers: ordered.clone(),
        options,
        generated_at: now_rfc3339(),
        files: BTreeMap::new(),
    };

    let mut written = Vec::new();
    for (rel, bytes) in &bytes_map {
        let path = target.join(rel);
        write_file(&path, bytes)?;
        let rel_str = crate::manifest::normalize_rel_path(&rel.to_string_lossy());
        manifest.files.insert(rel_str.clone(), sha256_hex(bytes));
        written.push(rel_str);
    }
    apply_executable_bits(&fm, &target)?;

    manifest.save(&target)?;

    Ok(GenerateReport {
        project_dir: target.display().to_string(),
        archetype: archetype_id,
        visibility: visibility_id,
        layers: ordered,
        files: written,
    })
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AdoptReport {
    pub project_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archetype: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visibility: Option<String>,
    pub layers: Vec<String>,
    pub created: Vec<String>,
    pub adopted: Vec<String>,
    pub conflicted: Vec<ConflictInfo>,
    pub needs_review: Vec<String>,
}

pub fn adopt_project(
    templates: &Templates,
    project_dir: &Path,
    selected: &[String],
    options: BTreeMap<String, serde_json::Value>,
    force: bool,
) -> Result<AdoptReport> {
    adopt_project_inner(templates, project_dir, selected, options, force, None, None)
}

pub fn adopt_project_with_archetype(
    templates: &Templates,
    project_dir: &Path,
    archetype: crate::archetype::Archetype,
    visibility: crate::archetype::Visibility,
    extra_layers: &[String],
    options: BTreeMap<String, serde_json::Value>,
    force: bool,
) -> Result<AdoptReport> {
    let plan = crate::archetype::expand_archetype(archetype, visibility, extra_layers, options);
    adopt_project_inner(
        templates,
        project_dir,
        &plan.layers,
        plan.options,
        force,
        Some(plan.archetype),
        Some(plan.visibility),
    )
}

#[allow(clippy::too_many_arguments)]
fn adopt_project_inner(
    templates: &Templates,
    project_dir: &Path,
    selected: &[String],
    options: BTreeMap<String, serde_json::Value>,
    force: bool,
    archetype: Option<crate::archetype::Archetype>,
    visibility: Option<crate::archetype::Visibility>,
) -> Result<AdoptReport> {
    if !project_dir.exists() || !project_dir.is_dir() {
        return Err(CoreError::DirExists(format!(
            "目录不存在或不是目录: {}",
            project_dir.display()
        )));
    }

    let manifest_path = project_dir.join(crate::manifest::MANIFEST_FILE);
    if manifest_path.exists() && !force {
        return Err(CoreError::DirExists(format!(
            "目录已存在 {}，如需重新纳管请使用 force 选项",
            crate::manifest::MANIFEST_FILE
        )));
    }

    let project_name = project_dir
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project".to_string());

    let ordered = templates.resolve_layers_with_linkage(selected)?;
    let mut options = options;
    if ordered.iter().any(|l| l == "agent") {
        let available: BTreeSet<String> = templates
            .list_skills()?
            .into_iter()
            .map(|s| s.name)
            .collect();
        if !options.contains_key("skills") {
            let defaults = templates.default_skills_for_layers(&ordered, &available)?;
            if !defaults.is_empty() {
                options.insert("skills".to_string(), serde_json::json!(defaults));
            }
        }
        migrate_skills_option(&mut options, &available);
        ensure_baseline_skills(&mut options, &available);
        templates.ensure_layer_skills(&mut options, &ordered, &available)?;
    }

    let ctx = RenderContext::with_project_dir(
        &project_name,
        ordered.clone(),
        options.clone(),
        project_dir,
    );
    let fm = templates.build_file_map(&ordered, &options)?;
    let bytes_map = render_file_map(&fm, &ctx)?;
    let ignores = templates.collect_update_ignores(&ordered)?;

    let mut created = Vec::new();
    let mut adopted = Vec::new();
    let mut conflicted = Vec::new();
    let mut needs_review = Vec::new();
    let mut manifest_files = BTreeMap::new();

    for (rel, bytes) in &bytes_map {
        let rel_str = crate::manifest::normalize_rel_path(&rel.to_string_lossy());
        let target = project_dir.join(rel);

        if ignores.contains(rel) {
            if !target.exists() {
                write_file(&target, bytes)?;
                created.push(rel_str.clone());
            }
            continue;
        }

        if rel == Path::new(VSCODE_SETTINGS_REL) {
            let workspaces = list_workspace_files(project_dir);
            if !target.exists() && !workspaces.is_empty() {
                let mut ws_changed = false;
                for ws_path in workspaces {
                    ws_changed |= sync_workspace_file(&ws_path, &ctx, &fm, project_dir)?;
                }
                if ws_changed {
                    needs_review.push(format!(
                        "{rel_str}：VS Code 配置已并入 *.code-workspace 文件的 settings 节点，请复核"
                    ));
                }
                manifest_files.insert(rel_str.clone(), sha256_hex(bytes));
                adopted.push(rel_str);
                continue;
            }
            if !workspaces.is_empty() {
                let mut ws_changed = false;
                for ws_path in workspaces.clone() {
                    ws_changed |= sync_workspace_file(&ws_path, &ctx, &fm, project_dir)?;
                }
                if ws_changed {
                    needs_review.push(format!(
                        "{rel_str}：VS Code 配置已并入 *.code-workspace 文件的 settings 节点，请复核"
                    ));
                }
            }
            match sync_settings_file(&target, &ctx, &fm, project_dir)? {
                SettingsSyncOutcome::Updated => {
                    needs_review.push(format!(
                        "{rel_str}：VS Code 配置已合并 fileNesting 等模板配置，请复核"
                    ));
                    adopted.push(rel_str.clone());
                }
                SettingsSyncOutcome::Created => created.push(rel_str.clone()),
                SettingsSyncOutcome::Unchanged => adopted.push(rel_str.clone()),
            }
            let disk_sha = std::fs::read(&target)
                .ok()
                .map(|b| sha256_hex(&b))
                .unwrap_or_else(|| sha256_hex(bytes));
            manifest_files.insert(rel_str, disk_sha);
            continue;
        }

        if target.exists() {
            let cur = std::fs::read(&target).unwrap_or_default();
            let rendered_has_block =
                crate::block::extract_managed_block(&String::from_utf8_lossy(bytes)).is_some();

            if (fm.normal.contains_key(rel) || fm.concat.contains_key(rel))
                && target.is_file()
                && is_text(&cur)
                && rendered_has_block
            {
                if crate::toml_merge::is_toml_managed(rel) {
                    let disk_text = String::from_utf8_lossy(&cur);
                    match crate::toml_merge::merge_toml_managed(
                        &disk_text,
                        &String::from_utf8_lossy(bytes),
                        crate::toml_merge::doc_lang(&options),
                    ) {
                        crate::toml_merge::TomlMergeOutcome::Merged(text) => {
                            let merged_bytes = text.into_bytes();
                            if merged_bytes != cur {
                                write_file(&target, &merged_bytes)?;
                            }
                            if !cur.is_empty()
                                && crate::block::extract_managed_block(&disk_text).is_none()
                            {
                                needs_review.push(format!(
                                    "{rel_str}：模板配置已结构化并入受管块，请复核与用户既有配置的等价性"
                                ));
                            }
                            manifest_files.insert(rel_str.clone(), sha256_hex(&merged_bytes));
                        }
                        crate::toml_merge::TomlMergeOutcome::Conflict(reason) => {
                            conflicted.push(ConflictInfo {
                                path: rel_str.clone(),
                                reason,
                            });
                            manifest_files.insert(rel_str.clone(), sha256_hex(bytes));
                        }
                    }
                    adopted.push(rel_str);
                    continue;
                }

                let legacy_without_block =
                    crate::block::extract_managed_block(&String::from_utf8_lossy(&cur)).is_none();

                if legacy_without_block
                    && is_skill_doc(rel)
                    && !String::from_utf8_lossy(&cur).trim().is_empty()
                {
                    let merged_bytes = take_over_legacy_skill(&cur, bytes);
                    write_file(&target, &merged_bytes)?;
                    manifest_files.insert(rel_str.clone(), sha256_hex(&merged_bytes));
                    needs_review.push(format!(
                        "{rel_str}：已接管——模板框架已插入 frontmatter 之后，原全文下移至纳管过渡区\
                         （暂时双流程）。请把领域差异合并进上方项目专属区后删除过渡区"
                    ));
                    adopted.push(rel_str);
                    continue;
                }

                let merged = merge_managed_block(project_dir, rel, bytes);
                if merged.bytes != cur {
                    write_file(&target, &merged.bytes)?;
                }
                if (merged.kind == ManagedTextMergeKind::Appended
                    || merged.kind == ManagedTextMergeKind::Prepended)
                    && legacy_without_block
                    && !cur.is_empty()
                {
                    let action = if merged.kind == ManagedTextMergeKind::Prepended {
                        "置顶插入到既有文件开头"
                    } else {
                        "追加到既有文件末尾"
                    };
                    needs_review.push(format!(
                        "{rel_str}：模板托管块已{action}，请人工检查是否与原有内容重复"
                    ));
                }
                manifest_files.insert(rel_str.clone(), sha256_hex(&merged.bytes));
                adopted.push(rel_str);
                continue;
            }

            manifest_files.insert(rel_str.clone(), sha256_hex(bytes));
            adopted.push(rel_str);
        } else {
            write_file(&target, bytes)?;
            manifest_files.insert(rel_str.clone(), sha256_hex(bytes));
            created.push(rel_str);
        }
    }

    apply_executable_bits(&fm, project_dir)?;

    let archetype_id = archetype.map(|a| a.id().to_string());
    let visibility_id = visibility.map(|v| v.id().to_string());
    let manifest = ProjectManifest {
        tool: "pengj-templates".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        project_name: project_name.clone(),
        archetype: archetype_id.clone(),
        visibility: visibility_id.clone(),
        layers: ordered.clone(),
        options,
        generated_at: now_rfc3339(),
        files: manifest_files,
    };
    manifest.save(project_dir)?;

    Ok(AdoptReport {
        project_name,
        archetype: archetype_id,
        visibility: visibility_id,
        layers: ordered,
        created,
        adopted,
        conflicted,
        needs_review,
    })
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ConflictInfo {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct UpdateReport {
    pub project_name: String,
    pub layers: Vec<String>,
    pub updated: Vec<String>,
    pub created: Vec<String>,
    pub conflicted: Vec<ConflictInfo>,
    pub removed: Vec<String>,
    pub needs_review: Vec<String>,
    pub dropped_skills: Vec<String>,
    pub docs_synced: Vec<String>,
    pub migrations: Vec<crate::migrations::MigrationNote>,
    pub unchanged: usize,
}

fn migrate_skills_option(
    options: &mut BTreeMap<String, serde_json::Value>,
    available_skills: &BTreeSet<String>,
) -> Vec<String> {
    let mut dropped = Vec::new();
    if let Some(serde_json::Value::Array(skills_arr)) = options.get_mut("skills") {
        let mut new_set = BTreeSet::new();
        for v in skills_arr.iter() {
            if let Some(s) = v.as_str() {
                match s {
                    "autopilot" => {
                        if available_skills.contains("go") {
                            new_set.insert("go".to_string());
                        } else if available_skills.contains(s) {
                            new_set.insert(s.to_string());
                        } else {
                            dropped.push(s.to_string());
                        }
                    }
                    "commit" | "branch-sync" => {
                        if available_skills.contains("git-workflow") {
                            new_set.insert("git-workflow".to_string());
                        } else if available_skills.contains(s) {
                            new_set.insert(s.to_string());
                        } else {
                            dropped.push(s.to_string());
                        }
                    }
                    other => {
                        if available_skills.contains(other) {
                            new_set.insert(other.to_string());
                        } else {
                            dropped.push(other.to_string());
                        }
                    }
                }
            }
        }
        *skills_arr = new_set.into_iter().map(serde_json::Value::String).collect();
    }
    dropped.sort();
    dropped.dedup();
    dropped
}

fn clean_empty_parent_dirs(file_path: &Path, project_dir: &Path) {
    let mut current = file_path.parent();
    while let Some(dir) = current {
        if dir == project_dir || !dir.starts_with(project_dir) {
            break;
        }
        if let Ok(mut entries) = std::fs::read_dir(dir) {
            if entries.next().is_none() {
                if std::fs::remove_dir(dir).is_err() {
                    break;
                }
            } else {
                break;
            }
        } else {
            break;
        }
        current = dir.parent();
    }
}

#[derive(Debug, Clone, Default)]
pub struct UpdateOptions {
    pub sync_skills: bool,
    pub reset_skills: bool,
}

pub fn update_project(templates: &Templates, project_dir: &Path) -> Result<UpdateReport> {
    update_project_with_options(templates, project_dir, &UpdateOptions::default())
}

pub fn update_project_with_options(
    templates: &Templates,
    project_dir: &Path,
    options: &UpdateOptions,
) -> Result<UpdateReport> {
    let mut manifest = ProjectManifest::load(project_dir)?;
    let migrations =
        crate::migrations::notes_between(&manifest.version, crate::migrations::current_version());
    let metas = templates.require_layer_metas()?;
    let mut seen_layers: BTreeSet<String> = BTreeSet::new();
    let valid_layers: Vec<String> = manifest
        .layers
        .iter()
        .map(|l| canonical_layer_id(l))
        .filter(|l| metas.contains_key(l))
        .filter(|l| seen_layers.insert(l.clone()))
        .collect();
    if !manifest.layers.is_empty() && valid_layers.is_empty() {
        return Err(CoreError::LayerSetUnresolved {
            requested: manifest.layers.join(", "),
            available: metas.keys().cloned().collect::<Vec<_>>().join(", "),
        });
    }
    let ordered = templates.resolve_layers_with_linkage(&valid_layers)?;
    let mut dropped_skills = Vec::new();
    if ordered.iter().any(|l| l == "agent") {
        let available_skills: BTreeSet<String> = templates
            .list_skills()
            .map(|list| list.into_iter().map(|s| s.name).collect())
            .unwrap_or_default();
        if options.reset_skills {
            manifest.options.remove("skills");
        }
        if !manifest.options.contains_key("skills") {
            let defaults = default_skills_for_layers(&ordered, &metas, &available_skills);
            if !defaults.is_empty() {
                manifest
                    .options
                    .insert("skills".to_string(), serde_json::json!(defaults));
            }
        } else {
            dropped_skills = migrate_skills_option(&mut manifest.options, &available_skills);
        }
        ensure_baseline_skills(&mut manifest.options, &available_skills);
        templates.ensure_layer_skills(&mut manifest.options, &ordered, &available_skills)?;
    }
    let ctx = RenderContext::with_project_dir(
        &manifest.project_name,
        ordered.clone(),
        manifest.options.clone(),
        project_dir,
    );
    let fm = templates.build_file_map(&ordered, &manifest.options)?;
    let bytes_map = render_file_map(&fm, &ctx)?;
    let ignores = templates.collect_update_ignores(&ordered)?;

    let mut updated = Vec::new();
    let mut created = Vec::new();
    let mut conflicted = Vec::new();
    let mut needs_review = Vec::new();
    let mut docs_synced = Vec::new();
    let mut unchanged = 0usize;
    let mut new_files: BTreeMap<String, String> = BTreeMap::new();

    for (rel, bytes) in &bytes_map {
        let rel_str = crate::manifest::normalize_rel_path(&rel.to_string_lossy());
        if ignores.contains(rel) && project_dir.join(rel).exists() {
            let ledger_sha = || match manifest.files.get(&rel_str) {
                Some(old_sha) => old_sha.clone(),
                None => std::fs::read(project_dir.join(rel))
                    .map(|b| sha256_hex(&b))
                    .unwrap_or_else(|_| sha256_hex(bytes)),
            };
            match refresh_ignored_doc_block(&project_dir.join(rel), bytes)? {
                IgnoredDocRefresh::Frozen => {
                    new_files.insert(rel_str.clone(), ledger_sha());
                }
                IgnoredDocRefresh::Unchanged => {
                    unchanged += 1;
                    let sha = std::fs::read(project_dir.join(rel))
                        .map(|b| sha256_hex(&b))
                        .unwrap_or_else(|_| ledger_sha());
                    new_files.insert(rel_str.clone(), sha);
                }
                IgnoredDocRefresh::Replaced(written) => {
                    new_files.insert(rel_str.clone(), sha256_hex(&written));
                    docs_synced.push(rel_str);
                }
                IgnoredDocRefresh::Injected(written) => {
                    new_files.insert(rel_str.clone(), sha256_hex(&written));
                    docs_synced.push(rel_str.clone());
                    needs_review.push(format!(
                        "{rel_str}：模板说明块已置顶插入（配置值未被改动）——文件里原有的\
                         旧版说明可能与新块重复甚至相反，请人工合并后删掉多余段落"
                    ));
                }
            }
            continue;
        }
        let new_sha = sha256_hex(bytes);

        let target = project_dir.join(rel);

        if rel == Path::new(VSCODE_SETTINGS_REL) {
            if !target.exists() && !list_workspace_files(project_dir).is_empty() {
                continue;
            }
            match sync_settings_file(&target, &ctx, &fm, project_dir)? {
                SettingsSyncOutcome::Updated => updated.push(rel_str.clone()),
                SettingsSyncOutcome::Created => created.push(rel_str.clone()),
                SettingsSyncOutcome::Unchanged => unchanged += 1,
            }
            let disk_sha = std::fs::read(&target)
                .ok()
                .map(|b| sha256_hex(&b))
                .unwrap_or(new_sha);
            new_files.insert(rel_str, disk_sha);
            continue;
        }

        if fm.normal.contains_key(rel) && crate::toml_merge::is_toml_managed(rel) {
            if !target.is_file() {
                write_file(&target, bytes)?;
                new_files.insert(rel_str.clone(), new_sha);
                created.push(rel_str);
                continue;
            }
            let cur = std::fs::read(&target).unwrap_or_default();
            if is_text(&cur)
                && crate::block::extract_managed_block(&String::from_utf8_lossy(bytes)).is_some()
            {
                let disk_text = String::from_utf8_lossy(&cur);
                match crate::toml_merge::merge_toml_managed(
                    &disk_text,
                    &String::from_utf8_lossy(bytes),
                    crate::toml_merge::doc_lang(&manifest.options),
                ) {
                    crate::toml_merge::TomlMergeOutcome::Merged(text) => {
                        let merged_bytes = text.into_bytes();
                        if merged_bytes == cur {
                            unchanged += 1;
                            new_files.insert(rel_str.clone(), sha256_hex(&cur));
                        } else {
                            write_file(&target, &merged_bytes)?;
                            new_files.insert(rel_str.clone(), sha256_hex(&merged_bytes));
                            updated.push(rel_str.clone());
                        }
                    }
                    crate::toml_merge::TomlMergeOutcome::Conflict(reason) => {
                        match manifest.files.get(&rel_str) {
                            Some(old_sha) => {
                                new_files.insert(rel_str.clone(), old_sha.clone());
                            }
                            None => {
                                new_files.insert(rel_str.clone(), new_sha);
                            }
                        }
                        conflicted.push(ConflictInfo {
                            path: rel_str,
                            reason,
                        });
                    }
                }
                continue;
            }
        }

        if (fm.normal.contains_key(rel) || fm.concat.contains_key(rel)) && target.is_file() {
            let cur = std::fs::read(&target).unwrap_or_default();
            if is_text(&cur)
                && crate::block::extract_managed_block(&String::from_utf8_lossy(bytes)).is_some()
            {
                let legacy_without_block =
                    crate::block::extract_managed_block(&String::from_utf8_lossy(&cur)).is_none();

                if legacy_without_block
                    && is_skill_doc(rel)
                    && !String::from_utf8_lossy(&cur).trim().is_empty()
                {
                    let merged_bytes = take_over_legacy_skill(&cur, bytes);
                    write_file(&target, &merged_bytes)?;
                    new_files.insert(rel_str.clone(), sha256_hex(&merged_bytes));
                    updated.push(rel_str.clone());
                    needs_review.push(format!(
                        "{rel_str}：已接管——模板框架已插入 frontmatter 之后，原全文下移至纳管过渡区\
                         （暂时双流程）。请把领域差异合并进上方项目专属区后删除过渡区"
                    ));
                    continue;
                }

                let merged = merge_managed_block(project_dir, rel, bytes);
                if merged.bytes == cur {
                    unchanged += 1;
                    new_files.insert(rel_str.clone(), sha256_hex(&cur));
                } else {
                    write_file(&target, &merged.bytes)?;
                    new_files.insert(rel_str.clone(), sha256_hex(&merged.bytes));
                    updated.push(rel_str.clone());
                    if (merged.kind == ManagedTextMergeKind::Appended
                        || merged.kind == ManagedTextMergeKind::Prepended)
                        && legacy_without_block
                        && !cur.is_empty()
                    {
                        let action = if merged.kind == ManagedTextMergeKind::Prepended {
                            "置顶插入到既有文件开头"
                        } else {
                            "追加到既有文件末尾"
                        };
                        needs_review.push(format!(
                            "{rel_str}：模板托管块已{action}，请人工检查是否与原有内容重复"
                        ));
                    }
                }
                continue;
            }
        }

        if options.sync_skills && skill_name_of(rel).is_some() && target.is_file() {
            let cur = std::fs::read(&target).unwrap_or_default();
            let cur_has_block = is_text(&cur)
                && crate::block::extract_managed_block(&String::from_utf8_lossy(&cur)).is_some();
            let tpl_has_block = is_text(bytes)
                && crate::block::extract_managed_block(&String::from_utf8_lossy(bytes)).is_some();
            if !cur_has_block && !tpl_has_block {
                if cur.as_slice() == *bytes {
                    unchanged += 1;
                    new_files.insert(rel_str.clone(), new_sha);
                } else {
                    write_file(&target, bytes)?;
                    new_files.insert(rel_str.clone(), new_sha);
                    updated.push(rel_str);
                }
                continue;
            }
        }

        match manifest.files.get(&rel_str) {
            Some(old_sha) if *old_sha == new_sha => {
                if target.is_file() {
                    unchanged += 1;
                    new_files.insert(rel_str, new_sha);
                } else {
                    write_file(&target, bytes)?;
                    new_files.insert(rel_str.clone(), new_sha);
                    created.push(rel_str);
                }
            }
            Some(old_sha) => {
                let current = std::fs::read(&target).ok();
                match current {
                    None => {
                        write_file(&target, bytes)?;
                        new_files.insert(rel_str.clone(), new_sha);
                        created.push(rel_str);
                    }
                    Some(cur) if sha256_hex(&cur) == *old_sha => {
                        write_file(&target, bytes)?;
                        new_files.insert(rel_str.clone(), new_sha);
                        updated.push(rel_str);
                    }
                    Some(cur)
                        if sha256_hex(&cur) == new_sha
                            || (is_text(&cur)
                                && is_text(bytes)
                                && String::from_utf8_lossy(&cur)
                                    .replace("\r\n", "\n")
                                    .trim_end()
                                    == String::from_utf8_lossy(bytes)
                                        .replace("\r\n", "\n")
                                        .trim_end()) =>
                    {
                        unchanged += 1;
                        new_files.insert(rel_str.clone(), new_sha);
                    }
                    Some(_) => {
                        new_files.insert(rel_str.clone(), old_sha.clone());
                        conflicted.push(ConflictInfo {
                            path: rel_str,
                            reason: "文件已被本地修改，跳过更新".to_string(),
                        });
                    }
                }
            }
            None => {
                if target.exists() {
                    conflicted.push(ConflictInfo {
                        path: rel_str.clone(),
                        reason: "文件已存在但未被模板托管，跳过".to_string(),
                    });
                } else {
                    write_file(&target, bytes)?;
                    new_files.insert(rel_str.clone(), new_sha);
                    created.push(rel_str);
                }
            }
        }
    }

    apply_executable_bits(&fm, project_dir)?;

    let tpl_keys_norm: BTreeSet<String> = bytes_map
        .keys()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .collect();
    let ignores_norm: BTreeSet<String> = ignores
        .iter()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .collect();

    let mut removed = Vec::new();
    for (rel_str, old_sha) in &manifest.files {
        let rel_norm = rel_str.replace('\\', "/");
        if tpl_keys_norm.contains(&rel_norm) || ignores_norm.contains(&rel_norm) {
            continue;
        }

        let target = project_dir.join(rel_str);
        if target.is_file() {
            let disk_bytes = std::fs::read(&target).unwrap_or_default();
            let disk_sha = sha256_hex(&disk_bytes);
            if disk_sha == *old_sha {
                if let Err(e) = std::fs::remove_file(&target) {
                    conflicted.push(ConflictInfo {
                        path: rel_str.clone(),
                        reason: format!("移除废弃文件失败: {e}"),
                    });
                    new_files.insert(rel_str.clone(), old_sha.clone());
                } else {
                    clean_empty_parent_dirs(&target, project_dir);
                    removed.push(rel_str.clone());
                }
            } else {
                conflicted.push(ConflictInfo {
                    path: rel_str.clone(),
                    reason: "上游模板已删除此文件，但本地已被修改，跳过删除保留在磁盘".to_string(),
                });
                new_files.insert(rel_str.clone(), old_sha.clone());
            }
        } else {
            removed.push(rel_str.clone());
        }
    }

    for ws_path in list_workspace_files(project_dir) {
        if sync_workspace_file(&ws_path, &ctx, &fm, project_dir)?
            && let Some(name) = ws_path.file_name()
        {
            updated.push(name.to_string_lossy().into_owned());
        }
    }

    manifest.layers = ordered.clone();
    manifest.files = new_files;
    manifest.version = crate::migrations::current_version().to_string();
    manifest.save(project_dir)?;

    Ok(UpdateReport {
        project_name: manifest.project_name.clone(),
        layers: ordered,
        updated,
        created,
        conflicted,
        removed,
        needs_review,
        dropped_skills,
        docs_synced,
        migrations,
        unchanged,
    })
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AddLayersReport {
    pub project_name: String,
    pub layers: Vec<String>,
    pub added_layers: Vec<String>,
    pub added_skills: Vec<String>,
    pub update: UpdateReport,
}

pub fn add_layers_to_project(
    templates: &Templates,
    project_dir: &Path,
    new_layers: &[String],
    options: &UpdateOptions,
) -> Result<AddLayersReport> {
    let requested: Vec<String> = new_layers
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if requested.is_empty() {
        return Err(CoreError::EmptyLayerSelection);
    }

    let mut manifest = ProjectManifest::load(project_dir)?;
    templates.require_layer_metas()?;
    let mut merged = manifest.layers.clone();
    for layer in &requested {
        if !merged.iter().any(|l| l == layer) {
            merged.push(layer.clone());
        }
    }
    let ordered = templates.resolve_layers_with_linkage(&merged)?;

    let mut added_skills = Vec::new();
    if ordered.iter().any(|l| l == "agent") {
        let available: BTreeSet<String> = templates
            .list_skills()?
            .into_iter()
            .map(|s| s.name)
            .collect();
        added_skills =
            templates.ensure_layer_skills(&mut manifest.options, &ordered, &available)?;
    }

    let added_layers: Vec<String> = ordered
        .iter()
        .filter(|l| !manifest.layers.iter().any(|old| old == *l))
        .cloned()
        .collect();
    manifest.layers = ordered;
    manifest.save(project_dir)?;

    let update = update_project_with_options(templates, project_dir, options)?;
    Ok(AddLayersReport {
        project_name: update.project_name.clone(),
        layers: update.layers.clone(),
        added_layers,
        added_skills,
        update,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum AuditFileStatus {
    InSync,
    UpstreamNewer,
    ProjectCustomized,
    ViolatedManagedBlock,
    LocallyModifiedFile,
    MissingOnDisk,
    OrphanInManifest,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AuditItem {
    pub path: String,
    pub status: AuditFileStatus,
    pub diff: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AuditReport {
    pub project_name: String,
    pub layers: Vec<String>,
    pub items: Vec<AuditItem>,
    pub has_violations: bool,
    pub warnings: Vec<String>,
}

fn generate_unified_diff(old_name: &str, old_text: &str, new_name: &str, new_text: &str) -> String {
    similar::TextDiff::from_lines(old_text, new_text)
        .unified_diff()
        .context_radius(3)
        .header(old_name, new_name)
        .to_string()
}

pub fn audit_project(
    templates: &Templates,
    project_dir: &Path,
    include_diff: bool,
) -> Result<AuditReport> {
    let manifest = ProjectManifest::load(project_dir)?;
    let metas = templates.require_layer_metas()?;
    let mut seen_layers: BTreeSet<String> = BTreeSet::new();
    let valid_layers: Vec<String> = manifest
        .layers
        .iter()
        .map(|l| canonical_layer_id(l))
        .filter(|l| metas.contains_key(l))
        .filter(|l| seen_layers.insert(l.clone()))
        .collect();
    if !manifest.layers.is_empty() && valid_layers.is_empty() {
        return Err(CoreError::LayerSetUnresolved {
            requested: manifest.layers.join(", "),
            available: metas.keys().cloned().collect::<Vec<_>>().join(", "),
        });
    }
    let ordered = templates.resolve_layers(&valid_layers)?;
    let mut options = manifest.options.clone();
    if ordered.iter().any(|l| l == "agent") {
        let available_skills: BTreeSet<String> = templates
            .list_skills()
            .map(|list| list.into_iter().map(|s| s.name).collect())
            .unwrap_or_default();
        if !options.contains_key("skills") {
            let defaults = default_skills_for_layers(&ordered, &metas, &available_skills);
            if !defaults.is_empty() {
                options.insert("skills".to_string(), serde_json::json!(defaults));
            }
        } else {
            let _ = migrate_skills_option(&mut options, &available_skills);
        }
    }
    let ctx = RenderContext::with_project_dir(
        &manifest.project_name,
        ordered.clone(),
        options.clone(),
        project_dir,
    );
    let fm = templates.build_file_map(&ordered, &options)?;
    let bytes_map = render_file_map(&fm, &ctx)?;
    let ignores = templates.collect_update_ignores(&ordered)?;

    let mut items = Vec::new();
    let mut has_violations = false;

    for (rel, tpl_bytes) in &bytes_map {
        if ignores.contains(rel) {
            continue;
        }
        let rel_str = crate::manifest::normalize_rel_path(&rel.to_string_lossy());
        let target = project_dir.join(rel);

        if !target.exists() {
            items.push(AuditItem {
                path: rel_str,
                status: AuditFileStatus::MissingOnDisk,
                diff: None,
            });
            continue;
        }

        let disk_bytes = match std::fs::read(&target) {
            Ok(b) => b,
            Err(_) => {
                items.push(AuditItem {
                    path: rel_str,
                    status: AuditFileStatus::MissingOnDisk,
                    diff: None,
                });
                continue;
            }
        };

        let tpl_sha = sha256_hex(tpl_bytes);
        let disk_sha = sha256_hex(&disk_bytes);
        let manifest_sha = manifest.files.get(&rel_str);

        let is_tpl_text = is_text(tpl_bytes);
        let is_disk_text = is_text(&disk_bytes);

        if disk_sha == tpl_sha
            || (is_tpl_text
                && is_disk_text
                && String::from_utf8_lossy(tpl_bytes)
                    .replace("\r\n", "\n")
                    .trim_end()
                    == String::from_utf8_lossy(&disk_bytes)
                        .replace("\r\n", "\n")
                        .trim_end())
        {
            items.push(AuditItem {
                path: rel_str,
                status: AuditFileStatus::InSync,
                diff: None,
            });
            continue;
        }

        if rel == Path::new(VSCODE_SETTINGS_REL) {
            let src = vscode_settings_source(&ctx, &fm, project_dir)?;
            if let Some(src_map) = src.as_object() {
                let cur_str = std::fs::read_to_string(&target).unwrap_or_default();
                let settings =
                    serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&cur_str)
                        .unwrap_or_default();
                let mut dummy = settings.clone();
                if merge_vscode_settings(&mut dummy, src_map, &ctx) {
                    items.push(AuditItem {
                        path: rel_str,
                        status: AuditFileStatus::UpstreamNewer,
                        diff: None,
                    });
                } else {
                    items.push(AuditItem {
                        path: rel_str,
                        status: AuditFileStatus::ProjectCustomized,
                        diff: None,
                    });
                }
                continue;
            }
        }

        if fm.normal.contains_key(rel)
            && crate::toml_merge::is_toml_managed(rel)
            && is_text(&disk_bytes)
            && is_text(tpl_bytes)
        {
            let disk_text = String::from_utf8_lossy(&disk_bytes);
            let tpl_text = String::from_utf8_lossy(tpl_bytes);
            match crate::toml_merge::merge_toml_managed(
                &disk_text,
                &tpl_text,
                crate::toml_merge::doc_lang(&options),
            ) {
                crate::toml_merge::TomlMergeOutcome::Merged(merged_text) => {
                    if merged_text.as_bytes() == disk_bytes.as_slice() {
                        items.push(AuditItem {
                            path: rel_str,
                            status: AuditFileStatus::ProjectCustomized,
                            diff: None,
                        });
                    } else {
                        items.push(AuditItem {
                            path: rel_str,
                            status: AuditFileStatus::UpstreamNewer,
                            diff: None,
                        });
                    }
                }
                crate::toml_merge::TomlMergeOutcome::Conflict(reason) => {
                    has_violations = true;
                    let diff_str = if include_diff {
                        Some(format!("TOML 结构化合并冲突: {reason}\n"))
                    } else {
                        None
                    };
                    items.push(AuditItem {
                        path: rel_str,
                        status: AuditFileStatus::ViolatedManagedBlock,
                        diff: diff_str,
                    });
                }
            }
            continue;
        }

        if (fm.normal.contains_key(rel) || fm.concat.contains_key(rel))
            && is_text(tpl_bytes)
            && is_text(&disk_bytes)
        {
            let tpl_text = String::from_utf8_lossy(tpl_bytes);
            let disk_text = String::from_utf8_lossy(&disk_bytes);

            if let Some(tpl_block) = crate::block::extract_managed_block(&tpl_text) {
                if let Some(disk_block) = crate::block::extract_managed_block(&disk_text) {
                    if disk_block.body.trim() == tpl_block.body.trim() {
                        items.push(AuditItem {
                            path: rel_str,
                            status: AuditFileStatus::ProjectCustomized,
                            diff: None,
                        });
                    } else {
                        has_violations = true;
                        let diff_str = if include_diff {
                            Some(generate_unified_diff(
                                &format!("{rel_str} (template block)"),
                                &tpl_block.body,
                                &format!("{rel_str} (disk block)"),
                                &disk_block.body,
                            ))
                        } else {
                            None
                        };
                        items.push(AuditItem {
                            path: rel_str,
                            status: AuditFileStatus::ViolatedManagedBlock,
                            diff: diff_str,
                        });
                    }
                    continue;
                } else {
                    has_violations = true;
                    let diff_str = if include_diff {
                        Some(generate_unified_diff(
                            &format!("{rel_str} (template)"),
                            &tpl_text,
                            &format!("{rel_str} (disk without block)"),
                            &disk_text,
                        ))
                    } else {
                        None
                    };
                    items.push(AuditItem {
                        path: rel_str,
                        status: AuditFileStatus::ViolatedManagedBlock,
                        diff: diff_str,
                    });
                    continue;
                }
            }
        }

        if let Some(m_sha) = manifest_sha
            && disk_sha == *m_sha
            && tpl_sha != *m_sha
        {
            items.push(AuditItem {
                path: rel_str,
                status: AuditFileStatus::UpstreamNewer,
                diff: None,
            });
            continue;
        }

        has_violations = true;
        let diff_str = if include_diff && is_text(tpl_bytes) && is_text(&disk_bytes) {
            let tpl_text = String::from_utf8_lossy(tpl_bytes);
            let disk_text = String::from_utf8_lossy(&disk_bytes);
            Some(generate_unified_diff(
                &format!("{rel_str} (template)"),
                &tpl_text,
                &format!("{rel_str} (disk)"),
                &disk_text,
            ))
        } else {
            None
        };
        items.push(AuditItem {
            path: rel_str,
            status: AuditFileStatus::LocallyModifiedFile,
            diff: diff_str,
        });
    }

    let tpl_keys_norm: BTreeSet<String> = bytes_map
        .keys()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .collect();
    let ignores_norm: BTreeSet<String> = ignores
        .iter()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .collect();
    for rel_str in manifest.files.keys() {
        let rel_norm = rel_str.replace('\\', "/");
        if !tpl_keys_norm.contains(&rel_norm) && !ignores_norm.contains(&rel_norm) {
            items.push(AuditItem {
                path: rel_str.clone(),
                status: AuditFileStatus::OrphanInManifest,
                diff: None,
            });
        }
    }

    let mut warnings = Vec::new();
    for layer in &ordered {
        let Some(meta) = metas.get(layer) else {
            continue;
        };
        if meta.skills.is_empty() {
            continue;
        }
        let Some(serde_json::Value::Array(skills)) = manifest.options.get("skills") else {
            continue;
        };
        if skills.is_empty() {
            continue;
        }
        let missing: Vec<&str> = meta
            .skills
            .iter()
            .filter(|skill| !skills.iter().any(|v| v.as_str() == Some(skill.as_str())))
            .map(|s| s.as_str())
            .collect();
        if !missing.is_empty() {
            warnings.push(format!(
                "已启用 {layer} 层但未勾选配套技能（半接入）：{}；运行 update 或 add-layer 自动补齐",
                missing.join("、")
            ));
        }
    }
    if let Ok(text) = std::fs::read_to_string(project_dir.join("justfile"))
        && crate::block::extract_managed_block(&text).is_none()
    {
        warnings.push(
                "justfile 缺少 PENGJ_TEMPLATE 托管块：模板更新无法同步框架区，请先迁移为「托管块 + 项目专属区」格式"
                    .to_string(),
            );
    }

    Ok(AuditReport {
        project_name: manifest.project_name,
        layers: ordered,
        items,
        has_violations,
        warnings,
    })
}

pub fn list_workspace_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let is_workspace = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("code-workspace"));
        if is_workspace {
            out.push(path);
        }
    }
    out.sort();
    out
}

fn json_set_if_changed(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    value: serde_json::Value,
) -> bool {
    if obj.get(key) == Some(&value) {
        return false;
    }
    obj.insert(key.to_string(), value);
    true
}

fn vscode_settings_source(
    ctx: &RenderContext,
    fm: &FileMap,
    project_dir: &Path,
) -> Result<serde_json::Value> {
    let value = match fm.normal.get(Path::new(VSCODE_SETTINGS_REL)) {
        Some(bytes) => serde_json::from_slice(&render_bytes(bytes, ctx)?).unwrap_or_default(),
        None => std::fs::read_to_string(project_dir.join(VSCODE_SETTINGS_REL))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default(),
    };
    Ok(value)
}

fn merge_vscode_settings(
    settings: &mut serde_json::Map<String, serde_json::Value>,
    src: &serde_json::Map<String, serde_json::Value>,
    ctx: &RenderContext,
) -> bool {
    let mut changed = false;

    for key in [
        "explorer.fileNesting.enabled",
        "explorer.fileNesting.expand",
    ] {
        if let Some(v) = src.get(key) {
            changed |= json_set_if_changed(settings, key, v.clone());
        }
    }

    if let Some(tpl_patterns) = src.get("explorer.fileNesting.patterns") {
        let patterns = settings
            .entry("explorer.fileNesting.patterns")
            .or_insert_with(|| serde_json::json!({}));
        match patterns.as_object_mut() {
            Some(pobj) => {
                if let Some(tpl_map) = tpl_patterns.as_object() {
                    for (k, v) in tpl_map {
                        changed |= json_set_if_changed(pobj, k, v.clone());
                    }
                }
            }
            None => {
                changed |= json_set_if_changed(
                    settings,
                    "explorer.fileNesting.patterns",
                    tpl_patterns.clone(),
                );
            }
        }
    }

    let rust_with_chinese = ctx
        .options
        .get("chinese_programming")
        .and_then(|v| v.as_bool())
        == Some(true)
        && ctx.layers.iter().any(|l| l == "rust");
    if rust_with_chinese {
        changed |= json_set_if_changed(
            settings,
            "rust-analyzer.cargo.checkOnSave.command",
            serde_json::json!("clippy"),
        );
    }

    changed
}

pub fn sync_workspace_file(
    path: &Path,
    ctx: &RenderContext,
    fm: &FileMap,
    project_dir: &Path,
) -> Result<bool> {
    let settings_value = vscode_settings_source(ctx, fm, project_dir)?;
    let Some(src) = settings_value.as_object() else {
        return Ok(false);
    };

    let Ok(text) = std::fs::read_to_string(path) else {
        return Ok(false);
    };
    let mut ws = match serde_json::from_str::<serde_json::Value>(&text) {
        Ok(v) => v,
        Err(_) => {
            let stripped = strip_jsonc_comments_and_trailing_commas(&text);
            match serde_json::from_str::<serde_json::Value>(&stripped) {
                Ok(v) => v,
                Err(_) => return Ok(false),
            }
        }
    };
    let Some(ws_obj) = ws.as_object_mut() else {
        return Ok(false);
    };
    let Some(settings) = ws_obj
        .entry("settings")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
    else {
        return Ok(false);
    };

    let changed = merge_vscode_settings(settings, src, ctx);

    if !changed {
        return Ok(false);
    }

    let settings_text = serde_json::to_string_pretty(&ws["settings"])?;
    if let Some(final_text) = replace_top_level_member_value(&text, "settings", &settings_text) {
        std::fs::write(path, final_text)?;
        return Ok(true);
    }

    let mut out = serde_json::to_string_pretty(&ws)?;
    out.push('\n');
    let final_text = match crate::block::extract_managed_block(&text) {
        Some(_) => {
            let replaced = crate::block::replace_managed_block(&text, &out);
            if replaced == text { out } else { replaced }
        }
        None => out,
    };
    std::fs::write(path, final_text)?;
    Ok(true)
}

fn strip_jsonc_comments_and_trailing_commas(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' => match chars.peek() {
                Some('/') => {
                    while let Some(&n) = chars.peek() {
                        if n == '\n' {
                            break;
                        }
                        chars.next();
                    }
                }
                Some('*') => {
                    chars.next();
                    while let Some(n) = chars.next() {
                        if n == '*' && chars.peek() == Some(&'/') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => out.push('/'),
            },
            ',' => {
                let mut lookahead = chars.clone();
                let next_significant = loop {
                    match lookahead.next() {
                        Some(' ' | '\t' | '\r' | '\n') => continue,
                        other => break other,
                    }
                };
                if next_significant != Some('}') && next_significant != Some(']') {
                    out.push(',');
                }
            }
            _ => out.push(c),
        }
    }
    out
}

fn find_top_level_member_span(text: &str, key: &str) -> Option<(usize, usize, usize)> {
    let target = format!("\"{key}\"");
    let b = text.as_bytes();
    let len = b.len();

    fn string_token_end(b: &[u8], start: usize) -> usize {
        let mut j = start + 1;
        let mut escaped = false;
        while j < b.len() {
            let c = b[j];
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == b'"' {
                return j;
            }
            j += 1;
        }
        b.len()
    }

    let mut i = 0usize;
    let mut depth: usize = 0;
    while i < len {
        match b[i] {
            b'"' => {
                let close = string_token_end(b, i);
                if depth == 1
                    && text.get(i..=(close.min(len.saturating_sub(1)))) == Some(target.as_str())
                {
                    let mut k = close + 1;
                    while matches!(
                        b.get(k),
                        Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n')
                    ) {
                        k += 1;
                    }
                    if b.get(k) == Some(&b':') {
                        k += 1;
                        while matches!(
                            b.get(k),
                            Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n')
                        ) {
                            k += 1;
                        }
                        if b.get(k) == Some(&b'{') {
                            let mut local_depth: usize = 0;
                            let mut m = k;
                            while m < len {
                                match b[m] {
                                    b'"' => m = string_token_end(b, m),
                                    b'{' => local_depth += 1,
                                    b'}' => {
                                        local_depth -= 1;
                                        if local_depth == 0 {
                                            return Some((i, k, m + 1));
                                        }
                                    }
                                    _ => {}
                                }
                                m += 1;
                            }
                            return None;
                        }
                    }
                }
                i = close + 1;
            }
            b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            _ => i += 1,
        }
    }
    None
}

fn replace_top_level_member_value(text: &str, key: &str, replacement: &str) -> Option<String> {
    let (key_start, value_start, value_end) = find_top_level_member_span(text, key)?;
    let replacement = reindent_block(text, key_start, value_start, replacement);
    Some(format!(
        "{}{}{}",
        &text[..value_start],
        replacement,
        &text[value_end..]
    ))
}

fn reindent_block(text: &str, key_start: usize, value_start: usize, replacement: &str) -> String {
    let line_start = text[..key_start].rfind('\n').map(|p| p + 1).unwrap_or(0);
    let key_indent = &text[line_start..key_start];

    let unit = text
        .get(value_start..)
        .and_then(|rest| rest.find('\n'))
        .and_then(|nl| {
            text.get(value_start + nl + 1..).and_then(|tail| {
                let ind = tail.len() - tail.trim_start_matches([' ', '\t']).len();
                let non_ws = tail.trim_start_matches([' ', '\t']).chars().next()?;
                (non_ws != '}' && non_ws != ']').then_some(ind.saturating_sub(key_indent.len()))
            })
        })
        .filter(|&u| u > 0)
        .unwrap_or(2);

    let mut out = String::with_capacity(replacement.len() + 64);
    for (idx, line) in replacement.lines().enumerate() {
        if idx == 0 {
            out.push_str(line);
        } else {
            let trimmed = line.trim_start_matches(' ');
            let lead = line.len() - trimmed.len();
            let depth = lead / 2;
            out.push('\n');
            out.push_str(key_indent);
            for _ in 0..depth * unit {
                out.push(' ');
            }
            out.push_str(trimmed);
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSyncOutcome {
    Updated,
    Created,
    Unchanged,
}

pub fn sync_settings_file(
    path: &Path,
    ctx: &RenderContext,
    fm: &FileMap,
    project_dir: &Path,
) -> Result<SettingsSyncOutcome> {
    let settings_value = vscode_settings_source(ctx, fm, project_dir)?;
    let Some(src) = settings_value.as_object() else {
        return Ok(SettingsSyncOutcome::Unchanged);
    };

    let existed = path.exists();
    let disk: serde_json::Value = std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    let mut merged = if disk.is_object() {
        disk
    } else {
        serde_json::json!({})
    };
    let changed = match merged.as_object_mut() {
        Some(base) => merge_vscode_settings(base, src, ctx),
        None => false,
    };

    if existed && !changed {
        return Ok(SettingsSyncOutcome::Unchanged);
    }
    if !existed && merged.as_object().is_some_and(|o| o.is_empty()) {
        return Ok(SettingsSyncOutcome::Unchanged);
    }

    let mut out = serde_json::to_string_pretty(&merged)?;
    out.push('\n');
    write_file(path, out.as_bytes())?;
    Ok(if existed {
        SettingsSyncOutcome::Updated
    } else {
        SettingsSyncOutcome::Created
    })
}

fn now_rfc3339() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    fn write_test_file(path: impl AsRef<Path>, content: impl AsRef<[u8]>) -> std::io::Result<()> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, content)
    }

    fn manifest_key(path: &str) -> String {
        path.replace('/', std::path::MAIN_SEPARATOR_STR)
    }

    fn unique_id() -> u32 {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        COUNTER.fetch_add(1, Ordering::SeqCst)
    }

    use super::*;

    #[test]
    fn skill_name_of_detects_skill_dirs() {
        assert_eq!(
            skill_name_of(Path::new(".agents/skills/commit/SKILL.md")),
            Some("commit".to_string())
        );
        assert_eq!(
            skill_name_of(Path::new(".agents/skills/caveman/references/x.md")),
            Some("caveman".to_string())
        );
        assert_eq!(
            skill_name_of(
                &Path::new(".agents")
                    .join("skills")
                    .join("grill-me")
                    .join("SKILL.md")
            ),
            Some("grill-me".to_string())
        );
        assert_eq!(skill_name_of(Path::new("AGENTS.md")), None);
        assert_eq!(skill_name_of(Path::new(".agents/AGENTS.md")), None);
        assert_eq!(
            skill_name_of(Path::new(".agents/skills")),
            None,
            "缺少技能名组件"
        );
        assert_eq!(
            skill_name_of(Path::new("other/.agents/skills/x/SKILL.md")),
            None
        );
    }

    #[test]
    fn selected_skills_parses_option() {
        let mut opts = BTreeMap::new();
        assert_eq!(selected_skills(&opts), None, "缺失选项 = 全部技能");

        opts.insert("skills".to_string(), serde_json::json!([]));
        assert_eq!(
            selected_skills(&opts),
            Some(BTreeSet::new()),
            "空数组 = 不生成任何技能"
        );

        opts.insert(
            "skills".to_string(),
            serde_json::json!(["commit", "caveman"]),
        );
        let set = selected_skills(&opts).unwrap();
        assert!(set.contains("commit") && set.contains("caveman") && !set.contains("grill-me"));
        assert!(
            !set.contains("dagu")
                && !set.contains("mcp-bootstrap")
                && !set.contains("patch-handoff")
                && !set.contains("six-thinking-hats")
                && !set.contains("verify-routing"),
            "BASELINE_SKILLS 已置空，不应再向显式选择强制注入个人基建技能"
        );
    }

    #[test]
    fn baseline_skill_respects_explicit_empty_selection() {
        let mut opts = BTreeMap::new();
        opts.insert("skills".to_string(), serde_json::json!([]));
        assert_eq!(
            selected_skills(&opts),
            Some(BTreeSet::new()),
            "显式空列表视为完全不要技能，不注入基线"
        );
    }

    #[test]
    fn ensure_baseline_skills_updates_persisted_option() {
        let available: BTreeSet<String> = [
            "caveman",
            "dagu",
            "mcp-bootstrap",
            "patch-handoff",
            "six-thinking-hats",
            "verify-routing",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let mut opts = BTreeMap::new();
        opts.insert("skills".to_string(), serde_json::json!(["caveman"]));
        ensure_baseline_skills(&mut opts, &available);
        let arr = opts["skills"].as_array().unwrap();
        let names: Vec<&str> = arr.iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(
            names,
            vec!["caveman"],
            "BASELINE_SKILLS 已置空，不应强制补入个人基建技能"
        );

        let empty_available = BTreeSet::new();
        let mut opts2 = BTreeMap::new();
        opts2.insert("skills".to_string(), serde_json::json!(["caveman"]));
        ensure_baseline_skills(&mut opts2, &empty_available);
        assert_eq!(opts2["skills"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn default_skills_for_layers_aggregates_declared_and_falls_back_when_undeclared() {
        let available: BTreeSet<String> = ["code-review", "write-just", "go", "bque"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let metas = metas_with_skills(&[
            ("common", &[]),
            ("agent", &["code-review", "nonexistent"]),
            ("just", &["write-just"]),
            ("bque", &["bque"]),
        ]);
        let ordered = vec![
            "common".to_string(),
            "agent".to_string(),
            "just".to_string(),
        ];
        assert_eq!(
            default_skills_for_layers(&ordered, &metas, &available),
            vec!["code-review".to_string(), "write-just".to_string()],
            "应仅聚合已启用层声明且存在于模板的技能，不带入未启用层或未声明技能"
        );

        let undeclared_metas = metas_with_skills(&[("common", &[]), ("agent", &[])]);
        assert_eq!(
            default_skills_for_layers(
                &["common".to_string(), "agent".to_string()],
                &undeclared_metas,
                &available,
            ),
            vec![
                "bque".to_string(),
                "code-review".to_string(),
                "go".to_string(),
                "write-just".to_string(),
            ],
            "所有已启用层均未声明 skills 时应回落为全部可用技能"
        );
    }

    #[test]
    fn default_skills_for_agent_and_rust_excludes_personal_and_unselected_layer_skills() {
        let templates = real_templates();
        let tmp = std::env::temp_dir().join(format!(
            "pengj-default-skills-agent-rust-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let layers = vec!["agent".to_string(), "rust".to_string()];
        generate(&templates, "demo", &layers, BTreeMap::new(), &tmp).unwrap();

        let proj = tmp.join("demo");
        let manifest = ProjectManifest::load(&proj).unwrap();
        let persisted: BTreeSet<String> = manifest.options["skills"]
            .as_array()
            .expect("manifest 应持久化默认 skills 清单")
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();

        let expected_present = [
            "caveman",
            "code-review",
            "codebase-design",
            "dagu",
            "diagnosing-bugs",
            "domain-modeling",
            "git-workflow",
            "go",
            "grilling",
            "handoff",
            "implement",
            "implement-spec",
            "improve-codebase-architecture",
            "mcp-bootstrap",
            "patch-handoff",
            "pr",
            "prototype",
            "repo-create",
            "repo-hygiene",
            "research",
            "six-thinking-hats",
            "skill-evolver",
            "tdd",
            "template-sync",
            "to-spec",
            "to-tickets",
            "triage",
            "ui-design",
            "ui-refactor",
            "unslop",
            "verify-routing",
            "write-docs",
            "write-just",
        ];
        for skill in expected_present {
            assert!(
                persisted.contains(skill),
                "默认生成 [agent, rust] 应包含技能 {skill}，实际: {persisted:?}"
            );
            assert!(
                proj.join(format!(".agents/skills/{skill}/SKILL.md"))
                    .is_file(),
                "默认生成 [agent, rust] 应在磁盘产出技能文件 {skill}/SKILL.md"
            );
        }

        let forbidden = [
            "ask-matt",
            "setup-matt-pocock-skills",
            "bque",
            "delta-release",
            "subrepo-sync",
            "dependency-migrate",
            "qa-accept",
            "unbound-ui-design",
        ];
        for skill in forbidden {
            assert!(
                !persisted.contains(skill),
                "默认生成 [agent, rust] 不应包含排除或未启用层技能 {skill}，实际: {persisted:?}"
            );
            assert!(
                !proj.join(format!(".agents/skills/{skill}")).exists(),
                "默认生成 [agent, rust] 不应在磁盘产出技能目录 {skill}"
            );
        }

        let mut no_skills_manifest = manifest.clone();
        no_skills_manifest.options.remove("skills");
        no_skills_manifest.save(&proj).unwrap();

        let audit = audit_project(&templates, &proj, false).unwrap();
        assert!(
            !audit.has_violations,
            "缺省 skills 的 audit 不应报违规: {:?}",
            audit.items
        );
        assert!(
            !audit
                .items
                .iter()
                .any(|i| i.status == AuditFileStatus::MissingOnDisk),
            "缺省 skills 的 audit 不应将未启用层/个人技能报为缺失: {:?}",
            audit.items
        );

        let upd = update_project(&templates, &proj).unwrap();
        assert!(
            upd.created.is_empty(),
            "缺省 skills 的 update 不应补灌个人/未启用层技能: {:?}",
            upd.created
        );
        let after_upd = ProjectManifest::load(&proj).unwrap();
        let after_set: BTreeSet<String> = after_upd.options["skills"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();
        assert_eq!(after_set, persisted);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_project_with_reset_skills_cleans_legacy_redundant_skills() {
        let templates = real_templates();
        let tmp = std::env::temp_dir().join(format!(
            "pengj-reset-skills-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let all_legacy_skills: Vec<String> = templates
            .list_skills()
            .unwrap()
            .into_iter()
            .map(|s| s.name)
            .collect();
        let mut legacy_opts = BTreeMap::new();
        legacy_opts.insert("skills".to_string(), serde_json::json!(all_legacy_skills));
        let layers = vec!["agent".to_string(), "rust".to_string()];
        generate(&templates, "legacy_demo", &layers, legacy_opts, &tmp).unwrap();

        let proj = tmp.join("legacy_demo");
        let legacy_redundant = [
            "ask-matt",
            "setup-matt-pocock-skills",
            "bque",
            "delta-release",
            "subrepo-sync",
            "dependency-migrate",
            "qa-accept",
        ];
        for skill in ["ask-matt", "setup-matt-pocock-skills", "bque", "qa-accept"] {
            assert!(
                proj.join(format!(".agents/skills/{skill}/SKILL.md"))
                    .is_file(),
                "老项目初始应包含历史冗余技能 {skill}"
            );
        }

        let normal_upd = update_project(&templates, &proj).unwrap();
        assert!(normal_upd.removed.is_empty());
        assert!(proj.join(".agents/skills/ask-matt/SKILL.md").is_file());

        let reset_upd = update_project_with_options(
            &templates,
            &proj,
            &UpdateOptions {
                reset_skills: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            !reset_upd.removed.is_empty(),
            "reset_skills 应清理冗余技能文件"
        );
        assert!(
            reset_upd.conflicted.is_empty(),
            "未修改的冗余技能不应报冲突: {:?}",
            reset_upd.conflicted
        );

        let manifest = ProjectManifest::load(&proj).unwrap();
        let persisted: BTreeSet<String> = manifest.options["skills"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect();

        for skill in legacy_redundant {
            assert!(
                !persisted.contains(skill),
                "reset_skills 后 manifest 不应保留冗余技能 {skill}"
            );
            assert!(
                !proj.join(format!(".agents/skills/{skill}")).exists(),
                "reset_skills 后磁盘不应残留冗余技能目录 {skill}"
            );
            assert!(
                !manifest.files.keys().any(|k| k
                    .replace('\\', "/")
                    .contains(&format!(".agents/skills/{skill}/"))),
                "reset_skills 后 manifest.files 不应残留冗余技能条目 {skill}"
            );
        }

        for core_skill in [
            "code-review",
            "git-workflow",
            "implement",
            "tdd",
            "write-docs",
            "write-just",
        ] {
            assert!(
                persisted.contains(core_skill),
                "reset_skills 后应保留已启用层核心技能 {core_skill}"
            );
            assert!(
                proj.join(format!(".agents/skills/{core_skill}/SKILL.md"))
                    .is_file(),
                "reset_skills 后磁盘应保留核心技能文件 {core_skill}/SKILL.md"
            );
        }

        let again = update_project(&templates, &proj).unwrap();
        assert!(again.created.is_empty());
        assert!(again.updated.is_empty());
        assert!(again.removed.is_empty());
        assert!(again.conflicted.is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_skill_description_folded_block() {
        let text = "---\nname: caveman\ndescription: >-\n\n  超压缩通信模式。省略废话。\n  Triggers: caveman, be brief\n\n---\n\n# Caveman 模式\n";
        assert_eq!(
            parse_skill_description(text),
            "超压缩通信模式。省略废话。 Triggers: caveman, be brief"
        );
    }

    #[test]
    fn parse_skill_description_inline_value() {
        let text =
            "---\nname: grill-me\ndescription: 就计划持续追问，直至达成共识。\n---\n\n正文\n";
        assert_eq!(
            parse_skill_description(text),
            "就计划持续追问，直至达成共识。"
        );
    }

    #[test]
    fn parse_skill_description_missing_or_empty() {
        assert_eq!(parse_skill_description("no frontmatter here"), "");
        assert_eq!(parse_skill_description("---\nname: x\n---\n"), "");
    }

    #[test]
    fn list_workspace_files_finds_sorted_code_workspaces() {
        let dir = std::env::temp_dir().join(format!("pengj-ws-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        write_test_file(dir.join("sub").join("inner.code-workspace"), "{}").unwrap();
        write_test_file(dir.join("b.code-workspace"), "{}").unwrap();
        write_test_file(dir.join("a.CODE-WORKSPACE"), "{}").unwrap();
        write_test_file(dir.join("not-ws.json"), "{}").unwrap();

        let names: Vec<String> = list_workspace_files(&dir)
            .into_iter()
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        assert_eq!(names, vec!["a.CODE-WORKSPACE", "b.code-workspace"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn ws_test_fixture() -> (FileMap, RenderContext) {
        let mut fm = FileMap {
            normal: BTreeMap::new(),
            concat: BTreeMap::new(),
            executable: BTreeSet::new(),
        };
        fm.normal.insert(
            PathBuf::from(".vscode/settings.json"),
            br#"{
  "explorer.fileNesting.enabled": true,
  "explorer.fileNesting.expand": false,
  "explorer.fileNesting.patterns": { "Cargo.toml": "tpl" }
}"#
            .to_vec(),
        );
        let mut options = BTreeMap::new();
        options.insert("chinese_programming".to_string(), serde_json::json!(true));
        let ctx = RenderContext::new(
            "proj",
            vec!["vscode".to_string(), "rust".to_string()],
            options,
        );
        (fm, ctx)
    }

    #[test]
    fn sync_workspace_file_merges_filenesting_template_priority() {
        let tmp = std::env::temp_dir().join(format!("pengj-ws-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let (fm, ctx) = ws_test_fixture();

        let ws = tmp.join("proj.code-workspace");
        write_test_file(
            &ws,
            r#"{
  "folders": [{ "path": "." }],
  "settings": {
    "editor.fontSize": 14,
    "explorer.fileNesting.enabled": false,
    "explorer.fileNesting.patterns": { "Cargo.toml": "user", "README.md": "keep-me" }
  }
}"#,
        )
        .unwrap();

        assert!(sync_workspace_file(&ws, &ctx, &fm, &proj).unwrap());
        assert!(!sync_workspace_file(&ws, &ctx, &fm, &proj).unwrap());

        let parsed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&ws).unwrap()).unwrap();
        let s = &parsed["settings"];
        assert_eq!(s["explorer.fileNesting.enabled"], serde_json::json!(true));
        assert_eq!(s["explorer.fileNesting.expand"], serde_json::json!(false));
        assert_eq!(s["editor.fontSize"], serde_json::json!(14), "用户标量保留");
        assert_eq!(
            s["explorer.fileNesting.patterns"]["Cargo.toml"],
            serde_json::json!("tpl"),
            "模板覆盖同名 key"
        );
        assert_eq!(
            s["explorer.fileNesting.patterns"]["README.md"],
            serde_json::json!("keep-me"),
            "用户其它 key 保留"
        );
        assert_eq!(
            s["rust-analyzer.cargo.checkOnSave.command"],
            serde_json::json!("clippy"),
            "中文编程 + rust 层写入 clippy"
        );
        assert!(parsed["folders"].is_array());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn strip_jsonc_keeps_strings_and_drops_trailing_commas() {
        let src = "{\n  // 行注释\n  \"a\": \"http://x // 不是注释\", /* 块\n注释 */\n  \"b\": [1, 2,],\n  \"c\": {\"d\": true,}\n}\n";
        let out = strip_jsonc_comments_and_trailing_commas(src);
        let v: serde_json::Value = serde_json::from_str(&out).expect("剥离后必须是合法 JSON");
        assert_eq!(v["a"], "http://x // 不是注释", "字符串内记号原样保留");
        assert_eq!(v["b"], serde_json::json!([1, 2]));
        assert_eq!(v["c"]["d"], serde_json::json!(true));
    }

    #[test]
    fn sync_workspace_file_merges_jsonc_workspace_preserving_rest_of_file() {
        let tmp = std::env::temp_dir().join(format!("pengj-ws-jsonc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let (fm, ctx) = ws_test_fixture();

        let ws = tmp.join("app.code-workspace");
        let original = "// 根级注释\n{\n  \"folders\": [\n    { \"path\": \".\" },\n  ],\n  \"settings\": {\n    \"editor.fontSize\": 14,\n    \"explorer.fileNesting.patterns\": {\n      \"README.md\": \"keep-me\",\n    },\n  },\n}\n";
        write_test_file(&ws, original).unwrap();

        assert!(sync_workspace_file(&ws, &ctx, &fm, &proj).unwrap());
        let merged = std::fs::read_to_string(&ws).unwrap();
        assert!(merged.starts_with("// 根级注释"));
        assert!(merged.contains("{ \"path\": \".\" },"));
        assert!(merged.contains("\"editor.fontSize\": 14"), "用户设置保留");
        let sanitized = strip_jsonc_comments_and_trailing_commas(&merged);
        let parsed: serde_json::Value =
            serde_json::from_str(&sanitized).expect("结果仍是合法 JSONC");
        let s = &parsed["settings"];
        assert_eq!(s["explorer.fileNesting.enabled"], serde_json::json!(true));
        assert_eq!(
            s["explorer.fileNesting.patterns"]["Cargo.toml"],
            serde_json::json!("tpl"),
            "模板 patterns 并入"
        );
        assert_eq!(
            s["explorer.fileNesting.patterns"]["README.md"],
            serde_json::json!("keep-me")
        );

        let before = std::fs::read_to_string(&ws).unwrap();
        assert!(!sync_workspace_file(&ws, &ctx, &fm, &proj).unwrap());
        assert_eq!(std::fs::read_to_string(&ws).unwrap(), before);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sync_workspace_file_reindents_settings_to_document_style() {
        let tmp = std::env::temp_dir().join(format!("pengj-ws-indent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let (fm, ctx) = ws_test_fixture();

        let ws = tmp.join("app.code-workspace");
        write_test_file(
            &ws,
            "{\n    \"folders\": [\n        { \"path\": \".\" }\n    ],\n    \"settings\": {\n        \"editor.fontSize\": 14\n    }\n}\n",
        )
        .unwrap();

        assert!(sync_workspace_file(&ws, &ctx, &fm, &proj).unwrap());
        let merged = std::fs::read_to_string(&ws).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(
            parsed["settings"]["explorer.fileNesting.enabled"],
            serde_json::json!(true)
        );
        assert_eq!(parsed["folders"][0]["path"], serde_json::json!("."));
        let enabled_line = merged
            .lines()
            .find(|l| l.contains("\"explorer.fileNesting.enabled\""))
            .expect("应包含合并进来的 fileNesting 开关");
        assert!(
            enabled_line.starts_with("        \"explorer.fileNesting.enabled\""),
            "settings 子成员应按 4 空格单位重排，实际: {enabled_line:?}"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sync_workspace_file_skips_broken_or_missing_sources() {
        let tmp = std::env::temp_dir().join(format!("pengj-ws-skip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let (fm, ctx) = ws_test_fixture();

        let broken = tmp.join("broken.code-workspace");
        write_test_file(&broken, "{ not json").unwrap();
        assert!(!sync_workspace_file(&broken, &ctx, &fm, &proj).unwrap());

        let bad_settings = tmp.join("bad.code-workspace");
        write_test_file(&bad_settings, r#"{ "folders": [], "settings": "nope" }"#).unwrap();
        assert!(!sync_workspace_file(&bad_settings, &ctx, &fm, &proj).unwrap());

        let empty_fm = FileMap {
            normal: BTreeMap::new(),
            concat: BTreeMap::new(),
            executable: BTreeSet::new(),
        };
        let plain = tmp.join("plain.code-workspace");
        write_test_file(&plain, r#"{ "folders": [{ "path": "." }] }"#).unwrap();
        assert!(!sync_workspace_file(&plain, &ctx, &empty_fm, &proj).unwrap());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sync_settings_file_merges_filenesting_and_preserves_user_keys() {
        let tmp = std::env::temp_dir().join(format!("pengj-st-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let proj = tmp.join("proj");
        std::fs::create_dir_all(proj.join(".vscode")).unwrap();
        let (fm, ctx) = ws_test_fixture();

        let settings = proj.join(".vscode").join("settings.json");
        write_test_file(
            &settings,
            r#"{
  "editor.fontSize": 14,
  "explorer.fileNesting.enabled": false,
  "explorer.fileNesting.patterns": { "Cargo.toml": "user", "README.md": "keep-me" }
}"#,
        )
        .unwrap();

        assert_eq!(
            sync_settings_file(&settings, &ctx, &fm, &proj).unwrap(),
            SettingsSyncOutcome::Updated
        );
        assert_eq!(
            sync_settings_file(&settings, &ctx, &fm, &proj).unwrap(),
            SettingsSyncOutcome::Unchanged
        );

        let parsed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
        assert_eq!(
            parsed["explorer.fileNesting.enabled"],
            serde_json::json!(true)
        );
        assert_eq!(
            parsed["explorer.fileNesting.expand"],
            serde_json::json!(false)
        );
        assert_eq!(
            parsed["editor.fontSize"],
            serde_json::json!(14),
            "用户标量保留"
        );
        assert_eq!(
            parsed["explorer.fileNesting.patterns"]["Cargo.toml"],
            serde_json::json!("tpl"),
            "模板覆盖同名 key"
        );
        assert_eq!(
            parsed["explorer.fileNesting.patterns"]["README.md"],
            serde_json::json!("keep-me"),
            "用户其它 key 保留"
        );
        assert_eq!(
            parsed["rust-analyzer.cargo.checkOnSave.command"],
            serde_json::json!("clippy"),
            "中文编程 + rust 层写入 clippy"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sync_settings_file_creates_missing_file() {
        let tmp = std::env::temp_dir().join(format!("pengj-st-create-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let (fm, ctx) = ws_test_fixture();

        let settings = proj.join(".vscode").join("settings.json");
        assert_eq!(
            sync_settings_file(&settings, &ctx, &fm, &proj).unwrap(),
            SettingsSyncOutcome::Created
        );
        assert_eq!(
            sync_settings_file(&settings, &ctx, &fm, &proj).unwrap(),
            SettingsSyncOutcome::Unchanged
        );
        let parsed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
        assert_eq!(
            parsed["explorer.fileNesting.enabled"],
            serde_json::json!(true)
        );
        assert_eq!(
            parsed["rust-analyzer.cargo.checkOnSave.command"],
            serde_json::json!("clippy")
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sync_settings_file_skips_without_template_or_disk_source() {
        let tmp = std::env::temp_dir().join(format!("pengj-st-skip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let empty_fm = FileMap {
            normal: BTreeMap::new(),
            concat: BTreeMap::new(),
            executable: BTreeSet::new(),
        };
        let ctx = RenderContext::new("proj", vec!["vscode".to_string()], BTreeMap::new());

        let settings = proj.join(".vscode").join("settings.json");
        assert_eq!(
            sync_settings_file(&settings, &ctx, &empty_fm, &proj).unwrap(),
            SettingsSyncOutcome::Unchanged
        );
        assert!(!settings.exists());

        let mut arr_fm = FileMap {
            normal: BTreeMap::new(),
            concat: BTreeMap::new(),
            executable: BTreeSet::new(),
        };
        arr_fm
            .normal
            .insert(PathBuf::from(".vscode/settings.json"), b"[1, 2]".to_vec());
        std::fs::create_dir_all(proj.join(".vscode")).unwrap();
        write_test_file(&settings, r#"{ "editor.fontSize": 14 }"#).unwrap();
        assert_eq!(
            sync_settings_file(&settings, &ctx, &arr_fm, &proj).unwrap(),
            SettingsSyncOutcome::Unchanged
        );
        let parsed: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
        assert_eq!(
            parsed["editor.fontSize"],
            serde_json::json!(14),
            "用户文件未被改动"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_project_merges_vscode_settings_incrementally() {
        let tmp = std::env::temp_dir().join(format!("pengj-upd-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("common")).unwrap();
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(tpl.join("vscode").join(".vscode")).unwrap();
        write_test_file(
            tpl.join("vscode").join("layer.toml"),
            "name = \"VS Code\"\ndescription = \"x\"\ndepends = [\"common\"]\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("vscode").join(".vscode").join("settings.json"),
            r#"{
  "explorer.fileNesting.enabled": true,
  "explorer.fileNesting.patterns": { "Cargo.toml": "tpl" }
}"#,
        )
        .unwrap();

        let proj = tmp.join("proj");
        std::fs::create_dir_all(proj.join(".vscode")).unwrap();
        write_test_file(
            proj.join(".vscode").join("settings.json"),
            r#"{
  "editor.fontSize": 14,
  "explorer.fileNesting.enabled": false,
  "explorer.fileNesting.patterns": { "Cargo.toml": "user", "README.md": "keep-me" }
}"#,
        )
        .unwrap();
        write_test_file(
            proj.join(crate::manifest::MANIFEST_FILE),
            serde_json::json!({
                "tool": "pengj-templates",
                "version": "0.0.0",
                "project_name": "proj",
                "layers": ["common", "vscode"],
                "options": { "chinese_programming": true },
                "generated_at": "2026-01-01T00:00:00Z",
                "files": {},
            })
            .to_string(),
        )
        .unwrap();

        let templates = Templates::new(&tpl);
        let settings_rel = Path::new(".vscode/settings.json");
        let report = update_project(&templates, &proj).unwrap();
        assert!(
            report.updated.iter().any(|f| Path::new(f) == settings_rel),
            "模板变更应合并写入 settings.json"
        );

        let parsed: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(proj.join(".vscode").join("settings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            parsed["explorer.fileNesting.enabled"],
            serde_json::json!(true)
        );
        assert_eq!(
            parsed["explorer.fileNesting.patterns"]["Cargo.toml"],
            serde_json::json!("tpl"),
            "模板覆盖同名 key"
        );
        assert_eq!(
            parsed["explorer.fileNesting.patterns"]["README.md"],
            serde_json::json!("keep-me"),
            "用户其它 key 保留"
        );
        assert_eq!(
            parsed["editor.fontSize"],
            serde_json::json!(14),
            "用户标量保留"
        );

        let report2 = update_project(&templates, &proj).unwrap();
        assert!(!report2.updated.iter().any(|f| Path::new(f) == settings_rel));
        assert!(!report2.created.iter().any(|f| Path::new(f) == settings_rel));

        let manifest = ProjectManifest::load(&proj).unwrap();
        let disk = std::fs::read(proj.join(settings_rel)).unwrap();
        let key = manifest
            .files
            .keys()
            .find(|k| Path::new(k) == settings_rel)
            .expect("manifest 应记录 settings.json");
        assert_eq!(manifest.files[key], sha256_hex(&disk));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn gitattributes_accumulates_across_layers() {
        let tmp = std::env::temp_dir().join(format!("pengj-gitattr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let tpl = tmp.join("templates");

        let layer_a = tpl.join("layer_a");
        std::fs::create_dir_all(&layer_a).unwrap();
        write_test_file(
            layer_a.join("layer.toml"),
            "name = \"Layer A\"\ndescription = \"A\"\ndepends = []\n",
        )
        .unwrap();
        write_test_file(layer_a.join(".gitattributes"), "* text=auto eol=lf\n").unwrap();

        let layer_b = tpl.join("layer_b");
        std::fs::create_dir_all(&layer_b).unwrap();
        write_test_file(
            layer_b.join("layer.toml"),
            "name = \"Layer B\"\ndescription = \"B\"\ndepends = [\"layer_a\"]\n",
        )
        .unwrap();
        write_test_file(
            layer_b.join(".gitattributes"),
            "*.rs text eol=lf diff=rust\n",
        )
        .unwrap();

        let templates = Templates::new(&tpl);
        let report = generate(
            &templates,
            "demo",
            &["layer_b".to_string()],
            BTreeMap::new(),
            &tmp,
        )
        .unwrap();

        let gitattributes_path = PathBuf::from(&report.project_dir).join(".gitattributes");
        assert!(gitattributes_path.exists());
        let content = std::fs::read_to_string(&gitattributes_path).unwrap();
        assert!(content.contains("# --- layer_a 层 ---"));
        assert!(content.contains("* text=auto eol=lf"));
        assert!(content.contains("# --- layer_b 层 ---"));
        assert!(content.contains("*.rs text eol=lf diff=rust"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn replace_managed_block_injects_into_legacy_file() {
        let disk = "# Header\n\n[build]\nrustflags = [\"-C\", \"target-cpu=native\"]\n\n[alias]\nb = \"build\"\n";
        let tmpl = "<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->\n";
        let merged = crate::block::replace_managed_block(disk, tmpl);
        assert_eq!(
            merged,
            "# Header\n\n[build]\nrustflags = [\"-C\", \"target-cpu=native\"]\n\n[alias]\nb = \"build\"\n\n<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->\n"
        );

        let disk_annotated = "# Header\n\n<!-- PENGJ_TEMPLATE_START -->\nold template\n<!-- PENGJ_TEMPLATE_END -->\n\n## Custom User Rules\n- Rule 1\n";
        let tmpl2 =
            "<!-- PENGJ_TEMPLATE_START -->\nnew updated template\n<!-- PENGJ_TEMPLATE_END -->\n";
        let merged2 = crate::block::replace_managed_block(disk_annotated, tmpl2);
        assert!(merged2.starts_with("# Header\n\n"));
        assert!(merged2.contains("new updated template"));
        assert!(merged2.ends_with("\n\n## Custom User Rules\n- Rule 1\n"));
        assert!(!merged2.contains("old template"));

        let disk_hash = "# PENGJ_TEMPLATE_START\nold cfg\n# PENGJ_TEMPLATE_END\ncustom = 1\n";
        let tmpl_hash = "# PENGJ_TEMPLATE_START\nnew cfg\n# PENGJ_TEMPLATE_END\n";
        let merged_hash = crate::block::replace_managed_block(disk_hash, tmpl_hash);
        assert_eq!(
            merged_hash,
            "# PENGJ_TEMPLATE_START\nnew cfg\n# PENGJ_TEMPLATE_END\ncustom = 1\n"
        );
    }

    #[test]
    fn merge_managed_block_updates_skill_frontmatter_and_managed_block() {
        let tmp = std::env::temp_dir().join(format!("pengj-merge-skill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let skill_dir = tmp.join(".agents").join("skills").join("my-skill");
        std::fs::create_dir_all(&skill_dir).unwrap();
        let disk = "---\nname: my-skill\ndescription: old description\n---\n\n<!-- PENGJ_TEMPLATE_START -->\nold managed body\n<!-- PENGJ_TEMPLATE_END -->\n\n## Custom Section\n- custom user note\n";
        write_test_file(skill_dir.join("SKILL.md"), disk).unwrap();

        let tmpl = b"---\nname: my-skill\ndescription: new bilingual description\n---\n\n<!-- PENGJ_TEMPLATE_START -->\nnew managed body\n<!-- PENGJ_TEMPLATE_END -->\n";
        let rel = Path::new(".agents/skills/my-skill/SKILL.md");
        let result = merge_managed_block(&tmp, rel, tmpl);
        assert_eq!(result.kind, ManagedTextMergeKind::Replaced);
        let merged = String::from_utf8(result.bytes).unwrap();
        assert!(merged.contains("description: new bilingual description"));
        assert!(!merged.contains("description: old description"));
        assert!(merged.contains("new managed body"));
        assert!(!merged.contains("old managed body"));
        assert!(merged.contains("## Custom Section\n- custom user note"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn render_file_map_returns_pure_rendered_normal_files() {
        let tmp = std::env::temp_dir().join(format!("pengj-mblock-render-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();

        let mut fm = FileMap {
            normal: BTreeMap::new(),
            concat: BTreeMap::new(),
            executable: BTreeSet::new(),
        };
        fm.normal.insert(
            PathBuf::from("AGENTS.md"),
            b"<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->\n".to_vec(),
        );
        let ctx = RenderContext::new("proj", vec!["agent".to_string()], BTreeMap::new());

        write_test_file(
            proj.join("AGENTS.md"),
            "# Header\n\n<!-- PENGJ_TEMPLATE_START -->\nmanaged v1\n<!-- PENGJ_TEMPLATE_END -->\n\n## Custom\n- user content\n",
        )
        .unwrap();

        let out = render_file_map(&fm, &ctx).unwrap();
        let rendered = String::from_utf8(out[&PathBuf::from("AGENTS.md")].clone()).unwrap();
        assert_eq!(
            rendered,
            "<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->"
        );

        let empty_proj = tmp.join("empty");
        std::fs::create_dir_all(&empty_proj).unwrap();
        let out2 = render_file_map(&fm, &ctx).unwrap();
        assert_eq!(
            out2[&PathBuf::from("AGENTS.md")].as_slice(),
            b"<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_project_preserves_user_content_outside_managed_block() {
        let tmp = std::env::temp_dir().join(format!("pengj-upd-mblock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("common")).unwrap();
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(tpl.join("agent")).unwrap();
        write_test_file(
            tpl.join("agent").join("layer.toml"),
            "name = \"Agent\"\ndescription = \"x\"\ndepends = [\"common\"]\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("agent").join("AGENTS.md"),
            "# {{ project_name }} 编码规范\n\n<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->\n",
        )
        .unwrap();

        let v1_template = "# proj 编码规范\n\n<!-- PENGJ_TEMPLATE_START -->\nmanaged v1\n<!-- PENGJ_TEMPLATE_END -->\n";
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        write_test_file(
            proj.join("AGENTS.md"),
            "# proj 编码规范\n\n<!-- PENGJ_TEMPLATE_START -->\nmanaged v1\n<!-- PENGJ_TEMPLATE_END -->\n\n## 项目专属\n- 用户规则\n",
        )
        .unwrap();
        write_test_file(
            proj.join(crate::manifest::MANIFEST_FILE),
            serde_json::json!({
                "tool": "pengj-templates",
                "version": "0.0.0",
                "project_name": "proj",
                "layers": ["common", "agent"],
                "options": {},
                "generated_at": "2026-01-01T00:00:00Z",
                "files": { "AGENTS.md": sha256_hex(v1_template.as_bytes()) },
            })
            .to_string(),
        )
        .unwrap();

        let templates = Templates::new(&tpl);
        let report = update_project(&templates, &proj).unwrap();
        assert!(
            report.updated.iter().any(|f| f == "AGENTS.md"),
            "块内内容变更应更新 AGENTS.md"
        );
        assert!(report.conflicted.is_empty(), "含受管块的文件不应报冲突");

        let merged = std::fs::read_to_string(proj.join("AGENTS.md")).unwrap();
        assert!(merged.starts_with("# proj 编码规范\n\n"));
        assert!(merged.contains("managed v2"));
        assert!(merged.ends_with("\n\n## 项目专属\n- 用户规则\n"));
        assert!(!merged.contains("managed v1"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_restores_missing_managed_file_even_when_template_unchanged() {
        let tmp = std::env::temp_dir().join(format!("pengj-upd-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("common")).unwrap();
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"
description = \"x\"
",
        )
        .unwrap();
        write_test_file(
            tpl.join("common").join("README.md"),
            "hello
",
        )
        .unwrap();

        let templates = Templates::new(&tpl);
        generate(
            &templates,
            "proj",
            &["common".to_string()],
            BTreeMap::new(),
            &tmp,
        )
        .unwrap();

        let proj = tmp.join("proj");
        let target = proj.join("README.md");
        assert!(target.is_file());
        std::fs::remove_file(&target).unwrap();

        let report = update_project(&templates, &proj).unwrap();
        assert_eq!(
            report.created,
            vec!["README.md".to_string()],
            "模板未变但文件被删时，update 应把它补回来而不是报未变"
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "hello");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_project_injects_managed_block_into_legacy_file() {
        let tmp = std::env::temp_dir().join(format!("pengj-upd-legacy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("common")).unwrap();
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(tpl.join("agent")).unwrap();
        write_test_file(
            tpl.join("agent").join("layer.toml"),
            "name = \"Agent\"\ndescription = \"x\"\ndepends = [\"common\"]\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("agent").join("AGENTS.md"),
            "# {{ project_name }} 编码规范\n\n<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->\n",
        )
        .unwrap();

        let v1_template = "# proj 编码规范\n\n<!-- PENGJ_TEMPLATE_START -->\nmanaged v1\n<!-- PENGJ_TEMPLATE_END -->\n";
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        write_test_file(
            proj.join("AGENTS.md"),
            "# proj 编码规范\n\n## 项目专属\n- 用户规则\n",
        )
        .unwrap();
        write_test_file(
            proj.join(crate::manifest::MANIFEST_FILE),
            serde_json::json!({
                "tool": "pengj-templates",
                "version": "0.0.0",
                "project_name": "proj",
                "layers": ["common", "agent"],
                "options": {},
                "generated_at": "2026-01-01T00:00:00Z",
                "files": { "AGENTS.md": sha256_hex(v1_template.as_bytes()) },
            })
            .to_string(),
        )
        .unwrap();

        let templates = Templates::new(&tpl);
        let report = update_project(&templates, &proj).unwrap();

        assert!(
            report.updated.iter().any(|f| f == "AGENTS.md"),
            "legacy 文件应注入受管块并更新"
        );
        assert!(report.conflicted.is_empty(), "含受管块的文件不应报冲突");

        let merged = std::fs::read_to_string(proj.join("AGENTS.md")).unwrap();
        assert!(merged.starts_with(
            "<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->\n\n# proj 编码规范"
        ));
        assert!(merged.contains("## 项目专属\n- 用户规则"));
        assert!(!merged.contains("managed v1"));

        let manifest = ProjectManifest::load(&proj).unwrap();
        assert_eq!(
            manifest.files["AGENTS.md"],
            sha256_hex(merged.as_bytes()),
            "manifest 应记录合并后文件哈希"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_project_injects_block_when_manifest_records_merged_hash() {
        let tmp =
            std::env::temp_dir().join(format!("pengj-upd-legacy-hash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("common")).unwrap();
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(tpl.join("agent")).unwrap();
        write_test_file(
            tpl.join("agent").join("layer.toml"),
            "name = \"Agent\"\ndescription = \"x\"\ndepends = [\"common\"]\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("agent").join("AGENTS.md"),
            "# {{ project_name }} 编码规范\n\n<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->\n",
        )
        .unwrap();

        let disk = "# proj 编码规范\n\n## 项目专属\n- 用户规则\n";
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        write_test_file(proj.join("AGENTS.md"), disk).unwrap();

        let templates = Templates::new(&tpl);
        let merged = crate::block::replace_managed_block(
            disk,
            "<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->\n",
        );
        write_test_file(
            proj.join(crate::manifest::MANIFEST_FILE),
            serde_json::json!({
                "tool": "pengj-templates",
                "version": "0.0.0",
                "project_name": "proj",
                "layers": ["common", "agent"],
                "options": {},
                "generated_at": "2026-01-01T00:00:00Z",
                "files": { "AGENTS.md": sha256_hex(merged.as_bytes()) },
            })
            .to_string(),
        )
        .unwrap();

        let report = update_project(&templates, &proj).unwrap();
        assert!(
            report.updated.iter().any(|f| f == "AGENTS.md"),
            "磁盘无标记时即使 manifest 哈希已匹配也应注入受管块"
        );
        assert!(report.conflicted.is_empty(), "含受管块的文件不应报冲突");

        let now = std::fs::read_to_string(proj.join("AGENTS.md")).unwrap();
        assert!(now.starts_with(
            "<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->\n\n# proj 编码规范"
        ));
        assert!(now.contains("## 项目专属\n- 用户规则"));
        assert!(now.contains("managed v2"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_project_keeps_concat_file_with_managed_block_untouched() {
        let tmp = std::env::temp_dir().join(format!("pengj-upd-concat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("common")).unwrap();
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("common").join(".gitignore"),
            "# PENGJ_TEMPLATE_START\n/node_modules\n# PENGJ_TEMPLATE_END\n",
        )
        .unwrap();

        let user_gitignore = "/target/\n/debug/\n/my-custom-ignore/\n";
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        write_test_file(proj.join(".gitignore"), user_gitignore).unwrap();

        let templates = Templates::new(&tpl);
        let ordered = templates.resolve_layers(&["common".to_string()]).unwrap();
        let ctx = RenderContext::new("proj", ordered.clone(), BTreeMap::new());
        let fm = templates
            .build_file_map(&ordered, &BTreeMap::new())
            .unwrap();
        let bytes_map = render_file_map(&fm, &ctx).unwrap();
        let concat_sha = sha256_hex(&bytes_map[&PathBuf::from(".gitignore")]);
        write_test_file(
            proj.join(crate::manifest::MANIFEST_FILE),
            serde_json::json!({
                "tool": "pengj-templates",
                "version": "0.0.0",
                "project_name": "proj",
                "layers": ["common"],
                "options": {},
                "generated_at": "2026-01-01T00:00:00Z",
                "files": { ".gitignore": concat_sha },
            })
            .to_string(),
        )
        .unwrap();

        let report = update_project(&templates, &proj).unwrap();

        let expected = "/target/\n/debug/\n/my-custom-ignore/\n\n# PENGJ_TEMPLATE_START\n# --- common 层 ---\n\n/node_modules\n# PENGJ_TEMPLATE_END\n";
        assert_eq!(
            std::fs::read_to_string(proj.join(".gitignore")).unwrap(),
            expected
        );
        assert!(report.updated.iter().any(|f| f == ".gitignore"));
        assert!(report.conflicted.is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn adopt_project_injects_managed_block_into_legacy_file() {
        let tmp = std::env::temp_dir().join(format!("pengj-adopt-mblock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("common")).unwrap();
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(tpl.join("agent")).unwrap();
        write_test_file(
            tpl.join("agent").join("layer.toml"),
            "name = \"Agent\"\ndescription = \"x\"\ndepends = [\"common\"]\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("agent").join("AGENTS.md"),
            "<!-- PENGJ_TEMPLATE_START -->\nmanaged v1\n<!-- PENGJ_TEMPLATE_END -->\n",
        )
        .unwrap();

        let proj = tmp.join("legacy-app");
        std::fs::create_dir_all(&proj).unwrap();
        write_test_file(
            proj.join("AGENTS.md"),
            "# 项目规范\n\n## 用户自定义规则\n- 规则 A\n- 规则 B\n",
        )
        .unwrap();

        let templates = Templates::new(&tpl);
        let report = adopt_project(
            &templates,
            &proj,
            &["common".to_string(), "agent".to_string()],
            BTreeMap::new(),
            false,
        )
        .expect("adopt should succeed");

        assert!(report.adopted.iter().any(|f| f == "AGENTS.md"));

        let disk = std::fs::read_to_string(proj.join("AGENTS.md")).unwrap();
        assert!(disk.starts_with(
            "<!-- PENGJ_TEMPLATE_START -->\nmanaged v1\n<!-- PENGJ_TEMPLATE_END -->\n\n# 项目规范"
        ));
        assert!(disk.contains("## 用户自定义规则\n- 规则 A\n- 规则 B"));

        let manifest = ProjectManifest::load(&proj).unwrap();
        assert_eq!(
            manifest.files["AGENTS.md"],
            sha256_hex(disk.as_bytes()),
            "manifest 应记录合并后文件哈希"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn adopt_project_initializes_manifest_for_existing_directory() {
        let tmp = std::env::temp_dir().join(format!("pengj-adopt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        let common = tpl.join("common");
        std::fs::create_dir_all(&common).unwrap();
        write_test_file(
            common.join("layer.toml"),
            "name = \"Common\"\ndescription = \"Common\"\n",
        )
        .unwrap();
        write_test_file(common.join(".gitignore"), "target/\n").unwrap();

        let existing_project = tmp.join("my-existing-app");
        std::fs::create_dir_all(&existing_project).unwrap();
        write_test_file(existing_project.join("README.md"), "# Existing").unwrap();
        write_test_file(
            existing_project.join(".gitignore"),
            "target/\nlocal_custom/\n",
        )
        .unwrap();

        let templates = Templates::new(&tpl);
        let report = adopt_project(
            &templates,
            &existing_project,
            &["common".to_string()],
            BTreeMap::new(),
            false,
        )
        .expect("adopt should succeed");

        assert_eq!(report.project_name, "my-existing-app");
        assert!(
            existing_project
                .join(".pengj-templates/manifest.json")
                .exists()
        );
        let manifest = ProjectManifest::load(&existing_project).unwrap();
        assert_eq!(manifest.layers, vec!["common".to_string()]);
        assert!(manifest.files.contains_key(".gitignore"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn adopt_takes_over_legacy_custom_skill_with_transition_zone() {
        let tmp = std::env::temp_dir().join(format!("pengj-adopt-skill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("common")).unwrap();
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(tpl.join("agent")).unwrap();
        write_test_file(
            tpl.join("agent").join("layer.toml"),
            "name = \"Agent\"\ndescription = \"x\"\ndepends = [\"common\"]\n",
        )
        .unwrap();
        let tpl_skill = tpl
            .join("agent")
            .join(".agents")
            .join("skills")
            .join("commit");
        std::fs::create_dir_all(&tpl_skill).unwrap();
        write_test_file(
            tpl_skill.join("SKILL.md"),
            "---\nname: commit\ndescription: x\n---\n\n<!-- PENGJ_TEMPLATE_START -->\n模板流程 v1\n<!-- PENGJ_TEMPLATE_END -->\n",
        )
        .unwrap();

        let proj = tmp.join("legacy-app");
        let user_skill = proj.join(".agents").join("skills").join("commit");
        std::fs::create_dir_all(&user_skill).unwrap();
        let user_content =
            "---\nname: commit\ndescription: 我自己的提交规范\n---\n\n# 我的流程\n- 领域三问\n";
        write_test_file(user_skill.join("SKILL.md"), user_content).unwrap();

        let templates = Templates::new(&tpl);
        let report = adopt_project(
            &templates,
            &proj,
            &["common".to_string(), "agent".to_string()],
            BTreeMap::new(),
            false,
        )
        .expect("adopt should succeed");

        let merged_text = std::fs::read_to_string(user_skill.join("SKILL.md")).unwrap();
        assert!(
            merged_text.starts_with("---\nname: commit\ndescription: x\n---"),
            "应以模板 frontmatter 开头，实际:\n{merged_text}"
        );
        assert!(
            !merged_text.contains("description: 我自己的提交规范"),
            "用户 frontmatter 应被模板覆盖丢弃"
        );
        assert_eq!(
            merged_text.matches("name: commit").count(),
            1,
            "全文只应有模板的 frontmatter"
        );
        let block_start = merged_text
            .find("PENGJ_TEMPLATE_START")
            .expect("应注入模板框架");
        assert!(merged_text.contains("模板流程 v1"));
        assert!(
            merged_text.contains("纳管过渡区") && merged_text.contains("# 我的流程"),
            "原全文应整体下移到过渡区下方"
        );
        assert!(
            block_start > merged_text.find("---\nname: commit").unwrap(),
            "框架应在 frontmatter 之后"
        );
        let manifest = ProjectManifest::load(&proj).unwrap();
        assert!(
            manifest
                .files
                .keys()
                .any(|k| k.replace('\\', "/").contains("commit/SKILL.md")),
            "接管后应入托管清单"
        );
        assert!(
            report
                .needs_review
                .iter()
                .any(|s| s.contains("SKILL.md") && s.contains("双流程")),
            "应报双流程复核提示，实际: {:?}",
            report.needs_review
        );

        let upd = update_project(&templates, &proj).expect("update should succeed");
        assert!(
            !upd.conflicted.iter().any(|c| c.path.contains("SKILL.md")),
            "接管后不应再报冲突，实际: {:?}",
            upd.conflicted
        );
        let again = update_project(&templates, &proj).unwrap();
        assert!(!again.updated.iter().any(|f| f.contains("SKILL.md")));
        assert_eq!(
            std::fs::read_to_string(user_skill.join("SKILL.md")).unwrap(),
            merged_text,
            "二次 update 不应改动文件"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn adopt_still_replaces_managed_block_in_existing_skill() {
        let tmp = std::env::temp_dir().join(format!("pengj-adopt-skill2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("common")).unwrap();
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(tpl.join("agent")).unwrap();
        write_test_file(
            tpl.join("agent").join("layer.toml"),
            "name = \"Agent\"\ndescription = \"x\"\ndepends = [\"common\"]\n",
        )
        .unwrap();
        let tpl_skill = tpl
            .join("agent")
            .join(".agents")
            .join("skills")
            .join("caveman");
        std::fs::create_dir_all(&tpl_skill).unwrap();
        write_test_file(
            tpl_skill.join("SKILL.md"),
            "---\nname: caveman\ndescription: x\n---\n\n<!-- PENGJ_TEMPLATE_START -->\n模板 v1\n<!-- PENGJ_TEMPLATE_END -->\n",
        )
        .unwrap();

        let proj = tmp.join("legacy-app");
        let user_skill = proj.join(".agents").join("skills").join("caveman");
        std::fs::create_dir_all(&user_skill).unwrap();
        write_test_file(
            user_skill.join("SKILL.md"),
            "---\nname: caveman\ndescription: x\n---\n\n<!-- PENGJ_TEMPLATE_START -->\n旧版 v0\n<!-- PENGJ_TEMPLATE_END -->\n\n## 用户备注\n- 保留\n",
        )
        .unwrap();

        let templates = Templates::new(&tpl);
        let report = adopt_project(
            &templates,
            &proj,
            &["common".to_string(), "agent".to_string()],
            BTreeMap::new(),
            false,
        )
        .expect("adopt should succeed");

        let merged = std::fs::read_to_string(user_skill.join("SKILL.md")).unwrap();
        assert!(merged.contains("模板 v1"));
        assert!(!merged.contains("旧版 v0"));
        assert!(merged.contains("## 用户备注"));
        let manifest = ProjectManifest::load(&proj).unwrap();
        assert!(
            manifest
                .files
                .keys()
                .any(|k| k.replace('\\', "/").contains("caveman/SKILL.md")),
            "已托管的技能应入清单，实际: {:?}",
            manifest.files.keys().collect::<Vec<_>>()
        );
        assert!(
            !report.needs_review.iter().any(|s| s.contains("caveman")),
            "正常替换不应报未接管"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn adopt_legacy_project_full_scenario_then_update_is_idempotent() {
        let tmp = std::env::temp_dir().join(format!("pengj-adopt-chahu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("common")).unwrap();
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();

        std::fs::create_dir_all(tpl.join("gate").join(".githooks")).unwrap();
        write_test_file(
            tpl.join("gate").join("layer.toml"),
            "name = \"Gate\"\ndescription = \"x\"\ndepends = [\"common\"]\nupdate_ignore = [\".pengj-templates/gate.toml\"]\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("gate").join(".pengj-templates/gate.toml"),
            "mode = \"chinese\"\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("gate").join(".githooks").join("pre-commit"),
            "#!/bin/sh\n# gate hook: the pre-commit stage.\nexec gate hook pre-commit\n",
        )
        .unwrap();

        std::fs::create_dir_all(tpl.join("rustx").join(".cargo")).unwrap();
        write_test_file(
            tpl.join("rustx").join("layer.toml"),
            "name = \"RustX\"\ndescription = \"x\"\ndepends = [\"common\"]\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("rustx").join(".cargo").join("config.toml"),
            "# PENGJ_TEMPLATE_START\n[target.x86_64-pc-windows-msvc]\nlinker = \"rust-lld\"\n\n[target.x86_64-unknown-linux-gnu]\nlinker = \"lld\"\n# PENGJ_TEMPLATE_END\n",
        )
        .unwrap();

        std::fs::create_dir_all(tpl.join("agentdoc")).unwrap();
        write_test_file(
            tpl.join("agentdoc").join("layer.toml"),
            "name = \"AgentDoc\"\ndescription = \"x\"\ndepends = [\"common\"]\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("agentdoc").join("AGENTS.md"),
            "<!-- PENGJ_TEMPLATE_START -->\n# 模板规范 v1\n<!-- PENGJ_TEMPLATE_END -->\n",
        )
        .unwrap();

        let proj = tmp.join("legacy-app");
        std::fs::create_dir_all(proj.join(".cargo")).unwrap();
        write_test_file(
            proj.join(".cargo").join("config.toml"),
            "[target.x86_64-pc-windows-msvc]\nlinker = \"rust-lld\"\nrustflags = [\"-C\", \"target-cpu=x86-64-v3\"]\n",
        )
        .unwrap();
        let user_pkg = "{\n  \"name\": \"legacy-app\",\n  \"version\": \"0.2.0\",\n  \"private\": true,\n  \"scripts\": {\n    \"prepare\": \"lefthook install\"\n  },\n  \"devDependencies\": {\n    \"lefthook\": \"^2.1.10\"\n  }\n}\n";
        write_test_file(proj.join("package.json"), user_pkg).unwrap();
        let user_commitlint = "export default { extends: ['@commitlint/config-conventional'] };\n";
        write_test_file(proj.join("commitlint.config.js"), user_commitlint).unwrap();
        write_test_file(proj.join("AGENTS.md"), "# 项目自有规范\n- 规则 A\n").unwrap();

        let templates = Templates::new(&tpl);
        let layers = [
            "common".to_string(),
            "gate".to_string(),
            "rustx".to_string(),
            "agentdoc".to_string(),
        ];
        let report = adopt_project(&templates, &proj, &layers, BTreeMap::new(), false)
            .expect("adopt should succeed");

        assert!(
            report
                .created
                .iter()
                .any(|f| f.replace('\\', "/") == ".pengj-templates/gate.toml")
        );
        assert!(
            report
                .created
                .iter()
                .any(|f| f.replace('\\', "/") == ".githooks/pre-commit"),
            "钩子脚本应被创建，实际: {:?}",
            report.created
        );

        assert_eq!(
            std::fs::read_to_string(proj.join("package.json")).unwrap(),
            user_pkg,
            "package.json 已不由模板管理，必须原样保留"
        );
        assert_eq!(
            std::fs::read_to_string(proj.join("commitlint.config.js")).unwrap(),
            user_commitlint,
            "commitlint.config.js 已不由模板管理，必须原样保留"
        );

        let cfg_text = std::fs::read_to_string(proj.join(".cargo").join("config.toml")).unwrap();
        let cfg: toml::Value = toml::from_str(&cfg_text).expect("合并结果必须是合法 TOML");
        assert_eq!(
            cfg["target"]["x86_64-pc-windows-msvc"]["linker"].as_str(),
            Some("rust-lld")
        );
        assert_eq!(
            cfg["target"]["x86_64-pc-windows-msvc"]["rustflags"]
                .as_array()
                .map(|a| a.len()),
            Some(2),
            "用户 rustflags 必须原样保留"
        );
        assert_eq!(
            cfg["target"]["x86_64-unknown-linux-gnu"]["linker"].as_str(),
            Some("lld")
        );
        assert_eq!(
            cfg_text.matches("[target.x86_64-pc-windows-msvc]").count(),
            1,
            "windows 表不得重复定义"
        );
        assert!(
            report
                .needs_review
                .iter()
                .any(|f| f.replace('\\', "/").starts_with(".cargo/config.toml")),
            "TOML 首次接入应标记复核，实际: {:?}",
            report.needs_review
        );

        let agents = std::fs::read_to_string(proj.join("AGENTS.md")).unwrap();
        assert!(agents.starts_with("<!-- PENGJ_TEMPLATE_START -->"));
        assert!(agents.contains("# 项目自有规范"));
        assert!(
            report
                .needs_review
                .iter()
                .any(|f| f.starts_with("AGENTS.md")),
            "置顶插入 legacy 文件应标记复核，实际: {:?}",
            report.needs_review
        );

        let upd = update_project(&templates, &proj).expect("update should succeed");
        assert!(upd.updated.is_empty(), "不应再有更新: {:?}", upd.updated);
        assert!(upd.created.is_empty());
        assert!(
            upd.conflicted.is_empty(),
            "不应有冲突: {:?}",
            upd.conflicted
        );
        assert!(upd.needs_review.is_empty());
        assert_eq!(
            std::fs::read_to_string(proj.join(".cargo").join("config.toml")).unwrap(),
            cfg_text
        );
        assert_eq!(
            std::fs::read_to_string(proj.join("package.json")).unwrap(),
            user_pkg,
            "update 也不得动已不归模板管理的 package.json"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_creates_missing_update_ignore_file_and_then_leaves_it_alone() {
        let tmp = std::env::temp_dir().join(format!("pengj-ignore-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("gate")).unwrap();
        write_test_file(
            tpl.join("gate").join("layer.toml"),
            "name = \"Gate\"\ndescription = \"x\"\nupdate_ignore = [\".pengj-templates/gate.toml\"]\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("gate").join(".pengj-templates/gate.toml"),
            "mode = \"chinese\"\n",
        )
        .unwrap();

        let proj = tmp.join("app");
        std::fs::create_dir_all(&proj).unwrap();
        ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: "0.0.0".to_string(),
            project_name: "app".to_string(),
            archetype: None,
            visibility: None,
            layers: vec!["gate".to_string()],
            options: BTreeMap::new(),
            generated_at: "2026-01-01T00:00:00Z".to_string(),
            files: BTreeMap::new(),
        }
        .save(&proj)
        .unwrap();

        let templates = Templates::new(&tpl);
        let upd = update_project(&templates, &proj).expect("update should succeed");
        assert!(
            upd.created
                .iter()
                .any(|f| f.replace('\\', "/") == ".pengj-templates/gate.toml"),
            "缺失的门禁配置必须补写，实际: {:?}",
            upd.created
        );
        assert_eq!(
            std::fs::read_to_string(proj.join(".pengj-templates/gate.toml"))
                .unwrap()
                .trim(),
            "mode = \"chinese\""
        );
        assert!(
            ProjectManifest::load(&proj)
                .unwrap()
                .files
                .keys()
                .any(|k| k.replace('\\', "/") == ".pengj-templates/gate.toml"),
            "补写后的门禁配置应进入托管账本"
        );

        write_test_file(
            proj.join(".pengj-templates/gate.toml"),
            "mode = \"english\"\n",
        )
        .unwrap();
        let upd = update_project(&templates, &proj).expect("second update should succeed");
        assert!(upd.updated.is_empty(), "不应再有更新: {:?}", upd.updated);
        assert!(upd.created.is_empty());
        assert_eq!(
            std::fs::read_to_string(proj.join(".pengj-templates/gate.toml"))
                .unwrap()
                .trim(),
            "mode = \"english\"",
            "归用户所有的配置不得被覆盖"
        );
        assert!(
            ProjectManifest::load(&proj)
                .unwrap()
                .files
                .keys()
                .any(|k| k.replace('\\', "/") == ".pengj-templates/gate.toml"),
            "归用户所有的文件不得从托管账本消失"
        );

        let mut healed = ProjectManifest::load(&proj).unwrap();
        healed
            .files
            .retain(|k, _| k.replace('\\', "/") != ".pengj-templates/gate.toml");
        healed.save(&proj).unwrap();
        let upd = update_project(&templates, &proj).expect("third update should succeed");
        assert!(upd.updated.is_empty() && upd.created.is_empty());
        assert!(
            ProjectManifest::load(&proj)
                .unwrap()
                .files
                .keys()
                .any(|k| k.replace('\\', "/") == ".pengj-templates/gate.toml"),
            "账本缺失时必须按磁盘内容补登"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_refreshes_managed_doc_block_of_update_ignore_file() {
        let tmp =
            std::env::temp_dir().join(format!("pengj-ignore-docblock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("gate")).unwrap();
        write_test_file(
            tpl.join("gate").join("layer.toml"),
            "name = \"Gate\"\ndescription = \"x\"\nupdate_ignore = [\".pengj-templates/gate.toml\"]\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("gate").join(".pengj-templates/gate.toml"),
            "# PENGJ_TEMPLATE_START\n# 新版说明：空列表 = 拒绝所有 scope\n# PENGJ_TEMPLATE_END\n\ncommit.scopes = [\"*\"]\n",
        )
        .unwrap();

        let proj = tmp.join("app");
        std::fs::create_dir_all(&proj).unwrap();
        write_test_file(
            proj.join(".pengj-templates/gate.toml"),
            "# PENGJ_TEMPLATE_START\n# 旧版说明：空列表 = 放行所有 scope\n# PENGJ_TEMPLATE_END\n\ncommit.scopes = [\"vulkan\", \"common\"]\n",
        )
        .unwrap();
        ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: "0.0.0".to_string(),
            project_name: "app".to_string(),
            archetype: None,
            visibility: None,
            layers: vec!["gate".to_string()],
            options: BTreeMap::new(),
            generated_at: "2026-01-01T00:00:00Z".to_string(),
            files: BTreeMap::new(),
        }
        .save(&proj)
        .unwrap();

        let templates = Templates::new(&tpl);
        let upd = update_project(&templates, &proj).expect("update should succeed");
        let text = std::fs::read_to_string(proj.join(".pengj-templates/gate.toml")).unwrap();

        assert!(text.contains("新版说明"), "说明块必须被刷新: {text}");
        assert!(!text.contains("旧版说明"), "旧说明必须消失: {text}");
        assert!(
            text.contains("commit.scopes = [\"vulkan\", \"common\"]"),
            "配置值归用户，不得被模板默认值覆盖: {text}"
        );
        assert_eq!(
            upd.docs_synced
                .iter()
                .map(|p| p.replace('\\', "/"))
                .collect::<Vec<_>>(),
            vec![".pengj-templates/gate.toml".to_string()]
        );
        assert!(
            upd.updated.is_empty(),
            "说明块刷新不应混进普通文件更新: {:?}",
            upd.updated
        );
        assert!(
            upd.needs_review.is_empty(),
            "已有块时是原位替换，不该要求人工复核: {:?}",
            upd.needs_review
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_injects_doc_block_into_legacy_ignored_file() {
        let tmp = std::env::temp_dir().join(format!("pengj-ignore-inject-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("gate")).unwrap();
        write_test_file(
            tpl.join("gate").join("layer.toml"),
            "name = \"Gate\"\ndescription = \"x\"\nupdate_ignore = [\".pengj-templates/gate.toml\"]\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("gate").join(".pengj-templates/gate.toml"),
            "# PENGJ_TEMPLATE_START\n# 新版说明\n# PENGJ_TEMPLATE_END\n\ncommit.scopes = [\"*\"]\n",
        )
        .unwrap();

        let proj = tmp.join("app");
        std::fs::create_dir_all(&proj).unwrap();
        let legacy = "# 旧版说明（无受管块）\nmode = \"chinese\"\ncommit.scopes = [\"rdd\"]\n";
        write_test_file(proj.join(".pengj-templates/gate.toml"), legacy).unwrap();
        ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: "0.0.0".to_string(),
            project_name: "app".to_string(),
            archetype: None,
            visibility: None,
            layers: vec!["gate".to_string()],
            options: BTreeMap::new(),
            generated_at: "2026-01-01T00:00:00Z".to_string(),
            files: BTreeMap::new(),
        }
        .save(&proj)
        .unwrap();

        let templates = Templates::new(&tpl);
        let upd = update_project(&templates, &proj).expect("update should succeed");
        let text = std::fs::read_to_string(proj.join(".pengj-templates/gate.toml")).unwrap();

        assert!(
            text.starts_with("# PENGJ_TEMPLATE_START"),
            "说明块必须置顶插入而不是追加到文件末尾: {text}"
        );
        assert!(text.contains("# 新版说明"));
        assert!(
            text.trim_end().ends_with("commit.scopes = [\"rdd\"]"),
            "legacy 的配置值必须原样保留在文件末尾: {text}"
        );
        assert!(
            upd.needs_review.iter().any(|m| m.contains("人工合并")),
            "插入后必须提示清理残留旧说明: {:?}",
            upd.needs_review
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_reports_migrations_and_bumps_manifest_version() {
        let tmp = std::env::temp_dir().join(format!("pengj-migrations-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("common")).unwrap();
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();
        write_test_file(tpl.join("common").join("README.md"), "common\n").unwrap();

        let proj = tmp.join("app");
        std::fs::create_dir_all(&proj).unwrap();
        ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: "0.66.0".to_string(),
            project_name: "app".to_string(),
            archetype: None,
            visibility: None,
            layers: vec!["common".to_string()],
            options: BTreeMap::new(),
            generated_at: "2026-01-01T00:00:00Z".to_string(),
            files: BTreeMap::new(),
        }
        .save(&proj)
        .unwrap();

        let templates = Templates::new(&tpl);
        let upd = update_project(&templates, &proj).expect("update should succeed");
        assert!(
            upd.migrations.iter().any(|m| m.version == "0.67.0"),
            "从 0.66.0 更新必须提示 0.67.0 的破坏性变更: {:?}",
            upd.migrations
        );
        assert_eq!(
            ProjectManifest::load(&proj).unwrap().version,
            crate::migrations::current_version(),
            "update 成功后 manifest 版本要跟到当前，否则同一条提示每次都会重播"
        );

        let again = update_project(&templates, &proj).expect("second update should succeed");
        assert!(
            again.migrations.is_empty(),
            "同一版本区间只报一次: {:?}",
            again.migrations
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn legacy_lefthook_layer_maps_to_gate() {
        let tmp = std::env::temp_dir().join(format!("pengj-legacy-layer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("gate")).unwrap();
        write_test_file(
            tpl.join("gate").join("layer.toml"),
            "name = \"Gate\"\ndescription = \"x\"\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("gate").join(".pengj-templates/gate.toml"),
            "mode = \"english\"\n",
        )
        .unwrap();

        let templates = Templates::new(&tpl);

        let ordered = templates
            .resolve_layers(&["lefthook".to_string()])
            .expect("lefthook 应映射到 gate");
        assert_eq!(ordered, vec!["gate".to_string()]);

        let proj = tmp.join("legacy");
        std::fs::create_dir_all(&proj).unwrap();
        let manifest = ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: "0.0.0".to_string(),
            project_name: "legacy".to_string(),
            archetype: None,
            visibility: None,
            layers: vec!["lefthook".to_string()],
            options: BTreeMap::new(),
            generated_at: "2026-01-01T00:00:00Z".to_string(),
            files: BTreeMap::new(),
        };
        manifest.save(&proj).unwrap();

        let upd = update_project(&templates, &proj).expect("update 应成功");
        assert!(
            upd.created
                .iter()
                .any(|f| f.replace('\\', "/") == ".pengj-templates/gate.toml"),
            "门禁配置应被补齐，实际: {:?}",
            upd.created
        );
        let after = ProjectManifest::load(&proj).unwrap();
        assert_eq!(after.layers, vec!["gate".to_string()], "层名应迁移到 gate");
        assert!(
            proj.join(".pengj-templates/gate.toml").is_file(),
            "门禁配置应落盘"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn generate_keeps_executable_bit_for_hook_scripts() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = std::env::temp_dir().join(format!("pengj-exec-bit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("gate").join(".githooks")).unwrap();
        write_test_file(
            tpl.join("gate").join("layer.toml"),
            "name = \"Gate\"\ndescription = \"x\"\n",
        )
        .unwrap();
        let hook = tpl.join("gate").join(".githooks").join("pre-commit");
        write_test_file(&hook, "#!/bin/sh\n# gate hook: the pre-commit stage.\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();

        let templates = Templates::new(&tpl);
        let out_dir = tmp.join("out");
        std::fs::create_dir_all(&out_dir).unwrap();
        generate(
            &templates,
            "demo",
            &["gate".to_string()],
            BTreeMap::new(),
            &out_dir,
        )
        .unwrap();

        let generated = out_dir.join("demo").join(".githooks").join("pre-commit");
        let mode = std::fs::metadata(&generated).unwrap().permissions().mode();
        assert!(
            mode & 0o111 != 0,
            "生成的钩子脚本必须可执行，实际模式: {mode:o}"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn adopt_merges_settings_into_workspace_file_instead_of_creating_settings() {
        let tmp = std::env::temp_dir().join(format!("pengj-adopt-ws-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(tpl.join("common")).unwrap();
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();
        std::fs::create_dir_all(tpl.join("vscode").join(".vscode")).unwrap();
        write_test_file(
            tpl.join("vscode").join("layer.toml"),
            "name = \"VS Code\"\ndescription = \"x\"\ndepends = [\"common\"]\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("vscode").join(".vscode").join("settings.json"),
            r#"{
  "explorer.fileNesting.enabled": true,
  "explorer.fileNesting.patterns": { "Cargo.toml": "tpl" }
}"#,
        )
        .unwrap();

        let proj = tmp.join("legacy-ws-app");
        std::fs::create_dir_all(&proj).unwrap();
        write_test_file(
            proj.join("my.code-workspace"),
            r#"{
  "folders": [{ "path": "." }],
  "settings": {
    "editor.fontSize": 14,
    "explorer.fileNesting.patterns": { "README.md": "keep-me" }
  }
}"#,
        )
        .unwrap();

        let templates = Templates::new(&tpl);
        let report = adopt_project(
            &templates,
            &proj,
            &["common".to_string(), "vscode".to_string()],
            BTreeMap::new(),
            false,
        )
        .expect("adopt should succeed");

        assert!(
            !proj.join(".vscode").join("settings.json").exists(),
            "有工作区文件时不得新建 .vscode/settings.json"
        );
        assert!(
            report
                .needs_review
                .iter()
                .any(|s| s.contains("code-workspace")),
            "并入工作区文件应标记复核，实际: {:?}",
            report.needs_review
        );
        let ws: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(proj.join("my.code-workspace")).unwrap())
                .unwrap();
        assert_eq!(
            ws["settings"]["editor.fontSize"],
            serde_json::json!(14),
            "用户标量保留"
        );
        assert_eq!(
            ws["settings"]["explorer.fileNesting.enabled"],
            serde_json::json!(true)
        );
        assert_eq!(
            ws["settings"]["explorer.fileNesting.patterns"]["Cargo.toml"],
            serde_json::json!("tpl")
        );
        assert_eq!(
            ws["settings"]["explorer.fileNesting.patterns"]["README.md"],
            serde_json::json!("keep-me"),
            "用户 patterns 其它 key 保留"
        );

        let upd = update_project(&templates, &proj).expect("update should succeed");
        assert!(!upd.created.iter().any(|f| f.contains("settings.json")));
        assert!(!proj.join(".vscode").join("settings.json").exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn generate_and_update_populates_default_skills_when_missing() {
        let tmp = std::env::temp_dir().join(format!("pengj-skills-pop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let tpl = tmp.join("templates");
        std::fs::create_dir_all(
            tpl.join("agent")
                .join(".agents")
                .join("skills")
                .join("commit"),
        )
        .unwrap();
        write_test_file(
            tpl.join("agent").join("layer.toml"),
            "name = \"Agent\"\ndescription = \"x\"\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("agent")
                .join(".agents")
                .join("skills")
                .join("commit")
                .join("SKILL.md"),
            "---\nname: commit\ndescription: 提交技能\n---\n# Commit\n",
        )
        .unwrap();
        write_test_file(
            tpl.join("agent").join("AGENTS.md"),
            "<!-- PENGJ_TEMPLATE_START -->\n{% if options[\"skills\"] is defined %}{% for s in options[\"skills\"] %}- {{ s }}\n{% endfor %}{% endif %}<!-- PENGJ_TEMPLATE_END -->\n",
        )
        .unwrap();

        let templates = Templates::new(&tpl);
        let out_dir = tmp.join("out");
        std::fs::create_dir_all(&out_dir).unwrap();

        let report = generate(
            &templates,
            "demo",
            &["agent".to_string()],
            BTreeMap::new(),
            &out_dir,
        )
        .unwrap();
        assert!(report.files.iter().any(|f| f.contains("commit")));

        let manifest = ProjectManifest::load(&out_dir.join("demo")).unwrap();
        assert_eq!(manifest.options["skills"], serde_json::json!(["commit"]));

        let upd_report = update_project(&templates, &out_dir.join("demo")).unwrap();
        assert_eq!(
            upd_report.unchanged + upd_report.updated.len(),
            manifest.files.len()
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn commit_and_push_option_renders_task_conclusion_rule() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp = std::env::temp_dir().join(format!("pengj-cap-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut opts = BTreeMap::new();
        opts.insert("commit_and_push".to_string(), serde_json::json!(true));
        opts.insert("skill_lang".to_string(), serde_json::json!("zh"));
        let report = generate(&templates, "zh_proj", &["agent".to_string()], opts, &tmp).unwrap();
        assert!(report.files.iter().any(|f| f.ends_with("SKILL.md")));
        let zh_md = std::fs::read_to_string(
            tmp.join("zh_proj")
                .join(".agents")
                .join("skills")
                .join("git-workflow")
                .join("SKILL.md"),
        )
        .unwrap();
        assert!(zh_md.contains("回复前提交门禁"));
        assert!(zh_md.contains("规划模式（`/plan` / `/boost`）特别约束"));
        assert!(zh_md.contains("**自己**的改动必须已提交并推送"));
        assert!(zh_md.contains("只提交自己的部分，刻意不推送"));
        assert!(zh_md.contains("跨仓改动"));
        assert!(zh_md.contains("禁止征询"));
        assert!(zh_md.contains("脏工作区"));

        let mut opts_en = BTreeMap::new();
        opts_en.insert("commit_and_push".to_string(), serde_json::json!(true));
        opts_en.insert("skill_lang".to_string(), serde_json::json!("en"));
        generate(&templates, "en_proj", &["agent".to_string()], opts_en, &tmp).unwrap();
        let en_md = std::fs::read_to_string(
            tmp.join("en_proj")
                .join(".agents")
                .join("skills")
                .join("git-workflow")
                .join("SKILL.md"),
        )
        .unwrap();
        assert!(en_md.contains("Pre-Response Commit Gate (Mandatory Barrier — No Accumulation)"));
        assert!(en_md.contains("Planning Modes (`/plan` / `/boost`) Enforcement"));
        assert!(en_md.contains("Cross-Repository Changes"));
        assert!(en_md.contains("No Consent Round-Trip"));
        assert!(en_md.contains("Dirty Worktree"));
        assert!(en_md.contains("all of **your own** changes must be committed and pushed"));
        assert!(en_md.contains("deliberately leave it unpushed"));

        let mut opts_off = BTreeMap::new();
        opts_off.insert("commit_and_push".to_string(), serde_json::json!(false));
        generate(
            &templates,
            "off_proj",
            &["agent".to_string()],
            opts_off,
            &tmp,
        )
        .unwrap();
        let off_md = std::fs::read_to_string(
            tmp.join("off_proj")
                .join(".agents")
                .join("skills")
                .join("git-workflow")
                .join("SKILL.md"),
        )
        .unwrap();
        assert!(!off_md.contains("回复前提交门禁"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn chinese_programming_option_renders_generalized_rules() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp = std::env::temp_dir().join(format!("pengj-cp-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut opts = BTreeMap::new();
        opts.insert("chinese_programming".to_string(), serde_json::json!(true));
        opts.insert("skill_lang".to_string(), serde_json::json!("zh"));
        let report = generate(
            &templates,
            "cp_zh",
            &["agent".to_string(), "rust".to_string()],
            opts,
            &tmp,
        )
        .unwrap();
        assert!(report.files.iter().any(|f| f == "AGENTS.md"));
        let zh_md = std::fs::read_to_string(tmp.join("cp_zh").join("AGENTS.md")).unwrap();
        assert!(zh_md.contains("### 中文编程规范"));
        assert!(zh_md.contains("### Rust 中文编程特定规范"));
        assert!(zh_md.contains("英文锚点 + 中文角色"));
        assert!(zh_md.contains("禁止英文黑话直译"));
        assert!(zh_md.contains("derive_more"));
        let rust_cargo = std::fs::read_to_string(tmp.join("cp_zh").join("Cargo.toml")).unwrap();
        assert!(rust_cargo.contains("non_ascii_idents = \"allow\""));
        assert!(rust_cargo.contains("non_snake_case = \"allow\""));
        assert!(rust_cargo.contains("non_camel_case_types = \"allow\""));
        assert!(rust_cargo.contains("non_upper_case_globals = \"allow\""));

        let mut opts_ws = BTreeMap::new();
        opts_ws.insert("chinese_programming".to_string(), serde_json::json!(true));
        opts_ws.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(
            &templates,
            "cp_ws",
            &["agent".to_string(), "rust-workspace".to_string()],
            opts_ws,
            &tmp,
        )
        .unwrap();
        let ws_cargo = std::fs::read_to_string(tmp.join("cp_ws").join("Cargo.toml")).unwrap();
        assert!(ws_cargo.contains("[workspace.lints.rust]"));
        assert!(ws_cargo.contains("non_ascii_idents = \"allow\""));
        assert!(ws_cargo.contains("non_snake_case = \"allow\""));
        assert!(ws_cargo.contains("non_camel_case_types = \"allow\""));
        assert!(ws_cargo.contains("non_upper_case_globals = \"allow\""));
        let ws_tc = std::fs::read_to_string(tmp.join("cp_ws").join("rust-toolchain.toml")).unwrap();
        assert!(ws_tc.contains("profile = \"minimal\""));

        let mut opts_en = BTreeMap::new();
        opts_en.insert("chinese_programming".to_string(), serde_json::json!(true));
        opts_en.insert("skill_lang".to_string(), serde_json::json!("en"));
        generate(
            &templates,
            "cp_en",
            &["agent".to_string(), "rust".to_string()],
            opts_en,
            &tmp,
        )
        .unwrap();
        let en_md = std::fs::read_to_string(tmp.join("cp_en").join("AGENTS.md")).unwrap();
        assert!(en_md.contains("### Chinese programming conventions"));
        assert!(en_md.contains("### Rust Chinese-programming specifics"));
        assert!(en_md.contains("English anchor + Chinese role"));
        assert!(en_md.contains("No literal jargon translation"));

        let mut opts_non_rust = BTreeMap::new();
        opts_non_rust.insert("chinese_programming".to_string(), serde_json::json!(true));
        opts_non_rust.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(
            &templates,
            "cp_agent_only",
            &["agent".to_string()],
            opts_non_rust,
            &tmp,
        )
        .unwrap();
        let agent_only_md =
            std::fs::read_to_string(tmp.join("cp_agent_only").join("AGENTS.md")).unwrap();
        assert!(agent_only_md.contains("### 中文编程规范"));
        assert!(!agent_only_md.contains("Rust"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rust_style_anchors_render_for_rust_layers_only() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp =
            std::env::temp_dir().join(format!("pengj-rust-anchors-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut opts_zh = BTreeMap::new();
        opts_zh.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(
            &templates,
            "rs_zh",
            &["agent".to_string(), "rust".to_string()],
            opts_zh,
            &tmp,
        )
        .unwrap();
        let zh_agents = std::fs::read_to_string(tmp.join("rs_zh").join("AGENTS.md")).unwrap();
        let zh_cr = std::fs::read_to_string(
            tmp.join("rs_zh")
                .join(".agents/skills/code-review/SKILL.md"),
        )
        .unwrap();
        assert!(zh_agents.contains("clippy::pedantic"));
        assert!(zh_agents.contains("Microsoft Pragmatic Rust Guidelines"));
        assert!(zh_agents.contains("Google Rust Style Guide"));
        assert!(zh_agents.contains("Rust API Guidelines"));
        assert!(zh_cr.contains("clippy::pedantic"));
        assert!(zh_cr.contains("Microsoft Pragmatic Rust Guidelines"));

        let mut opts_en = BTreeMap::new();
        opts_en.insert("skill_lang".to_string(), serde_json::json!("en"));
        generate(
            &templates,
            "rs_en",
            &["agent".to_string(), "rust-workspace".to_string()],
            opts_en,
            &tmp,
        )
        .unwrap();
        let en_agents = std::fs::read_to_string(tmp.join("rs_en").join("AGENTS.md")).unwrap();
        let en_cr = std::fs::read_to_string(
            tmp.join("rs_en")
                .join(".agents/skills/code-review/SKILL.md"),
        )
        .unwrap();
        assert!(en_agents.contains("**Rust style & lints**"));
        assert!(en_agents.contains("Microsoft Pragmatic Rust Guidelines"));
        assert!(en_cr.contains("For Rust changes, also review against"));
        assert!(
            !en_agents
                .chars()
                .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
        );
        assert!(
            !en_cr
                .chars()
                .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
        );

        let mut opts_plain = BTreeMap::new();
        opts_plain.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(
            &templates,
            "plain_zh",
            &["agent".to_string()],
            opts_plain,
            &tmp,
        )
        .unwrap();
        let plain_agents = std::fs::read_to_string(tmp.join("plain_zh").join("AGENTS.md")).unwrap();
        let plain_cr = std::fs::read_to_string(
            tmp.join("plain_zh")
                .join(".agents/skills/code-review/SKILL.md"),
        )
        .unwrap();
        assert!(!plain_agents.contains("clippy::pedantic"));
        assert!(!plain_cr.contains("clippy::pedantic"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rust_just_recipes_include_clean_stale_and_auto_prune() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp =
            std::env::temp_dir().join(format!("pengj-target-prune-tpl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut opts_en = BTreeMap::new();
        opts_en.insert("skill_lang".to_string(), serde_json::json!("en"));
        generate(
            &templates,
            "prune_en",
            &[
                "rust-workspace".to_string(),
                "bque".to_string(),
                "worktree".to_string(),
            ],
            opts_en,
            &tmp,
        )
        .unwrap();
        let just_en = std::fs::read_to_string(
            tmp.join("prune_en")
                .join(".pengj-templates/just/rust-workspace.just"),
        )
        .unwrap();
        assert!(just_en.contains("clean-stale *ARGS:"));
        assert!(just_en.contains("pengj-templates-cli target prune --auto --dir ."));
        assert!(!crate::i18n_audit::contains_han(&just_en));

        let mut opts_zh = BTreeMap::new();
        opts_zh.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(
            &templates,
            "prune_zh",
            &["rust".to_string(), "bque".to_string()],
            opts_zh,
            &tmp,
        )
        .unwrap();
        let just_zh =
            std::fs::read_to_string(tmp.join("prune_zh").join(".pengj-templates/just/rust.just"))
                .unwrap();
        assert!(just_zh.contains("clean-stale *ARGS:"));
        assert!(just_zh.contains("pengj-templates-cli target prune --auto --dir ."));
        assert!(crate::i18n_audit::contains_han(&just_zh));

        for rendered in [&just_en, &just_zh] {
            assert!(rendered.contains("fmt-diff:"));
            assert!(rendered.contains("fmt-diff-check:"));
            assert!(rendered.contains("origin/main..HEAD -- '*.rs'"));
            assert!(rendered.contains("--config-path rustfmt.toml"));
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn gate_layer_ships_code_language_guard() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp = std::env::temp_dir().join(format!("pengj-lang-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let layers: Vec<String> = ["agent", "gate", "rust-workspace"]
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        let mut zh_opts = BTreeMap::new();
        zh_opts.insert("chinese_programming".to_string(), serde_json::json!(false));
        zh_opts.insert("skill_lang".to_string(), serde_json::json!("zh"));
        zh_opts.insert("commit_zh".to_string(), serde_json::json!(true));
        generate(&templates, "guard_zh", &layers, zh_opts, &tmp).unwrap();

        let mut en_opts = BTreeMap::new();
        en_opts.insert("chinese_programming".to_string(), serde_json::json!(true));
        en_opts.insert("skill_lang".to_string(), serde_json::json!("en"));
        en_opts.insert("commit_zh".to_string(), serde_json::json!(false));
        generate(&templates, "guard_en", &layers, en_opts, &tmp).unwrap();

        let zh_root = tmp.join("guard_zh");
        let en_root = tmp.join("guard_en");

        let zh_config =
            std::fs::read_to_string(zh_root.join(".pengj-templates/gate.toml")).unwrap();
        assert!(
            !zh_config.contains("mode =") && !zh_config.contains("lang.max_ratio"),
            "已下线 lang-guard，不应再渲染 mode / lang.*，实际:\n{zh_config}"
        );
        assert!(
            zh_config.contains("repo_lang = \"zh\""),
            "commit_zh=true 应渲染成 zh，实际:\n{zh_config}"
        );
        assert!(zh_config.contains("commit.types = ["));
        assert!(
            zh_config.contains("commit.scopes = [\"*\"]"),
            "新项目默认放行任意 scope，实际:\n{zh_config}"
        );
        assert!(
            zh_config.contains("prepush.commands = []"),
            "新项目 pre-push 默认留空（仅秒级内置门禁），实际:\n{zh_config}"
        );

        let en_config =
            std::fs::read_to_string(en_root.join(".pengj-templates/gate.toml")).unwrap();
        assert!(
            !en_config.contains("mode =") && !en_config.contains("lang.max_ratio"),
            "已下线 lang-guard，不应再渲染 mode / lang.*，实际:\n{en_config}"
        );
        assert!(
            en_config.contains("repo_lang = \"en\""),
            "commit_zh=false 应渲染成 en，实际:\n{en_config}"
        );
        assert!(
            !contains_cjk(&en_config),
            "英文项目的 .pengj-templates/gate.toml 不得含汉字，实际:\n{en_config}"
        );

        let zh_hook =
            std::fs::read_to_string(zh_root.join(".githooks").join("pre-commit")).unwrap();
        let en_hook =
            std::fs::read_to_string(en_root.join(".githooks").join("pre-commit")).unwrap();
        assert!(zh_hook.contains("gate hook"), "钩子必须带 gate 标记");
        assert!(zh_hook.contains("hook pre-commit"));
        assert!(en_hook.contains("gate hook"));
        assert!(
            !contains_cjk(&en_hook),
            "英文项目的钩子不得含汉字，实际:\n{en_hook}"
        );
        let zh_msg_hook =
            std::fs::read_to_string(zh_root.join(".githooks").join("commit-msg")).unwrap();
        assert!(zh_msg_hook.contains("hook commit-msg"));

        let zh_agents = std::fs::read_to_string(zh_root.join("AGENTS.md")).unwrap();
        assert!(!zh_agents.contains("代码语言守卫"));
        assert!(!zh_agents.contains("lang-ok"));
        assert!(!zh_agents.contains("lang-allow"));
        assert!(zh_agents.contains("禁止代码注释"));

        let en_agents = std::fs::read_to_string(en_root.join("AGENTS.md")).unwrap();
        assert!(!en_agents.contains("Code-language guard"));
        assert!(!en_agents.contains("lang-ok"));
        assert!(!en_agents.contains("lang-allow"));
        assert!(en_agents.contains("No code comments"));

        let mut bare_opts = BTreeMap::new();
        bare_opts.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(
            &templates,
            "guard_bare",
            &["agent".to_string()],
            bare_opts,
            &tmp,
        )
        .unwrap();
        let bare_agents =
            std::fs::read_to_string(tmp.join("guard_bare").join("AGENTS.md")).unwrap();
        assert!(!bare_agents.contains("代码语言守卫"));
        assert!(
            !tmp.join("guard_bare")
                .join(".pengj-templates/gate.toml")
                .exists()
        );
        assert!(!tmp.join("guard_bare").join(".githooks").exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn gate_and_ci_layers_ship_one_implementation() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp = std::env::temp_dir().join(format!("pengj-no-cli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let layers = vec![
            "common".to_string(),
            "just".to_string(),
            "gate".to_string(),
            "ci".to_string(),
            "agent".to_string(),
        ];
        let mut zh_opts = BTreeMap::new();
        zh_opts.insert("chinese_programming".to_string(), serde_json::json!(true));
        zh_opts.insert("skill_lang".to_string(), serde_json::json!("zh"));
        zh_opts.insert("commit_zh".to_string(), serde_json::json!(true));
        generate(&templates, "no_cli_zh", &layers, zh_opts, &tmp).unwrap();

        let mut en_opts = BTreeMap::new();
        en_opts.insert("chinese_programming".to_string(), serde_json::json!(false));
        en_opts.insert("skill_lang".to_string(), serde_json::json!("en"));
        en_opts.insert("commit_zh".to_string(), serde_json::json!(false));
        generate(&templates, "no_cli_en", &layers, en_opts, &tmp).unwrap();

        let zh_root = tmp.join("no_cli_zh");
        let en_root = tmp.join("no_cli_en");

        assert!(
            !zh_root.join(".githooks").join("install.sh").exists(),
            "钩子激活已收编进 CLI，模板不得再产出 .githooks/install.sh"
        );
        assert!(
            zh_root.join(".pengj-templates/scripts/doctor.sh").is_file()
                && zh_root
                    .join(".pengj-templates/scripts/doctor.cmd")
                    .is_file(),
            "common 层应产出双语无交互引导脚本 doctor.sh / doctor.cmd"
        );

        assert!(
            !zh_root.join(".githooks").join("gate-fallback.sh").exists(),
            "门禁只在 CLI 里实现，模板不得再产出兜底脚本"
        );

        let msg_hook =
            std::fs::read_to_string(zh_root.join(".githooks").join("commit-msg")).unwrap();
        assert!(
            msg_hook.contains("gate hook commit-msg") && msg_hook.contains("exit 1"),
            "commit-msg 必须调用 CLI，找不到 CLI 时拦下提交"
        );
        assert!(
            !msg_hook.contains("fallback"),
            "commit-msg 不得再有兜底分支"
        );
        let pre_hook =
            std::fs::read_to_string(zh_root.join(".githooks").join("pre-commit")).unwrap();
        assert!(
            pre_hook.contains("gate hook pre-commit") && pre_hook.contains("exit 1"),
            "pre-commit 必须调用 CLI，找不到 CLI 时拦下提交而不是放行"
        );
        assert!(
            !pre_hook.contains("fallback"),
            "pre-commit 不得再有兜底分支"
        );

        let justfile = std::fs::read_to_string(zh_root.join("justfile")).unwrap();
        assert!(
            justfile.contains("pengj-templates-cli doctor --dir ."),
            "justfile 的 doctor 配方必须直调 pengj-templates-cli doctor --dir .: {justfile}"
        );
        let gate_just = std::fs::read_to_string(
            zh_root
                .join(".pengj-templates")
                .join("just")
                .join("gate.just"),
        )
        .unwrap();
        assert!(
            !gate_just.contains("gate-hooks-local") && !gate_just.contains("install.sh"),
            "gate.just 不得再包含旧的 gate-hooks-local 或 install.sh: {gate_just}"
        );

        let workflow =
            std::fs::read_to_string(zh_root.join(".github").join("workflows").join("gate.yml"))
                .unwrap();
        assert!(
            workflow.contains("GITHUB_STEP_SUMMARY"),
            "CI 失败时必须把可操作的提示写进 step summary"
        );
        assert!(workflow.contains("merge_group"), "CI 必须覆盖合并队列");
        assert!(workflow.contains("concurrency:"), "CI 必须取消过期的运行");
        assert!(
            workflow.contains("actions/checkout@v7") && !workflow.contains("actions/checkout@v4"),
            "CI 模板必须升级至最新主版本 actions/checkout@v7"
        );

        let ruleset =
            std::fs::read_to_string(zh_root.join(".github").join("rulesets").join("gate.json"))
                .unwrap();
        let job_name = workflow
            .lines()
            .filter_map(|line| {
                let trimmed = line.trim_start();
                if line.starts_with(' ') && trimmed.starts_with("name: ") {
                    Some(trimmed.trim_start_matches("name: ").trim().to_string())
                } else {
                    None
                }
            })
            .next()
            .expect("the workflow must name its job");
        assert!(
            ruleset.contains(&format!("\"context\": \"{job_name}\"")),
            "ruleset 引用的状态检查名必须与 workflow 的 job 名一致：{job_name}"
        );

        assert!(
            zh_root
                .join(".github")
                .join("pull_request_template.md")
                .is_file(),
            "ci 层必须产出 PR 自查清单"
        );

        let mut files = Vec::new();
        collect_files(&en_root.join(".githooks"), &mut files);
        collect_files(&en_root.join(".github"), &mut files);
        assert!(!files.is_empty());
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            assert!(
                !contains_cjk(&text),
                "英文项目的 {} 不得含汉字",
                file.display()
            );
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn audit_project_detects_clean_customized_and_violations() {
        let tmp = std::env::temp_dir().join(format!("pengj_test_audit_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let tpl_dir = tmp.join("templates");
        let proj_dir = tmp.join("project");

        let l1 = tpl_dir.join("layer1");
        std::fs::create_dir_all(&l1).unwrap();
        write_test_file(
            l1.join("layer.toml"),
            "name = \"L1\"\ndescription = \"Test\"\n",
        )
        .unwrap();
        write_test_file(
            l1.join("doc.md"),
            "Intro\n<!-- PENGJ_TEMPLATE_START -->\nManaged Block V1\n<!-- PENGJ_TEMPLATE_END -->\nOutro",
        )
        .unwrap();
        write_test_file(l1.join("script.sh"), "#!/bin/sh\necho hello\n").unwrap();

        let templates = Templates::new(&tpl_dir);

        let opts = BTreeMap::new();
        generate(&templates, "project", &["layer1".to_string()], opts, &tmp).unwrap();

        let rep1 = audit_project(&templates, &proj_dir, true).unwrap();
        assert!(!rep1.has_violations);
        let doc_item = rep1.items.iter().find(|i| i.path == "doc.md").unwrap();
        assert_eq!(doc_item.status, AuditFileStatus::InSync);
        let script_item = rep1.items.iter().find(|i| i.path == "script.sh").unwrap();
        assert_eq!(script_item.status, AuditFileStatus::InSync);

        write_test_file(
            proj_dir.join("doc.md"),
            "Intro\n<!-- PENGJ_TEMPLATE_START -->\nManaged Block V1\n<!-- PENGJ_TEMPLATE_END -->\nOutro\n## Project Custom Notes\n",
        )
        .unwrap();
        let rep2 = audit_project(&templates, &proj_dir, true).unwrap();
        assert!(!rep2.has_violations);
        let doc_item2 = rep2.items.iter().find(|i| i.path == "doc.md").unwrap();
        assert_eq!(doc_item2.status, AuditFileStatus::ProjectCustomized);

        write_test_file(
            proj_dir.join("doc.md"),
            "Intro\n<!-- PENGJ_TEMPLATE_START -->\nManaged Block TAMPERED\n<!-- PENGJ_TEMPLATE_END -->\nOutro\n## Project Custom Notes\n",
        )
        .unwrap();
        let rep3 = audit_project(&templates, &proj_dir, true).unwrap();
        assert!(rep3.has_violations);
        let doc_item3 = rep3.items.iter().find(|i| i.path == "doc.md").unwrap();
        assert_eq!(doc_item3.status, AuditFileStatus::ViolatedManagedBlock);
        assert!(doc_item3.diff.as_ref().unwrap().contains("TAMPERED"));

        write_test_file(proj_dir.join("script.sh"), "#!/bin/sh\necho hacked\n").unwrap();
        let rep4 = audit_project(&templates, &proj_dir, true).unwrap();
        assert!(rep4.has_violations);
        let script_item4 = rep4.items.iter().find(|i| i.path == "script.sh").unwrap();
        assert_eq!(script_item4.status, AuditFileStatus::LocallyModifiedFile);
        assert!(script_item4.diff.as_ref().unwrap().contains("hacked"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_update_project_with_options_sync_skills() {
        let tmp =
            std::env::temp_dir().join(format!("pengj_test_sync_skills_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let tpl_dir = tmp.join("templates");
        let proj_dir = tmp.join("myproject");

        let agent_layer = tpl_dir.join("agent");
        std::fs::create_dir_all(agent_layer.join(".agents/skills/caveman")).unwrap();
        write_test_file(
            agent_layer.join("layer.toml"),
            "name = \"agent\"\ndescription = \"Agent 层\"\n",
        )
        .unwrap();
        write_test_file(
            agent_layer.join(".agents/skills/caveman/SKILL.md"),
            "---\nname: caveman\ndescription: caveman\n---\n# Caveman V1\n",
        )
        .unwrap();

        let templates = Templates::new(&tpl_dir);
        let mut opts = BTreeMap::new();
        opts.insert("skills".to_string(), serde_json::json!(["caveman"]));
        generate(&templates, "myproject", &["agent".to_string()], opts, &tmp).unwrap();

        write_test_file(
            agent_layer.join(".agents/skills/caveman/SKILL.md"),
            "---\nname: caveman\ndescription: caveman\n---\n# Caveman V2 Updated\n",
        )
        .unwrap();

        write_test_file(
            proj_dir.join(".agents/skills/caveman/SKILL.md"),
            "---\nname: caveman\ndescription: caveman\n---\n# Caveman V1 Local Tweaked\n",
        )
        .unwrap();

        let rep_no_sync = update_project_with_options(
            &templates,
            &proj_dir,
            &UpdateOptions {
                sync_skills: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            rep_no_sync
                .conflicted
                .iter()
                .any(|c| c.path.contains("caveman")),
            "sync_skills = false 时应当报冲突"
        );

        let rep_sync = update_project_with_options(
            &templates,
            &proj_dir,
            &UpdateOptions {
                sync_skills: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            rep_sync.conflicted.is_empty(),
            "开启 sync_skills 不应当产生冲突"
        );
        assert!(
            rep_sync.updated.iter().any(|u| u.contains("caveman")),
            "应当被更新覆盖"
        );

        let content =
            std::fs::read_to_string(proj_dir.join(".agents/skills/caveman/SKILL.md")).unwrap();
        assert!(content.contains("Caveman V2 Updated"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_update_project_removes_unmodified_files_and_cleans_empty_dirs() {
        let tmp = std::env::temp_dir().join(format!("pengj_test_remove_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let tpl_dir = tmp.join("templates");
        let proj_dir = tmp.join("myproject");

        let l1 = tpl_dir.join("layer1");
        std::fs::create_dir_all(l1.join("sub")).unwrap();
        write_test_file(
            l1.join("layer.toml"),
            "name = \"layer1\"\ndescription = \"Test\"\n",
        )
        .unwrap();
        write_test_file(l1.join("sub/orphan.txt"), "delete me\n").unwrap();
        write_test_file(l1.join("modified_orphan.txt"), "keep my modifications\n").unwrap();
        write_test_file(l1.join("stay.txt"), "stay here\n").unwrap();

        let templates = Templates::new(&tpl_dir);
        generate(
            &templates,
            "myproject",
            &["layer1".to_string()],
            BTreeMap::new(),
            &tmp,
        )
        .unwrap();

        assert!(proj_dir.join("sub/orphan.txt").is_file());
        assert!(proj_dir.join("modified_orphan.txt").is_file());
        assert!(proj_dir.join("stay.txt").is_file());

        write_test_file(
            proj_dir.join("modified_orphan.txt"),
            "user modified content\n",
        )
        .unwrap();

        std::fs::remove_file(l1.join("sub/orphan.txt")).unwrap();
        std::fs::remove_dir(l1.join("sub")).unwrap();
        std::fs::remove_file(l1.join("modified_orphan.txt")).unwrap();

        let rep = update_project(&templates, &proj_dir).unwrap();

        assert!(
            !proj_dir.join("sub/orphan.txt").exists(),
            "未修改的废弃文件应当被物理删除"
        );
        assert!(!proj_dir.join("sub").exists(), "空父目录应当被递归清理");
        assert!(
            rep.removed
                .iter()
                .any(|r| r.replace('\\', "/").contains("sub/orphan.txt")),
            "应当记录在 removed 报告中"
        );

        assert!(
            proj_dir.join("modified_orphan.txt").is_file(),
            "被修改的废弃文件不应当被误删"
        );
        assert!(
            rep.conflicted
                .iter()
                .any(|c| c.path.replace('\\', "/").contains("modified_orphan.txt")),
            "应当作为冲突上报"
        );

        let manifest = ProjectManifest::load(&proj_dir).unwrap();
        assert!(
            !manifest
                .files
                .keys()
                .any(|k| k.replace('\\', "/").contains("sub/orphan.txt")),
            "manifest 中应当已移除被删除文件"
        );
        assert!(
            manifest
                .files
                .keys()
                .any(|k| k.replace('\\', "/").contains("modified_orphan.txt")),
            "manifest 中应当保留仍存在于磁盘的冲突文件"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_migrate_skills_option_migrates_commit_and_branch_sync_to_git_workflow() {
        let mut opts = BTreeMap::new();
        opts.insert(
            "skills".to_string(),
            serde_json::json!(["commit", "branch-sync", "caveman", "obsolete-skill"]),
        );

        let mut available = BTreeSet::new();
        available.insert("git-workflow".to_string());
        available.insert("caveman".to_string());

        let dropped = migrate_skills_option(&mut opts, &available);
        assert_eq!(
            dropped,
            vec!["obsolete-skill".to_string()],
            "失效技能名应被上报"
        );

        let migrated = opts["skills"].as_array().unwrap();
        let list: Vec<String> = migrated
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();

        assert_eq!(
            list,
            vec!["caveman".to_string(), "git-workflow".to_string()]
        );
    }

    #[test]
    fn generate_and_update_prune_skill_names_missing_from_templates() {
        let tmp = std::env::temp_dir().join(format!("pengj-skill-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let tpl_dir = tmp.join("templates");
        let proj_dir = tmp.join("proj");

        let layer = tpl_dir.join("agent");
        std::fs::create_dir_all(layer.join(".agents/skills/caveman")).unwrap();
        write_test_file(
            layer.join("layer.toml"),
            "name = \"agent\"
description = \"Test\"
",
        )
        .unwrap();
        write_test_file(
            layer.join(".agents/skills/caveman/SKILL.md"),
            "---
name: caveman
description: test
---
body
",
        )
        .unwrap();

        let templates = Templates::new(&tpl_dir);
        let mut options = BTreeMap::new();
        options.insert(
            "skills".to_string(),
            serde_json::json!(["caveman", "arch-align"]),
        );
        generate(&templates, "proj", &["agent".to_string()], options, &tmp).unwrap();

        let manifest = ProjectManifest::load(&proj_dir).unwrap();
        let names = |m: &ProjectManifest| -> Vec<String> {
            m.options["skills"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        assert_eq!(
            names(&manifest),
            vec!["caveman".to_string()],
            "生成时就该丢弃模板里不存在的技能名"
        );

        let mut stale = manifest;
        stale.options.insert(
            "skills".to_string(),
            serde_json::json!(["arch-align", "caveman"]),
        );
        stale.save(&proj_dir).unwrap();

        let report = update_project(&templates, &proj_dir).unwrap();
        assert_eq!(
            report.dropped_skills,
            vec!["arch-align".to_string()],
            "update 报告应列出被清理的失效技能名"
        );
        let after = ProjectManifest::load(&proj_dir).unwrap();
        assert_eq!(names(&after), vec!["caveman".to_string()]);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    fn metas_with_skills(entries: &[(&str, &[&str])]) -> BTreeMap<String, LayerMeta> {
        entries
            .iter()
            .map(|(layer, skills)| {
                (
                    (*layer).to_string(),
                    LayerMeta {
                        name: (*layer).to_string(),
                        description: String::new(),
                        depends: Vec::new(),
                        skills: skills.iter().map(|s| (*s).to_string()).collect(),
                        update_ignore: Vec::new(),
                    },
                )
            })
            .collect()
    }

    #[test]
    fn ensure_layer_skills_injects_declared_skills() {
        let available: BTreeSet<String> =
            ["bque", "caveman"].iter().map(|s| s.to_string()).collect();
        let metas = metas_with_skills(&[("bque", &["bque"]), ("common", &[])]);
        let mut opts = BTreeMap::new();
        opts.insert("skills".to_string(), serde_json::json!(["caveman"]));
        let with_bque = vec!["common".to_string(), "bque".to_string()];
        let added = ensure_layer_skills(&mut opts, &with_bque, &metas, &available);
        assert_eq!(added, vec!["bque".to_string()]);
        let names: Vec<&str> = opts["skills"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert_eq!(names, vec!["bque", "caveman"]);

        let mut opts2 = BTreeMap::new();
        opts2.insert("skills".to_string(), serde_json::json!(["caveman"]));
        assert!(
            ensure_layer_skills(&mut opts2, &["common".to_string()], &metas, &available).is_empty()
        );
        let mut opts3 = BTreeMap::new();
        opts3.insert("skills".to_string(), serde_json::json!([]));
        assert!(ensure_layer_skills(&mut opts3, &with_bque, &metas, &available).is_empty());
        assert!(ensure_layer_skills(&mut opts, &with_bque, &metas, &available).is_empty());
    }

    #[test]
    fn ensure_layer_skills_skips_missing_skill_without_blocking() {
        let available: BTreeSet<String> = ["caveman"].iter().map(|s| s.to_string()).collect();
        let metas = metas_with_skills(&[("gone", &["vanished"])]);
        let mut opts = BTreeMap::new();
        opts.insert("skills".to_string(), serde_json::json!(["caveman"]));
        let added = ensure_layer_skills(&mut opts, &["gone".to_string()], &metas, &available);
        assert!(added.is_empty());
        let names: Vec<&str> = opts["skills"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert_eq!(names, vec!["caveman"]);
    }

    #[test]
    fn layer_meta_declares_its_companion_skills() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let layers = templates.list_layers().unwrap();
        let bque = layers.iter().find(|l| l.id == "bque").expect("bque 层");
        assert_eq!(
            bque.skills,
            vec!["bque".to_string()],
            "排队层应声明式声明配套技能"
        );
        let common = layers.iter().find(|l| l.id == "common").expect("common 层");
        assert!(common.skills.is_empty());
    }

    #[test]
    fn layer_skill_linkage_is_consistent_across_four_entry_points() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp = std::env::temp_dir().join(format!(
            "pengj-linkage-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let options = |skills: Vec<&str>| -> BTreeMap<String, serde_json::Value> {
            let mut map = BTreeMap::new();
            map.insert(
                "skills".to_string(),
                serde_json::json!(skills.iter().map(|s| s.to_string()).collect::<Vec<_>>()),
            );
            map
        };
        let names_of = |m: &ProjectManifest| -> Vec<String> {
            m.options["skills"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };

        let gen_dir = tmp.join("gen");
        generate(
            &templates,
            "gen",
            &[
                "common".to_string(),
                "bque".to_string(),
                "agent".to_string(),
            ],
            options(vec!["caveman"]),
            &tmp,
        )
        .unwrap();
        let gen_manifest = ProjectManifest::load(&gen_dir).unwrap();
        assert!(
            names_of(&gen_manifest).iter().any(|i: &String| i == "bque"),
            "生成入口应补齐层声明的配套技能，实际: {:?}",
            names_of(&gen_manifest)
        );

        let adopt_dir = tmp.join("adopt");
        std::fs::create_dir_all(&adopt_dir).unwrap();
        adopt_project(
            &templates,
            &adopt_dir,
            &[
                "common".to_string(),
                "bque".to_string(),
                "agent".to_string(),
            ],
            options(vec!["caveman"]),
            false,
        )
        .unwrap();
        let adopt_manifest = ProjectManifest::load(&adopt_dir).unwrap();
        assert!(
            names_of(&adopt_manifest)
                .iter()
                .any(|i: &String| i == "bque"),
            "纳管入口应补齐层声明的配套技能，实际: {:?}",
            names_of(&adopt_manifest)
        );

        let mut stale = adopt_manifest.clone();
        stale
            .options
            .insert("skills".to_string(), serde_json::json!(["caveman"]));
        stale.save(&adopt_dir).unwrap();
        update_project(&templates, &adopt_dir).unwrap();
        let updated = ProjectManifest::load(&adopt_dir).unwrap();
        assert!(
            names_of(&updated).iter().any(|i: &String| i == "bque"),
            "更新入口应补齐层声明的配套技能，实际: {:?}",
            names_of(&updated)
        );

        let add_dir = tmp.join("add");
        std::fs::create_dir_all(&add_dir).unwrap();
        adopt_project(
            &templates,
            &add_dir,
            &["common".to_string(), "agent".to_string()],
            options(vec!["caveman"]),
            false,
        )
        .unwrap();
        let report = add_layers_to_project(
            &templates,
            &add_dir,
            &["bque".to_string()],
            &UpdateOptions {
                sync_skills: false,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            report.added_skills.iter().any(|i| i == "bque"),
            "增量加层入口应补齐层声明的配套技能，实际: {:?}",
            report.added_skills
        );
        let added_manifest = ProjectManifest::load(&add_dir).unwrap();
        assert!(
            names_of(&added_manifest)
                .iter()
                .any(|i: &String| i == "bque"),
            "增量加层后 manifest 应含配套技能，实际: {:?}",
            names_of(&added_manifest)
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn explicit_empty_skill_list_blocks_layer_linkage_in_every_entry_point() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp = std::env::temp_dir().join(format!(
            "pengj-empty-skills-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut options = BTreeMap::new();
        options.insert("skills".to_string(), serde_json::json!([]));
        let dir = tmp.join("empty");
        generate(
            &templates,
            "empty",
            &[
                "common".to_string(),
                "bque".to_string(),
                "agent".to_string(),
            ],
            options.clone(),
            &tmp,
        )
        .unwrap();
        let manifest = ProjectManifest::load(&dir).unwrap();
        let skills = manifest.options["skills"].as_array().unwrap();
        assert!(skills.is_empty(), "显式清空技能列表后不应注入任何技能");

        let mut stale = manifest;
        stale
            .options
            .insert("skills".to_string(), serde_json::json!([]));
        stale.save(&dir).unwrap();
        update_project(&templates, &dir).unwrap();
        let after = ProjectManifest::load(&dir).unwrap();
        assert!(
            after.options["skills"].as_array().unwrap().is_empty(),
            "显式清空技能列表后更新入口不应注入任何技能"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    fn real_templates() -> Templates {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        Templates::new(&root)
    }

    #[test]
    fn subrepo_layer_ships_registry_recipes_and_skill() {
        let templates = real_templates();
        let tmp = std::env::temp_dir().join(format!(
            "pengj-subrepo-layer-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut options = BTreeMap::new();
        options.insert("skill_lang".to_string(), serde_json::json!("zh"));
        let with_layer = vec![
            "common".to_string(),
            "just".to_string(),
            "agent".to_string(),
            "subrepo".to_string(),
        ];
        generate(&templates, "with_sub", &with_layer, options.clone(), &tmp).unwrap();
        let proj = tmp.join("with_sub");

        let registry_path = proj.join(crate::subrepo::SUBREPO_REGISTRY_REL);
        assert!(registry_path.is_file(), "勾选子仓库层应产出登记表");
        let registry_text = std::fs::read_to_string(&registry_path).unwrap();
        assert!(
            registry_text.contains("# PENGJ_TEMPLATE_START")
                && registry_text.contains("# PENGJ_TEMPLATE_END"),
            "登记表必须有受管说明块（说明随模板刷新，条目归用户）: {registry_text}"
        );
        let parsed = crate::subrepo::SubrepoRegistry::parse(&registry_text)
            .expect("生成的登记表必须能被机器解析");
        assert!(parsed.entries.is_empty(), "默认登记表不带任何生效条目");

        assert!(
            proj.join(".pengj-templates/just/subrepo.just").is_file(),
            "勾选子仓库层应产出配方模块"
        );
        let justfile = std::fs::read_to_string(proj.join("justfile")).unwrap();
        assert!(
            justfile.contains("import '.pengj-templates/just/subrepo.just'"),
            "配方模块必须被 justfile 条件 import: {justfile}"
        );

        let manifest = ProjectManifest::load(&proj).unwrap();
        let skills: Vec<&str> = manifest.options["skills"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(
            skills.contains(&"subrepo-sync"),
            "勾选子仓库层应自动带上同步技能，实际: {skills:?}"
        );
        let skill =
            std::fs::read_to_string(proj.join(".agents/skills/subrepo-sync/SKILL.md")).unwrap();
        assert!(
            skill.contains(crate::subrepo::SUBREPO_REGISTRY_REL),
            "技能必须指向登记表这个唯一事实源"
        );

        let plain = vec![
            "common".to_string(),
            "just".to_string(),
            "agent".to_string(),
        ];
        generate(&templates, "plain", &plain, options, &tmp).unwrap();
        let plain_dir = tmp.join("plain");
        assert!(
            !plain_dir
                .join(crate::subrepo::SUBREPO_REGISTRY_REL)
                .exists(),
            "不勾选子仓库层不得产出登记表"
        );
        assert!(
            !plain_dir
                .join(".pengj-templates/just/subrepo.just")
                .exists(),
            "不勾选子仓库层不得产出配方模块"
        );
        let plain_justfile = std::fs::read_to_string(plain_dir.join("justfile")).unwrap();
        assert!(!plain_justfile.contains("subrepo.just"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn subrepo_registry_keeps_user_entries_across_update() {
        let templates = real_templates();
        let tmp = std::env::temp_dir().join(format!(
            "pengj-subrepo-update-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let layers = vec![
            "common".to_string(),
            "just".to_string(),
            "agent".to_string(),
            "subrepo".to_string(),
        ];
        let mut options = BTreeMap::new();
        options.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(&templates, "keep", &layers, options, &tmp).unwrap();
        let proj = tmp.join("keep");

        let registry_path = proj.join(crate::subrepo::SUBREPO_REGISTRY_REL);
        let entry = "\n[[subrepo]]\nname = \"shared-ui\"\npath = \"submodules/shared-ui\"\nmode = \"fetch\"\nhas_workspace = true\n";
        let mut text = std::fs::read_to_string(&registry_path).unwrap();
        text.push_str(entry);
        write_test_file(&registry_path, &text).unwrap();

        update_project(&templates, &proj).expect("update 应成功");

        let after = std::fs::read_to_string(&registry_path).unwrap();
        assert!(
            after.contains("name = \"shared-ui\"") && after.contains("has_workspace = true"),
            "用户填的条目必须在更新后逐字保留: {after}"
        );
        assert!(
            after.contains("# PENGJ_TEMPLATE_START") && after.contains("# PENGJ_TEMPLATE_END"),
            "说明块必须仍在（说明随模板刷新）: {after}"
        );
        let registry = crate::subrepo::SubrepoRegistry::load(&proj)
            .expect("更新后的登记表仍可解析")
            .expect("登记表存在");
        assert_eq!(registry.entries.len(), 1);
        assert_eq!(registry.entries[0].name, "shared-ui");
        assert!(registry.entries[0].has_workspace);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn worktree_layer_wires_shared_target_without_touching_cargo_config() {
        let templates = real_templates();
        let tmp = std::env::temp_dir().join(format!(
            "pengj-worktree-layer-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut options = BTreeMap::new();
        options.insert("skill_lang".to_string(), serde_json::json!("zh"));
        let with_layer = vec![
            "common".to_string(),
            "just".to_string(),
            "agent".to_string(),
            "rust".to_string(),
            "worktree".to_string(),
        ];
        generate(&templates, "with_wt", &with_layer, options.clone(), &tmp).unwrap();
        let proj = tmp.join("with_wt");

        assert!(
            proj.join(".pengj-templates/just/worktree.just").is_file(),
            "勾选工作树层应产出配方模块"
        );
        let justfile = std::fs::read_to_string(proj.join("justfile")).unwrap();
        assert!(
            justfile.contains("import '.pengj-templates/just/worktree.just'"),
            "配方模块必须被 justfile 条件 import: {justfile}"
        );

        let rust_just =
            std::fs::read_to_string(proj.join(".pengj-templates/just/rust.just")).unwrap();
        assert!(
            rust_just.contains("CARGO_TARGET_DIR"),
            "构建配方必须注入 CARGO_TARGET_DIR: {rust_just}"
        );
        assert!(
            rust_just.contains("worktree target-dir"),
            "配方必须从 CLI 读同一条推导结果，不得自己拼路径: {rust_just}"
        );

        let cargo_config = std::fs::read_to_string(proj.join(".cargo/config.toml")).unwrap();
        assert!(
            !cargo_config.contains("target-dir"),
            "共享目录不得写进 Cargo 配置（会与用户自定义区冲突并整文件不写盘）: {cargo_config}"
        );

        let manifest = ProjectManifest::load(&proj).unwrap();
        let skills: Vec<&str> = manifest.options["skills"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|v| v.as_str())
            .collect();
        assert!(
            skills.contains(&"worktree"),
            "勾选工作树层应自动带上工作树技能，实际: {skills:?}"
        );

        for script in [
            ".pengj-templates/scripts/doctor.sh",
            ".pengj-templates/scripts/doctor.cmd",
        ] {
            assert!(
                proj.join(script).is_file(),
                "common 层应产出引导脚本 {script}"
            );
        }
        assert!(
            justfile.contains("pengj-templates-cli doctor --dir ."),
            "justfile 必须直调 pengj-templates-cli doctor --dir .: {justfile}"
        );

        let plain = vec![
            "common".to_string(),
            "just".to_string(),
            "agent".to_string(),
            "rust".to_string(),
        ];
        generate(&templates, "plain_wt", &plain, options, &tmp).unwrap();
        let plain_dir = tmp.join("plain_wt");
        assert!(
            !plain_dir
                .join(".pengj-templates/just/worktree.just")
                .exists(),
            "不勾选工作树层不得产出配方模块"
        );
        let plain_rust =
            std::fs::read_to_string(plain_dir.join(".pengj-templates/just/rust.just")).unwrap();
        assert!(
            !plain_rust.contains("CARGO_TARGET_DIR"),
            "不勾选工作树层时构建配方不得注入共享目录: {plain_rust}"
        );
        assert!(
            plain_dir
                .join(".pengj-templates/scripts/doctor.sh")
                .is_file()
                && plain_dir
                    .join(".pengj-templates/scripts/doctor.cmd")
                    .is_file(),
            "common 层应产出引导脚本 doctor.sh / doctor.cmd"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn new_layers_stay_independent() {
        let templates = real_templates();
        let tmp = std::env::temp_dir().join(format!(
            "pengj-layer-independence-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut options = BTreeMap::new();
        options.insert("skill_lang".to_string(), serde_json::json!("en"));

        let only_sub = vec![
            "common".to_string(),
            "just".to_string(),
            "agent".to_string(),
            "subrepo".to_string(),
        ];
        generate(&templates, "only_sub", &only_sub, options.clone(), &tmp).unwrap();
        let sub_dir = tmp.join("only_sub");
        assert!(sub_dir.join(crate::subrepo::SUBREPO_REGISTRY_REL).is_file());
        assert!(!sub_dir.join(".pengj-templates/just/worktree.just").exists());
        assert!(
            sub_dir.join(".pengj-templates/scripts/doctor.sh").is_file()
                && sub_dir
                    .join(".pengj-templates/scripts/doctor.cmd")
                    .is_file(),
            "common 层应产出引导脚本 doctor.sh / doctor.cmd"
        );
        let sub_justfile = std::fs::read_to_string(sub_dir.join("justfile")).unwrap();
        assert!(sub_justfile.contains("pengj-templates-cli doctor --dir ."));
        let sub_manifest = ProjectManifest::load(&sub_dir).unwrap();
        assert!(sub_manifest.layers.iter().any(|l| l == "subrepo"));
        assert!(!sub_manifest.layers.iter().any(|l| l == "worktree"));

        let only_wt = vec![
            "common".to_string(),
            "just".to_string(),
            "agent".to_string(),
            "worktree".to_string(),
        ];
        generate(&templates, "only_wt", &only_wt, options, &tmp).unwrap();
        let wt_dir = tmp.join("only_wt");
        assert!(wt_dir.join(".pengj-templates/just/worktree.just").is_file());
        assert!(!wt_dir.join(crate::subrepo::SUBREPO_REGISTRY_REL).exists());
        assert!(
            wt_dir.join(".pengj-templates/scripts/doctor.sh").is_file()
                && wt_dir.join(".pengj-templates/scripts/doctor.cmd").is_file(),
            "common 层应产出引导脚本 doctor.sh / doctor.cmd"
        );
        let wt_justfile = std::fs::read_to_string(wt_dir.join("justfile")).unwrap();
        assert!(wt_justfile.contains("pengj-templates-cli doctor --dir ."));
        let wt_manifest = ProjectManifest::load(&wt_dir).unwrap();
        assert!(wt_manifest.layers.iter().any(|l| l == "worktree"));
        assert!(!wt_manifest.layers.iter().any(|l| l == "subrepo"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn gate_layer_implies_ci_layer() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);

        let linked = templates
            .resolve_layers_with_linkage(&["gate".to_string()])
            .unwrap();
        assert!(
            linked.iter().any(|l| l == "ci"),
            "只选 gate 时应联动 ci，实际: {linked:?}"
        );

        let plain = templates.resolve_layers(&["gate".to_string()]).unwrap();
        assert!(
            !plain.iter().any(|l| l == "ci"),
            "audit 路径不应注入 ci，实际: {plain:?}"
        );
    }

    #[test]
    fn generate_gate_project_ships_server_side_ci() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp = std::env::temp_dir().join(format!("pengj-gate-ci-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let mut options = BTreeMap::new();
        options.insert("skill_lang".to_string(), serde_json::json!("en"));
        options.insert("commit_zh".to_string(), serde_json::json!(false));

        let report = generate(&templates, "gate_ci", &["gate".to_string()], options, &tmp).unwrap();
        assert!(
            report.layers.iter().any(|l| l == "ci"),
            "generate 的层清单应包含联动的 ci，实际: {:?}",
            report.layers
        );

        let workflow = tmp.join("gate_ci").join(".github/workflows/gate.yml");
        assert!(workflow.is_file(), "gate 项目应生成服务端门禁 workflow");
        let text = std::fs::read_to_string(&workflow).unwrap();
        assert!(text.contains("check-commits"));
        assert!(!contains_cjk(&text), "英文项目的 workflow 不得含汉字");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn add_layers_to_project_adds_dependencies_queue_skill_and_files() {
        let tmp = std::env::temp_dir().join(format!("pengj-add-layer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let tpl = tmp.join("templates");

        let common = tpl.join("common");
        std::fs::create_dir_all(&common).unwrap();
        write_test_file(
            common.join("layer.toml"),
            "name = \"Common\"\ndescription = \"C\"\ndepends = []\n",
        )
        .unwrap();

        let just = tpl.join("just");
        std::fs::create_dir_all(&just).unwrap();
        write_test_file(
            just.join("layer.toml"),
            "name = \"Just\"\ndescription = \"J\"\ndepends = [\"common\"]\n",
        )
        .unwrap();
        write_test_file(
            just.join("justfile"),
            "# PENGJ_TEMPLATE_START\n{% if \"bque\" in layers %}\nimport '.pengj-templates/just/bque.just'\n{% endif %}\ndefault:\n    @just --list\n# PENGJ_TEMPLATE_END\n",
        )
        .unwrap();

        let bque = tpl.join("bque");
        std::fs::create_dir_all(bque.join("just")).unwrap();
        write_test_file(
            bque.join("layer.toml"),
            "name = \"bque\"\ndescription = \"Q\"\ndepends = [\"common\", \"just\"]\nskills = [\"bque\"]\n",
        )
        .unwrap();
        write_test_file(
            bque.join(".pengj-templates/just/bque.just"),
            "queue-status:\n    @bque status\n",
        )
        .unwrap();

        let agent = tpl.join("agent");
        for skill in ["bque", "caveman"] {
            let dir = agent.join(".agents/skills").join(skill);
            std::fs::create_dir_all(&dir).unwrap();
            write_test_file(
                dir.join("SKILL.md"),
                format!("---\nname: {skill}\ndescription: d\n---\n\n# {skill}\n"),
            )
            .unwrap();
        }
        write_test_file(
            agent.join("layer.toml"),
            "name = \"Agent\"\ndescription = \"A\"\ndepends = [\"common\"]\n",
        )
        .unwrap();

        let templates = Templates::new(&tpl);
        let mut options = BTreeMap::new();
        options.insert("skills".to_string(), serde_json::json!(["caveman"]));
        generate(
            &templates,
            "demo",
            &["just".to_string(), "agent".to_string()],
            options,
            &tmp,
        )
        .unwrap();
        let proj = tmp.join("demo");
        let justfile = proj.join("justfile");
        let mut text = std::fs::read_to_string(&justfile).unwrap();
        text.push_str("\n# project-owned marker\n");
        write_test_file(&justfile, &text).unwrap();
        assert!(!text.contains("import '.pengj-templates/just/bque.just'"));

        let report = add_layers_to_project(
            &templates,
            &proj,
            &["bque".to_string()],
            &UpdateOptions::default(),
        )
        .unwrap();
        assert!(report.layers.iter().any(|l| l == "bque"));
        assert!(report.layers.iter().any(|l| l == "just"));
        assert_eq!(report.added_skills, vec!["bque".to_string()]);

        let manifest = ProjectManifest::load(&proj).unwrap();
        let skills = manifest.options["skills"].as_array().unwrap();
        assert!(skills.iter().any(|v| v.as_str() == Some("bque")));
        assert!(proj.join(".pengj-templates/just/bque.just").is_file());

        let after = std::fs::read_to_string(&justfile).unwrap();
        assert!(after.contains("import '.pengj-templates/just/bque.just'"));
        assert!(
            after.contains("# project-owned marker"),
            "项目专属区必须原样保留"
        );

        assert!(matches!(
            add_layers_to_project(&templates, &proj, &[], &UpdateOptions::default()),
            Err(CoreError::EmptyLayerSelection)
        ));
    }

    fn contains_cjk(text: &str) -> bool {
        text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    }

    fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect_files(&path, out);
            } else {
                out.push(path);
            }
        }
    }

    #[test]
    fn skill_lang_drives_every_generated_file_language() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp = std::env::temp_dir().join(format!("pengj-lang-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let layers: Vec<String> = [
            "common",
            "agent",
            "just",
            "bque",
            "vscode",
            "gate",
            "rust-workspace",
            "subrepo",
            "worktree",
            "ci-worker",
            "release",
            "auto-release",
            "delta-release",
            "visual-delivery",
            "unbound-ui",
        ]
        .iter()
        .map(|s| (*s).to_string())
        .collect();

        for (name, lang, commit_zh) in [("lang_zh", "zh", true), ("lang_en", "en", false)] {
            let mut options = BTreeMap::new();
            options.insert("skill_lang".to_string(), serde_json::json!(lang));
            options.insert("commit_zh".to_string(), serde_json::json!(commit_zh));
            generate(&templates, name, &layers, options, &tmp).unwrap();
        }

        let zh_lint =
            std::fs::read_to_string(tmp.join("lang_zh").join(".pengj-templates/gate.toml"))
                .unwrap();
        assert!(contains_cjk(&zh_lint), "zh 项目应保留中文文案");
        let zh_just =
            std::fs::read_to_string(tmp.join("lang_zh").join(".pengj-templates/just/gate.just"))
                .unwrap();
        assert!(contains_cjk(&zh_just), "zh 项目应保留中文注释");

        for dir_name in ["lang_zh", "lang_en"] {
            let dir = tmp.join(dir_name);
            assert!(
                !dir.join(".githooks/install.sh").exists(),
                "{dir_name} 不得再产出旧脚本 .githooks/install.sh"
            );
            for script in [
                ".pengj-templates/scripts/doctor.sh",
                ".pengj-templates/scripts/doctor.cmd",
            ] {
                assert!(
                    dir.join(script).is_file(),
                    "{dir_name} 应产出引导脚本 {script}"
                );
            }
            let justfile = std::fs::read_to_string(dir.join("justfile")).unwrap();
            assert!(
                justfile.contains("pengj-templates-cli doctor --dir ."),
                "{dir_name} 的 justfile 必须直调 pengj-templates-cli doctor --dir ."
            );
            let gate_just =
                std::fs::read_to_string(dir.join(".pengj-templates/just/gate.just")).unwrap();
            assert!(
                !gate_just.contains("gate-hooks-local"),
                "{dir_name} 的 gate.just 不得再包含 gate-hooks-local"
            );
        }

        let en_audit =
            crate::i18n_audit::audit_generated(&tmp.join("lang_en"), crate::i18n_audit::Lang::En);
        assert!(
            !en_audit.has_violations(),
            "英文项目语言违规: {:?}",
            en_audit.findings
        );
        let zh_audit =
            crate::i18n_audit::audit_generated(&tmp.join("lang_zh"), crate::i18n_audit::Lang::Zh);
        assert!(
            !zh_audit.has_violations(),
            "中文项目语言违规: {:?}",
            zh_audit.findings
        );
        assert!(en_audit.files_checked > 20, "英文项目扫描文件数异常");
        assert_eq!(
            en_audit.files_checked, zh_audit.files_checked,
            "两种语言生成的文件数应一致"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn language_variant_files_pick_matching_language() {
        let tpl = std::env::temp_dir().join(format!("pengj-langvar-tpl-{}", std::process::id()));
        let tmp = std::env::temp_dir().join(format!("pengj-langvar-out-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tpl);
        let _ = std::fs::remove_dir_all(&tmp);
        let layer = tpl.join("demo");
        std::fs::create_dir_all(layer.join("sub")).unwrap();
        write_test_file(
            layer.join(LAYER_META_FILE),
            "name = \"Demo\"\ndescription = \"demo layer\"\n",
        )
        .unwrap();
        write_test_file(layer.join("config.zh.js"), "// 中文版本\n").unwrap();
        write_test_file(layer.join("config.en.js"), "// english version\n").unwrap();
        write_test_file(layer.join("sub/plain.zh.txt"), "中文纯文本\n").unwrap();
        write_test_file(layer.join("sub/plain.en.txt"), "english plain text\n").unwrap();
        write_test_file(layer.join("shared.txt"), "shared file\n").unwrap();
        write_test_file(layer.join("msg.commit.zh.js"), "// 中文提交校验\n").unwrap();
        write_test_file(layer.join("msg.commit.en.js"), "// english commit check\n").unwrap();
        std::fs::create_dir_all(&tmp).unwrap();

        let templates = Templates::new(&tpl);
        let layers = vec!["demo".to_string()];
        for (proj, lang, js, txt, msg) in [
            (
                "proj_zh",
                "zh",
                "// 中文版本\n",
                "中文纯文本\n",
                "// 中文提交校验\n",
            ),
            (
                "proj_en",
                "en",
                "// english version\n",
                "english plain text\n",
                "// english commit check\n",
            ),
        ] {
            let mut options = BTreeMap::new();
            options.insert("repo_lang".to_string(), serde_json::json!(lang));
            generate(&templates, proj, &layers, options, &tmp).unwrap();

            let dir = tmp.join(proj);
            assert_eq!(
                std::fs::read_to_string(dir.join("config.js"))
                    .unwrap()
                    .trim(),
                js.trim(),
                "{} 应取对应语言变体",
                proj
            );
            assert_eq!(
                std::fs::read_to_string(dir.join("sub/plain.txt"))
                    .unwrap()
                    .trim(),
                txt.trim(),
                "{} 子目录变体应生效",
                proj
            );
            assert_eq!(
                std::fs::read_to_string(dir.join("msg.js")).unwrap().trim(),
                msg.trim(),
                "{} 提交轴变体应跟随 commit_zh",
                proj
            );
            assert!(dir.join("shared.txt").is_file(), "普通文件应照常生成");
            assert!(
                !dir.join("config.zh.js").exists()
                    && !dir.join("config.en.js").exists()
                    && !dir.join("msg.commit.zh.js").exists()
                    && !dir.join("msg.commit.en.js").exists(),
                "变体源文件不应出现在产物里"
            );
        }

        let _ = std::fs::remove_dir_all(&tpl);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_refuses_when_templates_root_holds_no_layers() {
        let id = unique_id();
        let tmp = std::env::temp_dir().join(format!("pengj-root-guard-{}", id));
        let _ = std::fs::remove_dir_all(&tmp);
        let tpl = tmp.join("templates");
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();
        write_test_file(tpl.join("common").join("README.md"), "hello\n").unwrap();

        let templates = Templates::new(&tpl);
        generate(
            &templates,
            "proj",
            &["common".to_string()],
            BTreeMap::new(),
            &tmp,
        )
        .unwrap();
        let proj = tmp.join("proj");
        assert!(proj.join("README.md").is_file());

        let wrong_root = Templates::new(&tmp);
        let err = update_project(&wrong_root, &proj).unwrap_err();
        assert!(
            matches!(err, CoreError::EmptyTemplateRoot(_)),
            "应报模板根无层目录，实际: {err}"
        );
        assert!(
            proj.join("README.md").is_file(),
            "报错前不得动磁盘，受管文件必须原样保留"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_refuses_when_manifest_layers_all_unknown() {
        let id = unique_id();
        let tmp = std::env::temp_dir().join(format!("pengj-layer-guard-{}", id));
        let _ = std::fs::remove_dir_all(&tmp);
        let tpl = tmp.join("templates");
        write_test_file(
            tpl.join("common").join("layer.toml"),
            "name = \"Common\"\ndescription = \"x\"\n",
        )
        .unwrap();
        write_test_file(tpl.join("common").join("README.md"), "hello\n").unwrap();

        let templates = Templates::new(&tpl);
        generate(
            &templates,
            "proj",
            &["common".to_string()],
            BTreeMap::new(),
            &tmp,
        )
        .unwrap();
        let proj = tmp.join("proj");

        let other = tmp.join("other-templates");
        write_test_file(
            other.join("rust").join("layer.toml"),
            "name = \"Rust\"\ndescription = \"x\"\n",
        )
        .unwrap();
        let wrong_root = Templates::new(&other);
        let err = update_project(&wrong_root, &proj).unwrap_err();
        assert!(
            matches!(err, CoreError::LayerSetUnresolved { .. }),
            "应报清单层全部无法解析，实际: {err}"
        );
        assert!(
            proj.join("README.md").is_file(),
            "报错前不得动磁盘，受管文件必须原样保留"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn update_cleans_up_legacy_doctor_and_hook_install_scripts() {
        let templates = real_templates();
        let tmp = std::env::temp_dir().join(format!(
            "pengj-legacy-doctor-cleanup-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let layers = vec!["common".to_string(), "just".to_string(), "gate".to_string()];
        let mut options = BTreeMap::new();
        options.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(&templates, "legacy_proj", &layers, options, &tmp).unwrap();
        let proj = tmp.join("legacy_proj");

        let legacy_files = [
            (
                ".pengj-templates/scripts/doctor.sh",
                "#!/bin/sh\necho legacy doctor.sh\n",
            ),
            (
                ".pengj-templates/scripts/doctor.ps1",
                "# legacy doctor.ps1\nWrite-Host legacy\n",
            ),
            (
                ".githooks/install.sh",
                "#!/bin/sh\ngit config core.hooksPath .githooks\n",
            ),
        ];
        let mut manifest = ProjectManifest::load(&proj).unwrap();
        for (rel, content) in legacy_files {
            write_test_file(proj.join(rel), content).unwrap();
            manifest
                .files
                .insert(rel.to_string(), sha256_hex(content.as_bytes()));
        }
        manifest.save(&proj).unwrap();

        let rep = update_project(&templates, &proj).unwrap();

        for obsolete in [
            ".githooks/install.sh",
            ".pengj-templates/scripts/doctor.ps1",
        ] {
            assert!(
                !proj.join(obsolete).exists(),
                "未改动的旧脚本 {obsolete} 应在 update 后被物理删除"
            );
            assert!(
                rep.removed.iter().any(|r| r.replace('\\', "/") == obsolete),
                "旧脚本 {obsolete} 应记入 removed，实际: {:?}",
                rep.removed
            );
        }
        assert!(
            proj.join(".pengj-templates/scripts/doctor.sh").is_file(),
            "引导脚本 doctor.sh 应在 update 后更新保留"
        );
        assert!(
            rep.updated
                .iter()
                .any(|u| u.replace('\\', "/") == ".pengj-templates/scripts/doctor.sh"),
            "旧版 doctor.sh 应被升级并记入 updated，实际: {:?}",
            rep.updated
        );
        let sh_content =
            std::fs::read_to_string(proj.join(".pengj-templates/scripts/doctor.sh")).unwrap();
        assert!(
            !sh_content.contains("legacy doctor"),
            "doctor.sh 应已替换为最新引导脚本"
        );
        assert!(
            proj.join(".pengj-templates/scripts/doctor.cmd").is_file(),
            "update 后应存在新的 Windows 引导脚本 doctor.cmd"
        );

        let updated = ProjectManifest::load(&proj).unwrap();
        for obsolete in [
            ".githooks/install.sh",
            ".pengj-templates/scripts/doctor.ps1",
        ] {
            assert!(
                !updated
                    .files
                    .keys()
                    .any(|k| k.replace('\\', "/") == obsolete),
                "manifest 不应再残留已清理的旧脚本 {obsolete}"
            );
        }
        assert!(
            proj.join(".pengj-templates/scripts/doctor.d/README.md")
                .is_file(),
            "doctor.d 扩展点说明应原样保留"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn contributing_md_generated_bilingual_and_layer_aware() {
        let templates =
            Templates::new(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates"));
        let tmp = std::env::temp_dir().join(format!(
            "pengj-contrib-gen-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let full_layers = vec![
            "common".to_string(),
            "just".to_string(),
            "gate".to_string(),
            "subrepo".to_string(),
            "rust-workspace".to_string(),
            "bque".to_string(),
            "worktree".to_string(),
        ];

        for (name, lang) in [("contrib_zh", "zh"), ("contrib_en", "en")] {
            let mut options = BTreeMap::new();
            options.insert("skill_lang".to_string(), serde_json::json!(lang));
            options.insert("commit_zh".to_string(), serde_json::json!(lang == "zh"));
            generate(&templates, name, &full_layers, options, &tmp).unwrap();
        }

        let zh = std::fs::read_to_string(tmp.join("contrib_zh/CONTRIBUTING.md")).unwrap();
        assert!(zh.contains("<!-- PENGJ_TEMPLATE_START -->"));
        assert!(zh.contains("<!-- PENGJ_TEMPLATE_END -->"));
        assert!(zh.contains("sh .pengj-templates/scripts/doctor.sh"));
        assert!(zh.contains(r".pengj-templates\scripts\doctor.cmd"));
        assert!(!zh.contains("doctor.ps1"));
        assert!(zh.contains("git clone --recursive"));
        assert!(!zh.contains("pengj-templates-cli"));
        assert!(!zh.contains("## 3."));
        assert!(zh.contains("项目专属贡献说明写在下方"));
        assert!(
            crate::i18n_audit::contains_han(&zh),
            "中文 CONTRIBUTING.md 必须含汉字"
        );

        let en = std::fs::read_to_string(tmp.join("contrib_en/CONTRIBUTING.md")).unwrap();
        assert!(en.contains("<!-- PENGJ_TEMPLATE_START -->"));
        assert!(en.contains("<!-- PENGJ_TEMPLATE_END -->"));
        assert!(en.contains("sh .pengj-templates/scripts/doctor.sh"));
        assert!(en.contains(r".pengj-templates\scripts\doctor.cmd"));
        assert!(!en.contains("doctor.ps1"));
        assert!(en.contains("git clone --recursive"));
        assert!(!en.contains("pengj-templates-cli"));
        assert!(!en.contains("## 3."));
        assert!(en.contains("Project-specific contribution notes go below"));
        assert!(
            !crate::i18n_audit::contains_han(&en),
            "英文 CONTRIBUTING.md 不得出现汉字"
        );

        let en_audit = crate::i18n_audit::audit_project_lang(
            &tmp.join("contrib_en"),
            Some(crate::i18n_audit::Lang::En),
        )
        .unwrap();
        assert!(
            !en_audit.has_violations(),
            "en 审计违规: {:?}",
            en_audit.findings
        );
        let zh_audit = crate::i18n_audit::audit_project_lang(
            &tmp.join("contrib_zh"),
            Some(crate::i18n_audit::Lang::Zh),
        )
        .unwrap();
        assert!(
            !zh_audit.has_violations(),
            "zh 审计违规: {:?}",
            zh_audit.findings
        );

        let mut bare_opts = BTreeMap::new();
        bare_opts.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(
            &templates,
            "contrib_bare",
            &["common".to_string()],
            bare_opts,
            &tmp,
        )
        .unwrap();
        let bare = std::fs::read_to_string(tmp.join("contrib_bare/CONTRIBUTING.md")).unwrap();
        assert!(bare.contains("sh .pengj-templates/scripts/doctor.sh"));
        assert!(bare.contains(r".pengj-templates\scripts\doctor.cmd"));
        assert!(!bare.contains("doctor.ps1"));

        let cmd_zh =
            std::fs::read_to_string(tmp.join("contrib_zh/.pengj-templates/scripts/doctor.cmd"))
                .unwrap();
        assert!(cmd_zh.starts_with("@echo off"));
        assert!(cmd_zh.contains("chcp 65001 >nul"));
        assert!(cmd_zh.contains("where pwsh >nul 2>&1"));
        assert!(cmd_zh.contains("winget install Microsoft.PowerShell"));
        assert!(cmd_zh.contains(r".pengj-templates\scripts\doctor.cmd"));
        assert!(
            crate::i18n_audit::contains_han(&cmd_zh),
            "中文 doctor.cmd 必须含汉字"
        );

        let cmd_en =
            std::fs::read_to_string(tmp.join("contrib_en/.pengj-templates/scripts/doctor.cmd"))
                .unwrap();
        assert!(cmd_en.starts_with("@echo off"));
        assert!(cmd_en.contains("chcp 65001 >nul"));
        assert!(cmd_en.contains("where pwsh >nul 2>&1"));
        assert!(cmd_en.contains("winget install Microsoft.PowerShell"));
        assert!(cmd_en.contains(r".pengj-templates\scripts\doctor.cmd"));
        assert!(
            !crate::i18n_audit::contains_han(&cmd_en),
            "英文 doctor.cmd 不得出现汉字"
        );
        assert!(bare.contains("git clone <repo-url>"));
        assert!(!bare.contains("git clone --recursive"));
        assert!(!bare.contains("若仓库含子模块"));
        assert!(!bare.contains("pengj-templates-cli"));
        assert!(!bare.contains("## 3."));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn contributing_md_preserves_custom_content_on_update_and_legacy_prepend() {
        let templates =
            Templates::new(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../templates"));
        let tmp = std::env::temp_dir().join(format!(
            "pengj-contrib-upd-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let layers = vec!["common".to_string(), "just".to_string()];
        let mut options = BTreeMap::new();
        options.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(&templates, "proj_managed", &layers, options.clone(), &tmp).unwrap();
        let proj = tmp.join("proj_managed");

        let custom_section = "
## 本项目专属流程

- 提 PR 前请补充设计说明。
- 自定义数据目录：`data/`。
";
        let old_block = "<!-- PENGJ_TEMPLATE_START -->
# 旧版贡献指南
<!-- PENGJ_TEMPLATE_END -->
";
        write_test_file(
            proj.join("CONTRIBUTING.md"),
            format!("{old_block}{custom_section}"),
        )
        .unwrap();
        let mut manifest = ProjectManifest::load(&proj).unwrap();
        let disk_bytes = std::fs::read(proj.join("CONTRIBUTING.md")).unwrap();
        manifest
            .files
            .insert("CONTRIBUTING.md".to_string(), sha256_hex(&disk_bytes));
        manifest.save(&proj).unwrap();

        let rep = update_project(&templates, &proj).unwrap();
        assert!(
            rep.updated.iter().any(|f| f == "CONTRIBUTING.md"),
            "块内变更应更新 CONTRIBUTING.md，实际: {:?}",
            rep
        );
        let merged = std::fs::read_to_string(proj.join("CONTRIBUTING.md")).unwrap();
        assert!(
            merged.contains("sh .pengj-templates/scripts/doctor.sh"),
            "块内应更新为最新模板内容"
        );
        assert!(!merged.contains("旧版贡献指南"), "旧块内容应被替换");
        assert!(
            merged.ends_with(custom_section),
            "块外用户自定义内容必须 100% 逐字节保留，实际:
{merged}"
        );

        generate(&templates, "proj_legacy", &layers, options, &tmp).unwrap();
        let legacy_proj = tmp.join("proj_legacy");
        let legacy_custom = "# Legacy Contributing Guide

- Keep every single line here.
";
        write_test_file(legacy_proj.join("CONTRIBUTING.md"), legacy_custom).unwrap();
        let mut legacy_manifest = ProjectManifest::load(&legacy_proj).unwrap();
        legacy_manifest.files.remove("CONTRIBUTING.md");
        legacy_manifest.save(&legacy_proj).unwrap();

        let legacy_rep = update_project(&templates, &legacy_proj).unwrap();
        let legacy_merged = std::fs::read_to_string(legacy_proj.join("CONTRIBUTING.md")).unwrap();
        assert!(
            legacy_merged.starts_with("<!-- PENGJ_TEMPLATE_START -->"),
            "无锚点存量 CONTRIBUTING.md 应置顶插入托管块"
        );
        assert!(
            legacy_merged.ends_with(legacy_custom),
            "无锚点存量 CONTRIBUTING.md 原有内容应 100% 保留在块下方"
        );
        assert!(
            legacy_rep
                .needs_review
                .iter()
                .any(|f| f.starts_with("CONTRIBUTING.md")),
            "首次向无锚点文件置顶注入应计入 needs_review，实际: {:?}",
            legacy_rep.needs_review
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn contributing_and_doctor_scripts_auto_detect_repo_meta() {
        let templates = real_templates();
        let tmp = std::env::temp_dir().join(format!(
            "pengj-contrib-meta-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let layers = vec!["common".to_string(), "just".to_string()];
        let mut options = BTreeMap::new();
        options.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(&templates, "meta_proj", &layers, options, &tmp).unwrap();
        let proj = tmp.join("meta_proj");

        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(&proj)
                .arg("init")
                .status()
                .unwrap()
                .success()
        );
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(&proj)
                .args([
                    "remote",
                    "add",
                    "origin",
                    "git@github.com:acme/meta-proj.git",
                ])
                .status()
                .unwrap()
                .success()
        );

        update_project(&templates, &proj).unwrap();
        let contrib_no_sub = std::fs::read_to_string(proj.join("CONTRIBUTING.md")).unwrap();
        assert!(
            contrib_no_sub.contains("git clone https://github.com/acme/meta-proj.git"),
            "应自动归一化 origin 为 HTTPS URL: {contrib_no_sub}"
        );
        assert!(
            !contrib_no_sub.contains("git clone --recursive"),
            "无子模块时不应出现 --recursive: {contrib_no_sub}"
        );

        std::fs::write(
            proj.join(".gitmodules"),
            "[submodule \"ext\"]\n\tpath = ext\n\turl = https://github.com/acme/ext.git\n",
        )
        .unwrap();
        update_project(&templates, &proj).unwrap();
        let contrib_with_sub = std::fs::read_to_string(proj.join("CONTRIBUTING.md")).unwrap();
        assert!(
            contrib_with_sub
                .contains("git clone --recursive https://github.com/acme/meta-proj.git"),
            "存在非空 .gitmodules 时应自动切换为 --recursive: {contrib_with_sub}"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(proj.join(".pengj-templates/scripts/doctor.sh"))
                .unwrap()
                .permissions()
                .mode();
            assert!(
                mode & 0o111 != 0,
                "doctor.sh 必须保留可执行权限位，实际模式: {mode:o}"
            );
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn setup_scripts_bilingual_executable_and_doctor_readonly() {
        let templates = real_templates();
        let tmp = std::env::temp_dir().join(format!(
            "pengj-setup-scripts-{}-{}",
            std::process::id(),
            unique_id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let layers = vec!["common".to_string()];

        for (lang_str, expected_lang) in [
            ("zh", crate::i18n_audit::Lang::Zh),
            ("en", crate::i18n_audit::Lang::En),
        ] {
            let proj_name = format!("setup_proj_{lang_str}");
            let mut options = BTreeMap::new();
            options.insert("skill_lang".to_string(), serde_json::json!(lang_str));
            generate(&templates, &proj_name, &layers, options, &tmp).unwrap();
            let proj = tmp.join(&proj_name);

            let setup_sh_path = proj.join(".pengj-templates/scripts/setup.sh");
            let setup_cmd_path = proj.join(".pengj-templates/scripts/setup.cmd");
            assert!(setup_sh_path.is_file(), "{lang_str} 应生成 setup.sh");
            assert!(setup_cmd_path.is_file(), "{lang_str} 应生成 setup.cmd");

            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&setup_sh_path)
                    .unwrap()
                    .permissions()
                    .mode();
                assert!(
                    mode & 0o111 != 0,
                    "{lang_str} 的 setup.sh 必须保留可执行权限位，实际模式: {mode:o}"
                );
            }

            let setup_sh = std::fs::read_to_string(&setup_sh_path).unwrap();
            assert!(setup_sh.starts_with("#!/bin/sh\n"));
            assert!(setup_sh.contains("${XDG_DATA_HOME:-$HOME/.local/share}/pengj-templates/bin"));
            assert!(setup_sh.contains("--dry-run"));
            assert!(setup_sh.contains(
                "curl -fsSL https://github.com/pengjiaxusz/pengj-templates/releases/latest/download/install.sh | sh"
            ));
            assert!(setup_sh.contains(
                "wget -qO- https://github.com/pengjiaxusz/pengj-templates/releases/latest/download/install.sh | sh"
            ));
            assert!(setup_sh.contains("GITHUB_PATH"));
            assert!(setup_sh.contains(r#"exec pengj-templates-cli setup --dir . "$@""#));

            let setup_cmd_bytes = std::fs::read(&setup_cmd_path).unwrap();
            assert!(
                !setup_cmd_bytes.starts_with(&[0xEF, 0xBB, 0xBF]),
                "{lang_str} 的 setup.cmd 不得带 UTF-8 BOM"
            );
            let setup_cmd = String::from_utf8(setup_cmd_bytes).unwrap();
            assert!(
                setup_cmd.contains("\r\n"),
                "{lang_str} 的 setup.cmd 必须使用 CRLF 换行"
            );
            assert!(
                !setup_cmd.replace("\r\n", "").contains('\n'),
                "{lang_str} 的 setup.cmd 不得混入孤立 LF"
            );
            assert!(setup_cmd.starts_with("@echo off\r\n"));
            assert!(setup_cmd.contains("setlocal EnableExtensions\r\n"));
            assert!(setup_cmd.contains("chcp 65001 >nul\r\n"));
            assert!(setup_cmd.contains(r"%LOCALAPPDATA%\pengj-templates\bin"));
            assert!(setup_cmd.contains("--dry-run"));
            assert!(setup_cmd.contains(
                r#"powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://github.com/pengjiaxusz/pengj-templates/releases/latest/download/install.ps1 | iex""#
            ));
            assert!(setup_cmd.contains("GITHUB_PATH"));
            assert!(setup_cmd.contains("pengj-templates-cli setup --dir . %*"));

            if expected_lang == crate::i18n_audit::Lang::Zh {
                assert!(
                    crate::i18n_audit::contains_han(&setup_sh),
                    "中文 setup.sh 必须含汉字"
                );
                assert!(
                    crate::i18n_audit::contains_han(&setup_cmd),
                    "中文 setup.cmd 必须含汉字"
                );
            } else {
                assert!(
                    !crate::i18n_audit::contains_han(&setup_sh),
                    "英文 setup.sh 不得含汉字"
                );
                assert!(
                    !crate::i18n_audit::contains_han(&setup_cmd),
                    "英文 setup.cmd 不得含汉字"
                );
            }

            let audit = crate::i18n_audit::audit_generated(&proj, expected_lang);
            assert!(
                !audit.has_violations(),
                "{lang_str} 项目双向语言审计应零违规，实际: {:?}",
                audit.findings
            );

            let doctor_sh =
                std::fs::read_to_string(proj.join(".pengj-templates/scripts/doctor.sh")).unwrap();
            for line in doctor_sh.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("echo ") {
                    continue;
                }
                assert!(
                    !trimmed.contains("curl") && !trimmed.contains("wget"),
                    "{lang_str} 的 doctor.sh 非提示行不得包含下载命令: {trimmed}"
                );
            }

            let doctor_cmd =
                std::fs::read_to_string(proj.join(".pengj-templates/scripts/doctor.cmd")).unwrap();
            for line in doctor_cmd.lines() {
                let trimmed = line.trim();
                let lower = trimmed.to_ascii_lowercase();
                if trimmed.is_empty()
                    || lower.starts_with("rem ")
                    || lower.starts_with("echo ")
                    || lower.starts_with(">&2 echo")
                {
                    continue;
                }
                assert!(
                    !lower.contains("powershell")
                        && !lower.contains("irm ")
                        && !lower.contains("iex"),
                    "{lang_str} 的 doctor.cmd 非提示行不得包含下载命令: {trimmed}"
                );
            }
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }
    #[test]
    fn delta_release_layer_end_to_end_generate_add_layer_and_update_ignore() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp =
            std::env::temp_dir().join(format!("pengj-delta-release-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        for (name, lang_str, expected_lang) in [
            ("delta_zh", "zh", crate::i18n_audit::Lang::Zh),
            ("delta_en", "en", crate::i18n_audit::Lang::En),
        ] {
            let mut options = BTreeMap::new();
            options.insert("skill_lang".to_string(), serde_json::json!(lang_str));
            options.insert("skills".to_string(), serde_json::json!(["git-workflow"]));
            let layers = vec!["agent".to_string(), "delta-release".to_string()];
            generate(&templates, name, &layers, options, &tmp).unwrap();

            let proj = tmp.join(name);
            assert!(proj.join(".pengj-templates/delta-release.toml").is_file());
            assert!(
                proj.join(".pengj-templates/just/delta-release.just")
                    .is_file()
            );
            assert!(
                !proj.join(".pengj-templates/ci-worker.toml").exists(),
                "{name} 未启用 ci-worker 层时，delta-release 不应硬拉入 ci-worker.toml"
            );
            assert!(
                proj.join(".agents/skills/delta-release/SKILL.md").is_file(),
                "{name} 应通过 layer.toml 声明式联动生成 delta-release 技能"
            );

            let justfile = std::fs::read_to_string(proj.join("justfile")).unwrap();
            assert!(
                justfile.contains("import '.pengj-templates/just/delta-release.just'"),
                "{name} 的 justfile 必须条件导入 delta-release.just"
            );

            let audit = crate::i18n_audit::audit_generated(&proj, expected_lang);
            assert!(
                !audit.has_violations(),
                "{name} 双向语言审计违规: {:?}",
                audit.findings
            );
        }

        let proj = tmp.join("delta_zh");
        let cfg_path = proj.join(".pengj-templates/delta-release.toml");
        let custom_content = "# PENGJ_TEMPLATE_START\n# 旧的过期说明\n# PENGJ_TEMPLATE_END\n\nchannel = \"beta\"\nwindow = 5\npatch_threshold = 0.65\ncompression = \"none\"\nmanifest_prefix = \"custom-manifest\"\nimmutable_components = [\"runtime\"]\ndelta_targets = [\"myapp\"]\n";
        std::fs::write(&cfg_path, custom_content).unwrap();

        update_project(&templates, &proj).unwrap();
        let after = std::fs::read_to_string(&cfg_path).unwrap();
        assert!(!after.contains("旧的过期说明"), "受管说明块应被模板刷新");
        assert!(
            after.contains("channel = \"beta\""),
            "用户配置值必须冻结保留"
        );
        assert!(after.contains("window = 5"), "用户配置值必须冻结保留");
        assert!(
            after.contains("delta_targets = [\"myapp\"]"),
            "用户配置值必须冻结保留"
        );

        let mut opts = BTreeMap::new();
        opts.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(
            &templates,
            "existing_app",
            &[
                "common".to_string(),
                "agent".to_string(),
                "just".to_string(),
            ],
            opts,
            &tmp,
        )
        .unwrap();
        let existing = tmp.join("existing_app");
        assert!(
            !existing
                .join(".pengj-templates/delta-release.toml")
                .exists()
        );

        add_layers_to_project(
            &templates,
            &existing,
            &["delta-release".to_string()],
            &UpdateOptions::default(),
        )
        .unwrap();
        assert!(
            existing
                .join(".pengj-templates/delta-release.toml")
                .is_file()
        );
        assert!(
            existing
                .join(".pengj-templates/just/delta-release.just")
                .is_file()
        );
        assert!(
            existing
                .join(".agents/skills/delta-release/SKILL.md")
                .is_file()
        );
        let existing_just = std::fs::read_to_string(existing.join("justfile")).unwrap();
        assert!(existing_just.contains("import '.pengj-templates/just/delta-release.just'"));
        assert!(
            !existing.join(".pengj-templates/ci-worker.toml").exists(),
            "开源仓增量加入 delta-release 层不应拉入 ci-worker.toml"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn release_just_dual_track_routing_and_i18n_audit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp = std::env::temp_dir().join(format!(
            "pengj-release-just-dual-track-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        for (name, lang_str, expected_lang) in [
            ("private_zh", "zh", crate::i18n_audit::Lang::Zh),
            ("private_en", "en", crate::i18n_audit::Lang::En),
        ] {
            let mut options = BTreeMap::new();
            options.insert("skill_lang".to_string(), serde_json::json!(lang_str));
            let layers = vec![
                "common".to_string(),
                "just".to_string(),
                "ci-worker".to_string(),
            ];
            generate(&templates, name, &layers, options, &tmp).unwrap();

            let proj = tmp.join(name);
            let justfile = std::fs::read_to_string(proj.join("justfile")).unwrap();
            assert!(
                justfile.contains("import '.pengj-templates/just/release.just'"),
                "{name} 的 justfile 托管块必须自动导入 release.just"
            );

            let release_just =
                std::fs::read_to_string(proj.join(".pengj-templates/just/release.just")).unwrap();
            assert!(release_just.contains(r#"release VERSION="" REF="":"#));
            assert!(release_just.contains(r#"release-draft VERSION="" REF="":"#));
            assert!(release_just.contains(r#"release-dry VERSION="" REF="":"#));
            assert!(
                release_just.contains("release-run.yml")
                    && release_just.contains("ci-worker-")
                    && release_just.contains("CI_WORKER_REPO"),
                "{name} 必须路由至代理仓 release-run.yml: {release_just}"
            );
            assert!(
                !release_just.contains("workflow run release.yml"),
                "{name} 不应包含公开仓本仓 release.yml 路由"
            );

            let audit = crate::i18n_audit::audit_generated(&proj, expected_lang);
            assert!(
                !audit.has_violations(),
                "{name} 双向语言审计违规: {:?}",
                audit.findings
            );
        }

        for (name, lang_str, expected_lang) in [
            ("public_zh", "zh", crate::i18n_audit::Lang::Zh),
            ("public_en", "en", crate::i18n_audit::Lang::En),
        ] {
            let mut options = BTreeMap::new();
            options.insert("skill_lang".to_string(), serde_json::json!(lang_str));
            let layers = vec![
                "common".to_string(),
                "just".to_string(),
                "rust-ci".to_string(),
            ];
            generate(&templates, name, &layers, options, &tmp).unwrap();

            let proj = tmp.join(name);
            let justfile = std::fs::read_to_string(proj.join("justfile")).unwrap();
            assert!(
                justfile.contains("import '.pengj-templates/just/release.just'"),
                "{name} 的 justfile 托管块必须自动导入 release.just"
            );

            let release_just =
                std::fs::read_to_string(proj.join(".pengj-templates/just/release.just")).unwrap();
            assert!(release_just.contains(r#"release VERSION="" REF="":"#));
            assert!(release_just.contains(r#"release-draft VERSION="" REF="":"#));
            assert!(release_just.contains(r#"release-dry VERSION="" REF="":"#));
            assert!(
                release_just.contains("workflow run release.yml")
                    && release_just.contains("tag_name")
                    && release_just.contains("target_ref")
                    && release_just.contains("draft=true")
                    && release_just.contains("dry_run=true"),
                "{name} 必须路由至本仓 release.yml 并支持 draft/dry_run/target_ref: {release_just}"
            );
            assert!(
                !release_just.contains("release-run.yml"),
                "{name} 不应包含代理仓 release-run.yml 路由"
            );

            let audit = crate::i18n_audit::audit_generated(&proj, expected_lang);
            assert!(
                !audit.has_violations(),
                "{name} 双向语言审计违规: {:?}",
                audit.findings
            );
        }

        let mut opts = BTreeMap::new();
        opts.insert("skill_lang".to_string(), serde_json::json!("zh"));
        generate(
            &templates,
            "local_only",
            &["common".to_string(), "just".to_string()],
            opts,
            &tmp,
        )
        .unwrap();
        let local_dir = tmp.join("local_only");
        let local_just = std::fs::read_to_string(local_dir.join("justfile")).unwrap();
        assert!(
            !local_just.contains("import '.pengj-templates/just/release.just'"),
            "未选任何 CI 层时 justfile 不应导入 release.just"
        );

        add_layers_to_project(
            &templates,
            &local_dir,
            &["ci-worker".to_string()],
            &UpdateOptions::default(),
        )
        .unwrap();
        let upgraded_just = std::fs::read_to_string(local_dir.join("justfile")).unwrap();
        assert!(
            upgraded_just.contains("import '.pengj-templates/just/release.just'"),
            "增量加入 ci-worker 层后 justfile 必须自动导入 release.just"
        );
        let upgraded_release =
            std::fs::read_to_string(local_dir.join(".pengj-templates/just/release.just")).unwrap();
        assert!(
            upgraded_release.contains("release-run.yml"),
            "增量加入 ci-worker 层后 release.just 必须切换为代理仓轨道"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn release_layer_modes_update_ignore_and_i18n_audit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp =
            std::env::temp_dir().join(format!("pengj-release-layer-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let cases = [
            ("cli_zh", "zh", crate::i18n_audit::Lang::Zh, "cli", false),
            ("cli_en", "en", crate::i18n_audit::Lang::En, "cli", false),
            (
                "desktop_zh",
                "zh",
                crate::i18n_audit::Lang::Zh,
                "desktop",
                true,
            ),
            (
                "desktop_en",
                "en",
                crate::i18n_audit::Lang::En,
                "desktop",
                true,
            ),
            (
                "library_zh",
                "zh",
                crate::i18n_audit::Lang::Zh,
                "library",
                false,
            ),
            (
                "library_en",
                "en",
                crate::i18n_audit::Lang::En,
                "library",
                false,
            ),
        ];

        for (name, lang_str, expected_lang, mode, with_delta) in cases {
            let mut options = BTreeMap::new();
            options.insert("skill_lang".to_string(), serde_json::json!(lang_str));
            options.insert("release_mode".to_string(), serde_json::json!(mode));
            let mut layers = vec!["release".to_string()];
            if with_delta {
                layers.push("delta-release".to_string());
            }
            generate(&templates, name, &layers, options, &tmp).unwrap();

            let proj = tmp.join(name);
            assert!(
                !proj.join(".pengj-templates/ci-worker.toml").exists(),
                "{name} 开源发版层不应拉入 ci-worker.toml"
            );

            let manifest_raw =
                std::fs::read_to_string(proj.join(".pengj-templates/release.toml")).unwrap();
            assert!(manifest_raw.contains("# PENGJ_TEMPLATE_START"));
            assert!(manifest_raw.contains("# PENGJ_TEMPLATE_END"));

            let doc: toml::Value = toml::from_str(&manifest_raw).unwrap_or_else(|e| {
                panic!("{name} 的 release.toml 须为合法 TOML: {e}\n{manifest_raw}")
            });
            assert_eq!(doc["version"].as_integer(), Some(1));
            assert_eq!(doc["mode"].as_str(), Some(mode));
            assert_eq!(
                doc["release"]["symbols"]["forbid_in_user_packages"].as_bool(),
                Some(true)
            );
            assert_eq!(
                doc["release"]["notes"]["curated_dir"].as_str(),
                Some("docs/release-notes")
            );
            assert_eq!(
                doc["release"]["delta"]["enabled"].as_bool(),
                Some(with_delta)
            );

            match mode {
                "cli" => {
                    assert_eq!(doc["release"]["profile"].as_str(), Some("release"));
                    assert_eq!(
                        doc["release"]["symbols"]["separate_archive"].as_bool(),
                        Some(false)
                    );
                    assert_eq!(doc["release"]["targets"].as_array().map(Vec::len), Some(4));
                }
                "desktop" => {
                    assert_eq!(doc["release"]["profile"].as_str(), Some("dist"));
                    assert_eq!(
                        doc["release"]["symbols"]["separate_archive"].as_bool(),
                        Some(true)
                    );
                    assert_eq!(doc["release"]["targets"].as_array().map(Vec::len), Some(2));
                }
                "library" => {
                    assert_eq!(doc["release"]["binary_name"].as_str(), Some(""));
                    assert_eq!(
                        doc["release"]["library"]["publish_crates_io"].as_bool(),
                        Some(false)
                    );
                    assert_eq!(doc["release"]["targets"].as_array().map(Vec::len), Some(0));
                }
                _ => unreachable!(),
            }

            let wf = std::fs::read_to_string(proj.join(".github/workflows/release.yml")).unwrap();
            assert!(wf.contains(
                "pengjiaxusz/pengj-templates/.github/workflows/release-manual-reusable.yml@main"
            ));
            assert!(wf.contains("secrets: inherit"));
            assert!(wf.contains("tag_name:"));
            assert!(wf.contains("target_ref:"));
            assert!(wf.contains("draft:"));
            assert!(wf.contains("dry_run:"));

            let justfile = std::fs::read_to_string(proj.join("justfile")).unwrap();
            assert!(justfile.contains("import '.pengj-templates/just/release.just'"));

            let audit = crate::i18n_audit::audit_generated(&proj, expected_lang);
            assert!(
                !audit.has_violations(),
                "{name} 双向语言审计违规: {:?}",
                audit.findings
            );
        }

        let desktop_proj = tmp.join("desktop_zh");
        let cfg_path = desktop_proj.join(".pengj-templates/release.toml");
        let custom_cfg = "# PENGJ_TEMPLATE_START\n# 旧版发版说明\n# PENGJ_TEMPLATE_END\n\nversion = 1\nmode = \"desktop\"\n\n[release]\npackage_name = \"custom-app\"\nbinary_name = \"custom-app\"\nsmoke_cmd = \"./custom-app --version\"\n";
        std::fs::write(&cfg_path, custom_cfg).unwrap();

        update_project(&templates, &desktop_proj).unwrap();
        let after = std::fs::read_to_string(&cfg_path).unwrap();
        assert!(!after.contains("旧版发版说明"), "受管说明块应随更新刷新");
        assert!(
            after.contains("package_name = \"custom-app\""),
            "用户自定义配置字段必须保留"
        );
        assert!(
            after.contains("smoke_cmd = \"./custom-app --version\""),
            "用户自定义冒烟命令必须保留"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn auto_release_dual_track_routing_and_private_compat() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp = std::env::temp_dir().join(format!(
            "pengj-auto-release-dual-track-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        for (name, lang_str, expected_lang) in [
            ("oss_zh", "zh", crate::i18n_audit::Lang::Zh),
            ("oss_en", "en", crate::i18n_audit::Lang::En),
        ] {
            let mut options = BTreeMap::new();
            options.insert("skill_lang".to_string(), serde_json::json!(lang_str));
            let layers = vec!["release".to_string(), "auto-release".to_string()];
            generate(&templates, name, &layers, options, &tmp).unwrap();

            let proj = tmp.join(name);
            let wf =
                std::fs::read_to_string(proj.join(".github/workflows/scheduled-auto-release.yml"))
                    .unwrap();
            assert!(wf.contains("dispatch_mode: templates"));
            assert!(wf.contains("release_workflow: release.yml"));
            assert!(!wf.contains("dispatch_mode: ci-worker"));

            let audit = crate::i18n_audit::audit_generated(&proj, expected_lang);
            assert!(
                !audit.has_violations(),
                "{name} 双向语言审计违规: {:?}",
                audit.findings
            );
        }

        for (name, lang_str, expected_lang) in [
            ("priv_zh", "zh", crate::i18n_audit::Lang::Zh),
            ("priv_en", "en", crate::i18n_audit::Lang::En),
        ] {
            let mut options = BTreeMap::new();
            options.insert("skill_lang".to_string(), serde_json::json!(lang_str));
            let layers = vec![
                "ci-worker".to_string(),
                "delta-release".to_string(),
                "auto-release".to_string(),
            ];
            generate(&templates, name, &layers, options, &tmp).unwrap();

            let proj = tmp.join(name);
            assert!(proj.join(".pengj-templates/ci-worker.toml").is_file());
            assert!(proj.join(".pengj-templates/delta-release.toml").is_file());
            let wf =
                std::fs::read_to_string(proj.join(".github/workflows/scheduled-auto-release.yml"))
                    .unwrap();
            assert!(wf.contains("dispatch_mode: ci-worker"));
            assert!(wf.contains("release_workflow: release-run.yml"));
            assert!(!wf.contains("dispatch_mode: templates"));

            let audit = crate::i18n_audit::audit_generated(&proj, expected_lang);
            assert!(
                !audit.has_violations(),
                "{name} 双向语言审计违规: {:?}",
                audit.findings
            );
        }

        let oss_proj = tmp.join("oss_zh");
        let auto_cfg = oss_proj.join(".pengj-templates/auto-release.toml");
        let custom_auto = "# PENGJ_TEMPLATE_START\n# 旧版自动发版说明\n# PENGJ_TEMPLATE_END\n\n[release]\ntag_prefix = \"v\"\n\n[release.auto]\nenabled = false\nmin_commits = 7\n";
        std::fs::write(&auto_cfg, custom_auto).unwrap();
        update_project(&templates, &oss_proj).unwrap();
        let after_auto = std::fs::read_to_string(&auto_cfg).unwrap();
        assert!(!after_auto.contains("旧版自动发版说明"));
        assert!(after_auto.contains("min_commits = 7"));
        assert!(after_auto.contains("enabled = false"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rust_baseline_templates_profiles_stack_hakari_nextest_and_i18n() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        let templates = Templates::new(&root);
        let tmp = std::env::temp_dir().join(format!("pengj-rust-baseline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let assert_valid_toml = |path: &Path| -> toml::Value {
            let text = std::fs::read_to_string(path).unwrap();
            toml::from_str(&text)
                .unwrap_or_else(|e| panic!("{} 必须是合法 TOML: {e}\n{text}", path.display()))
        };

        for (name, lang_str, expected_lang, use_lld, desktop) in [
            ("cli_zh", "zh", crate::i18n_audit::Lang::Zh, true, false),
            ("cli_en", "en", crate::i18n_audit::Lang::En, true, false),
            (
                "cli_no_lld",
                "en",
                crate::i18n_audit::Lang::En,
                false,
                false,
            ),
            ("cli_desktop", "zh", crate::i18n_audit::Lang::Zh, true, true),
        ] {
            let mut options = BTreeMap::new();
            options.insert("repo_lang".to_string(), serde_json::json!(lang_str));
            options.insert("use_lld".to_string(), serde_json::json!(use_lld));
            let mut layers = vec!["common".to_string(), "just".to_string(), "rust".to_string()];
            if desktop {
                layers.push("visual-delivery".to_string());
            }
            generate(&templates, name, &layers, options, &tmp).unwrap();

            let proj = tmp.join(name);
            let cargo_cfg = assert_valid_toml(&proj.join(".cargo/config.toml"));
            let win_flags = cargo_cfg["target"]["x86_64-pc-windows-msvc"]["rustflags"]
                .as_array()
                .expect("Windows MSVC rustflags 必须存在");
            assert!(
                win_flags
                    .iter()
                    .any(|v| v.as_str() == Some("link-arg=/STACK:8388608")),
                "{name} 必须包含 Windows 8 MiB 主线程栈参数: {win_flags:?}"
            );
            if use_lld {
                assert_eq!(
                    cargo_cfg["target"]["x86_64-pc-windows-msvc"]["linker"].as_str(),
                    Some("rust-lld")
                );
                assert!(
                    win_flags
                        .iter()
                        .any(|v| v.as_str() == Some("link-arg=/pdbpagesize:16384"))
                );
                assert!(win_flags.iter().any(|v| v.as_str() == Some("threads=4")));
                assert_eq!(
                    cargo_cfg["target"]["x86_64-unknown-linux-gnu"]["linker"].as_str(),
                    Some("cc")
                );
            }
            assert_eq!(
                cargo_cfg["unstable"]["embed-metadata"].as_bool(),
                Some(false)
            );

            let cargo_toml = assert_valid_toml(&proj.join("Cargo.toml"));
            assert_eq!(
                cargo_toml["profile"]["dev"]["debug"].as_str(),
                Some("line-tables-only")
            );
            assert_eq!(
                cargo_toml["profile"]["dev"]["package"]["*"]["opt-level"].as_integer(),
                Some(2)
            );
            assert_eq!(
                cargo_toml["profile"]["dev"]["package"]["*"]["debug"].as_integer(),
                Some(0)
            );
            assert_eq!(
                cargo_toml["profile"]["test"]["debug"].as_str(),
                Some("line-tables-only")
            );
            assert_eq!(
                cargo_toml["profile"]["test"]["package"]["*"]["opt-level"].as_integer(),
                Some(2)
            );
            assert_eq!(
                cargo_toml["profile"]["test"]["package"]["*"]["debug"].as_integer(),
                Some(0)
            );
            assert_eq!(
                cargo_toml["profile"]["release"]["lto"].as_str(),
                Some("off")
            );
            assert_eq!(
                cargo_toml["profile"]["release"]["codegen-units"].as_integer(),
                Some(16)
            );
            assert_eq!(
                cargo_toml["profile"]["release"]["incremental"].as_bool(),
                Some(true)
            );
            assert_eq!(
                cargo_toml["profile"]["release"]["debug"].as_integer(),
                Some(0)
            );
            assert_eq!(
                cargo_toml["profile"]["rel-diag"]["debug"].as_str(),
                Some("line-tables-only")
            );
            assert_eq!(
                cargo_toml["profile"]["dist"]["opt-level"].as_integer(),
                Some(3)
            );
            assert_eq!(cargo_toml["profile"]["dist"]["lto"].as_str(), Some("thin"));
            assert_eq!(
                cargo_toml["profile"]["dist"]["codegen-units"].as_integer(),
                Some(16)
            );
            assert_eq!(
                cargo_toml["profile"]["dist"]["incremental"].as_bool(),
                Some(false)
            );
            if desktop {
                assert_eq!(
                    cargo_toml["profile"]["dist"]["debug"].as_str(),
                    Some("line-tables-only")
                );
                assert_eq!(
                    cargo_toml["profile"]["dist"]["strip"].as_bool(),
                    Some(false)
                );
            } else {
                assert_eq!(cargo_toml["profile"]["dist"]["debug"].as_integer(), Some(0));
                assert_eq!(cargo_toml["profile"]["dist"]["strip"].as_bool(), Some(true));
            }

            let nextest_raw = std::fs::read_to_string(proj.join(".config/nextest.toml")).unwrap();
            assert!(nextest_raw.contains("gpu-timing"));
            assert!(nextest_raw.contains("headless-linux"));
            let nextest_toml = assert_valid_toml(&proj.join(".config/nextest.toml"));
            if desktop {
                assert_eq!(
                    nextest_toml["test-groups"]["gpu-timing"]["max-threads"].as_integer(),
                    Some(1)
                );
                assert_eq!(
                    nextest_toml["profile"]["headless-linux"]["inherits"].as_str(),
                    Some("default")
                );
            } else {
                assert!(nextest_toml.get("test-groups").is_none());
                assert!(nextest_toml["profile"].get("headless-linux").is_none());
            }

            assert!(!proj.join(".config/hakari.toml").exists());

            let audit = crate::i18n_audit::audit_generated(&proj, expected_lang);
            assert!(
                !audit.has_violations(),
                "{name} 双向语言审计违规: {:?}",
                audit.findings
            );
        }

        for (name, lang_str, expected_lang, desktop) in [
            ("ws_zh", "zh", crate::i18n_audit::Lang::Zh, false),
            ("ws_en", "en", crate::i18n_audit::Lang::En, false),
            ("ws_desktop_zh", "zh", crate::i18n_audit::Lang::Zh, true),
            ("ws_desktop_en", "en", crate::i18n_audit::Lang::En, true),
        ] {
            let mut options = BTreeMap::new();
            options.insert("repo_lang".to_string(), serde_json::json!(lang_str));
            options.insert("use_lld".to_string(), serde_json::json!(true));
            let mut layers = vec![
                "common".to_string(),
                "just".to_string(),
                "rust-workspace".to_string(),
            ];
            if desktop {
                layers.push("visual-delivery".to_string());
            }
            generate(&templates, name, &layers, options, &tmp).unwrap();

            let proj = tmp.join(name);
            let cargo_cfg = assert_valid_toml(&proj.join(".cargo/config.toml"));
            let win_flags = cargo_cfg["target"]["x86_64-pc-windows-msvc"]["rustflags"]
                .as_array()
                .expect("Windows MSVC rustflags 必须存在");
            assert!(
                win_flags
                    .iter()
                    .any(|v| v.as_str() == Some("link-arg=/STACK:8388608"))
            );
            assert!(
                win_flags
                    .iter()
                    .any(|v| v.as_str() == Some("link-arg=/pdbpagesize:16384"))
            );

            let cargo_toml = assert_valid_toml(&proj.join("Cargo.toml"));
            assert_eq!(cargo_toml["profile"]["test"]["debug"].as_integer(), Some(0));
            assert_eq!(
                cargo_toml["profile"]["test"]["package"]["*"]["opt-level"].as_integer(),
                Some(2)
            );
            assert_eq!(
                cargo_toml["profile"]["test"]["package"]["*"]["debug"].as_integer(),
                Some(0)
            );
            assert_eq!(
                cargo_toml["profile"]["release"]["opt-level"].as_integer(),
                Some(1)
            );
            assert_eq!(
                cargo_toml["profile"]["release"]["lto"].as_str(),
                Some("off")
            );
            assert_eq!(
                cargo_toml["profile"]["release"]["codegen-units"].as_integer(),
                Some(32)
            );
            assert_eq!(
                cargo_toml["profile"]["release"]["incremental"].as_bool(),
                Some(true)
            );
            assert_eq!(
                cargo_toml["profile"]["release"]["debug"].as_integer(),
                Some(0)
            );
            assert_eq!(
                cargo_toml["profile"]["release"]["package"]["*"]["opt-level"].as_integer(),
                Some(3)
            );
            assert_eq!(
                cargo_toml["profile"]["dist"]["opt-level"].as_integer(),
                Some(3)
            );
            assert_eq!(cargo_toml["profile"]["dist"]["lto"].as_str(), Some("thin"));
            if desktop {
                assert_eq!(
                    cargo_toml["profile"]["dist"]["debug"].as_str(),
                    Some("line-tables-only")
                );
                assert_eq!(
                    cargo_toml["profile"]["dist"]["strip"].as_bool(),
                    Some(false)
                );
            } else {
                assert_eq!(cargo_toml["profile"]["dist"]["debug"].as_integer(), Some(0));
                assert_eq!(cargo_toml["profile"]["dist"]["strip"].as_bool(), Some(true));
            }

            let hakari_path = proj.join(".config/hakari.toml");
            assert!(hakari_path.is_file(), "{name} 必须产出 .config/hakari.toml");
            let hakari_raw = std::fs::read_to_string(&hakari_path).unwrap();
            assert!(hakari_raw.contains("# PENGJ_TEMPLATE_START"));
            assert!(hakari_raw.contains("# PENGJ_TEMPLATE_END"));
            assert!(hakari_raw.contains("proc-macro"));
            assert!(hakari_raw.contains("ash"));
            assert!(hakari_raw.contains("sdl3-sys"));
            let hakari_toml = assert_valid_toml(&hakari_path);
            assert_eq!(
                hakari_toml["hakari-package"].as_str(),
                Some("workspace-hack")
            );
            assert_eq!(hakari_toml["resolver"].as_str(), Some("3"));

            let ws_just =
                std::fs::read_to_string(proj.join(".pengj-templates/just/rust-workspace.just"))
                    .unwrap();
            assert!(ws_just.contains("hakari:"));
            assert!(ws_just.contains("hakari-check:"));
            assert!(ws_just.contains("hakari-verify: hakari-check"));

            let nextest_toml = assert_valid_toml(&proj.join(".config/nextest.toml"));
            if desktop {
                assert_eq!(
                    nextest_toml["test-groups"]["gpu-timing"]["max-threads"].as_integer(),
                    Some(1)
                );
                let overrides = nextest_toml["profile"]["default"]["overrides"]
                    .as_array()
                    .expect("桌面 nextest 必须包含 default overrides");
                assert!(overrides.iter().any(|o| {
                    o["test-group"].as_str() == Some("gpu-timing")
                        && o["threads-required"].as_str() == Some("num-cpus")
                }));
                assert_eq!(
                    nextest_toml["profile"]["headless-linux"]["inherits"].as_str(),
                    Some("default")
                );
            } else {
                assert!(nextest_toml.get("test-groups").is_none());
                assert!(nextest_toml["profile"].get("headless-linux").is_none());
            }

            let audit = crate::i18n_audit::audit_generated(&proj, expected_lang);
            assert!(
                !audit.has_violations(),
                "{name} 双向语言审计违规: {:?}",
                audit.findings
            );
        }

        let ws_dir = tmp.join("ws_zh");
        let hakari_path = ws_dir.join(".config/hakari.toml");
        let custom_hakari = std::fs::read_to_string(&hakari_path)
            .unwrap()
            .replace(
                "hakari-package = \"workspace-hack\"",
                "hakari-package = \"custom-hack\"",
            )
            .replace("# 【本块由模板托管】", "# 【旧版受管说明】");
        std::fs::write(&hakari_path, custom_hakari).unwrap();
        update_project(&templates, &ws_dir).unwrap();
        let after_update = std::fs::read_to_string(&hakari_path).unwrap();
        assert!(
            after_update.contains("hakari-package = \"custom-hack\""),
            "hakari.toml 受 update_ignore 保护，用户配置不得被覆盖"
        );
        assert!(
            after_update.contains("# 【本块由模板托管】"),
            "hakari.toml 顶部受管说明块应在 update 时自动刷新"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn archetypes_dual_track_end_to_end_generate_idempotent_update_and_i18n_audit() {
        use crate::archetype::{Archetype, Visibility};

        let templates = real_templates();
        let tmp =
            std::env::temp_dir().join(format!("pengj-archetype-matrix-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let assert_valid_toml = |path: &Path| -> toml::Value {
            let text = std::fs::read_to_string(path).unwrap();
            toml::from_str(&text)
                .unwrap_or_else(|e| panic!("{} 必须是合法 TOML: {e}\n{text}", path.display()))
        };

        for archetype in Archetype::ALL {
            for visibility in Visibility::ALL {
                for (lang_str, expected_lang) in [
                    ("zh", crate::i18n_audit::Lang::Zh),
                    ("en", crate::i18n_audit::Lang::En),
                ] {
                    let project_name = format!(
                        "{}-{}-{}",
                        archetype.id().replace('-', "_"),
                        visibility.id(),
                        lang_str
                    );
                    let mut options = BTreeMap::new();
                    options.insert("repo_lang".to_string(), serde_json::json!(lang_str));
                    options.insert("use_lld".to_string(), serde_json::json!(true));

                    let report = generate_with_archetype(
                        &templates,
                        &project_name,
                        *archetype,
                        *visibility,
                        &[],
                        options,
                        &tmp,
                    )
                    .unwrap_or_else(|e| panic!("{project_name} 生成失败: {e}"));

                    assert_eq!(report.archetype.as_deref(), Some(archetype.id()));
                    assert_eq!(report.visibility.as_deref(), Some(visibility.id()));

                    let proj = tmp.join(&project_name);
                    let manifest = ProjectManifest::load(&proj).unwrap();
                    assert_eq!(manifest.archetype.as_deref(), Some(archetype.id()));
                    assert_eq!(manifest.visibility.as_deref(), Some(visibility.id()));
                    assert_eq!(manifest.archetype_preset(), Some(*archetype));
                    assert_eq!(manifest.visibility_track(), Some(*visibility));

                    assert!(manifest.layers.iter().any(|l| l == "worktree"));
                    assert!(manifest.layers.iter().any(|l| l == "bque"));
                    assert!(
                        !manifest.layers.iter().any(|l| l == "unbound-ui"),
                        "{project_name} 默认不得硬绑定 unbound-ui"
                    );

                    match visibility {
                        Visibility::Public => {
                            assert!(manifest.layers.iter().any(|l| l == "rust-ci"));
                            assert!(manifest.layers.iter().any(|l| l == "release"));
                            assert!(!manifest.layers.iter().any(|l| l == "ci-worker"));
                            assert!(proj.join(".pengj-templates/release.toml").is_file());
                            assert!(proj.join(".github/workflows/release.yml").is_file());
                        }
                        Visibility::Private => {
                            assert!(manifest.layers.iter().any(|l| l == "ci-worker"));
                            assert!(!manifest.layers.iter().any(|l| l == "release"));
                            assert!(!manifest.layers.iter().any(|l| l == "rust-ci"));
                            assert!(proj.join(".pengj-templates/ci-worker.toml").is_file());
                        }
                    }

                    let cargo_toml = assert_valid_toml(&proj.join("Cargo.toml"));
                    match archetype {
                        Archetype::RustCli => {
                            assert!(manifest.layers.iter().any(|l| l == "rust"));
                            assert!(!manifest.layers.iter().any(|l| l == "rust-workspace"));
                            assert!(!manifest.layers.iter().any(|l| l == "visual-delivery"));
                            assert!(!manifest.layers.iter().any(|l| l == "delta-release"));
                            assert!(manifest.layers.iter().any(|l| l == "auto-release"));
                            assert_eq!(
                                manifest
                                    .options
                                    .get("desktop_app")
                                    .and_then(|v| v.as_bool()),
                                Some(false)
                            );
                            assert_eq!(
                                cargo_toml["profile"]["dist"]["debug"].as_integer(),
                                Some(0)
                            );
                            assert_eq!(
                                cargo_toml["profile"]["dist"]["strip"].as_bool(),
                                Some(true)
                            );
                            if matches!(visibility, Visibility::Public) {
                                let rel =
                                    assert_valid_toml(&proj.join(".pengj-templates/release.toml"));
                                assert_eq!(rel["mode"].as_str(), Some("cli"));
                                assert_eq!(
                                    rel["release"]["symbols"]["separate_archive"].as_bool(),
                                    Some(false)
                                );
                                assert_eq!(
                                    rel["release"]["delta"]["enabled"].as_bool(),
                                    Some(false)
                                );
                            }
                        }
                        Archetype::RustLibWorkspace => {
                            assert!(manifest.layers.iter().any(|l| l == "rust-workspace"));
                            assert!(!manifest.layers.iter().any(|l| l == "visual-delivery"));
                            assert!(!manifest.layers.iter().any(|l| l == "delta-release"));
                            assert!(manifest.layers.iter().any(|l| l == "auto-release"));
                            assert!(proj.join(".config/hakari.toml").is_file());
                            assert_eq!(
                                manifest
                                    .options
                                    .get("desktop_app")
                                    .and_then(|v| v.as_bool()),
                                Some(false)
                            );
                            assert_eq!(
                                cargo_toml["profile"]["dist"]["debug"].as_integer(),
                                Some(0)
                            );
                            assert_eq!(
                                cargo_toml["profile"]["dist"]["strip"].as_bool(),
                                Some(true)
                            );
                            if matches!(visibility, Visibility::Public) {
                                let rel =
                                    assert_valid_toml(&proj.join(".pengj-templates/release.toml"));
                                assert_eq!(rel["mode"].as_str(), Some("library"));
                                assert_eq!(
                                    rel["release"]["delta"]["enabled"].as_bool(),
                                    Some(false)
                                );
                            }
                        }
                        Archetype::RustDesktopApp => {
                            assert!(manifest.layers.iter().any(|l| l == "rust-workspace"));
                            assert!(manifest.layers.iter().any(|l| l == "visual-delivery"));
                            assert!(manifest.layers.iter().any(|l| l == "delta-release"));
                            assert!(manifest.layers.iter().any(|l| l == "auto-release"));
                            assert!(proj.join(".config/hakari.toml").is_file());
                            assert!(proj.join(".github/visual-manifest.toml").is_file());
                            assert!(proj.join(".pengj-templates/delta-release.toml").is_file());
                            assert_eq!(
                                manifest
                                    .options
                                    .get("desktop_app")
                                    .and_then(|v| v.as_bool()),
                                Some(true)
                            );
                            assert_eq!(
                                cargo_toml["profile"]["dist"]["debug"].as_str(),
                                Some("line-tables-only")
                            );
                            assert_eq!(
                                cargo_toml["profile"]["dist"]["strip"].as_bool(),
                                Some(false)
                            );
                            let nextest = assert_valid_toml(&proj.join(".config/nextest.toml"));
                            assert!(nextest["test-groups"].get("gpu-timing").is_some());
                            assert!(nextest["profile"].get("headless-linux").is_some());
                            if matches!(visibility, Visibility::Public) {
                                let rel =
                                    assert_valid_toml(&proj.join(".pengj-templates/release.toml"));
                                assert_eq!(rel["mode"].as_str(), Some("desktop"));
                                assert_eq!(
                                    rel["release"]["symbols"]["separate_archive"].as_bool(),
                                    Some(true)
                                );
                                assert_eq!(
                                    rel["release"]["delta"]["enabled"].as_bool(),
                                    Some(true)
                                );
                            }
                        }
                    }

                    let audit =
                        crate::i18n_audit::audit_project_lang(&proj, Some(expected_lang)).unwrap();
                    assert!(
                        !audit.has_violations(),
                        "{project_name} 双向语言审计违规: {:?}",
                        audit.findings
                    );

                    let upd1 = update_project(&templates, &proj).unwrap();
                    assert!(
                        upd1.created.is_empty()
                            && upd1.conflicted.is_empty()
                            && upd1.removed.is_empty(),
                        "{project_name} 首次更新不得产生新增/冲突/移除: created={:?} conflicted={:?} removed={:?}",
                        upd1.created,
                        upd1.conflicted,
                        upd1.removed
                    );
                    let upd2 = update_project(&templates, &proj).unwrap();
                    assert!(
                        upd2.updated.is_empty()
                            && upd2.created.is_empty()
                            && upd2.conflicted.is_empty()
                            && upd2.removed.is_empty(),
                        "{project_name} 重复更新必须完全幂等: updated={:?} created={:?} conflicted={:?} removed={:?}",
                        upd2.updated,
                        upd2.created,
                        upd2.conflicted,
                        upd2.removed
                    );
                    let after_manifest = ProjectManifest::load(&proj).unwrap();
                    assert_eq!(after_manifest.archetype.as_deref(), Some(archetype.id()));
                    assert_eq!(after_manifest.visibility.as_deref(), Some(visibility.id()));
                }
            }
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn archetype_desktop_explicit_unbound_ui_and_adopt_preserves_metadata() {
        use crate::archetype::{Archetype, Visibility};

        let templates = real_templates();
        let tmp =
            std::env::temp_dir().join(format!("pengj-archetype-optin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        let report = generate_with_archetype(
            &templates,
            "desktop_with_ui",
            Archetype::RustDesktopApp,
            Visibility::Public,
            &["unbound-ui".to_string()],
            BTreeMap::new(),
            &tmp,
        )
        .unwrap();
        assert!(report.layers.iter().any(|l| l == "unbound-ui"));

        let proj = tmp.join("desktop_with_ui");
        let manifest = ProjectManifest::load(&proj).unwrap();
        let skills: Vec<String> = manifest
            .options
            .get("skills")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        assert!(skills.iter().any(|s| s == "unbound-ui-design"));
        assert!(skills.iter().any(|s| s == "unbound-ui-visual"));

        let adopt_dir = tmp.join("existing_lib");
        std::fs::create_dir_all(&adopt_dir).unwrap();
        let adopt_report = adopt_project_with_archetype(
            &templates,
            &adopt_dir,
            Archetype::RustLibWorkspace,
            Visibility::Private,
            &[],
            BTreeMap::new(),
            false,
        )
        .unwrap();
        assert_eq!(
            adopt_report.archetype.as_deref(),
            Some("rust-lib-workspace")
        );
        assert_eq!(adopt_report.visibility.as_deref(), Some("private"));

        add_layers_to_project(
            &templates,
            &adopt_dir,
            &["subrepo".to_string()],
            &UpdateOptions::default(),
        )
        .unwrap();
        let adopted_manifest = ProjectManifest::load(&adopt_dir).unwrap();
        assert_eq!(
            adopted_manifest.archetype.as_deref(),
            Some("rust-lib-workspace")
        );
        assert_eq!(adopted_manifest.visibility.as_deref(), Some("private"));
        assert!(adopted_manifest.layers.iter().any(|l| l == "subrepo"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn legacy_manifest_without_archetype_and_all_atomic_layers_stay_compatible() {
        let templates = real_templates();
        let all_layers: BTreeSet<String> = templates
            .list_layers()
            .unwrap()
            .into_iter()
            .map(|l| l.id)
            .collect();
        for expected in [
            "agent",
            "auto-release",
            "bque",
            "ci",
            "ci-worker",
            "common",
            "delta-release",
            "gate",
            "just",
            "release",
            "rust",
            "rust-ci",
            "rust-workspace",
            "subrepo",
            "unbound-ui",
            "visual-delivery",
            "vscode",
            "worktree",
        ] {
            assert!(
                all_layers.contains(expected),
                "原子层 {expected} 必须完整保留: {all_layers:?}"
            );
        }

        let tmp = std::env::temp_dir().join(format!("pengj-legacy-compat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join(".pengj-templates")).unwrap();

        let raw = r#"{
  "tool": "pengj-templates",
  "version": "0.97.0",
  "project_name": "legacy-app",
  "layers": ["common", "lefthook"],
  "options": { "repo_lang": "zh" },
  "generated_at": "2026-01-01T00:00:00Z",
  "files": {}
}"#;
        std::fs::write(tmp.join(crate::manifest::MANIFEST_FILE), raw).unwrap();

        let loaded = ProjectManifest::load(&tmp).unwrap();
        assert_eq!(loaded.archetype, None);
        assert_eq!(loaded.visibility, None);
        assert_eq!(loaded.archetype_preset(), None);
        assert_eq!(loaded.visibility_track(), None);

        let upd = update_project(&templates, &tmp).unwrap();
        assert!(upd.layers.iter().any(|l| l == "gate"));
        assert!(upd.layers.iter().any(|l| l == "ci"));

        let saved = std::fs::read_to_string(tmp.join(crate::manifest::MANIFEST_FILE)).unwrap();
        assert!(!saved.contains("\"archetype\""));
        assert!(!saved.contains("\"visibility\""));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
