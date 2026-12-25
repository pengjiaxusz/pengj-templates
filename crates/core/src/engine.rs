use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::context::RenderContext;
use crate::error::{CoreError, Result};
use crate::layer::{LAYER_META_FILE, LayerInfo, LayerMeta, SkillInfo};
use crate::manifest::ProjectManifest;
use crate::render::{is_text, render_text};

/// 模板根目录（磁盘上的 `templates/` 目录）。
///
/// 模板不再编译期嵌入二进制，而是运行时按该目录读取：
/// 增删层/文件无需重新编译，改完模板直接 re-run 即可。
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

    /// 递归收集某层目录下的所有文件，返回 层内相对路径（相对层根）-> 原始字节
    fn collect_files(&self, layer: &str) -> Result<Vec<(PathBuf, Vec<u8>)>> {
        let base = self.root.join(layer);
        let mut out = Vec::new();
        read_recursive(&base, &base, &mut out)?;
        Ok(out)
    }

    /// 各层元数据：层 id -> LayerMeta（模板根的直接子目录中带 layer.toml 的）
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

    /// 读取层元数据，并确认模板根确实是一份模板目录（至少含一个带 layer.toml 的层）。
    ///
    /// `Templates::new` 只记路径、不校验内容，指错目录时 `layer_metas()` 会安静地
    /// 返回空表；`update` 随后会把清单里的每个文件都当成「上游已删除」清掉。
    /// 把仓库根当成模板根（少写末尾的 `templates/`）就会命中这条路，因此凡是
    /// 会按层清单**动磁盘**或有诊断结论的入口，都先过这一关。
    pub fn require_layer_metas(&self) -> Result<BTreeMap<String, LayerMeta>> {
        let metas = self.layer_metas()?;
        if metas.is_empty() {
            return Err(CoreError::EmptyTemplateRoot(
                self.root.display().to_string(),
            ));
        }
        Ok(metas)
    }

    /// 列出所有可用层（模板根的直接子目录中带 layer.toml 的）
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

    /// 列出各层可用的技能（`.agents/skills/<name>/SKILL.md`）
    ///
    /// 描述从 SKILL.md 的 frontmatter 解析：先按 zh 语言渲染模板，再取 `description`
    /// 字段（支持 `description: >` / `description: >-` 折叠块）。解析失败时回退为空
    /// 字符串，不阻断整个列表。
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

    /// 解析选中的层，返回按依赖顺序排列的完整层列表（先依赖、后自己）
    pub fn resolve_layers(&self, selected: &[String]) -> Result<Vec<String>> {
        let metas = self.layer_metas()?;

        // 历史层名先映射到现名（lefthook -> gate），再校验存在性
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

    /// 解析选中的层，并应用层联动：`gate` 是本地钩子门禁，`ci` 是它的服务端兜底。
    ///
    /// 只选 `gate` 时自动补上 `ci`，否则「未装 CLI 的机器由服务端 CI 兜底」在
    /// 只选 gate 的项目里是假的。`ci` 层本身依赖 `gate`，补入不会引入循环。
    ///
    /// `audit` 刻意不走这里：它按 manifest 里实际记录的层巡检，避免存量项目在
    /// 首次 `update` 前被报「缺少 ci 文件」。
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

    /// 计算缺省 `options["skills"]` 时按已启用层聚合的默认技能清单。
    fn default_skills_for_layers(
        &self,
        ordered: &[String],
        available: &BTreeSet<String>,
    ) -> Result<Vec<String>> {
        let metas = self.layer_metas()?;
        Ok(default_skills_for_layers(ordered, &metas, available))
    }

    /// 把已启用层声明的配套技能并入已持久化的技能清单，返回本次补入的技能名。
    ///
    /// 四个入口（生成 / 纳管 / 更新 / 增量加层）都走这一条路径，注入结果因此一致。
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

/// 历史层名 -> 当前层名的别名表。
///
/// `lefthook` 层（Node 生态的 commitlint + lefthook + pnpm 钩子）已被
/// `gate` 层取代——纯 Rust 实现、零第三方依赖。老项目的 manifest 里仍写着
/// `lefthook`，更新时必须映射过来，否则层会被当成「已从模板中移除」而静默丢弃，
/// 老项目的提交门禁就此消失。
const LEGACY_LAYER_ALIASES: &[(&str, &str)] = &[("lefthook", "gate")];

/// 把层名映射到当前模板里的层名（历史别名 -> 现名）。
fn canonical_layer_id(id: &str) -> String {
    LEGACY_LAYER_ALIASES
        .iter()
        .find(|(old, _)| *old == id)
        .map(|(_, new)| (*new).to_string())
        .unwrap_or_else(|| id.to_string())
}

/// 解析 layer.toml（字节 -> 结构体）
fn parse_layer_meta(bytes: &[u8]) -> Result<LayerMeta> {
    let text = std::str::from_utf8(bytes).map_err(|e| CoreError::Render(e.to_string()))?;
    Ok(toml::from_str(text)?)
}

/// 递归读取 `base` 下（从 `dir` 开始）所有文件，写入相对 `base` 的路径与内容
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

/// 解析「语言变体文件」，`lang` 标记决定生成时取哪一份、输出时去掉标记。
///
/// 两种写法（都按语言各写一版完整文件，产物只保留命中那份，不含另一语言的分支）：
/// - `<stem>.<lang>.<ext>`：跟随文档语言轴 `skill_lang`（如 `foo.zh.js` / `foo.en.js`）
/// - `<stem>.commit.<lang>.<ext>`：跟随提交语言轴 `commit_zh`
///   （提交校验类脚本用它，避免「中文文档 + 英文提交」时选错校验实现）
///
/// 返回 `None` 表示该文件属于另一种语言，应整体跳过；非变体文件原样返回。
fn resolve_language_variant(rel: &Path, doc_lang: &str, commit_lang: &str) -> Option<PathBuf> {
    let Some(file_name) = rel.file_name().and_then(|s| s.to_str()) else {
        return Some(rel.to_path_buf());
    };
    // 先切扩展名，再切末尾的语言标记
    let Some((stem, ext)) = file_name.rsplit_once('.') else {
        return Some(rel.to_path_buf());
    };
    let Some((head, lang_tag)) = stem.rsplit_once('.') else {
        return Some(rel.to_path_buf());
    };
    if lang_tag != "zh" && lang_tag != "en" {
        return Some(rel.to_path_buf());
    }
    // 末段带 `.commit` 则走提交语言轴，否则走文档语言轴
    let (base, wanted) = match head.rsplit_once('.') {
        Some((base, "commit")) => (base, commit_lang),
        _ => (head, doc_lang),
    };
    if lang_tag != wanted {
        return None;
    }
    Some(rel.with_file_name(format!("{base}.{ext}")))
}

/// 定位模板根目录：
/// env `PENGJ_TEMPLATES` > 当前目录 `templates/` > 可执行文件旁 `templates/` >
/// 可执行文件上两级 `templates/` > 平台数据目录下的 `pengj-templates/templates/`
///
/// 当前目录优先：开发时在仓库根运行即用最新模板；可执行文件旁用于便携打包；
/// 上两级用于 `<安装目录>/bin/<可执行文件>` + `<安装目录>/templates/` 的安装布局；
/// 平台数据目录用于「可执行文件在 PATH、模板在数据目录」的标准安装布局。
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
        // 安装布局：<安装目录>/bin/<可执行文件> + <安装目录>/templates/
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

/// 平台数据目录（安装根）：Windows `%LOCALAPPDATA%\pengj-templates`，
/// Unix `$XDG_DATA_HOME`（默认 `~/.local/share`）下的 `pengj-templates`。
///
/// 一键安装脚本把可执行文件放进 `<根>/bin`、把模板放进 `<根>/templates`；
/// CLI 的运行时状态（如更新检查缓存）也落在同一目录，不会散落到系统各处。
#[cfg(windows)]
pub fn platform_data_dir() -> Option<PathBuf> {
    let base = env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("pengj-templates"))
}

/// 平台数据目录（安装根），见 [`platform_data_dir`] 的 Windows 版本。
#[cfg(not(windows))]
pub fn platform_data_dir() -> Option<PathBuf> {
    let base = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
        })?;
    Some(base.join("pengj-templates"))
}

/// 平台数据目录下的模板根；安装脚本把模板放进数据目录时靠这条找到。
fn platform_data_templates_dir() -> Option<PathBuf> {
    platform_data_dir().map(|dir| dir.join("templates"))
}

/// 需要按层累加拼接而非后层覆盖的文件（如 `.gitignore`、`.gitattributes`）。
/// 每个层贡献一段，按依赖顺序拼接，每段前带来源层注释。
const ACCUMULATE_FILES: &[&str] = &[".gitignore", ".gitattributes"];

/// 技能目录：`.agents/skills/<name>/`。技能文件受 `options["skills"]` 过滤：
/// 未在列表中的技能整目录跳过（选项缺失时包含全部，向后兼容）。
const SKILLS_ROOT: &str = ".agents/skills";

/// 基线技能：默认置空，不再向所有项目强制注入个人基建或跨仓编排技能。
///
/// 项目默认技能改为按已启用层在各自 `layer.toml` 中的 `skills` 声明聚合；
/// 需要个人编排、远程算力或元治理技能的项目通过 `options["skills"]` 显式勾选。
const BASELINE_SKILLS: &[&str] = &[];

/// 按已启用层聚合默认技能列表（供缺省 `options["skills"]` 时使用）。
///
/// 汇总 `ordered` 中各层 `layer.toml` 声明的 `skills`，并按 `available` 过滤；
/// 仅当全部已启用层均未声明 `skills` 时回落为全部可用技能，以兼容精简单测夹具。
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

/// 从选项解析选中的技能集合；`None` 表示未指定（包含全部技能，向后兼容）
fn selected_skills(options: &BTreeMap<String, serde_json::Value>) -> Option<BTreeSet<String>> {
    let arr = options.get("skills")?.as_array()?;
    let mut set: BTreeSet<String> = arr
        .iter()
        .filter_map(|x| x.as_str())
        .map(|s| s.to_string())
        .collect();
    // 显式空列表 = 明确不要任何技能；其余情况补上基线技能
    if !set.is_empty() {
        set.extend(BASELINE_SKILLS.iter().map(|s| s.to_string()));
    }
    Some(set)
}

/// 把基线技能并入已持久化的 `options["skills"]`，保证 AGENTS.md 的技能清单
/// 与后续更新使用同一份集合。选项缺失（等于全部技能）时无需处理。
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

/// 层与技能的联动：按层元数据声明的 `skills` 注入配套技能。
///
/// 「层负责产出机制、技能负责讲清用法」，两者缺一即为「半接入」。
/// 联动规则由层自己在 `layer.toml` 的 `skills` 字段里声明，引擎不为某一层
/// 写死专用函数——每加一层不必再复制一份联动逻辑。
///
/// 不变式：
/// - 显式空技能列表视为用户明确不要技能，此时任何层都不注入；
/// - 声明的技能在模板中已不存在时静默跳过，不阻断流程；
/// - 只对「已启用且带声明」的层生效，返回本次真正补入的技能名。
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
            // 声明的技能在模板中已不存在时跳过：模板可以先删技能再删声明，
            // 中间这段窗口不该让整个流程失败。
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

/// 判断相对路径是否属于 `.agents/skills/<name>/...`，是则返回技能名。
/// 跨平台按路径组件判断（Windows 相对路径分隔符为 `\`）。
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

