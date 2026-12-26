use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{CoreError, Result};
use crate::i18n_audit::Lang;
use crate::subrepo::{DependencyMode, SubrepoEntry, SubrepoRegistry};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckLevel {
    Pass,
    Warn,
    Fail,
}

impl CheckLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            CheckLevel::Pass => "pass",
            CheckLevel::Warn => "warn",
            CheckLevel::Fail => "fail",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckItem {
    pub name: String,
    pub level: CheckLevel,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remedy: Option<String>,
}

impl CheckItem {
    fn pass(name: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            level: CheckLevel::Pass,
            detail: detail.into(),
            remedy: None,
        }
    }

    fn warn(name: impl Into<String>, detail: impl Into<String>, remedy: Option<String>) -> Self {
        Self {
            name: name.into(),
            level: CheckLevel::Warn,
            detail: detail.into(),
            remedy,
        }
    }

    fn fail(name: impl Into<String>, detail: impl Into<String>, remedy: Option<String>) -> Self {
        Self {
            name: name.into(),
            level: CheckLevel::Fail,
            detail: detail.into(),
            remedy,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckReport {
    pub root: String,
    pub items: Vec<CheckItem>,
}

impl CheckReport {
    pub fn has_failures(&self) -> bool {
        self.items.iter().any(|i| i.level == CheckLevel::Fail)
    }

    pub fn has_warnings(&self) -> bool {
        self.items.iter().any(|i| i.level == CheckLevel::Warn)
    }

    pub fn exit_code(&self) -> i32 {
        if self.has_failures() {
            1
        } else if self.has_warnings() {
            2
        } else {
            0
        }
    }
}

pub fn check_project(project_dir: &Path) -> Result<CheckReport> {
    check_project_with_lang(project_dir, Lang::Zh)
}

pub fn check_project_with_lang(project_dir: &Path, lang: Lang) -> Result<CheckReport> {
    let root = absolute(project_dir, lang)?;
    let registry = SubrepoRegistry::load(&root)?.ok_or_else(|| {
        let message = match lang {
            Lang::Zh => format!(
                "未找到子仓库登记表: {}（该项目可能未勾选「子仓库」层）",
                crate::subrepo::SUBREPO_REGISTRY_REL
            ),
            Lang::En => format!(
                "sub-repository registry not found: {} (the project may not have the subrepo layer enabled)",
                crate::subrepo::SUBREPO_REGISTRY_REL
            ),
        };
        CoreError::SubrepoRegistry(message)
    })?;

    let mut items = Vec::new();

    if registry.entries.is_empty() {
        let (name, detail, remedy) = match lang {
            Lang::Zh => (
                "登记表",
                "登记表里没有任何子仓库条目，本次体检没有可检查的对象",
                format!(
                    "在 {} 里登记 [[subrepo]] 条目后再跑一次",
                    crate::subrepo::SUBREPO_REGISTRY_REL
                ),
            ),
            Lang::En => (
                "registry",
                "no sub-repository entries registered; nothing to check",
                format!(
                    "add [[subrepo]] entries to {} and run the check again",
                    crate::subrepo::SUBREPO_REGISTRY_REL
                ),
            ),
        };
        items.push(CheckItem::warn(name, detail, Some(remedy)));
        return Ok(CheckReport {
            root: display_path(&root),
            items,
        });
    }

    let host_excludes = HostWorkspace::detect(&root);

    for entry in &registry.entries {
        check_entry(&root, entry, &host_excludes, lang, &mut items);
    }

    Ok(CheckReport {
        root: display_path(&root),
        items,
    })
}

struct HostWorkspace {
    definition: Option<String>,
    excludes: Vec<String>,
}

impl HostWorkspace {
    fn detect(root: &Path) -> Self {
        let cargo = root.join("Cargo.toml");
        if !cargo.is_file() {
            return Self {
                definition: None,
                excludes: Vec::new(),
            };
        }
        let Ok(text) = std::fs::read_to_string(&cargo) else {
            return Self {
                definition: None,
                excludes: Vec::new(),
            };
        };
        let Ok(value) = text.parse::<toml::Value>() else {
            return Self {
                definition: None,
                excludes: Vec::new(),
            };
        };
        if value.get("workspace").is_none() {
            return Self {
                definition: None,
                excludes: Vec::new(),
            };
        }
        let excludes = value
            .get("workspace")
            .and_then(|w| w.get("exclude"))
            .and_then(|e| e.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str())
                    .map(normalize_rel_path)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            definition: Some("Cargo.toml".to_string()),
            excludes,
        }
    }

    fn excludes(&self, path: &str) -> bool {
        let target = normalize_rel_path(path);
        self.excludes.iter().any(|excluded| {
            let dir = excluded.trim_end_matches('/');
            target == dir || target.starts_with(&format!("{dir}/"))
        })
    }
}

fn check_entry(
    root: &Path,
    entry: &SubrepoEntry,
    host: &HostWorkspace,
    lang: Lang,
    items: &mut Vec<CheckItem>,
) {
    if entry.has_workspace {
        match &host.definition {
            None => {
                let detail = match lang {
                    Lang::Zh => "该子仓库自带工作区定义，但宿主项目没有工作区定义，无需排除",
                    Lang::En => {
                        "this sub-repository defines its own workspace, but the host project has no workspace; no exclusion needed"
                    }
                };
                items.push(CheckItem::pass(&entry.name, detail));
            }
            Some(definition) => {
                if host.excludes(&entry.path) {
                    let detail = match lang {
                        Lang::Zh => {
                            format!(
                                "该子仓库自带工作区定义，已被 {definition} 的工作区排除清单覆盖"
                            )
                        }
                        Lang::En => format!(
                            "this sub-repository defines its own workspace and is excluded in {definition}"
                        ),
                    };
                    items.push(CheckItem::pass(&entry.name, detail));
                } else {
                    let (detail, remedy) = match lang {
                        Lang::Zh => (
                            format!(
                                "该子仓库自带工作区定义，但未出现在 {definition} 的工作区排除清单里——\
                                 宿主工作区会把它的成员当作自己的 path 成员，继承错误的包元数据并解析失败"
                            ),
                            format!(
                                "把 \"{}\" 加到 {definition} 的 [workspace] exclude 列表里",
                                entry.path
                            ),
                        ),
                        Lang::En => (
                            format!(
                                "this sub-repository defines its own workspace, but is missing from [workspace] exclude in {definition} — \
                                 the host workspace will treat its members as its own path members and fail to resolve"
                            ),
                            format!(
                                "add \"{}\" to [workspace] exclude in {definition}",
                                entry.path
                            ),
                        ),
                    };
                    items.push(CheckItem::fail(&entry.name, detail, Some(remedy)));
                }
            }
        }
    }

    match entry.mode {
        DependencyMode::Submodule => check_submodule(root, entry, lang, items),
        DependencyMode::Fetch => {
            let detail = match lang {
                Lang::Zh => "由宿主构建系统按版本拉取，版本锁定在构建系统里，无需指针检查",
                Lang::En => {
                    "fetched by version via the host build system; no git pointer check needed"
                }
            };
            items.push(CheckItem::pass(&entry.name, detail));
        }
        DependencyMode::Local => check_local(root, entry, lang, items),
    }

    check_exposed_skills(root, entry, lang, items);
}

fn check_submodule(root: &Path, entry: &SubrepoEntry, lang: Lang, items: &mut Vec<CheckItem>) {
    let target = root.join(&entry.path);

    if !target.exists() {
        let (detail, remedy) = match lang {
            Lang::Zh => (
                format!("子模块未初始化：{} 不存在", entry.path),
                format!(
                    "运行 git submodule update --init --recursive -- {}",
                    entry.path
                ),
            ),
            Lang::En => (
                format!(
                    "submodule is not initialized: {} does not exist",
                    entry.path
                ),
                format!(
                    "run: git submodule update --init --recursive -- {}",
                    entry.path
                ),
            ),
        };
        items.push(CheckItem::fail(&entry.name, detail, Some(remedy)));
        return;
    }

    let status = git_output(root, &["submodule", "status", "--", &entry.path]);
    let Some(status) = status else {
        let (detail, remedy) = match lang {
            Lang::Zh => (
                "无法读取子模块状态（当前目录不是 git 工作树，或 git 不可用）",
                "在 git 工作树里重跑一次体检",
            ),
            Lang::En => (
                "cannot read submodule status (not a git work tree, or git is unavailable)",
                "re-run the check inside a git work tree",
            ),
        };
        items.push(CheckItem::warn(
            &entry.name,
            detail,
            Some(remedy.to_string()),
        ));
        return;
    };

    let Some(line) = status.lines().find(|l| !l.trim().is_empty()) else {
        let (detail, remedy) = match lang {
            Lang::Zh => (
                format!("子模块 {} 没有出现在 git submodule status 里", entry.path),
                format!(
                    "确认它已登记进 .gitmodules：git submodule update --init --recursive -- {}",
                    entry.path
                ),
            ),
            Lang::En => (
                format!(
                    "submodule {} is not listed in git submodule status",
                    entry.path
                ),
                format!(
                    "ensure it is registered in .gitmodules: git submodule update --init --recursive -- {}",
                    entry.path
                ),
            ),
        };
        items.push(CheckItem::warn(&entry.name, detail, Some(remedy)));
        return;
    };

    let (marker, rest) = line.split_at(1);
    match marker {
        "-" => {
            let (detail, remedy) = match lang {
                Lang::Zh => (
                    format!("子模块未初始化：{}", rest.trim()),
                    format!(
                        "运行 git submodule update --init --recursive -- {}",
                        entry.path
                    ),
                ),
                Lang::En => (
                    format!("submodule is not initialized: {}", rest.trim()),
                    format!(
                        "run: git submodule update --init --recursive -- {}",
                        entry.path
                    ),
                ),
            };
            items.push(CheckItem::fail(&entry.name, detail, Some(remedy)));
            return;
        }
        "U" => {
            let (detail, remedy) = match lang {
                Lang::Zh => (
                    format!("子模块存在合并冲突：{}", rest.trim()),
                    format!("在 {} 里解决冲突后重新提交", entry.path),
                ),
                Lang::En => (
                    format!("submodule has merge conflicts: {}", rest.trim()),
                    format!("resolve conflicts inside {} and commit again", entry.path),
                ),
            };
            items.push(CheckItem::fail(&entry.name, detail, Some(remedy)));
            return;
        }
        "+" => {
            let (detail, remedy) = match lang {
                Lang::Zh => (
                    format!(
                        "子模块指针与索引不一致：{}（本地检出与仓库记录不是同一个提交）",
                        rest.trim()
                    ),
                    format!(
                        "确认要保留哪个指针：git -C {} checkout <目标提交>，或 git add {} 记录当前指针",
                        entry.path, entry.path
                    ),
                ),
                Lang::En => (
                    format!(
                        "submodule pointer differs from index: {} (checked-out commit differs from recorded commit)",
                        rest.trim()
                    ),
                    format!(
                        "decide which commit to keep: git -C {} checkout <commit>, or git add {} to record the current commit",
                        entry.path, entry.path
                    ),
                ),
            };
            items.push(CheckItem::warn(&entry.name, detail, Some(remedy)));
            return;
        }
        _ => {}
    }

    let upstream = entry.upstream.as_deref().unwrap_or("");
    if upstream.is_empty() {
        let (detail, remedy) = match lang {
            Lang::Zh => (
                "登记表里没有登记 upstream，无法核对指针漂移",
                "在登记表里补上 upstream（上游跟踪分支）",
            ),
            Lang::En => (
                "upstream is not set in the registry; cannot check pointer drift",
                "add upstream (tracking branch) to the registry entry",
            ),
        };
        items.push(CheckItem::warn(
            &entry.name,
            detail,
            Some(remedy.to_string()),
        ));
        return;
    }

    let head = git_output(&target, &["rev-parse", "HEAD"]);
    let upstream_sha = git_output(&target, &["rev-parse", "--verify", "--quiet", upstream]);
    match (head, upstream_sha) {
        (Some(head), Some(upstream_sha)) => {
            let head = head.trim();
            let upstream_sha = upstream_sha.trim();
            if head == upstream_sha {
                let detail = match lang {
                    Lang::Zh => format!("子模块已就绪，指针与上游 {} 一致", upstream),
                    Lang::En => format!("submodule is ready and matches upstream {}", upstream),
                };
                items.push(CheckItem::pass(&entry.name, detail));
            } else {
                let (detail, remedy) = match lang {
                    Lang::Zh => (
                        format!(
                            "子模块指针与登记的上游 {} 已经漂移：本地 {}，上游 {}",
                            upstream,
                            short_sha(head),
                            short_sha(upstream_sha)
                        ),
                        format!(
                            "确认是否需要同步：git -C {} fetch && git -C {} log --oneline {}..{}",
                            entry.path, entry.path, upstream, upstream
                        ),
                    ),
                    Lang::En => (
                        format!(
                            "submodule pointer drifted from upstream {}: local {}, upstream {}",
                            upstream,
                            short_sha(head),
                            short_sha(upstream_sha)
                        ),
                        format!(
                            "check if sync is needed: git -C {} fetch && git -C {} log --oneline {}..{}",
                            entry.path, entry.path, upstream, upstream
                        ),
                    ),
                };
                items.push(CheckItem::warn(&entry.name, detail, Some(remedy)));
            }
        }
        (Some(_), None) => {
            let (detail, remedy) = match lang {
                Lang::Zh => (
                    format!(
                        "本地没有上游引用 {}，无法核对指针漂移（可能还没 fetch 过）",
                        upstream
                    ),
                    format!("先 fetch 再体检：git -C {} fetch", entry.path),
                ),
                Lang::En => (
                    format!(
                        "local upstream ref {} not found; cannot check pointer drift (try fetching first)",
                        upstream
                    ),
                    format!("fetch first and re-run: git -C {} fetch", entry.path),
                ),
            };
            items.push(CheckItem::warn(&entry.name, detail, Some(remedy)));
        }
        _ => {
            let detail = match lang {
                Lang::Zh => "无法读取子模块的提交号，无法核对指针漂移",
                Lang::En => "cannot read submodule commit hash; unable to check pointer drift",
            };
            items.push(CheckItem::warn(&entry.name, detail, None));
        }
    }
}

fn check_local(root: &Path, entry: &SubrepoEntry, lang: Lang, items: &mut Vec<CheckItem>) {
    let local_dir = entry.local_dir.as_deref().unwrap_or("");
    if local_dir.is_empty() {
        let (detail, remedy) = match lang {
            Lang::Zh => (
                "登记表里没有登记 local_dir，无法检查本地目录",
                "在登记表里补上 local_dir（本地同级目录）",
            ),
            Lang::En => (
                "local_dir is not set in the registry; cannot check local directory",
                "add local_dir (sibling directory path) to the registry entry",
            ),
        };
        items.push(CheckItem::fail(
            &entry.name,
            detail,
            Some(remedy.to_string()),
        ));
        return;
    }
    let target = root.join(local_dir);
    if target.is_dir() {
        let detail = match lang {
            Lang::Zh => format!("本地同级目录存在：{}", local_dir),
            Lang::En => format!("local sibling directory exists: {}", local_dir),
        };
        items.push(CheckItem::pass(&entry.name, detail));
    } else {
        let (detail, remedy) = match lang {
            Lang::Zh => (
                format!("本地同级目录不存在：{}", local_dir),
                format!("准备该目录，或把它检出到 {}", display_path(&target)),
            ),
            Lang::En => (
                format!("local sibling directory is missing: {}", local_dir),
                format!(
                    "prepare this directory or check it out at {}",
                    display_path(&target)
                ),
            ),
        };
        items.push(CheckItem::fail(&entry.name, detail, Some(remedy)));
    }
}

const POINTER_START: &str = "<!-- PENGJ_TEMPLATE_START -->";
const POINTER_END: &str = "<!-- PENGJ_TEMPLATE_END -->";
const EXCLUDE_START: &str = "# PENGJ_TEMPLATE_SUBREPO_SKILLS_START";
const EXCLUDE_END: &str = "# PENGJ_TEMPLATE_SUBREPO_SKILLS_END";

pub fn sync_exposed_skills(project_dir: &Path) -> Result<()> {
    let root = absolute(project_dir, Lang::Zh)?;
    let Some(registry) = SubrepoRegistry::load(&root)? else {
        return Ok(());
    };

    let mut all_skills: Vec<String> = Vec::new();
    for entry in &registry.entries {
        for skill in &entry.expose_skills {
            if !all_skills.iter().any(|s| s == skill) {
                all_skills.push(skill.clone());
            }
        }
    }
    if all_skills.is_empty() {
        return Ok(());
    }

    let skills_root = root.join(".agents").join("skills");
    std::fs::create_dir_all(&skills_root)?;
    sync_git_info_exclude(&root, &all_skills);

    for entry in &registry.entries {
        let base_rel = normalize_rel_path(&entry.path);
        for skill in &entry.expose_skills {
            let source_rel = format!("{base_rel}/.agents/skills/{skill}");
            let src = root.join(&source_rel);
            if !src.is_dir() {
                continue;
            }
            let dest = skills_root.join(skill);
            sync_single_exposed_skill(&dest, &src, &source_rel, skill);
        }
    }

    Ok(())
}

fn sync_single_exposed_skill(dest: &Path, src: &Path, source_rel: &str, skill: &str) {
    match std::fs::symlink_metadata(dest) {
        Ok(meta) => {
            if links_to_same_target(dest, src) {
                return;
            }
            let is_broken_link = (meta.file_type().is_symlink() || is_windows_reparse_point(&meta))
                && dest.canonicalize().is_err();
            if is_broken_link {
                let _ = remove_link_entry(dest);
            } else if is_managed_pointer_shell(dest, source_rel) {
                let _ = std::fs::remove_dir_all(dest);
            } else {
                return;
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return,
    }

    if crate::repo::create_dir_link(dest, src).is_err() {
        let _ = write_managed_pointer_shell(dest, src, source_rel, skill);
    }
}

fn check_exposed_skills(root: &Path, entry: &SubrepoEntry, lang: Lang, items: &mut Vec<CheckItem>) {
    if entry.expose_skills.is_empty() {
        return;
    }
    let base_rel = normalize_rel_path(&entry.path);
    for skill in &entry.expose_skills {
        let item_name = format!("{}:skill:{skill}", entry.name);
        let source_rel = format!("{base_rel}/.agents/skills/{skill}");
        let src = root.join(&source_rel);
        if !src.is_dir() {
            let (detail, remedy) = match lang {
                Lang::Zh => (
                    format!("声明暴露的子仓技能不存在：{source_rel}"),
                    format!(
                        "确认子仓库 {} 已同步到包含该技能的提交，或从 {} 的 expose_skills 移除 \"{skill}\"",
                        entry.path,
                        crate::subrepo::SUBREPO_REGISTRY_REL
                    ),
                ),
                Lang::En => (
                    format!("declared exposed skill does not exist: {source_rel}"),
                    format!(
                        "ensure sub-repository {} is updated to a commit containing this skill, or remove \"{skill}\" from expose_skills in {}",
                        entry.path,
                        crate::subrepo::SUBREPO_REGISTRY_REL
                    ),
                ),
            };
            items.push(CheckItem::fail(item_name, detail, Some(remedy)));
            continue;
        }

        let dest = root.join(".agents").join("skills").join(skill);
        match std::fs::symlink_metadata(&dest) {
            Ok(meta) => {
                if links_to_same_target(&dest, &src) {
                    let detail = match lang {
                        Lang::Zh => format!("已投影到 .agents/skills/{skill} -> {source_rel}"),
                        Lang::En => format!("projected to .agents/skills/{skill} -> {source_rel}"),
                    };
                    items.push(CheckItem::pass(item_name, detail));
                } else if is_managed_pointer_shell(&dest, &source_rel) {
                    let detail = match lang {
                        Lang::Zh => {
                            format!("已通过受管指针壳投影到 .agents/skills/{skill} -> {source_rel}")
                        }
                        Lang::En => format!(
                            "projected via managed pointer shell to .agents/skills/{skill} -> {source_rel}"
                        ),
                    };
                    items.push(CheckItem::pass(item_name, detail));
                } else if (meta.file_type().is_symlink() || is_windows_reparse_point(&meta))
                    && dest.canonicalize().is_err()
                {
                    let (detail, remedy) = match lang {
                        Lang::Zh => (
                            format!(".agents/skills/{skill} 是失效断链"),
                            "运行 just doctor --fix 自动修复断链".to_string(),
                        ),
                        Lang::En => (
                            format!(".agents/skills/{skill} is a broken link"),
                            "run `just doctor --fix` to repair the broken link".to_string(),
                        ),
                    };
                    items.push(CheckItem::warn(item_name, detail, Some(remedy)));
                } else {
                    let (detail, remedy) = match lang {
                        Lang::Zh => (
                            format!(".agents/skills/{skill} 已存在且未指向 {source_rel}，不会覆盖"),
                            format!(
                                "手动清理或重命名 .agents/skills/{skill} 后再运行 just doctor --fix"
                            ),
                        ),
                        Lang::En => (
                            format!(
                                ".agents/skills/{skill} already exists and does not point to {source_rel}; will not overwrite"
                            ),
                            format!(
                                "manually resolve or rename .agents/skills/{skill}, then re-run `just doctor --fix`"
                            ),
                        ),
                    };
                    items.push(CheckItem::fail(item_name, detail, Some(remedy)));
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let (detail, remedy) = match lang {
                    Lang::Zh => (
                        format!("子仓技能尚未投影到 .agents/skills/{skill}"),
                        "运行 just doctor --fix 自动建立投影链接".to_string(),
                    ),
                    Lang::En => (
                        format!("sub-repository skill is not projected to .agents/skills/{skill}"),
                        "run `just doctor --fix` to create the projection link".to_string(),
                    ),
                };
                items.push(CheckItem::warn(item_name, detail, Some(remedy)));
            }
            Err(err) => {
                let detail = match lang {
                    Lang::Zh => format!("无法读取 .agents/skills/{skill}: {err}"),
                    Lang::En => format!("cannot inspect .agents/skills/{skill}: {err}"),
                };
                items.push(CheckItem::fail(item_name, detail, None));
            }
        }
    }
}

fn links_to_same_target(dest: &Path, src: &Path) -> bool {
    matches!(
        (dest.canonicalize(), src.canonicalize()),
        (Ok(actual), Ok(expected)) if actual == expected
    )
}

#[cfg(windows)]
fn is_windows_reparse_point(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

#[cfg(not(windows))]
fn is_windows_reparse_point(_meta: &std::fs::Metadata) -> bool {
    false
}

fn remove_link_entry(path: &Path) -> std::io::Result<()> {
    std::fs::remove_file(path).or_else(|_| std::fs::remove_dir(path))
}

fn is_managed_pointer_shell(dest: &Path, source_rel: &str) -> bool {
    let skill_md = dest.join("SKILL.md");
    let Ok(content) = std::fs::read_to_string(skill_md) else {
        return false;
    };
    content.contains(POINTER_START) && content.contains(POINTER_END) && content.contains(source_rel)
}

fn write_managed_pointer_shell(
    dest: &Path,
    src: &Path,
    source_rel: &str,
    skill: &str,
) -> std::io::Result<()> {
    std::fs::create_dir_all(dest)?;
    let (name, description) = extract_frontmatter_summary(&src.join("SKILL.md"), skill);
    let body = format!(
        "---\nname: {name}\ndescription: >-\n  {description}\n---\n\n\
         {POINTER_START}\n\
         # {name} (Subrepo Skill Pointer)\n\n\
         This skill is bridged from `{source_rel}`.\n\
         Read `{source_rel}/SKILL.md` as the single source of truth before proceeding.\n\
         {POINTER_END}\n"
    );
    std::fs::write(dest.join("SKILL.md"), body)
}

fn extract_frontmatter_summary(skill_md: &Path, fallback_name: &str) -> (String, String) {
    let fallback_desc = format!("Bridged skill `{fallback_name}` from sub-repository.");
    let Ok(text) = std::fs::read_to_string(skill_md) else {
        return (fallback_name.to_string(), fallback_desc);
    };
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return (fallback_name.to_string(), fallback_desc);
    }
    let mut name = fallback_name.to_string();
    let mut desc_lines: Vec<String> = Vec::new();
    let mut in_desc = false;
    for line in lines {
        if line.trim() == "---" {
            break;
        }
        if let Some(rest) = line.strip_prefix("name:") {
            in_desc = false;
            let val = rest.trim().trim_matches('"').trim_matches('\'');
            if !val.is_empty() {
                name = val.to_string();
            }
        } else if let Some(rest) = line.strip_prefix("description:") {
            let val = rest.trim();
            if val == ">-" || val == ">" || val == "|-" || val == "|" {
                in_desc = true;
            } else {
                in_desc = false;
                let cleaned = val.trim_matches('"').trim_matches('\'');
                if !cleaned.is_empty() {
                    desc_lines.push(cleaned.to_string());
                }
            }
        } else if in_desc && (line.starts_with(' ') || line.starts_with('\t')) {
            desc_lines.push(line.trim().to_string());
        } else {
            in_desc = false;
        }
    }
    let desc = if desc_lines.is_empty() {
        fallback_desc
    } else {
        desc_lines.join(" ")
    };
    (name, desc)
}

fn sync_git_info_exclude(root: &Path, skills: &[String]) {
    let Some(raw_path) = git_output(root, &["rev-parse", "--git-path", "info/exclude"]) else {
        return;
    };
    let rel_or_abs = raw_path.trim();
    if rel_or_abs.is_empty() {
        return;
    }
    let exclude_path = {
        let candidate = PathBuf::from(rel_or_abs);
        if candidate.is_absolute() {
            candidate
        } else {
            root.join(candidate)
        }
    };
    if let Some(parent) = exclude_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let existing = std::fs::read_to_string(&exclude_path).unwrap_or_default();

    let mut block = String::new();
    block.push_str(EXCLUDE_START);
    block.push('\n');
    for skill in skills {
        block.push_str("/.agents/skills/");
        block.push_str(skill);
        block.push('\n');
    }
    block.push_str(EXCLUDE_END);
    block.push('\n');

    let updated = if let (Some(start), Some(end)) =
        (existing.find(EXCLUDE_START), existing.find(EXCLUDE_END))
        && start < end
    {
        let after_end = end + EXCLUDE_END.len();
        let tail = existing[after_end..]
            .strip_prefix('\n')
            .unwrap_or(&existing[after_end..]);
        format!("{}{}{}", &existing[..start], block, tail)
    } else if existing.is_empty() || existing.ends_with('\n') {
        format!("{existing}{block}")
    } else {
        format!("{existing}\n{block}")
    };

    if updated != existing {
        let _ = std::fs::write(exclude_path, updated);
    }
}

fn git_output(root: &Path, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).to_string())
}

fn short_sha(sha: &str) -> &str {
    let trimmed = sha.trim();
    if trimmed.len() > 8 {
        &trimmed[..8]
    } else {
        trimmed
    }
}

fn normalize_rel_path(path: &str) -> String {
    let mut text = path.trim().replace('\\', "/");
    while let Some(rest) = text.strip_prefix("./") {
        text = rest.to_string();
    }
    text.trim_end_matches('/').to_string()
}

fn absolute(root: &Path, lang: Lang) -> Result<PathBuf> {
    root.canonicalize().map_err(|error| {
        let message = match lang {
            Lang::Zh => format!("无法访问目录 {}: {error}", root.display()),
            Lang::En => format!("cannot access directory {}: {error}", root.display()),
        };
        CoreError::Git(message)
    })
}

fn display_path(path: &Path) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, content: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pengj-subrepo-check-{}-{}-{}",
            tag,
            std::process::id(),
            line!()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn 缺失登记表时报错而不是报通过() {
        let dir = temp_dir("missing");
        let error = check_project(&dir).expect_err("登记表缺失必须报错");
        assert!(
            error.to_string().contains("登记表"),
            "报错应点明是登记表的问题: {error}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 空登记表给出警告而不是失败() {
        let dir = temp_dir("empty");
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "# 只有说明\n",
        );
        let report = check_project(&dir).expect("空登记表应能体检");
        assert!(!report.has_failures(), "空登记表不该判失败");
        assert!(report.has_warnings(), "空登记表应给出警告");
        assert_eq!(report.exit_code(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 嵌套工作区红线命中时报错并给出排除指引() {
        let dir = temp_dir("redline");
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"ui\"\npath = \"submodules/ui\"\nmode = \"fetch\"\nhas_workspace = true\n",
        );
        write(
            &dir.join("Cargo.toml"),
            "[workspace]\nmembers = []\nexclude = [\"other\"]\n",
        );
        let report = check_project(&dir).expect("应能体检");
        assert!(report.has_failures(), "红线命中应判失败");
        let item = report
            .items
            .iter()
            .find(|i| i.level == CheckLevel::Fail)
            .expect("应有失败项");
        assert!(
            item.detail.contains("子模块") || item.detail.contains("工作区"),
            "失败说明应点明工作区: {}",
            item.detail
        );
        let remedy = item.remedy.as_ref().expect("红线失败必须给出修复指引");
        assert!(
            remedy.contains("submodules/ui") && remedy.contains("exclude"),
            "指引应说明把哪个路径加到排除清单: {remedy}"
        );
        assert_eq!(report.exit_code(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 嵌套工作区红线未命中时通过() {
        let dir = temp_dir("redline-ok");
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"ui\"\npath = \"submodules/ui\"\nmode = \"fetch\"\nhas_workspace = true\n",
        );
        write(
            &dir.join("Cargo.toml"),
            "[workspace]\nmembers = []\nexclude = [\"submodules/ui\"]\n",
        );
        let report = check_project(&dir).expect("应能体检");
        assert!(
            !report.has_failures(),
            "已排除时不该判失败: {:?}",
            report.items
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 排除清单写成目录形式也认() {
        let dir = temp_dir("redline-dir");
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"ui\"\npath = \"submodules/ui/crates\"\nmode = \"fetch\"\nhas_workspace = true\n",
        );
        write(
            &dir.join("Cargo.toml"),
            "[workspace]\nexclude = [\"submodules/ui/\"]\n",
        );
        let report = check_project(&dir).expect("应能体检");
        assert!(
            !report.has_failures(),
            "目录形式的排除项应覆盖其下的路径: {:?}",
            report.items
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 没有工作区定义的项目不判红线() {
        let dir = temp_dir("no-workspace");
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"ui\"\npath = \"submodules/ui\"\nmode = \"fetch\"\nhas_workspace = true\n",
        );
        let report = check_project(&dir).expect("应能体检");
        assert!(!report.has_failures(), "没有宿主工作区就没有红线可违反");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 子模块未初始化时报告条目名与补齐命令() {
        let dir = temp_dir("submodule-missing");
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"engine\"\npath = \"submodules/engine\"\nmode = \"submodule\"\nupstream = \"origin/main\"\n",
        );
        let report = check_project(&dir).expect("应能体检");
        assert!(report.has_failures(), "未初始化的子模块应判失败");
        let item = report
            .items
            .iter()
            .find(|i| i.level == CheckLevel::Fail)
            .expect("应有失败项");
        assert_eq!(item.name, "engine", "失败项应指明是哪个条目");
        assert!(item.detail.contains("未初始化"), "说明应点明未初始化");
        let remedy = item.remedy.as_ref().expect("必须给出补齐命令");
        assert!(
            remedy.contains("git submodule update --init"),
            "指引应给出补齐命令: {remedy}"
        );
        assert_eq!(report.exit_code(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 本地目录缺失时判失败() {
        let dir = temp_dir("local-missing");
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"pe\"\npath = \"external/pe\"\nmode = \"local\"\nlocal_dir = \"../pe\"\n",
        );
        let report = check_project(&dir).expect("应能体检");
        assert!(report.has_failures(), "本地目录不存在应判失败");
        let item = report
            .items
            .iter()
            .find(|i| i.level == CheckLevel::Fail)
            .expect("应有失败项");
        assert!(
            item.detail.contains("本地同级目录"),
            "说明应点明是本地目录问题"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 本地目录存在时通过() {
        let dir = temp_dir("local-ok");
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"pe\"\npath = \"external/pe\"\nmode = \"local\"\nlocal_dir = \"external/pe\"\n",
        );
        std::fs::create_dir_all(dir.join("external/pe")).unwrap();
        let report = check_project(&dir).expect("应能体检");
        assert!(
            !report.has_failures(),
            "本地目录存在应通过: {:?}",
            report.items
        );
        assert_eq!(report.exit_code(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 未知依赖模式在体检时报错而不是静默跳过() {
        let dir = temp_dir("bad-mode");
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"x\"\npath = \"submodules/x\"\nmode = \"vendor-drop\"\n",
        );
        let error = check_project(&dir).expect_err("未知模式必须报错");
        assert!(
            error.to_string().contains("vendor-drop"),
            "报错应点明未知值: {error}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 退出码分级区分失败与仅警告() {
        let dir = temp_dir("levels");
        write(&dir.join(crate::subrepo::SUBREPO_REGISTRY_REL), "# 空\n");
        assert_eq!(check_project(&dir).unwrap().exit_code(), 2, "仅警告应为 2");

        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"pe\"\npath = \"external/pe\"\nmode = \"local\"\nlocal_dir = \"external/pe\"\n",
        );
        assert_eq!(check_project(&dir).unwrap().exit_code(), 1, "有失败应为 1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 路径归一化处理斜杠与前后缀() {
        assert_eq!(normalize_rel_path("./submodules/ui/"), "submodules/ui");
        assert_eq!(normalize_rel_path("submodules\\ui"), "submodules/ui");
        assert_eq!(normalize_rel_path("  submodules/ui  "), "submodules/ui");
    }

    #[test]
    fn 英文模式下体检明细与修复建议零汉字() {
        let dir = temp_dir("en-lang");
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"ui\"\npath = \"submodules/ui\"\nmode = \"submodule\"\nupstream = \"origin/main\"\nhas_workspace = true\n",
        );
        write(
            &dir.join("Cargo.toml"),
            "[workspace]\nmembers = []\nexclude = []\n",
        );
        let report = check_project_with_lang(&dir, Lang::En).expect("英文模式应能体检");
        assert!(report.has_failures());
        for item in &report.items {
            assert!(
                !crate::contains_han(&item.name),
                "name 不应含汉字: {}",
                item.name
            );
            assert!(
                !crate::contains_han(&item.detail),
                "detail 不应含汉字: {}",
                item.detail
            );
            if let Some(remedy) = &item.remedy {
                assert!(!crate::contains_han(remedy), "remedy 不应含汉字: {remedy}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expose_skills_投影与断链自愈全链路() {
        let dir = temp_dir("expose-skills");
        write(
            &dir.join("submodules/ui/.agents/skills/design-guide/SKILL.md"),
            "---\nname: design-guide\ndescription: >-\n  UI design guide.\n---\n# Guide\n",
        );
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"ui\"\npath = \"submodules/ui\"\nmode = \"fetch\"\nexpose_skills = [\"design-guide\"]\n",
        );

        let before = check_project(&dir).expect("体检应成功");
        assert!(!before.has_failures());
        assert!(before.has_warnings());
        assert!(
            before
                .items
                .iter()
                .any(|i| i.name == "ui:skill:design-guide" && i.level == CheckLevel::Warn)
        );

        sync_exposed_skills(&dir).expect("同步技能投影应成功");
        let after = check_project(&dir).expect("体检应成功");
        assert!(!after.has_failures(), "投影后不应失败: {:?}", after.items);
        assert!(!after.has_warnings(), "投影后不应告警: {:?}", after.items);
        assert!(dir.join(".agents/skills/design-guide/SKILL.md").is_file());

        #[cfg(unix)]
        {
            let dest = dir.join(".agents/skills/design-guide");
            let _ = std::fs::remove_file(&dest).or_else(|_| std::fs::remove_dir_all(&dest));
            std::os::unix::fs::symlink(dir.join("nonexistent-target"), &dest).unwrap();

            let broken = check_project(&dir).expect("断链体检应成功");
            assert!(
                broken
                    .items
                    .iter()
                    .any(|i| i.name == "ui:skill:design-guide" && i.level == CheckLevel::Warn),
                "断链应报 Warn: {:?}",
                broken.items
            );

            sync_exposed_skills(&dir).expect("断链应能自愈");
            let healed = check_project(&dir).expect("自愈后体检应成功");
            assert!(!healed.has_failures() && !healed.has_warnings());
        }

        let en_report = check_project_with_lang(&dir, Lang::En).expect("英文体检应成功");
        for item in &en_report.items {
            assert!(
                !crate::i18n_audit::contains_han(&item.detail),
                "英文输出不得含汉字: {}",
                item.detail
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expose_skills_源技能缺失或目标冲突时报错且不覆盖() {
        let dir = temp_dir("expose-conflict");
        write(
            &dir.join("submodules/ui/.agents/skills/existing-skill/SKILL.md"),
            "# Upstream\n",
        );
        write(
            &dir.join(".agents/skills/existing-skill/SKILL.md"),
            "# Custom host skill\n",
        );
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"ui\"\npath = \"submodules/ui\"\nmode = \"fetch\"\nexpose_skills = [\"existing-skill\", \"missing-skill\"]\n",
        );

        sync_exposed_skills(&dir).expect("同步不应崩溃");
        assert_eq!(
            std::fs::read_to_string(dir.join(".agents/skills/existing-skill/SKILL.md")).unwrap(),
            "# Custom host skill\n"
        );

        let report = check_project(&dir).expect("体检应返回报告");
        assert!(report.has_failures());
        assert!(
            report
                .items
                .iter()
                .any(|i| i.name == "ui:skill:existing-skill" && i.level == CheckLevel::Fail)
        );
        assert!(
            report
                .items
                .iter()
                .any(|i| i.name == "ui:skill:missing-skill" && i.level == CheckLevel::Fail)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expose_skills_受管薄指针壳识别为通过() {
        let dir = temp_dir("expose-pointer");
        let src = dir.join("submodules/ui/.agents/skills/guide");
        write(
            &src.join("SKILL.md"),
            "---\nname: guide\ndescription: >-\n  Guide desc.\n---\n# Body\n",
        );
        write(
            &dir.join(crate::subrepo::SUBREPO_REGISTRY_REL),
            "[[subrepo]]\nname = \"ui\"\npath = \"submodules/ui\"\nmode = \"fetch\"\nexpose_skills = [\"guide\"]\n",
        );
        let dest = dir.join(".agents/skills/guide");
        write_managed_pointer_shell(&dest, &src, "submodules/ui/.agents/skills/guide", "guide")
            .unwrap();

        let report = check_project(&dir).expect("体检应成功");
        assert!(!report.has_failures() && !report.has_warnings());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