/// 是否为技能主文档 `<技能名>/SKILL.md`（相对 `.agents/skills/` 的直接子文件）。
///
/// 技能主文档有特殊的纳管策略：存量项目的 SKILL.md 常见「整文件全自定义」的
/// 旧形态（无托管块），纳管/更新时执行「接管」——框架插入 frontmatter 之后、
/// 原文整体下移为纳管过渡区（见 [`take_over_legacy_skill`]）。
fn is_skill_doc(rel: &Path) -> bool {
    rel.file_name().is_some_and(|n| n == "SKILL.md") && skill_name_of(rel).is_some()
}

/// 把文本拆为 `(frontmatter 含闭合行, 其余正文)`。
/// 非 `---` 开头或缺少闭合标记时返回 `("", 全文)`。假定 LF 行尾。
fn split_frontmatter(text: &str) -> (&str, &str) {
    let Some(rest) = text.strip_prefix("---") else {
        return ("", text);
    };
    // 找闭合 `---` 所在行（其前必为换行）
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

/// 接管存量全自定义技能主文档：
/// 1. 以模板渲染结果**整页为准**——frontmatter（含 description）与托管框架都
///    用模板的，直接覆盖用户自己的 frontmatter（如 commit 这类技能只在提交时
///    触发，description 无项目差异，统一由模板维护）
/// 2. 原正文（剥去其 frontmatter）整体下移到「纳管过渡区」注释之后——短暂
///    双流程，由用户把领域差异合并进上方骨架后删除过渡区
fn take_over_legacy_skill(disk_bytes: &[u8], rendered_bytes: &[u8]) -> Vec<u8> {
    let disk = String::from_utf8_lossy(disk_bytes);
    let rendered = String::from_utf8_lossy(rendered_bytes);
    // 用户 frontmatter 丢弃：description 等元信息以模板为准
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

/// 从 SKILL.md 的 frontmatter（`---` 与 `---` 之间）解析 `description` 字段。
/// 支持 `description: 值` 与 `description: >` / `>-` 折叠块。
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

/// 渲染技能模板做描述提取时的占位上下文（zh 语言、默认选项）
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

/// 模板渲染出的 VS Code 配置文件在项目内的相对路径。
///
/// `update_project` 在同步普通文件之外，还会把其中的 fileNesting 等配置合并写入
/// 项目根目录下的 `*.code-workspace` 文件，保证多文件夹工作区与单文件夹使用一致
/// 的资源管理器嵌套显示。
const VSCODE_SETTINGS_REL: &str = ".vscode/settings.json";

/// 模板文件分两类收集：普通（后层覆盖）、拼接（.gitignore/.gitattributes）
///
/// 字段保持私有（模块内读取）；结构体本身 `pub` 是因为 `sync_workspace_file` 的公开
/// 签名需要引用它（供 CLI 调用）。
pub struct FileMap {
    /// 普通文件：路径 -> 最终原始字节（未渲染，后层覆盖前层）
    normal: BTreeMap<PathBuf, Vec<u8>>,
    /// 拼接累加文件：路径 -> [(层名, 该层原始字节)]，保持依赖顺序
    concat: BTreeMap<PathBuf, Vec<(String, Vec<u8>)>>,
    /// 需要保留可执行位的文件（钩子脚本）：路径集合
    ///
    /// 模板源文件在 git 里记录了可执行位，但 `std::fs::write` 不复制权限位，
    /// 新生成的项目里钩子会是 0644——git 在 Unix 上会静默跳过它，门禁等于没装。
    executable: BTreeSet<PathBuf>,
}

/// 按合并顺序收集模板文件，按类型分发到对应桶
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
        // 技能过滤：未选中的技能整目录跳过（选项缺失时包含全部）
        let skills = selected_skills(options);
        // 统一仓库主语言轴（repo_lang，兼容旧 skill_lang / commit_zh 推导）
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
                // 语言变体：与当前语言轴不符的整份跳过，命中则改回无标记路径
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
                    // 源文件带可执行位（钩子脚本），写盘时要一并保留
                    if is_executable(&base.join(&source_rel)) {
                        fm.executable.insert(rel.clone());
                    }
                    fm.normal.insert(rel, bytes);
                }
            }
        }
        Ok(fm)
    }

    /// 收集选中各层声明的更新黑名单（相对项目根路径）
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

/// 渲染整个文件映射：普通文件直接渲染；`.gitignore` / `.gitattributes` 按层拼接
///
/// 注意：普通文件的受管块合并不在这里做——adopt/update 需要结合磁盘状态区分
/// 「替换既有块」「追加进 legacy 文件」「TOML 结构化合并」并上报 needs_review，
/// 由两个入口各自调用 [`merge_managed_block`] / TOML 合并完成；generate 面向空目录，
/// 直接写渲染结果即可。
fn render_file_map(fm: &FileMap, ctx: &RenderContext) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut out: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();

    for (rel, bytes) in &fm.normal {
        let rendered = render_bytes(bytes, ctx)?;
        out.insert(rel.clone(), rendered);
    }

    for (rel, parts) in &fm.concat {
        // 累加文件（.gitignore/.gitattributes）走单一托管块：块内按层拼接，
        // 每层贡献前带 "# --- <层> 层 ---" 注释，避免多 START 块叠加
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

/// 受管块文本合并方式
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ManagedTextMergeKind {
    /// 目标文件不存在、渲染结果非文本或不含受管块：原样使用渲染结果
    Fresh,
    /// 磁盘已有同风格托管块：仅替换块区间，块外内容保留
    Replaced,
    /// 磁盘是无托管块的既有文件（legacy）：模板托管块被追加到文件末尾
    Appended,
    /// 磁盘是无托管块的既有规范文件（如 AGENTS.md）：模板托管块被置顶插入到文件开头
    Prepended,
}

/// 受管块文本合并结果
pub(crate) struct ManagedTextMerge {
    /// 合并后的完整文件内容
    pub bytes: Vec<u8>,
    /// 本次合并采用的方式
    pub kind: ManagedTextMergeKind,
}

/// 判断该文件在缺少托管块时是否应置顶插入（Prepend）：
/// 规范类与贡献指南文件（AGENTS.md / GEMINI.md / CONTRIBUTING.md）置顶可确保
/// 读者与 AI 编码助手最先看到总则、环境初始化入口与门禁，同时完整保留下方项目自有内容
fn is_prepend_file(rel: &Path) -> bool {
    let name = rel
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_uppercase())
        .unwrap_or_default();
    name == "AGENTS.MD" || name == "GEMINI.MD" || name == "CONTRIBUTING.MD"
}

/// 受管块文本合并（纯文本版）：把 `incoming_text` 中的托管块并入 `target_text`。
///
/// - 目标含同风格托管块 → 仅替换该区间（`Replaced`）
/// - 其余情况 → 按 `placement` 追加到末尾（`Appended`）或置顶插入（`Prepended`）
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

/// 受管块原位合并：把模板渲染结果写回磁盘前，若目标文件已存在、渲染结果是文本且
/// 含受管块（`PENGJ_TEMPLATE_START`/`END`），则以磁盘文件为底、仅替换块区间，
/// 保留块外的用户自定义内容。
///
/// 规则：
/// - 目标文件不存在、渲染结果非文本、或渲染结果不含受管块 -> 原样返回渲染结果（`Fresh`）
/// - 磁盘文件读取失败（权限等）-> 回退为渲染结果（`Fresh`）
/// - 磁盘已有同风格受管块 -> 仅替换块区间（`Replaced`）
/// - 磁盘是无块的 legacy 文件 -> 追加到末尾（`Appended`，调用方应标记 needs_review）
///
/// 磁盘内容 UTF-8 校验失败时按 lossy 处理，不 panic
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
    // 磁盘文件非文本时不做合并，避免把二进制内容按 lossy 文本处理后回写导致损坏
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

/// `update_ignore` 文件的受管说明块刷新结果
enum IgnoredDocRefresh {
    /// 模板侧没有受管块（或磁盘非文本）：整文件彻底冻结，保持老行为
    Frozen,
    /// 说明块已与模板一致，无需写盘
    Unchanged,
    /// 说明块被原位替换，块外的配置值与用户注释逐字节保留
    Replaced(Vec<u8>),
    /// 磁盘文件本无受管块（旧版模板产物 / 用户自建）：说明块置顶插入
    Injected(Vec<u8>),
}

/// 刷新 `update_ignore` 文件（配置值归用户）里的受管说明块。
///
/// 只动 `PENGJ_TEMPLATE_START` / `PENGJ_TEMPLATE_END` 之间的内容：
/// - 模板渲染结果不含受管块 -> `Frozen`，一个字节都不碰
/// - 磁盘已有同风格受管块 -> 原位替换该区间（`Replaced`）
/// - 磁盘无受管块 -> 置顶插入，交给调用方提示人工复核（`Injected`）
///
/// 置顶而非追加：配置文件的说明块属于文件头，追加到 TOML 末尾虽然语法无害，
/// 但把「怎么配」贴在文件屁股上等于没写。
fn refresh_ignored_doc_block(path: &Path, rendered: &[u8]) -> Result<IgnoredDocRefresh> {
    let rendered_text = String::from_utf8_lossy(rendered);
    let Some(incoming) = crate::block::extract_managed_block(&rendered_text) else {
        return Ok(IgnoredDocRefresh::Frozen);
    };
    let Ok(disk_bytes) = std::fs::read(path) else {
        return Ok(IgnoredDocRefresh::Frozen);
    };
    // 二进制内容按 lossy 文本回写会直接损坏文件，直接冻结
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

/// 源文件是否带可执行位（Unix）。
#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|meta| meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// Windows 没有可执行位，git 通过索引里的模式位记录它。
#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    false
}

/// 给写盘后的文件补上可执行位。
///
/// 模板源文件在 git 里以 100755 记录，`std::fs::write` 不会复制权限位，
/// 新生成的项目里钩子脚本会是 0644——git 在 Unix 上会静默跳过它，
/// 提交门禁等于没装。补位之后，`gate hooks install` 只需再把模式位
/// 写进索引即可。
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

/// 给钩子脚本补上可执行位。
///
/// 写盘流程统一在最后统一补位：文件可能因冲突跳过而没有被重写，
/// 但只要它还在磁盘上就该保持可执行——git 在 Unix 上靠这个位决定
/// 跑不跑这个钩子。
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

// ---------- 生成 ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct GenerateReport {
    pub project_dir: String,
    pub layers: Vec<String>,
    pub files: Vec<String>,
}

/// 在 parent_dir 下生成 <project_name>/ 目录
///
/// `options`：生成时用户选定的选项（如 edition、use_sccache），会持久化到 manifest，
/// 供后续 `update` 用同一批选项重渲染。
pub fn generate(
    templates: &Templates,
    project_name: &str,
    selected: &[String],
    options: BTreeMap<String, serde_json::Value>,
    parent_dir: &Path,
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
        // 用户显式勾选的技能名可能已从模板删除，先裁剪再补基线/联动技能
        migrate_skills_option(&mut options, &available);
        ensure_baseline_skills(&mut options, &available);
        // 层声明了配套技能时自动带上（层 -> 技能的联动由层自己声明）
        templates.ensure_layer_skills(&mut options, &ordered, &available)?;
    }

    let ctx =
        RenderContext::with_project_dir(project_name, ordered.clone(), options.clone(), &target);
    let fm = templates.build_file_map(&ordered, &options)?;
    let bytes_map = render_file_map(&fm, &ctx)?;
    let mut manifest = ProjectManifest {
        tool: "pengj-templates".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        project_name: project_name.to_string(),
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
        layers: ordered,
        files: written,
    })
}

// ---------- 存量纳管 (Adopt) ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct AdoptReport {
    pub project_name: String,
    pub layers: Vec<String>,
    pub created: Vec<String>,
    pub adopted: Vec<String>,
    /// TOML 结构化合并发现同名键值冲突、未写盘的文件
    pub conflicted: Vec<ConflictInfo>,
    /// 模板内容被追加/并入既有 legacy 文件、建议人工复核去重的路径
    pub needs_review: Vec<String>,
}

/// 纳管存量项目：为已有目录初始化 `.pengj-templates/manifest.json` manifest
///
/// 逻辑：
/// 1. 若项目根目录已存在 manifest，且没有指定 force，则返回错误。
/// 2. 解析所选层与渲染选项，在内存中渲染出完整的模板 FileMap。
/// 3. 对模板渲染出的每个文件：
///    - 若本地文件已存在：
///      - TOML 受管文件（`.cargo/config.toml`）：按表级并集 + 键级去重做结构化合并，
///        同键不同值报冲突不写盘；
///      - 其余含受管块（`PENGJ_TEMPLATE_START`/`END`）的文本文件：把模板受管块
///        注入/替换进磁盘文件，块外用户内容原样保留；追加进无块 legacy 文件时计入
///        `needs_review` 提示人工复核；
///      - 记录合并后（或模板渲染）哈希作为初始基线，计入 `adopted`。
///    - 若本地文件不存在：
///      - 写入新文件，记录新哈希，计入 `created`。
/// 4. 将层列表、持久化选项和文件哈希基线写入 `.pengj-templates/manifest.json`。
pub fn adopt_project(
    templates: &Templates,
    project_dir: &Path,
    selected: &[String],
    options: BTreeMap<String, serde_json::Value>,
    force: bool,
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
        // 用户显式勾选的技能名可能已从模板删除，先裁剪再补基线/联动技能
        migrate_skills_option(&mut options, &available);
        ensure_baseline_skills(&mut options, &available);
        // 层声明了配套技能时自动带上（层 -> 技能的联动由层自己声明）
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

        // VS Code settings：增量合并（与 `.code-workspace` 同一语义），不走
        // 通用托管块路径——模板的 fileNesting / rust-analyzer.clippy 并入用户文件。
        // 项目根已有 `*.code-workspace` 且尚无独立 settings 文件时：配置并入工作区
        // 文件，不再新建 `.vscode/settings.json`。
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

            // 含受管块的文本文件（fm.normal 或累加文件 fm.concat 单一托管块）：
            // 结合磁盘状态做合并注入，块外用户内容原样保留
            if (fm.normal.contains_key(rel) || fm.concat.contains_key(rel))
                && target.is_file()
                && is_text(&cur)
                && rendered_has_block
            {
                if crate::toml_merge::is_toml_managed(rel) {
                    // TOML 结构化受管合并：表级并集、键级去重、冲突跳过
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
                            // 冲突不写盘；基线记模板渲染哈希，后续 update 保持冲突保护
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

                // 技能主文档为全自定义 legacy 形态（无托管块且非空）时执行「接管」：
                // 模板框架插入 frontmatter 之后，原全文整体下移到纳管过渡区（归用户）。
                // 短暂存在双流程，由用户把领域差异合并进项目专属区后删除过渡区；
                // 接管后文件含托管块、入托管清单，后续 update 走正常的块替换路径。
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

            // 模板无受管块（或 concat/非文本文件）：manifest 记录模板渲染的哈希，
            // 这样后续 update 时，引擎能检测到 disk_sha != recorded_sha，从而触发
            // 冲突保护并跳过覆盖，绝不发生静默全量覆盖。
            manifest_files.insert(rel_str.clone(), sha256_hex(bytes));
            adopted.push(rel_str);
        } else {
            write_file(&target, bytes)?;
            manifest_files.insert(rel_str.clone(), sha256_hex(bytes));
            created.push(rel_str);
        }
    }

    apply_executable_bits(&fm, project_dir)?;

    let manifest = ProjectManifest {
        tool: "pengj-templates".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        project_name: project_name.clone(),
        layers: ordered.clone(),
        options,
        generated_at: now_rfc3339(),
        files: manifest_files,
    };
    manifest.save(project_dir)?;

    Ok(AdoptReport {
        project_name,
        layers: ordered,
        created,
        adopted,
        conflicted,
        needs_review,
    })
}

// ---------- 更新 ----------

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
    /// 模板内容被追加/并入既有 legacy 文件、建议人工复核去重的路径
    pub needs_review: Vec<String>,
    /// `options["skills"]` 中被清理掉的失效技能名（模板里已无此技能）
    pub dropped_skills: Vec<String>,
    /// `update_ignore` 归用户所有、但模板说明块被刷新过的路径（配置值未被改动）
    pub docs_synced: Vec<String>,
    /// 从 manifest 记录版本到当前版本区间内的破坏性模板变更（供 CLI 打印）
    pub migrations: Vec<crate::migrations::MigrationNote>,
    pub unchanged: usize,
}

/// 平滑迁移 options 中的技能列表（向后兼容废弃或合并的技能）。
///
/// 同时清理模板里已不存在的技能名：技能目录由模板自由增删，存量项目的
/// `options["skills"]` 会长期留着已删技能的名字，导致选项与磁盘实际技能不一致。
/// 返回被清理掉的名字（已排序去重），供调用方上报。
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
                    // autopilot 精简更名为 go（若新模板提供 go）
                    "autopilot" => {
                        if available_skills.contains("go") {
                            new_set.insert("go".to_string());
                        } else if available_skills.contains(s) {
                            new_set.insert(s.to_string());
                        } else {
                            dropped.push(s.to_string());
                        }
                    }
                    // commit / branch-sync 合并升级为 git-workflow（若新模板提供 git-workflow）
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

/// 递归清理因文件删除而变空的父目录（直到项目根目录停止）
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

/// 项目更新选项
#[derive(Debug, Clone, Default)]
pub struct UpdateOptions {
    /// 强制对齐纯受管技能资产（无托管块的工具技能或脚本），直接拉平覆盖为最新模板并刷新清单
    pub sync_skills: bool,
    /// 重置 `options["skills"]` 为当前已启用层的默认技能集合，并清理磁盘上不再属于默认集合的未修改技能文件
    pub reset_skills: bool,
}

/// 按 manifest 记录把模板的最新内容同步到已生成的项目（默认选项）
pub fn update_project(templates: &Templates, project_dir: &Path) -> Result<UpdateReport> {
    update_project_with_options(templates, project_dir, &UpdateOptions::default())
}

/// 同步模板更新到已生成项目（支持选项）：
/// - 黑名单文件 -> 跳过（不覆盖/不删除/不报冲突）
/// - 普通文本 -> 替换为新模板
/// - 含受管块文本 -> 原位替换块区间，保留块外用户内容
/// - TOML 受管配置（.cargo/config.toml）-> 结构化表级并集合并 + 等值去重 + 冲突跳过
/// - VS Code settings（.vscode/settings.json / *.code-workspace）-> 增量合并
/// - JSON 并集文件（package.json）-> 结构化并集合并
/// - 纯受管技能资产（若开启 sync_skills）-> 直接对齐覆盖为最新模板
/// - 模板新增文件 -> 创建（本地已有同名文件则跳过并上报）
/// - 模板删除文件 -> 本地未修改时安全物理删除并递归清理空父目录；本地被修改过时保留并标记冲突跳过
/// - 层声明的 `update_ignore` 黑名单文件 -> 完全跳过（不覆盖/不冲突/不删除上报），归用户所有
pub fn update_project_with_options(
    templates: &Templates,
    project_dir: &Path,
    options: &UpdateOptions,
) -> Result<UpdateReport> {
    let mut manifest = ProjectManifest::load(project_dir)?;
    // 破坏性变更的投递通道：manifest 记的是上次生成/更新时的版本，把区间内的
    // 迁移条目捞出来随报告返回。能自动迁移的变更不进表，所以这里不会重复喊。
    let migrations =
        crate::migrations::notes_between(&manifest.version, crate::migrations::current_version());
    // 过滤掉已从模板中移除/废弃的层，保留当前模板仍支持的层。
    // 历史层名先映射到现名：`lefthook` 已被 `gate` 取代，老项目若直接按
    // 名字过滤会被当成「已移除的层」丢掉，提交门禁就此消失。
    let metas = templates.require_layer_metas()?;
    let mut seen_layers: BTreeSet<String> = BTreeSet::new();
    let valid_layers: Vec<String> = manifest
        .layers
        .iter()
        .map(|l| canonical_layer_id(l))
        .filter(|l| metas.contains_key(l))
        .filter(|l| seen_layers.insert(l.clone()))
        .collect();
    // 清单里记着层、却一个都解析不出来 = 模板根指错了（很可能是别的仓库的
    // templates/）。不设这道闸，下面会把整份清单当「上游已删除」处理，把所有
    // 受管文件物理删除——版本号照样往上跳，看起来像一次正常的更新。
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
        // 新模板加进来的基线技能要在存量项目里补齐，否则更新永远带不上
        ensure_baseline_skills(&mut manifest.options, &available_skills);
        // 层已启用但配套技能未勾选的存量项目，更新时自动补齐，避免半接入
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
        // 黑名单文件：配置**值**首次生成时写入，之后归用户所有，模板不再接管。
        // 但「说明」不是用户资产——文件里的受管说明块（PENGJ_TEMPLATE_START/END）
        // 仍随模板演进。否则语义一反转，注释就原地烂成误导：文档冻结在用户手里，
        // 而作者以为它还在被维护。
        // 判据是磁盘上是否已有该文件——存量项目在 update / add-layer 里新接入
        // 某层时（例如 lefthook 迁移到 gate），该层的 update_ignore 文件还没
        // 落过盘，必须补写，否则新层缺配置直接跑不起来。
        if ignores.contains(rel) && project_dir.join(rel).exists() {
            // 清单里保留原记录；存量项目第一次补写后清单里还没有条目时，按磁盘
            // 实际内容补登，避免归用户所有的文件从托管账本里消失。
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
                    // 说明块已对齐，但用户可能刚手改过值区（比如清理旧说明的残留），
                    // 账本按磁盘实际内容记：忽略文件不做冲突判定，账本失真只会误导后人。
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

        // `.vscode/settings.json`：增量合并（与 `.code-workspace` 同一语义），不走
        // SHA 冲突判定——模板的 fileNesting / rust-analyzer.clippy 并入用户文件，
        // 用户自定义规则不丢失且能收到模板新规则。
        // 项目根已有 `*.code-workspace` 且尚无独立 settings 文件时：配置并入工作区
        // 文件（循环末统一执行），不再新建 `.vscode/settings.json`。
        if rel == Path::new(VSCODE_SETTINGS_REL) {
            if !target.exists() && !list_workspace_files(project_dir).is_empty() {
                continue;
            }
            match sync_settings_file(&target, &ctx, &fm, project_dir)? {
                SettingsSyncOutcome::Updated => updated.push(rel_str.clone()),
                SettingsSyncOutcome::Created => created.push(rel_str.clone()),
                SettingsSyncOutcome::Unchanged => unchanged += 1,
            }
            // 记录写盘后（或现有）内容的 sha，避免下次误判冲突
            let disk_sha = std::fs::read(&target)
                .ok()
                .map(|b| sha256_hex(&b))
                .unwrap_or(new_sha);
            new_files.insert(rel_str, disk_sha);
            continue;
        }

        // TOML 结构化受管合并（如 `.cargo/config.toml`）：表级并集 + 键级去重 +
        // 冲突跳过。文本追加对 TOML 不安全——同名表重复定义是非法 TOML，会让 cargo
        // 直接解析失败，因此这类文件不走下面的通用受管块分支。
        if fm.normal.contains_key(rel) && crate::toml_merge::is_toml_managed(rel) {
            if !target.is_file() {
                // 项目尚无该文件：直接写渲染结果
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
                        // 基线记模板渲染哈希：下次 update 检测到磁盘 != 基线时继续报
                        // 冲突，直到用户手工对齐为止；绝不静默覆盖用户的差异值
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
            // 磁盘内容非文本或渲染结果不含受管块：落入通用哈希/冲突判定
        }

        // 受管块文件：普通或累加文件（fm.normal / fm.concat 单一托管块）且磁盘已有同名文件、
        // 模板渲染结果含受管块时，合并/注入受管块：磁盘已有同风格托管块则仅替换块区间（块外用户内容原样保留）；
        // 磁盘是无块的 legacy 文件则把托管块追加到末尾并计入 needs_review 提示人工复核。
        // 与磁盘一致则记为未变；合并成功不视为冲突。
        if (fm.normal.contains_key(rel) || fm.concat.contains_key(rel)) && target.is_file() {
            let cur = std::fs::read(&target).unwrap_or_default();
            if is_text(&cur)
                && crate::block::extract_managed_block(&String::from_utf8_lossy(bytes)).is_some()
            {
                let legacy_without_block =
                    crate::block::extract_managed_block(&String::from_utf8_lossy(&cur)).is_none();

                // 技能主文档为全自定义 legacy 形态：与 adopt 同策略执行「接管」——
                // 框架插入 frontmatter 之后、原全文下移为纳管过渡区（暂时双流程），
                // 接管后入托管清单，后续 update 走正常的块替换路径。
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

        // 纯模板受管技能资产（若启用 sync_skills）：
        // 凡属于 .agents/skills/ 的文件（含纯工具技能主文档、scripts 脚本、references 等），
        // 且模板和磁盘均不含受管块时，sync_skills 模式下直接覆盖对齐最新模板，避免误判冲突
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
                // 模板没变，但用户可能删掉了文件（或换了工作树）：仍然要补回来，
                // 否则受管文件会永久缺失，而 update 每次都报「未变」。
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
                        // 本地未改动，安全覆盖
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
                        // 本地内容已对齐到新模板（含换行符归一化），直接记为未变并记录新 sha
                        unchanged += 1;
                        new_files.insert(rel_str.clone(), new_sha);
                    }
                    Some(_) => {
                        // 本地被用户改过且无受管块可合并，保持冲突跳过
                        new_files.insert(rel_str.clone(), old_sha.clone());
                        conflicted.push(ConflictInfo {
                            path: rel_str,
                            reason: "文件已被本地修改，跳过更新".to_string(),
                        });
                    }
                }
            }
            None => {
                // 模板新增的文件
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

    // 处理上游模板已删除/废弃的文件：
    // - 规范化路径比对（统一斜杠风格）
    // - 本地未修改（sha 与 manifest 记录一致）或已不在磁盘 -> 物理删除文件并清理空父目录，从 manifest 剔除，记入 removed
    // - 本地已被修改（sha 改变）-> 保留文件，标记 conflicted，并保留在 new_files 中继续追踪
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
                // 本地未修改，安全执行物理删除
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
                // 本地已被用户修改，严禁误删，保留在磁盘上并上报冲突
                conflicted.push(ConflictInfo {
                    path: rel_str.clone(),
                    reason: "上游模板已删除此文件，但本地已被修改，跳过删除保留在磁盘".to_string(),
                });
                new_files.insert(rel_str.clone(), old_sha.clone());
            }
        } else {
            // 磁盘上已不存在，正常从 manifest 清理
            removed.push(rel_str.clone());
        }
    }

    // `.code-workspace` 工作区文件同步：无论 manifest 是否托管，都扫描项目根目录下
    // 的工作区文件，把模板的 fileNesting 配置合并进其 `settings` 节点。
    // 变更的文件计入 `updated`（复用原有字段，不新增报告结构）。
    for ws_path in list_workspace_files(project_dir) {
        if sync_workspace_file(&ws_path, &ctx, &fm, project_dir)?
            && let Some(name) = ws_path.file_name()
        {
            updated.push(name.to_string_lossy().into_owned());
        }
    }

    manifest.layers = ordered.clone();
    manifest.files = new_files;
    // 版本跟着走：下一次 update 只报「这条变更之后新增」的迁移提示，不重复喊旧账。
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

// ---------- 增量加层 ----------

/// 增量加层报告：除常规 `update` 结果外，列出本次新增的层与联动补入的技能。
#[derive(Debug, Clone, serde::Serialize)]
pub struct AddLayersReport {
    pub project_name: String,
    pub layers: Vec<String>,
    pub added_layers: Vec<String>,
    pub added_skills: Vec<String>,
    pub update: UpdateReport,
}

/// 给已纳管项目增量加层：合并层清单、补齐联动技能、写回 manifest 后按新层重渲染。
///
/// 相较 `adopt --force` 的全量重纳管，这里只追加层并重跑 `update`，
/// 项目专属区、既有的合规定制与哈希基线都按 update 的常规规则保留。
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
    // 模板根不成立时先停在这里，免得报成「未知的层」把注意力引到层名上
    templates.require_layer_metas()?;
    let mut merged = manifest.layers.clone();
    for layer in &requested {
        if !merged.iter().any(|l| l == layer) {
            merged.push(layer.clone());
        }
    }
    // 校验未知层与循环依赖，并让依赖层与联动层自动进入清单
    let ordered = templates.resolve_layers_with_linkage(&merged)?;

    let mut added_skills = Vec::new();
    if ordered.iter().any(|l| l == "agent") {
        let available: BTreeSet<String> = templates
            .list_skills()?
            .into_iter()
            .map(|s| s.name)
            .collect();
        // 层声明了配套技能时自动带上（与生成 / 纳管 / 更新同一路径）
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

// ---------- 审计巡检 ----------

/// 项目受管文件与托管块的巡检审计状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum AuditFileStatus {
    /// 与模板完全一致
    InSync,
    /// 上游模板已有更新，下游未修改（可直接安全 update）
    UpstreamNewer,
    /// 包含受管块的文件：受管块与模板一致，块外包含项目专属自定义（合规定制）
    ProjectCustomized,
    /// 包含受管块的文件：受管块【内部】被下游修改（违规篡改/严重漂移）
    ViolatedManagedBlock,
    /// 无受管块的受管文件（脚本、基础配置等）：被下游修改（违规篡改/严重漂移）
    LocallyModifiedFile,
    /// 模板预期存在但在磁盘缺失
    MissingOnDisk,
    /// 存在于 manifest 但模板中已无此文件（上游已废弃）
    OrphanInManifest,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AuditItem {
    pub path: String,
    pub status: AuditFileStatus,
    /// 仅在存在漂移/修改且指定包含 diff 时生成
    pub diff: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AuditReport {
    pub project_name: String,
    pub layers: Vec<String>,
    pub items: Vec<AuditItem>,
    /// 是否存在违规篡改（ViolatedManagedBlock 或 LocallyModifiedFile）
    pub has_violations: bool,
    /// 非阻断的配置漂移提示（层与技能半接入、justfile 未迁移等），不计入违规
    pub warnings: Vec<String>,
}

fn generate_unified_diff(old_name: &str, old_text: &str, new_name: &str, new_text: &str) -> String {
    similar::TextDiff::from_lines(old_text, new_text)
        .unified_diff()
        .context_radius(3)
        .header(old_name, new_name)
        .to_string()
}

/// 巡检项目的模板对齐状态（只读诊断受管文件与托管块漂移）
///
/// 严格比对磁盘当前内容、Manifest 记录与模板最新渲染结果：
/// - 识别受管块内部篡改（ViolatedManagedBlock）
/// - 识别普通脚本/配置文件私改（LocallyModifiedFile）
/// - 识别合规的项目专属区自定义（ProjectCustomized）
/// - 识别上游有更新但本地未改（UpstreamNewer）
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
    // 与 update 同一道闸：巡检是只读的，但模板根指错时会把整份清单报成
    // 「上游已废弃」，比报错更容易误导人。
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
            // 巡检只做本地影子裁剪，不回写 manifest（audit 必须只读）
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

        // 1. 完全一致（支持文本换行符 CRLF/LF 归一化）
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

        // 2.5 VS Code settings 文件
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

        // 3. TOML 受管文件（如 .cargo/config.toml）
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

        // 4. 受管块文本文件（如 AGENTS.md, SKILL.md, .gitignore 等）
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

        // 5. 无受管块的普通文件（如 scripts/sync-branch.ps1, .pengj-templates/gate.toml 等）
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

    // 6. 检查 manifest 中存在但在模板中已不存在的文件（路径归一化比对）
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

    // 配置层巡检（非阻断提示）：层与技能半接入、justfile 未迁移到托管块格式
    let mut warnings = Vec::new();
    // 半接入：层已启用、层声明的配套技能却不在技能清单里。
    // 规则来自各层的 `skills` 声明，不再为某一层写死检查。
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

// ---------- .code-workspace 同步 ----------

/// 扫描 `dir` 下一级（非递归）所有 `*.code-workspace` 文件，按文件名排序返回。
///
/// 供 CLI / MCP 在展示或批量处理工作区文件时复用。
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

/// 若 `obj` 中 `key` 的值与 `value` 不同则写入并返回 `true`（未变化返回 `false`）。
///
/// 用于 JSON 合并时判断内容是否真正变更，避免无意义的写盘。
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

/// 取 VS Code settings 配置来源：模板渲染出的 `.vscode/settings.json`（经 RenderContext）
/// 优先；模板未提供时（未选 vscode 层）回退到磁盘上项目既有的 settings 文件。
/// 模板/磁盘文件缺失或 JSON 解析失败时返回空对象（`{}`），不阻断调用方。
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

/// 把模板 settings 的 VS Code 配置合并进 `settings` 对象（settings.json 顶层
/// 或 `.code-workspace` 的 `settings` 节点共用同一语义）：
/// - `explorer.fileNesting.enabled` / `expand`：模板有则直接设值
/// - `explorer.fileNesting.patterns`：对象合并，模板值覆盖同名 key，其余 key 保留
/// - `rust-analyzer.cargo.checkOnSave.command = "clippy"`：仅当「中文编程 + rust 层」时写入
///
/// 其余 key 原样保留（用户的自定义设置不动）。返回是否发生变更。
fn merge_vscode_settings(
    settings: &mut serde_json::Map<String, serde_json::Value>,
    src: &serde_json::Map<String, serde_json::Value>,
    ctx: &RenderContext,
) -> bool {
    let mut changed = false;

    // fileNesting 开关：直接设值
    for key in [
        "explorer.fileNesting.enabled",
        "explorer.fileNesting.expand",
    ] {
        if let Some(v) = src.get(key) {
            changed |= json_set_if_changed(settings, key, v.clone());
        }
    }

    // patterns：对象合并，模板值覆盖同名 key，其余 key 保留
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
                // 已有 patterns 但非对象：整体替换为模板值
                changed |= json_set_if_changed(
                    settings,
                    "explorer.fileNesting.patterns",
                    tpl_patterns.clone(),
                );
            }
        }
    }

    // rust-analyzer clippy：中文编程且含 rust 层时写入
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

/// 把一个 `*.code-workspace` 文件与模板的 VS Code 配置同步。
///
/// 读取 workspace 的 JSON，把 `.vscode/settings.json` 渲染结果里的 fileNesting 配置
/// 写入其顶层 `settings` 节点（顶层 `folders` / `extensions` 等其它字段原样保留）：
/// - `explorer.fileNesting.enabled` / `expand`：按模板值直接设值
/// - `explorer.fileNesting.patterns`：对象合并，模板值覆盖同名 key，其余 key 保留
/// - `rust-analyzer.cargo.checkOnSave.command = "clippy"`：仅当「中文编程 + rust 层」时写入
///
/// 配置来源优先取模板渲染出的 `.vscode/settings.json`（模板优先）；模板未提供时
/// （未选 vscode 层）回退到磁盘上项目既有的 settings 文件，保证独立调用也能工作。
/// 仅在内容真正变化时写盘并返回 `true`；workspace 读取/JSON 解析失败时静默返回
/// `Ok(false)` 跳过，不阻断更新流程。
///
/// **JSONC 容错 + 原格式保留**：workspace 文件常带注释与尾随逗号（VS Code 官方
/// 允许），严格解析失败时剥离注释/尾逗号后再解析。写回时**统一只替换顶层
/// `settings` 节点区间**（按原文档缩进重排），folders、注释与其余排版逐字节保留，
/// 不会整文档重序列化破坏用户风格；文档没有 `settings` 成员时才回退整文档重写。
///
/// 注：不写入 `rust-analyzer.linkedProjects`。VS Code 的 rust-analyzer 默认 `[]`
/// 会自动发现工作区内的 Cargo 项目；显式列出反而会禁用自动发现，冗余且有害，
/// 因此模板与同步逻辑都不维护该字段。
pub fn sync_workspace_file(
    path: &Path,
    ctx: &RenderContext,
    fm: &FileMap,
    project_dir: &Path,
) -> Result<bool> {
    // 配置来源：模板渲染出的 `.vscode/settings.json`，缺失时回退磁盘文件
    let settings_value = vscode_settings_source(ctx, fm, project_dir)?;
    let Some(src) = settings_value.as_object() else {
        // 无可用配置来源（未选 vscode 层且磁盘无 settings）
        return Ok(false);
    };

    // 读取 workspace：失败即跳过（不 panic）；严格解析失败回退 JSONC 剥离后再解析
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
    // 确保顶层有 `settings` 对象；已存在但非对象时跳过（避免覆盖用户数据）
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

    // 统一只替换顶层 `settings` 节点区间（按原文档缩进重排），其余原文
    // （folders、注释、格式）逐字节保留——严格 JSON 与 JSONC 一视同仁，
    // 避免整文档重序列化破坏用户的排版风格。
    let settings_text = serde_json::to_string_pretty(&ws["settings"])?;
    if let Some(final_text) = replace_top_level_member_value(&text, "settings", &settings_text) {
        std::fs::write(path, final_text)?;
        return Ok(true);
    }

    // 原文档没有顶层 `settings` 成员（合并是 entry 兜底造出来的）：回退整文档
    // 重序列化；含受管块时以原文件为底做原位替换，保留块外用户内容。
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

/// 剥离 JSONC 的 `//` 行注释、`/* */` 块注释与尾随逗号（仅用于解析，不用于回写）。
/// 字符串字面量内的引号、反斜杠与注释记号一律原样保留。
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
                // 尾随逗号：跳过空白后若紧跟 } 或 ] 则省略该逗号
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

/// 在 JSON 文本中定位顶层成员 `key` 的值区间并替换为 `replacement`，返回新全文。
///
/// 采用字符串感知的平衡花括号扫描：字符串字面量整体作为一个 token 消费，
/// 只在深度 1（根对象直下）匹配 `"key":`，值以 `{` 开始时扫描到与之配对的 `}`。
/// 其余成员的文本（含注释、格式）逐字节保留。未找到匹配或值不是对象时返回 `None`。
/// 在文本中定位顶层成员 `"key": <value>` 的区间（字符串感知的平衡括号扫描）。
/// 返回 `(键起始下标, 值起始下标, 值结束下标（不含）)`；未找到或值不是对象时返回 `None`。
fn find_top_level_member_span(text: &str, key: &str) -> Option<(usize, usize, usize)> {
    let target = format!("\"{key}\"");
    let b = text.as_bytes();
    let len = b.len();

    /// 从 `start`（引号处）读取完整字符串 token，返回收尾引号下标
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
                            // 平衡扫描到配对的 '}'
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

/// 在 JSON 文本中定位顶层成员 `key` 的值区间并替换为 `replacement`，返回新全文。
///
/// 替换文本会按原文档的缩进重排：以 `key` 所在行的缩进为基准、以文档首层子成员的
/// 缩进宽度为单位，对 `replacement` 的各行重新缩进，避免破坏原文档的排版风格。
/// 其余成员的文本（含注释、格式）逐字节保留。未找到匹配或值不是对象时返回 `None`。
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

/// 把多行替换文本按原文档缩进重排：
/// - 首行原样（它紧跟在 `"key": ` 之后）
/// - 其余行按其在替换文本中的相对深度（serde_json 固定 2 空格一级）加上
///   「key 行缩进 + 单位宽度」的前缀；单位宽度取文档首个根级子成员的缩进，
///   推断失败时回退 2 空格
fn reindent_block(text: &str, key_start: usize, value_start: usize, replacement: &str) -> String {
    // key 所在行缩进
    let line_start = text[..key_start].rfind('\n').map(|p| p + 1).unwrap_or(0);
    let key_indent = &text[line_start..key_start];

    // 单位宽度：value 首行之后第一个子成员行的缩进减去 key 行缩进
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

/// `.vscode/settings.json` 增量合并的结果分类（复用 `update_project` 的统计口径）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSyncOutcome {
    /// 内容已变更并写盘（文件原本存在）
    Updated,
    /// 文件原本不存在，本次创建
    Created,
    /// 无实质变更（含模板源缺失/非对象、磁盘 JSON 解析失败等保守跳过）
    Unchanged,
}

/// 把 `.vscode/settings.json` 与模板的 VS Code 配置增量合并。
///
/// 复用 `merge_vscode_settings` 的合并语义（与 `.code-workspace` 同步一致）：
/// - 配置来源：模板渲染出的 settings 优先，缺失时回退磁盘既有文件
/// - 模板源非对象 -> 保守跳过（`Unchanged`），不误伤用户文件
/// - 以磁盘现有 JSON 为底（不存在或解析失败视为 `{}`），模板的 fileNesting /
///   rust-analyzer.clippy 并入，用户其它 key 原样保留
/// - 仅真正变更才写盘；幂等（二次调用无变更返回 `Unchanged`）
pub fn sync_settings_file(
    path: &Path,
    ctx: &RenderContext,
    fm: &FileMap,
    project_dir: &Path,
) -> Result<SettingsSyncOutcome> {
    let settings_value = vscode_settings_source(ctx, fm, project_dir)?;
    let Some(src) = settings_value.as_object() else {
        // 模板源非对象：保守跳过
        return Ok(SettingsSyncOutcome::Unchanged);
    };

    let existed = path.exists();
    // 现有文件：不存在或 JSON 解析失败时视为空对象（保守，不覆盖用户数据）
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
        // 无任何可写内容（模板与磁盘均为空）：不创建空文件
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

// ---------- 时间 ----------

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

/// Howard Hinnant 的 civil_from_days 算法（公历日数 -> 年月日）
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
    /// 测试用写盘：模板产物现在收在 `.pengj-templates/` 子目录里，落盘前先建父目录。
    fn write_test_file(path: impl AsRef<Path>, content: impl AsRef<[u8]>) -> std::io::Result<()> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, content)
    }

    /// manifest 的键是 OS 原生分隔符的相对路径；测试按正斜杠书写，比较前先归一。
    fn manifest_key(path: &str) -> String {
        path.replace('/', std::path::MAIN_SEPARATOR_STR)
    }

    /// 同一进程内的临时目录序号：让并行跑的测试各占各的目录。
    fn unique_id() -> u32 {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        COUNTER.fetch_add(1, Ordering::SeqCst)
    }

    use super::*;

    #[test]
    fn skill_name_of_detects_skill_dirs() {
        // 正斜杠（Unix 风格相对路径）
        assert_eq!(
            skill_name_of(Path::new(".agents/skills/commit/SKILL.md")),
            Some("commit".to_string())
        );
        assert_eq!(
            skill_name_of(Path::new(".agents/skills/caveman/references/x.md")),
            Some("caveman".to_string())
        );
        // 反斜杠（Windows 相对路径，strip_prefix 产物）——用平台原生分隔符拼接，
        // 否则硬编码的 `\` 在 Linux 上会被当成单个路径分量，断言只在 Windows 成立。
        assert_eq!(
            skill_name_of(
                &Path::new(".agents")
                    .join("skills")
                    .join("grill-me")
                    .join("SKILL.md")
            ),
            Some("grill-me".to_string())
        );
        // 非技能路径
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

        // 模板里没有该技能时不应凭空写入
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

        // 全部已启用层均未声明 skills 时回落为全部可用技能（兼容精简单测夹具）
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
            "goal",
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

        // audit 与 update 在 manifest 缺失 options["skills"] 时也应沿用同一按层聚合逻辑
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

        // 模拟老项目：manifest.options["skills"] 写死了全部历史技能（含个人编排/无关层技能）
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
        // 前置校验：老项目磁盘与 manifest 确实带有这些冗余技能（模板中位于 agent 层）
        for skill in ["ask-matt", "setup-matt-pocock-skills", "bque", "qa-accept"] {
            assert!(
                proj.join(format!(".agents/skills/{skill}/SKILL.md"))
                    .is_file(),
                "老项目初始应包含历史冗余技能 {skill}"
            );
        }

        // 不传 reset_skills 时常规 update 不会自动删掉已持久化在 manifest 里的冗余技能
        let normal_upd = update_project(&templates, &proj).unwrap();
        assert!(normal_upd.removed.is_empty());
        assert!(proj.join(".agents/skills/ask-matt/SKILL.md").is_file());

        // 启用 reset_skills 后：重置为已启用层默认技能，磁盘未修改冗余技能及空目录被彻底移除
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

        // 二次常规 update 完全幂等
        let again = update_project(&templates, &proj).unwrap();
        assert!(again.created.is_empty());
        assert!(again.updated.is_empty());
        assert!(again.removed.is_empty());
        assert!(again.conflicted.is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn parse_skill_description_folded_block() {
        // 模拟 minijinja 渲染后的 frontmatter：`{% if %}` 行被移除留下空行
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
        // 子目录中的工作区文件不参与（非递归）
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

    /// 构造一个带 `.vscode/settings.json` 模板的 FileMap 与中文编程 + rust 的上下文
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

        // 首次同步发生变更，第二次幂等（不再写盘）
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
        // 顶层 folders / extensions 不被覆盖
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

        // 模仿真实 VS Code 工程的 JSONC：尾随逗号 + 注释
        let ws = tmp.join("app.code-workspace");
        let original = "// 根级注释\n{\n  \"folders\": [\n    { \"path\": \".\" },\n  ],\n  \"settings\": {\n    \"editor.fontSize\": 14,\n    \"explorer.fileNesting.patterns\": {\n      \"README.md\": \"keep-me\",\n    },\n  },\n}\n";
        write_test_file(&ws, original).unwrap();

        assert!(sync_workspace_file(&ws, &ctx, &fm, &proj).unwrap());
        let merged = std::fs::read_to_string(&ws).unwrap();
        // 其余部分逐字节保留：根注释与 folders 段
        assert!(merged.starts_with("// 根级注释"));
        assert!(merged.contains("{ \"path\": \".\" },"));
        assert!(merged.contains("\"editor.fontSize\": 14"), "用户设置保留");
        // settings 节点已合并模板内容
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

        // 幂等：二次同步无变更、不写盘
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

        // 4 空格缩进风格的文档
        let ws = tmp.join("app.code-workspace");
        write_test_file(
            &ws,
            "{\n    \"folders\": [\n        { \"path\": \".\" }\n    ],\n    \"settings\": {\n        \"editor.fontSize\": 14\n    }\n}\n",
        )
        .unwrap();

        assert!(sync_workspace_file(&ws, &ctx, &fm, &proj).unwrap());
        let merged = std::fs::read_to_string(&ws).unwrap();
        // 合并结果仍可被严格解析，值正确
        let parsed: serde_json::Value = serde_json::from_str(&merged).unwrap();
        assert_eq!(
            parsed["settings"]["explorer.fileNesting.enabled"],
            serde_json::json!(true)
        );
        assert_eq!(parsed["folders"][0]["path"], serde_json::json!("."));
        // settings 子成员行使用「key 缩进(4) + 单位(4)」= 8 空格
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

        // 无效 JSON：跳过且不 panic
        let broken = tmp.join("broken.code-workspace");
        write_test_file(&broken, "{ not json").unwrap();
        assert!(!sync_workspace_file(&broken, &ctx, &fm, &proj).unwrap());

        // 顶层 settings 非对象：跳过
        let bad_settings = tmp.join("bad.code-workspace");
        write_test_file(&bad_settings, r#"{ "folders": [], "settings": "nope" }"#).unwrap();
        assert!(!sync_workspace_file(&bad_settings, &ctx, &fm, &proj).unwrap());

        // 无模板来源（fm 无 .vscode/settings.json）且磁盘无 settings：跳过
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

        // 首次同步发生变更，第二次幂等（不再写盘）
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
        // 首次为项目补 vscode 层：创建文件；二次调用幂等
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

        // 无模板来源且磁盘无 settings：不创建空文件
        let settings = proj.join(".vscode").join("settings.json");
        assert_eq!(
            sync_settings_file(&settings, &ctx, &empty_fm, &proj).unwrap(),
            SettingsSyncOutcome::Unchanged
        );
        assert!(!settings.exists());

        // 模板源非对象：保守跳过，不改动用户文件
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

        // 模板：common + vscode（settings.json 带 fileNesting）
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

        // 项目：磁盘 settings 已有用户自定义，manifest 已记录 vscode 层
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
        // 报告/manifest 中的路径使用平台分隔符，比较时统一经 Path 归一化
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

        // 幂等：二次更新不再变更 settings.json
        let report2 = update_project(&templates, &proj).unwrap();
        assert!(!report2.updated.iter().any(|f| Path::new(f) == settings_rel));
        assert!(!report2.created.iter().any(|f| Path::new(f) == settings_rel));

        // manifest 记录的 sha 与磁盘内容一致，避免下次误判冲突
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

        // layer A
        let layer_a = tpl.join("layer_a");
        std::fs::create_dir_all(&layer_a).unwrap();
        write_test_file(
            layer_a.join("layer.toml"),
            "name = \"Layer A\"\ndescription = \"A\"\ndepends = []\n",
        )
        .unwrap();
        write_test_file(layer_a.join(".gitattributes"), "* text=auto eol=lf\n").unwrap();

        // layer B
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
        // 存量文件没有受管块标记（旧版工具生成的 legacy 文件）：模板的受管块应被
        // 追加到末尾，块前的全部用户内容逐字节保留。
        let disk = "# Header\n\n[build]\nrustflags = [\"-C\", \"target-cpu=native\"]\n\n[alias]\nb = \"build\"\n";
        let tmpl = "<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->\n";
        let merged = crate::block::replace_managed_block(disk, tmpl);
        assert_eq!(
            merged,
            "# Header\n\n[build]\nrustflags = [\"-C\", \"target-cpu=native\"]\n\n[alias]\nb = \"build\"\n\n<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->\n"
        );

        // 磁盘已有同风格受管块：仅替换块区间，块外用户内容原样保留
        let disk_annotated = "# Header\n\n<!-- PENGJ_TEMPLATE_START -->\nold template\n<!-- PENGJ_TEMPLATE_END -->\n\n## Custom User Rules\n- Rule 1\n";
        let tmpl2 =
            "<!-- PENGJ_TEMPLATE_START -->\nnew updated template\n<!-- PENGJ_TEMPLATE_END -->\n";
        let merged2 = crate::block::replace_managed_block(disk_annotated, tmpl2);
        assert!(merged2.starts_with("# Header\n\n"));
        assert!(merged2.contains("new updated template"));
        assert!(merged2.ends_with("\n\n## Custom User Rules\n- Rule 1\n"));
        assert!(!merged2.contains("old template"));

        // Shell/TOML 风格 # 注释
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
        // render_file_map 不再做受管块合并（合并决策在 adopt/update 循环里，
        // 以便区分替换/追加/TOML 结构化合并并上报 needs_review）：
        // 无论磁盘是否存在同名文件，普通文件一律返回纯渲染结果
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

        // 磁盘已存在旧版本文件：渲染结果仍是纯模板，不受磁盘影响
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

        // 磁盘不存在该文件：同样是纯渲染结果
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

        // 模板：common + agent 层（AGENTS.md 含受管块，块内为模板托管内容）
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

        // 项目：AGENTS.md 块外已有用户自定义内容，块内是旧版；manifest 记录的是
        // 原始生成内容（不含用户追加部分）的哈希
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

        // 模板：agent 层 AGENTS.md 含受管块（v2 内容）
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

        // 存量项目：AGENTS.md 是旧版 adopt 生成的 legacy 文件，没有受管块标记；
        // manifest 记录的是旧版模板渲染哈希（不含用户追加内容），模拟旧工具留下的状态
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

        // 合并成功：注入受管块、不视为冲突
        assert!(
            report.updated.iter().any(|f| f == "AGENTS.md"),
            "legacy 文件应注入受管块并更新"
        );
        assert!(report.conflicted.is_empty(), "含受管块的文件不应报冲突");

        // 磁盘内容 = 置顶的受管块 + 原用户内容，用户内容不丢失
        let merged = std::fs::read_to_string(proj.join("AGENTS.md")).unwrap();
        assert!(merged.starts_with(
            "<!-- PENGJ_TEMPLATE_START -->\nmanaged v2\n<!-- PENGJ_TEMPLATE_END -->\n\n# proj 编码规范"
        ));
        assert!(merged.contains("## 项目专属\n- 用户规则"));
        assert!(!merged.contains("managed v1"));

        // manifest 记录合并后文件的哈希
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
        // 复现真实 bug：旧版 adopt 已把「磁盘 + 受管块」的合并哈希写进 manifest，却没把
        // 合并结果写盘。即使 manifest 哈希与当前渲染合并结果一致，update 也必须把受管块
        // 注入到无标记的 legacy 磁盘文件，而不是被「哈希一致 → 未变」分支跳过。
        let tmp =
            std::env::temp_dir().join(format!("pengj-upd-legacy-hash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // 模板：agent 层 AGENTS.md 含受管块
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

        // 磁盘 legacy 文件（无受管块标记）+ 用户自定义内容
        let disk = "# proj 编码规范\n\n## 项目专属\n- 用户规则\n";
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        write_test_file(proj.join("AGENTS.md"), disk).unwrap();

        // 旧版 adopt 记录的「合并哈希」= sha(磁盘 + 追加的受管块)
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

        // 磁盘内容 = 置顶的受管块 + 原用户内容，用户内容不丢失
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
        // 累加文件（.gitignore/.gitattributes）现为单一托管块（块内按层拼接），
        // 需走受管块合并：用户已有内容保留在块外，模板块追加到末尾。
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

        // 项目：用户有自己的 .gitignore，与模板 concat 内容不同且无托管块
        let user_gitignore = "/target/\n/debug/\n/my-custom-ignore/\n";
        let proj = tmp.join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        write_test_file(proj.join(".gitignore"), user_gitignore).unwrap();

        // 渲染 concat，把模板哈希写进 manifest（模拟旧版 adopt 的基线）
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

        // 旧无块文件应追加单一托管块（块内带层头），用户内容保留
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

        // 模板：agent 层 AGENTS.md 含受管块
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

        // 存量项目：AGENTS.md 是 legacy 文件，没有受管块标记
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

        // 磁盘内容 = 置顶的受管块 + 原用户内容，用户内容不丢失
        let disk = std::fs::read_to_string(proj.join("AGENTS.md")).unwrap();
        assert!(disk.starts_with(
            "<!-- PENGJ_TEMPLATE_START -->\nmanaged v1\n<!-- PENGJ_TEMPLATE_END -->\n\n# 项目规范"
        ));
        assert!(disk.contains("## 用户自定义规则\n- 规则 A\n- 规则 B"));

        // manifest 记录合并后文件的哈希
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

    /// 存量项目的技能主文档是「整文件全自定义」旧形态（无托管块）时：
    /// adopt 自动接管——框架插入 frontmatter 之后、原文下移到纳管过渡区
    /// （暂时双流程）；文件入托管清单，后续 update 走正常替换且无冲突。
    #[test]
    fn adopt_takes_over_legacy_custom_skill_with_transition_zone() {
        let tmp = std::env::temp_dir().join(format!("pengj-adopt-skill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // 模板：agent 层带一个含受管块的 commit 技能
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

        // 存量项目：全自定义技能（无托管块、非空）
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

        // 接管结果：模板整页为准（frontmatter 含 description 用模板的），
        // 用户 frontmatter 丢弃，原正文保留在过渡区下方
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
        // 入托管清单 + 报双流程复核提示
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

        // 后续 update：走正常块替换路径——无冲突、幂等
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

    /// 磁盘上的技能文档已含托管块（旧版模板生成）：守卫不得误触发，
    /// adopt 仍走正常的「原位替换块区间」路径并纳入托管清单。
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

        // 项目：同结构旧版文件（含托管块 + 块外用户内容）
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

        // 块区间被替换为模板 v1，块外用户内容保留；纳入托管清单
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

    /// 复刻 ChahuRenderDebugger 纳管场景：存量项目自带 .cargo/config.toml（同名
    /// target 表）、自定义 AGENTS.md，以及旧的 Node 生态文件（package.json /
    /// commitlint.config.js）。adopt 必须产出合法 TOML（无重复表头）、保留用户键、
    /// 补齐 gate 层的门禁文件；旧的 Node 文件不再被模板接管、必须原样保留；
    /// 随后 update 幂等。
    #[test]
    fn adopt_legacy_project_full_scenario_then_update_is_idempotent() {
        let tmp = std::env::temp_dir().join(format!("pengj-adopt-chahu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();

        // ---- 模板三层：common / gate（提交门禁）/ rustx（cargo 配置）----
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

        // ---- 存量项目 ----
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

        // -- gate 层产出门禁配置与钩子脚本 --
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

        // -- 旧的 Node 生态文件不再被模板接管：必须原样保留 --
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

        // -- TOML 结构化合并：合法、去重、保用户键 --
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

        // -- 文本受管块置顶插入 legacy AGENTS.md 并标记复核 --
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

        // -- update 幂等：不再有更新/新增/冲突 --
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

    /// 存量项目从旧层迁移到 `gate` 时，`.pengj-templates/gate.toml` 从未落过盘——它是 gate 层的
    /// update_ignore 文件，但 update_ignore 的语义是「首次生成时写入、之后归用户
    /// 所有」，不是「永远不写」。缺失时必须补写，否则新接入的门禁没有配置；补写
    /// 之后用户改过的内容仍然不被覆盖。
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

        // 模拟「项目已有 manifest、层已接入，但 update_ignore 文件还缺失」
        let proj = tmp.join("app");
        std::fs::create_dir_all(&proj).unwrap();
        ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: "0.0.0".to_string(),
            project_name: "app".to_string(),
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

        // 用户改过之后，update 不再接管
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
                .contains_key(&manifest_key(".pengj-templates/gate.toml")),
            "归用户所有的文件不得从托管账本消失"
        );

        // 账本缺失时按磁盘内容补登：早期版本会在跳过 update_ignore 时丢条目
        let mut healed = ProjectManifest::load(&proj).unwrap();
        healed
            .files
            .remove(&manifest_key(".pengj-templates/gate.toml"));
        healed.save(&proj).unwrap();
        let upd = update_project(&templates, &proj).expect("third update should succeed");
        assert!(upd.updated.is_empty() && upd.created.is_empty());
        assert!(
            ProjectManifest::load(&proj)
                .unwrap()
                .files
                .contains_key(&manifest_key(".pengj-templates/gate.toml")),
            "账本缺失时必须按磁盘内容补登"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// `update_ignore` 冻结的是配置**值**，不是说明。文件里的受管说明块仍随模板刷新，
    /// 否则模板改了语义，项目里的注释会永久停在旧说法上——scope 三态从「空列表放行」
    /// 反转为「空列表拒绝」时踩的就是这个坑：注释比代码危险，因为它会被当真。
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

    /// 存量项目（旧版模板产物）的 `update_ignore` 文件没有受管块：说明块置顶插入，
    /// 配置值一个字节不动，并计入 needs_review 让用户清掉残留的旧说明。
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

    /// 跨过破坏性版本时，update 报告里必须带上迁移提示，并把 manifest 版本推到当前，
    /// 保证同一条提示不会每次 update 都重复喊。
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

    /// 老项目的 manifest 里写着 `lefthook` 层：模板已用 `gate` 层取代它，
    /// 更新时必须把层名迁移过去，而不是当成「已移除的层」静默丢弃——
    /// 否则老项目的提交门禁就此消失。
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

        // 直接用历史层名解析：应映射到 gate，而不是报「未知层」
        let ordered = templates
            .resolve_layers(&["lefthook".to_string()])
            .expect("lefthook 应映射到 gate");
        assert_eq!(ordered, vec!["gate".to_string()]);

        // 老项目的 manifest 写着 lefthook，update 后应变成 gate 且门禁文件被补齐
        let proj = tmp.join("legacy");
        std::fs::create_dir_all(&proj).unwrap();
        let manifest = ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: "0.0.0".to_string(),
            project_name: "legacy".to_string(),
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

    /// 钩子脚本必须带可执行位：git 在 Unix 上靠它决定跑不跑这个钩子，
    /// 缺位就等于门禁没装，而且不会有任何报错。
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

        // 模板：common + vscode 层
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

        // 存量项目：已有 *.code-workspace（含用户自定义 settings），没有 .vscode/settings.json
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

        // 不新建独立 settings 文件；配置并入 workspace 文件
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

        // 后续 update：不创建独立 settings 文件、workspace 合并幂等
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

        // 1. generate without "skills" in options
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

        // 2. update should also preserve or backfill skills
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

        // 1. With commit_and_push = true (zh)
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

        // 2. With commit_and_push = true (en)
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

        // 3. With commit_and_push = false (zh)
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

        // 1. With chinese_programming = true (zh, rust layer)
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

        // 1b. With chinese_programming = true (zh, rust-workspace layer)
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

        // 2. With chinese_programming = true (en, rust layer)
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

        // 3. With chinese_programming = true (zh, agent layer ONLY, no rust layer)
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

        // 1. rust layer (zh)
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

        // 2. rust-workspace layer (en)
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

        // 3. agent layer only (no rust / rust-workspace)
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

        // 校验 fmt-diff 与 fmt-diff-check 配方在单 crate 与 workspace 模板中均生效且双语无串语
        for rendered in [&just_en, &just_zh] {
            assert!(rendered.contains("fmt-diff:"));
            assert!(rendered.contains("fmt-diff-check:"));
            assert!(rendered.contains("origin/main..HEAD -- '*.rs'"));
            assert!(rendered.contains("--config-path rustfmt.toml"));
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// gate 层负责代码语言守卫：`.pengj-templates/gate.toml` 按 `chinese_programming` / `commit_zh`
    /// 渲染出配置与提交规则，`.githooks/*` 挂上钩子，AGENTS.md 的规范条目随层出现；
    /// 钩子脚本本身与语言轴无关（只跟随 skill_lang 的注释语言）。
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

        // -- .pengj-templates/gate.toml：代码语言与提交主题语言两条轴都按选项渲染 --
        let zh_config =
            std::fs::read_to_string(zh_root.join(".pengj-templates/gate.toml")).unwrap();
        assert!(
            zh_config.contains("mode = \"english\""),
            "chinese_programming=false 应渲染成 english，实际:\n{zh_config}"
        );
        assert!(
            zh_config.contains("repo_lang = \"zh\""),
            "commit_zh=true 应渲染成 zh，实际:\n{zh_config}"
        );
        assert!(zh_config.contains("commit.types = ["));
        // 生成即放行任意 scope：空列表在 0.67 之后意味着「拒绝所有」，
        // 拿它当新项目默认值等于开局就拦住 `feat(x): ...`。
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
            en_config.contains("mode = \"chinese\""),
            "chinese_programming=true 应渲染成 chinese，实际:\n{en_config}"
        );
        assert!(
            en_config.contains("repo_lang = \"en\""),
            "commit_zh=false 应渲染成 en，实际:\n{en_config}"
        );
        assert!(
            !contains_cjk(&en_config),
            "英文项目的 .pengj-templates/gate.toml 不得含汉字，实际:\n{en_config}"
        );

        // -- 钩子脚本：随层生成，带 gate 标记 --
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

        // -- 规范条目随层出现 --
        let zh_agents = std::fs::read_to_string(zh_root.join("AGENTS.md")).unwrap();
        assert!(zh_agents.contains("代码语言守卫"));
        assert!(!zh_agents.contains("Code-language guard"));
        assert!(zh_agents.contains("just gate-check"));

        let en_agents = std::fs::read_to_string(en_root.join("AGENTS.md")).unwrap();
        assert!(en_agents.contains("Code-language guard"));
        // 中文编程本身就会在示例里给出中文标识符（如 `HttpRequest快照`），这里只校验文案语言。
        assert!(!en_agents.contains("代码语言守卫"));

        // 没有 gate 层的项目不该出现这条规范（也就没有门禁可跑）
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

    /// 门禁只有一套实现：钩子直接调 CLI，没装 CLI 就拦下提交；强制力落在 `ci` 层的
    /// workflow + 必需状态检查的 ruleset 上，模板不再自带第二套 shell 规则集。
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

        // -- 钩子激活与环境自检已收编进 CLI：不再产出独立 install.sh / doctor.* 脚本 --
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

        // -- 只有一套实现：模板不再产出兜底脚本 --
        assert!(
            !zh_root.join(".githooks").join("gate-fallback.sh").exists(),
            "门禁只在 CLI 里实现，模板不得再产出兜底脚本"
        );

        // -- 钩子：只负责找到 CLI 并交给它，找不到就拦下提交 --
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

        // -- 配方入口：justfile 直调 CLI doctor，gate.just 不再含 gate-hooks-local --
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

        // -- 服务端第一道：workflow --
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

        // -- 服务端第二道：ruleset 的 context 必须与 workflow 的 job 名一致 --
        let ruleset =
            std::fs::read_to_string(zh_root.join(".github").join("rulesets").join("gate.json"))
                .unwrap();
        let job_name = workflow
            .lines()
            .filter_map(|line| {
                // job 的 `name:` 是缩进的；步骤名带 `- ` 前缀，workflow 顶层的 `name:` 不缩进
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

        // -- PR 自查清单 --
        assert!(
            zh_root
                .join(".github")
                .join("pull_request_template.md")
                .is_file(),
            "ci 层必须产出 PR 自查清单"
        );

        // -- 英文项目：这两处目录不得残留汉字 --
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

        // 构造一层模板：含 1 个带托管块文件，1 个无托管块文件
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

        // 生成项目
        let opts = BTreeMap::new();
        generate(&templates, "project", &["layer1".to_string()], opts, &tmp).unwrap();

        // 1. 刚刚生成：审计结果应当干净（无任何违规）
        let rep1 = audit_project(&templates, &proj_dir, true).unwrap();
        assert!(!rep1.has_violations);
        let doc_item = rep1.items.iter().find(|i| i.path == "doc.md").unwrap();
        assert_eq!(doc_item.status, AuditFileStatus::InSync);
        let script_item = rep1.items.iter().find(|i| i.path == "script.sh").unwrap();
        assert_eq!(script_item.status, AuditFileStatus::InSync);

        // 2. 在 doc.md 托管块外新增用户专属内容（合规自定义）
        write_test_file(
            proj_dir.join("doc.md"),
            "Intro\n<!-- PENGJ_TEMPLATE_START -->\nManaged Block V1\n<!-- PENGJ_TEMPLATE_END -->\nOutro\n## Project Custom Notes\n",
        )
        .unwrap();
        let rep2 = audit_project(&templates, &proj_dir, true).unwrap();
        assert!(!rep2.has_violations);
        let doc_item2 = rep2.items.iter().find(|i| i.path == "doc.md").unwrap();
        assert_eq!(doc_item2.status, AuditFileStatus::ProjectCustomized);

        // 3. 在 doc.md 托管块【内部】篡改内容 -> 产生 ViolatedManagedBlock 违规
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

        // 4. 篡改无托管块的 script.sh -> 产生 LocallyModifiedFile 违规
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

        // 构造层 agent
        let agent_layer = tpl_dir.join("agent");
        std::fs::create_dir_all(agent_layer.join(".agents/skills/caveman")).unwrap();
        write_test_file(
            agent_layer.join("layer.toml"),
            "name = \"agent\"\ndescription = \"Agent 层\"\n",
        )
        .unwrap();
        // 纯技能 caveman 无托管块
        write_test_file(
            agent_layer.join(".agents/skills/caveman/SKILL.md"),
            "---\nname: caveman\ndescription: caveman\n---\n# Caveman V1\n",
        )
        .unwrap();

        let templates = Templates::new(&tpl_dir);
        let mut opts = BTreeMap::new();
        opts.insert("skills".to_string(), serde_json::json!(["caveman"]));
        generate(&templates, "myproject", &["agent".to_string()], opts, &tmp).unwrap();

        // 模拟上游模板升级了 caveman
        write_test_file(
            agent_layer.join(".agents/skills/caveman/SKILL.md"),
            "---\nname: caveman\ndescription: caveman\n---\n# Caveman V2 Updated\n",
        )
        .unwrap();

        // 模拟本地磁盘存在修改（无托管块）
        write_test_file(
            proj_dir.join(".agents/skills/caveman/SKILL.md"),
            "---\nname: caveman\ndescription: caveman\n---\n# Caveman V1 Local Tweaked\n",
        )
        .unwrap();

        // 1. sync_skills = false 时更新：应当判定为冲突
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

        // 2. sync_skills = true 时更新：纯技能应当平滑覆盖更新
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

        // 验证文件内容已被更新为 V2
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

        // 验证文件初始存在
        assert!(proj_dir.join("sub/orphan.txt").is_file());
        assert!(proj_dir.join("modified_orphan.txt").is_file());
        assert!(proj_dir.join("stay.txt").is_file());

        // 用户修改了 modified_orphan.txt，未动 sub/orphan.txt
        write_test_file(
            proj_dir.join("modified_orphan.txt"),
            "user modified content\n",
        )
        .unwrap();

        // 模板移除了 sub/orphan.txt 与 modified_orphan.txt（仅保留 stay.txt）
        std::fs::remove_file(l1.join("sub/orphan.txt")).unwrap();
        std::fs::remove_dir(l1.join("sub")).unwrap();
        std::fs::remove_file(l1.join("modified_orphan.txt")).unwrap();

        // 执行 update
        let rep = update_project(&templates, &proj_dir).unwrap();

        // 1. 未修改的 orphan.txt 应当被物理删除，且空目录 sub 也被清理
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

        // 2. 被修改的 modified_orphan.txt 应当被保护，保留在磁盘上并上报冲突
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

        // 3. 检查 manifest 更新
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

        // 模拟模板又删掉一个技能：存量 manifest 里仍留着旧名字，update 应清理并上报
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

    /// 造一份层元数据表：层 id -> 声明的配套技能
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

        // 未启用该层不注入；显式空列表不注入；已存在时幂等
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
        // 声明的技能在模板中已不存在：静默跳过，不阻断流程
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
        // 未声明 skills 的层行为与之前完全一致（空列表）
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

        // 只勾选 caveman 技能 + bque 层：四个入口都应把 bque 补进技能清单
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

        // 1) 生成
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

        // 2) 纳管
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

        // 3) 更新：先把技能清单改回只有 caveman，模拟存量项目半接入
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

        // 4) 增量加层：先做只有 common+agent 的项目，再加 bque 层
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

        // 存量项目里显式清空技能列表后，update 也不该注入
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

    /// 真实模板目录（仓库里的 `templates/`）。
    fn real_templates() -> Templates {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("templates");
        Templates::new(&root)
    }

    /// 子仓库层：登记表与配方模块成对出现，登记表本身可被机器解析。
    ///
    /// 这是「新增层」最核心的断言形状——产物存在 + 反向断言（不勾选就没有）。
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

        // 层 -> 技能联动：勾层即带上技能，且技能指向同一份登记表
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

        // 反向断言：不勾选时产物一个都不出现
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

    /// 登记表归项目所有：模板更新刷新说明块，用户填的条目逐字保留且仍可解析。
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

        // 项目登记一条子仓库（模板不该动它）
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

    /// 工作树层：配方模块与共享编译目录接线成对出现，且不往 Cargo 配置里写产物目录。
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

        // 构建配方注入 CARGO_TARGET_DIR，且值来自 CLI 的同一份推导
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

        // 回归防线：结构化合并的 Cargo 配置里不得出现 target-dir
        let cargo_config = std::fs::read_to_string(proj.join(".cargo/config.toml")).unwrap();
        assert!(
            !cargo_config.contains("target-dir"),
            "共享目录不得写进 Cargo 配置（会与用户自定义区冲突并整文件不写盘）: {cargo_config}"
        );

        // 层 -> 技能联动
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

        // common 层产出薄引导脚本 doctor.sh / doctor.cmd，justfile 仍直调 CLI doctor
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

        // 反向断言：不勾选时产物与检查都不出现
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

    /// 两个新层互不依赖：只勾一个时，另一个的产物与检查项都不出现。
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

        // audit 路径按 manifest 实际记录的层巡检，不注入联动层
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

    /// 汉字（CJK 统一表意文字）检测，用于「英文项目零中文文案」回归校验。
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

    /// `skill_lang` 是全部模板层「面向人的文案」语言轴：`en` 时生成的所有文本文件
    /// （just/gate/Cargo/技能/AGENTS 等）都不得出现汉字；`zh` 时保持既有中文文案。
    /// `commit_zh` 独立控制门禁的提交主题语言规则值（`.pengj-templates/gate.toml` 的 `commit.subject_lang`）。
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

        // 钩子激活已收编进 CLI（无 .githooks/install.sh），common 层产出双语引导脚本 doctor.{sh,cmd}，justfile 直调 CLI doctor，gate.just 无旧配方。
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

        // 双向语言门禁：英文项目零汉字、中文项目面向人的文案不得缺中文。
        // 收口到 i18n_audit，避免「只查 en 不查 zh」漏掉缺双语分支的纯英文模板。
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

    /// 语言变体文件：`<stem>.<lang>.<ext>` 按 `skill_lang` 二选一，产物去掉语言标记，
    /// 且非命中语言的那份不会落到项目里。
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
        // 提交语言轴变体：跟随 commit_zh，而非 skill_lang
        write_test_file(layer.join("msg.commit.zh.js"), "// 中文提交校验\n").unwrap();
        write_test_file(layer.join("msg.commit.en.js"), "// english commit check\n").unwrap();
        std::fs::create_dir_all(&tmp).unwrap();

        let templates = Templates::new(&tpl);
        let layers = vec!["demo".to_string()];
        // (项目名, repo_lang, 文档轴期望, 提交轴期望)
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
            // 渲染器会去掉文件末尾换行，比较时统一 trim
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

    /// 把仓库根当成模板根（少写末尾的 `templates/`）时必须直接报错。
    ///
    /// 曾经的表现是：层清单解析为空 -> 清单里每个文件都被判「上游已删除」->
    /// 105 个受管文件被物理删除，版本号还照常往上跳，看起来像一次正常更新。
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

        // 指到父目录：它存在、可读，但直接子目录里没有 layer.toml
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

    /// 模板根有效但一个层都对不上（指到了别的仓库的 templates/）时同样必须报错。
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

        // 另一份模板根：有层目录，但没有本项目用到的 common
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

    /// 存量项目若曾由旧模板记录了未改动的 `doctor.sh` / `doctor.ps1` 与 `.githooks/install.sh`，
    /// 执行 `update_project` 后应自动清理这些旧脚本并记入 `removed`，同时保留 `doctor.d/`。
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

        // 模拟旧版模板曾产出且未被用户修改过的三个脚本，并登记进 manifest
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

        // .githooks/install.sh 与旧版 doctor.ps1 均应被清理；旧版 doctor.sh 由新引导脚本覆盖升级，并产出 doctor.cmd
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

    /// `common` 层生成 `CONTRIBUTING.md`：
    /// - 按 `layers` 动态渲染 `just` / `gate` / `subrepo` / `rust-workspace` / `bque` 条目；
    /// - 含 `<!-- PENGJ_TEMPLATE_START -->` / `<!-- PENGJ_TEMPLATE_END -->` 托管块；
    /// - 中英文双语分别通过 `i18n_audit`（英文零汉字，中文必含汉字）。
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

        // 双向语言审计均通过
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

        // 最小 common 层（未启用 just / gate / subrepo）直接给出 CLI doctor 入口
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

        // 校验 doctor.cmd 双语内容、chcp 65001 与 pwsh 检测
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

    /// `CONTRIBUTING.md` 更新与存量纳管：
    /// 1. 已有锚点块且块外有项目自定义内容时，`update` 仅刷新块内内容，块外 100% 保留；
    /// 2. 存量项目已有无锚点 `CONTRIBUTING.md` 时，`update` 将托管块置顶插入并 100% 保留原内容。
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

        // 模拟用户在块外追加项目专属内容，同时块内是旧版文案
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
        // 让 manifest 里的哈希与当前磁盘一致（模拟历史版本），确保触发更新而非冲突跳过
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

        // 场景 2：存量项目已有无锚点的自定义 CONTRIBUTING.md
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

    /// 自动探测 `repo_url` 与 `has_submodules`：
    /// - 无 `.gitmodules` 且未启用 `subrepo` 层时，生成 `git clone <https-url>`；
    /// - 存在非空 `.gitmodules` 时，即使未启用 `subrepo` 层也生成 `git clone --recursive <https-url>`；
    /// - `doctor.sh` 具备可执行位（Unix），中英文均通过 `i18n_audit`。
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

        // 初始化 git 并设置 SSH origin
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

        // 添加非空 .gitmodules 后重新 update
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

    /// 零前置薄引导脚本 `setup.sh` / `setup.cmd` 契约：
    /// - 随 `common` 层生成，支持 `skill_lang` 双语且双向 `i18n_audit` 均零违规；
    /// - `setup.sh` 具备可执行位（Unix `100755`）、补齐 PATH、支持 `--dry-run`、支持 `curl`/`wget` 回退与 `$GITHUB_PATH`；
    /// - `setup.cmd` 为 UTF-8 无 BOM + CRLF、启用 `chcp 65001`、支持 `--dry-run`、PowerShell 安装与 `%GITHUB_PATH%`；
    /// - 既有的 `doctor.sh` / `doctor.cmd` 依然保持纯只读，不包含自动下载执行逻辑。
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

            // 双向 i18n_audit 必须零违规
            let audit = crate::i18n_audit::audit_generated(&proj, expected_lang);
            assert!(
                !audit.has_violations(),
                "{lang_str} 项目双向语言审计应零违规，实际: {:?}",
                audit.findings
            );

            // 确认 doctor.sh / doctor.cmd 保持纯只读，无任何实际执行的下载逻辑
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

        // 1. 生成中英两版项目，验证层依赖、技能声明式联动、justfile 导入与双向语言审计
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
            assert!(proj.join(".pengj-templates/ci-worker.toml").is_file());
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

        // 2. 验证 update_ignore：刷新受管说明块，冻结块外用户配置值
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

        // 3. 验证 add_layer：存量项目增量接入 delta-release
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

        // 1. 私有仓轨道（含 ci-worker + just）：路由至同组织代理仓 release-run.yml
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

        // 2. 公开仓轨道（含 rust-ci + just，不含 ci-worker）：路由至本仓 release.yml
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

        // 3. 纯本地项目（仅 common + just，不含任何 CI 层）：不导入 release.just；增量加 ci-worker 后自动导入并切至代理轨道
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
}
