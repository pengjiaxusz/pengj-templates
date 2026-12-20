//! 下游迁移水位线（migration watermark）：解析 `.pengj-templates/migrations.toml`、
//! 确定性探测当前仓库的三类上游依赖实际指针（`submodule` / `cargo-git` / `release-pin`），
//! 并与 `last_migrated_ref` 水位线比对，输出未消费迁移告警与结构化报告。
//!
//! 本模块全链路纯离线执行（严禁发起网络请求），供 `doctor` 自检与 `migration check`
//! 子命令共用单一实现；退出码约定与 `subrepo_check` 一致：`0` 全部通过、`1` 有失败、
//! `2` 仅有警告。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::i18n_audit::Lang;
use crate::subrepo_check::CheckLevel;

/// 水位线配置相对项目根的路径（模板产物目录内，不占用项目根命名空间）
pub const MIGRATION_WATERMARK_REL: &str = ".pengj-templates/migrations.toml";

/// 上游依赖接入形态：封闭枚举
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UpstreamKind {
    /// Git 子模块接入（通过 `path` 定位）
    Submodule,
    /// Cargo Git 依赖接入（通过 `manifest_path` 定位 `Cargo.toml` + `Cargo.lock`）
    CargoGit,
    /// 发布版本/二进制锁定（通过 `path` + `pattern` 正则提取 release tag）
    ReleasePin,
}

impl UpstreamKind {
    /// 全集（用于报错提示可用值）
    pub const ALL: [UpstreamKind; 3] = [
        UpstreamKind::Submodule,
        UpstreamKind::CargoGit,
        UpstreamKind::ReleasePin,
    ];

    /// 稳定字面量（写进配置文件与命令输出的规范写法）
    pub fn as_str(self) -> &'static str {
        match self {
            UpstreamKind::Submodule => "submodule",
            UpstreamKind::CargoGit => "cargo-git",
            UpstreamKind::ReleasePin => "release-pin",
        }
    }

    /// 解析字面量；未知形态一律硬错误，不静默跳过
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "submodule" => Ok(UpstreamKind::Submodule),
            "cargo-git" => Ok(UpstreamKind::CargoGit),
            "release-pin" => Ok(UpstreamKind::ReleasePin),
            other => Err(CoreError::MigrationWatermark(format!(
                "未知的依赖接入形态: {other}（可用值: {}）",
                UpstreamKind::ALL
                    .iter()
                    .map(|k| k.as_str())
                    .collect::<Vec<_>>()
                    .join(" / ")
            ))),
        }
    }

    /// 面向人的中文说明
    pub fn describe(self) -> &'static str {
        match self {
            UpstreamKind::Submodule => "git 子模块",
            UpstreamKind::CargoGit => "Cargo Git 依赖",
            UpstreamKind::ReleasePin => "发布版本锁定",
        }
    }
}

/// 单条上游依赖水位线登记
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpstreamEntry {
    /// 上游唯一名称
    pub name: String,
    /// 上游仓库标识（`owner/repo`）
    pub repo: String,
    /// 依赖接入形态
    pub kind: UpstreamKind,
    /// 相对项目根路径（`submodule` 与 `release-pin` 必填）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Cargo 清单相对路径（`cargo-git` 必填）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_path: Option<String>,
    /// 提取发布版本的正则表达式（`release-pin` 必填；优先取第 1 捕获组，否则取整段匹配）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    /// 最近一次完成迁移的上游引用（commit SHA 或 release tag）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_migrated_ref: Option<String>,
    /// 已消费并适配的迁移账本条目 ID 列表
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub applied_ids: Vec<String>,
    /// 经评估无需适配而显式忽略的迁移账本条目 ID 列表
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dismissed_ids: Vec<String>,
}

/// 迁移水位线配置表
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationWatermarkRegistry {
    /// 登记的上游条目列表
    #[serde(default, rename = "upstream")]
    pub entries: Vec<UpstreamEntry>,
}

#[derive(Debug, Deserialize)]
struct RawUpstreamEntry {
    name: String,
    repo: String,
    kind: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    manifest_path: Option<String>,
    #[serde(default)]
    pattern: Option<String>,
    #[serde(default)]
    last_migrated_ref: Option<String>,
    #[serde(default)]
    applied_ids: Vec<String>,
    #[serde(default)]
    dismissed_ids: Vec<String>,
}

impl MigrationWatermarkRegistry {
    /// 从 TOML 文本解析并校验全部必填字段与正则语法。
    pub fn parse(text: &str) -> Result<Self> {
        #[derive(Deserialize)]
        struct RawRegistry {
            #[serde(default, rename = "upstream")]
            upstream: Vec<RawUpstreamEntry>,
        }

        let raw: RawRegistry = toml::from_str(text).map_err(|e| {
            CoreError::MigrationWatermark(format!("水位线配置不是合法的 TOML: {e}"))
        })?;

        let mut seen_names = HashSet::new();
        let mut entries = Vec::with_capacity(raw.upstream.len());
        for (idx, item) in raw.upstream.into_iter().enumerate() {
            let entry = Self::parse_entry(idx, item)?;
            if !seen_names.insert(entry.name.clone()) {
                return Err(CoreError::MigrationWatermark(format!(
                    "存在重复的上游名称: {}",
                    entry.name
                )));
            }
            entries.push(entry);
        }
        Ok(Self { entries })
    }

    fn parse_entry(index: usize, item: RawUpstreamEntry) -> Result<UpstreamEntry> {
        let pos = index + 1;
        let name = item.name.trim().to_string();
        if name.is_empty() {
            return Err(CoreError::MigrationWatermark(format!(
                "第 {pos} 条 [[upstream]] 缺少 name（上游名称）"
            )));
        }

        let repo = item.repo.trim().to_string();
        if !is_valid_owner_repo(&repo) {
            return Err(CoreError::MigrationWatermark(format!(
                "第 {pos} 条 [[upstream]]（{name}）的 repo 无效: {:?}（格式须为 owner/repo）",
                item.repo
            )));
        }

        let kind = UpstreamKind::parse(item.kind.trim())?;
        let path = trim_non_empty(item.path);
        let manifest_path = trim_non_empty(item.manifest_path);
        let pattern = trim_non_empty(item.pattern);
        let last_migrated_ref = trim_non_empty(item.last_migrated_ref);

        match kind {
            UpstreamKind::Submodule => {
                if path.is_none() {
                    return Err(CoreError::MigrationWatermark(format!(
                        "第 {pos} 条 [[upstream]]（{name}）的 kind 是 submodule，必须提供 path（子模块相对路径）"
                    )));
                }
            }
            UpstreamKind::CargoGit => {
                if manifest_path.is_none() {
                    return Err(CoreError::MigrationWatermark(format!(
                        "第 {pos} 条 [[upstream]]（{name}）的 kind 是 cargo-git，必须提供 manifest_path（Cargo.toml 相对路径）"
                    )));
                }
            }
            UpstreamKind::ReleasePin => {
                if path.is_none() {
                    return Err(CoreError::MigrationWatermark(format!(
                        "第 {pos} 条 [[upstream]]（{name}）的 kind 是 release-pin，必须提供 path（锁定版本的文件路径）"
                    )));
                }
                let Some(pat) = pattern.as_deref() else {
                    return Err(CoreError::MigrationWatermark(format!(
                        "第 {pos} 条 [[upstream]]（{name}）的 kind 是 release-pin，必须提供 pattern（版本提取正则）"
                    )));
                };
                MiniRegex::compile(pat).map_err(|e| {
                    CoreError::MigrationWatermark(format!(
                        "第 {pos} 条 [[upstream]]（{name}）的 pattern 不是合法正则: {e}"
                    ))
                })?;
            }
        }

        let applied_ids = normalize_id_list(item.applied_ids);
        let dismissed_ids = normalize_id_list(item.dismissed_ids);

        Ok(UpstreamEntry {
            name,
            repo,
            kind,
            path,
            manifest_path,
            pattern,
            last_migrated_ref,
            applied_ids,
            dismissed_ids,
        })
    }

    /// 从项目根加载水位线配置。
    ///
    /// 文件不存在时返回 `Ok(None)`；文件存在但解析失败时返回 `Err`。
    pub fn load(project_dir: &Path) -> Result<Option<Self>> {
        let path = Self::path_in(project_dir);
        if !path.is_file() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path)?;
        Ok(Some(Self::parse(&text)?))
    }

    /// 水位线配置文件在项目内的路径
    pub fn path_in(project_dir: &Path) -> PathBuf {
        project_dir.join(MIGRATION_WATERMARK_REL)
    }

    /// 按上游名称查找条目
    pub fn find(&self, name: &str) -> Option<&UpstreamEntry> {
        self.entries.iter().find(|e| e.name == name)
    }
}

/// 单条迁移水位线检查结论
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MigrationCheckItem {
    /// 上游名称（或配置级项名）
    pub name: String,
    /// 上游仓库标识（`owner/repo`）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    /// 依赖接入形态
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<UpstreamKind>,
    /// 结论级别（`pass` / `warn` / `fail`）
    pub level: CheckLevel,
    /// 当前探测到的实际引用
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_ref: Option<String>,
    /// 配置记录的最近已迁移引用
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_migrated_ref: Option<String>,
    /// 本地探测到的待消费迁移文件列表（仅在本地可获取 git diff 时填充）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_migrations: Vec<String>,
    /// 结论说明
    pub detail: String,
    /// 可操作的修复建议
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remedy: Option<String>,
}

/// 一次迁移水位线检查的完整报告
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MigrationCheckReport {
    /// 项目根绝对路径
    pub root: String,
    /// 水位线配置相对路径
    pub config_path: String,
    /// 逐条检查结论
    pub items: Vec<MigrationCheckItem>,
}

impl MigrationCheckReport {
    /// 存在失败项
    pub fn has_failures(&self) -> bool {
        self.items.iter().any(|i| i.level == CheckLevel::Fail)
    }

    /// 存在警告项
    pub fn has_warnings(&self) -> bool {
        self.items.iter().any(|i| i.level == CheckLevel::Warn)
    }

    /// 退出码：`0` 全部通过，`1` 有失败项，`2` 仅有警告项（与 `subrepo check` 保持一致）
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

/// 对给定项目执行迁移水位线检查（默认中文输出）。
pub fn check_migration_watermarks(project_dir: &Path) -> Result<MigrationCheckReport> {
    check_migration_watermarks_with_lang(project_dir, Lang::Zh)
}

/// 按指定语言对给定项目执行迁移水位线检查。
///
/// `Lang::En` 下所有条目名称、详情与修复建议均不含汉字，供 `doctor` 双语复用。
pub fn check_migration_watermarks_with_lang(
    project_dir: &Path,
    lang: Lang,
) -> Result<MigrationCheckReport> {
    let root = absolute(project_dir, lang)?;
    let registry = MigrationWatermarkRegistry::load(&root)?.ok_or_else(|| {
        let msg = match lang {
            Lang::Zh => format!("未找到迁移水位线配置: {MIGRATION_WATERMARK_REL}"),
            Lang::En => format!("migration watermark config not found: {MIGRATION_WATERMARK_REL}"),
        };
        CoreError::MigrationWatermark(msg)
    })?;

    let mut items = Vec::new();
    if registry.entries.is_empty() {
        let (name, detail) = match lang {
            Lang::Zh => (
                "migrations.toml".to_string(),
                "未登记任何 [[upstream]] 上游依赖条目，无需检查".to_string(),
            ),
            Lang::En => (
                "migrations.toml".to_string(),
                "no [[upstream]] entries registered; nothing to check".to_string(),
            ),
        };
        items.push(MigrationCheckItem {
            name,
            repo: None,
            kind: None,
            level: CheckLevel::Pass,
            current_ref: None,
            last_migrated_ref: None,
            pending_migrations: Vec::new(),
            detail,
            remedy: None,
        });
        return Ok(MigrationCheckReport {
            root: display_path(&root),
            config_path: MIGRATION_WATERMARK_REL.to_string(),
            items,
        });
    }

    for entry in &registry.entries {
        items.push(check_entry(&root, entry, lang));
    }

    Ok(MigrationCheckReport {
        root: display_path(&root),
        config_path: MIGRATION_WATERMARK_REL.to_string(),
        items,
    })
}

/// 计算 `applied_ids` 与 `dismissed_ids` 的排序交集。
fn find_overlapping_ids(applied_ids: &[String], dismissed_ids: &[String]) -> Vec<String> {
    let applied: HashSet<&str> = applied_ids
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let mut overlap: Vec<String> = dismissed_ids
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && applied.contains(s))
        .map(str::to_string)
        .collect();
    overlap.sort();
    overlap.dedup();
    overlap
}

/// 检查单条上游依赖的实际指针与水位线一致性
fn check_entry(root: &Path, entry: &UpstreamEntry, lang: Lang) -> MigrationCheckItem {
    let overlap = find_overlapping_ids(&entry.applied_ids, &entry.dismissed_ids);
    if !overlap.is_empty() {
        let joined = overlap.join(", ");
        let (detail, remedy) = match lang {
            Lang::Zh => (
                format!(
                    "账本状态冲突：applied_ids 与 dismissed_ids 存在重叠条目（{joined}）"
                ),
                format!(
                    "在 {MIGRATION_WATERMARK_REL} 中为 {} 保持每个 ID 仅属于 applied_ids 或 dismissed_ids 之一（可用 migration-ledger.mjs mark-applied 自动互斥去重）",
                    entry.name
                ),
            ),
            Lang::En => (
                format!(
                    "ledger conflict: overlapping ID(s) found in both applied_ids and dismissed_ids ({joined})"
                ),
                format!(
                    "keep each ID in only one of applied_ids or dismissed_ids for {} in {MIGRATION_WATERMARK_REL} (or re-run migration-ledger.mjs mark-applied to deduplicate)",
                    entry.name
                ),
            ),
        };
        return MigrationCheckItem {
            name: entry.name.clone(),
            repo: Some(entry.repo.clone()),
            kind: Some(entry.kind),
            level: CheckLevel::Fail,
            current_ref: None,
            last_migrated_ref: entry.last_migrated_ref.clone(),
            pending_migrations: Vec::new(),
            detail,
            remedy: Some(remedy),
        };
    }

    let probed = match entry.kind {
        UpstreamKind::Submodule => probe_submodule_ref(root, entry, lang),
        UpstreamKind::CargoGit => probe_cargo_git_ref(root, entry, lang),
        UpstreamKind::ReleasePin => probe_release_pin_ref(root, entry, lang),
    };

    let current_ref = match probed {
        Ok(r) => r,
        Err((detail, remedy)) => {
            return MigrationCheckItem {
                name: entry.name.clone(),
                repo: Some(entry.repo.clone()),
                kind: Some(entry.kind),
                level: CheckLevel::Fail,
                current_ref: None,
                last_migrated_ref: entry.last_migrated_ref.clone(),
                pending_migrations: Vec::new(),
                detail,
                remedy: Some(remedy),
            };
        }
    };

    let Some(last_ref) = entry.last_migrated_ref.as_deref() else {
        let (detail, remedy) = match lang {
            Lang::Zh => (
                format!(
                    "当前实际引用为 {}，但尚未记录 last_migrated_ref 水位线",
                    short_ref(&current_ref)
                ),
                format!(
                    "核对 {} 的迁移账本并补齐 {MIGRATION_WATERMARK_REL} 中的 last_migrated_ref",
                    entry.repo
                ),
            ),
            Lang::En => (
                format!(
                    "current ref is {}, but last_migrated_ref watermark is not set",
                    short_ref(&current_ref)
                ),
                format!(
                    "review migration notes for {} and record last_migrated_ref in {MIGRATION_WATERMARK_REL}",
                    entry.repo
                ),
            ),
        };
        return MigrationCheckItem {
            name: entry.name.clone(),
            repo: Some(entry.repo.clone()),
            kind: Some(entry.kind),
            level: CheckLevel::Warn,
            current_ref: Some(current_ref),
            last_migrated_ref: None,
            pending_migrations: Vec::new(),
            detail,
            remedy: Some(remedy),
        };
    };

    if refs_match(&current_ref, last_ref) {
        // 对本地已 fetch 的子模块，若远端跟踪分支领先于当前检出提交，仅给出非阻断提示（保持 Pass）
        let remote_hint = if entry.kind == UpstreamKind::Submodule {
            entry
                .path
                .as_deref()
                .and_then(|p| probe_submodule_local_remote_ahead(&root.join(p), &current_ref))
        } else {
            None
        };

        let detail = match (lang, remote_hint) {
            (Lang::Zh, Some((remote_ref, remote_sha))) => format!(
                "水位线已对齐（{}，{}）；提示：本地远端引用 {} 已领先至 {}",
                short_ref(&current_ref),
                entry.kind.as_str(),
                remote_ref,
                short_ref(&remote_sha)
            ),
            (Lang::En, Some((remote_ref, remote_sha))) => format!(
                "watermark aligned ({}, {}); note: local remote ref {} is ahead at {}",
                short_ref(&current_ref),
                entry.kind.as_str(),
                remote_ref,
                short_ref(&remote_sha)
            ),
            (Lang::Zh, None) => format!(
                "水位线已对齐（{}，{}）",
                short_ref(&current_ref),
                entry.kind.as_str()
            ),
            (Lang::En, None) => format!(
                "watermark aligned ({}, {})",
                short_ref(&current_ref),
                entry.kind.as_str()
            ),
        };

        return MigrationCheckItem {
            name: entry.name.clone(),
            repo: Some(entry.repo.clone()),
            kind: Some(entry.kind),
            level: CheckLevel::Pass,
            current_ref: Some(current_ref),
            last_migrated_ref: Some(last_ref.to_string()),
            pending_migrations: Vec::new(),
            detail,
            remedy: None,
        };
    }

    // 发生水位线漂移：子模块场景下尝试离线提取区间内未消费的 docs/migrations/*.md 清单
    let pending_migrations = if entry.kind == UpstreamKind::Submodule {
        entry
            .path
            .as_deref()
            .map(|p| {
                probe_submodule_pending_migrations(
                    &root.join(p),
                    last_ref,
                    &current_ref,
                    &entry.applied_ids,
                    &entry.dismissed_ids,
                )
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let (detail, remedy) = match lang {
        Lang::Zh => {
            let base = format!(
                "检测到未消费的依赖迁移漂移（{}）：当前 {} != 水位线 {}",
                entry.kind.as_str(),
                short_ref(&current_ref),
                short_ref(last_ref)
            );
            let detail = if pending_migrations.is_empty() {
                base
            } else {
                format!(
                    "{base}；待消费迁移条目（{} 份）：{}",
                    pending_migrations.len(),
                    pending_migrations.join(", ")
                )
            };
            let remedy = format!(
                "使用 dependency-migrate 消费 {} 在 {}..{} 区间的 docs/migrations/*.md，完成适配后推进 {MIGRATION_WATERMARK_REL} 的 last_migrated_ref",
                entry.repo,
                short_ref(last_ref),
                short_ref(&current_ref)
            );
            (detail, remedy)
        }
        Lang::En => {
            let base = format!(
                "unconsumed dependency migration drift ({}): current {} != watermark {}",
                entry.kind.as_str(),
                short_ref(&current_ref),
                short_ref(last_ref)
            );
            let detail = if pending_migrations.is_empty() {
                base
            } else {
                format!(
                    "{base}; pending migration files ({}): {}",
                    pending_migrations.len(),
                    pending_migrations.join(", ")
                )
            };
            let remedy = format!(
                "run dependency-migrate to consume docs/migrations/*.md for {} in {}..{}, then advance last_migrated_ref in {MIGRATION_WATERMARK_REL}",
                entry.repo,
                short_ref(last_ref),
                short_ref(&current_ref)
            );
            (detail, remedy)
        }
    };

    MigrationCheckItem {
        name: entry.name.clone(),
        repo: Some(entry.repo.clone()),
        kind: Some(entry.kind),
        level: CheckLevel::Warn,
        current_ref: Some(current_ref),
        last_migrated_ref: Some(last_ref.to_string()),
        pending_migrations,
        detail,
        remedy: Some(remedy),
    }
}

// ---------------------------------------------------------------------------
// 三类上游依赖的确定性引用探测
// ---------------------------------------------------------------------------

/// 探测 `submodule` 当前实际提交 SHA：优先读取子模块工作树 HEAD，未初始化时回落父仓 gitlink。
fn probe_submodule_ref(
    root: &Path,
    entry: &UpstreamEntry,
    lang: Lang,
) -> std::result::Result<String, (String, String)> {
    let rel_path = entry.path.as_deref().unwrap_or("");
    let sub_dir = root.join(rel_path);
    if sub_dir.is_dir()
        && let Some(head) = git_output(&sub_dir, &["rev-parse", "HEAD"])
    {
        let sha = head.trim();
        if !sha.is_empty() {
            return Ok(sha.to_string());
        }
    }

    // 回落读取父仓 HEAD 中的 gitlink（模式 160000）
    let normalized = normalize_rel_path(rel_path);
    if let Some(tree_line) = git_output(root, &["ls-tree", "HEAD", "--", &normalized])
        && let Some(sha) = parse_gitlink_sha(&tree_line)
    {
        return Ok(sha);
    }

    let (detail, remedy) = match lang {
        Lang::Zh => (
            format!("无法探测子模块 {rel_path} 的 git HEAD 或父仓 gitlink 指针"),
            format!(
                "确认子模块路径 {rel_path} 存在且已初始化：git submodule update --init {rel_path}"
            ),
        ),
        Lang::En => (
            format!("cannot resolve git HEAD or parent gitlink for submodule {rel_path}"),
            format!(
                "verify submodule path {rel_path} exists and run: git submodule update --init {rel_path}"
            ),
        ),
    };
    Err((detail, remedy))
}

fn parse_gitlink_sha(line: &str) -> Option<String> {
    // 格式：`160000 commit <sha>\t<path>`
    let first_line = line.lines().next()?.trim();
    let mut parts = first_line.split_whitespace();
    let mode = parts.next()?;
    let obj_type = parts.next()?;
    let sha = parts.next()?;
    if mode == "160000" && obj_type == "commit" && !sha.is_empty() {
        Some(sha.to_string())
    } else {
        None
    }
}

/// 离线提取子模块在 `(old_ref, new_ref]` 区间内新增或修改且未被消费/忽略的迁移文档路径。
fn probe_submodule_pending_migrations(
    sub_dir: &Path,
    old_ref: &str,
    new_ref: &str,
    applied_ids: &[String],
    dismissed_ids: &[String],
) -> Vec<String> {
    if !sub_dir.is_dir() {
        return Vec::new();
    }
    let range = format!("{old_ref}..{new_ref}");
    let Some(output) = git_output(
        sub_dir,
        &[
            "-c",
            "core.quotepath=false",
            "diff",
            "--name-only",
            "--diff-filter=AM",
            &range,
            "--",
            "docs/migrations/",
        ],
    ) else {
        return Vec::new();
    };

    let consumed: HashSet<&str> = applied_ids
        .iter()
        .chain(dismissed_ids.iter())
        .map(String::as_str)
        .collect();

    let mut pending = Vec::new();
    for line in output.lines() {
        let path = line.trim();
        if path.is_empty() || !path.ends_with(".md") {
            continue;
        }
        let stem = Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(path);
        if !consumed.contains(stem) && !consumed.contains(path) {
            pending.push(path.to_string());
        }
    }
    pending.sort();
    pending
}

/// 离线检查子模块本地已存在的远端跟踪引用是否领先于当前提交（仅作非阻断提示）。
fn probe_submodule_local_remote_ahead(
    sub_dir: &Path,
    current_ref: &str,
) -> Option<(String, String)> {
    if !sub_dir.is_dir() {
        return None;
    }
    for candidate in ["origin/HEAD", "origin/main", "origin/master"] {
        if let Some(remote_sha) =
            git_output(sub_dir, &["rev-parse", "--verify", "--quiet", candidate])
        {
            let remote_sha = remote_sha.trim();
            if remote_sha.is_empty() || refs_match(current_ref, remote_sha) {
                return None;
            }
            // 仅当 current_ref 是 remote_sha 的祖先时判定为远端领先
            let is_ancestor = Command::new("git")
                .arg("-C")
                .arg(sub_dir)
                .args(["merge-base", "--is-ancestor", current_ref, remote_sha])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if is_ancestor {
                return Some((candidate.to_string(), remote_sha.to_string()));
            }
            return None;
        }
    }
    None
}

/// 探测 `cargo-git` 依赖当前实际锁定引用：结合 `manifest_path`（`Cargo.toml`）与工作区 `Cargo.lock`。
fn probe_cargo_git_ref(
    root: &Path,
    entry: &UpstreamEntry,
    lang: Lang,
) -> std::result::Result<String, (String, String)> {
    let rel_manifest = entry.manifest_path.as_deref().unwrap_or("");
    let manifest_file = root.join(rel_manifest);
    if !manifest_file.is_file() {
        let (detail, remedy) = match lang {
            Lang::Zh => (
                format!("Cargo 清单文件不存在: {rel_manifest}"),
                format!(
                    "检查 {MIGRATION_WATERMARK_REL} 中 {} 的 manifest_path 配置",
                    entry.name
                ),
            ),
            Lang::En => (
                format!("Cargo manifest not found: {rel_manifest}"),
                format!(
                    "check manifest_path for {} in {MIGRATION_WATERMARK_REL}",
                    entry.name
                ),
            ),
        };
        return Err((detail, remedy));
    }

    let text = std::fs::read_to_string(&manifest_file).map_err(|e| {
        let (detail, remedy) = match lang {
            Lang::Zh => (
                format!("无法读取 {rel_manifest}: {e}"),
                format!("检查 {rel_manifest} 的文件读取权限"),
            ),
            Lang::En => (
                format!("cannot read {rel_manifest}: {e}"),
                format!("check file permissions for {rel_manifest}"),
            ),
        };
        (detail, remedy)
    })?;

    let doc: toml::Value = text.parse().map_err(|e| {
        let detail = match lang {
            Lang::Zh => format!("{rel_manifest} 不是合法的 TOML: {e}"),
            Lang::En => format!("{rel_manifest} is not valid TOML: {e}"),
        };
        let remedy = match lang {
            Lang::Zh => format!("修复 {rel_manifest} 的 TOML 语法错误"),
            Lang::En => format!("fix TOML syntax errors in {rel_manifest}"),
        };
        (detail, remedy)
    })?;

    let matched = find_cargo_git_spec(&doc, &entry.repo);
    let Some(spec) = matched else {
        let (detail, remedy) = match lang {
            Lang::Zh => (
                format!(
                    "在 {rel_manifest} 中未找到指向 {} 的 git 依赖声明",
                    entry.repo
                ),
                format!(
                    "确认 {rel_manifest} 声明了指向 {} 的 git 依赖，或修正 {MIGRATION_WATERMARK_REL} 中的 repo / manifest_path",
                    entry.repo
                ),
            ),
            Lang::En => (
                format!(
                    "no git dependency matching {} found in {rel_manifest}",
                    entry.repo
                ),
                format!(
                    "verify {rel_manifest} declares a git dependency for {} or update repo/manifest_path in {MIGRATION_WATERMARK_REL}",
                    entry.repo
                ),
            ),
        };
        return Err((detail, remedy));
    };

    // 1. 优先使用 Cargo.toml 显式锁定的 rev 或 tag
    if let Some(rev) = spec.rev {
        return Ok(rev);
    }
    if let Some(tag) = spec.tag {
        return Ok(tag);
    }

    // 2. Cargo.toml 未写 rev/tag（如仅写 git/branch）时，从最近的 Cargo.lock 提取实际解析提交 SHA
    if let Some(lock_sha) = find_cargo_lock_git_rev(root, &manifest_file, &entry.repo) {
        return Ok(lock_sha);
    }

    let (detail, remedy) = match lang {
        Lang::Zh => (
            format!(
                "{rel_manifest} 中指向 {} 的 git 依赖未固定 rev/tag，且未在 Cargo.lock 中找到解析提交",
                entry.repo
            ),
            format!(
                "在 {rel_manifest} 中显式锁定 rev，或生成并提交包含 {} 的 Cargo.lock",
                entry.repo
            ),
        ),
        Lang::En => (
            format!(
                "git dependency for {} in {rel_manifest} has no rev/tag and no resolved commit in Cargo.lock",
                entry.repo
            ),
            format!(
                "pin an explicit rev in {rel_manifest} or ensure Cargo.lock resolves {}",
                entry.repo
            ),
        ),
    };
    Err((detail, remedy))
}

#[derive(Debug, Default)]
struct CargoGitSpec {
    rev: Option<String>,
    tag: Option<String>,
}

fn find_cargo_git_spec(doc: &toml::Value, target_repo: &str) -> Option<CargoGitSpec> {
    let tables = collect_cargo_dep_tables(doc);
    for table in tables {
        for (_dep_name, dep_val) in table {
            let Some(dep_tbl) = dep_val.as_table() else {
                continue;
            };
            let Some(git_url) = dep_tbl.get("git").and_then(toml::Value::as_str) else {
                continue;
            };
            if git_url_matches_repo(git_url, target_repo) {
                let rev = dep_tbl
                    .get("rev")
                    .and_then(toml::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                let tag = dep_tbl
                    .get("tag")
                    .and_then(toml::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                return Some(CargoGitSpec { rev, tag });
            }
        }
    }
    None
}

fn collect_cargo_dep_tables(doc: &toml::Value) -> Vec<&toml::map::Map<String, toml::Value>> {
    let mut out = Vec::new();
    for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(tbl) = doc.get(key).and_then(toml::Value::as_table) {
            out.push(tbl);
        }
    }
    if let Some(ws_deps) = doc
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .and_then(toml::Value::as_table)
    {
        out.push(ws_deps);
    }
    if let Some(targets) = doc.get("target").and_then(toml::Value::as_table) {
        for (_cfg, target_val) in targets {
            for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
                if let Some(tbl) = target_val.get(key).and_then(toml::Value::as_table) {
                    out.push(tbl);
                }
            }
        }
    }
    out
}

/// 从 `manifest_file` 所在目录向上查找至 `root` 定位 `Cargo.lock`，提取匹配 `target_repo` 的 git 提交 SHA。
fn find_cargo_lock_git_rev(root: &Path, manifest_file: &Path, target_repo: &str) -> Option<String> {
    let mut dir = manifest_file.parent();
    while let Some(current) = dir {
        let lock_path = current.join("Cargo.lock");
        if lock_path.is_file()
            && let Ok(text) = std::fs::read_to_string(&lock_path)
            && let Ok(doc) = text.parse::<toml::Value>()
            && let Some(pkgs) = doc.get("package").and_then(toml::Value::as_array)
        {
            for pkg in pkgs {
                let Some(source) = pkg.get("source").and_then(toml::Value::as_str) else {
                    continue;
                };
                if let Some(rest) = source.strip_prefix("git+")
                    && let Some((url_part, sha)) = rest.split_once('#')
                {
                    let base_url = url_part.split('?').next().unwrap_or(url_part);
                    let sha = sha.trim();
                    if !sha.is_empty() && git_url_matches_repo(base_url, target_repo) {
                        return Some(sha.to_string());
                    }
                }
            }
        }
        if current == root {
            break;
        }
        dir = current.parent();
    }
    None
}

/// 探测 `release-pin` 锁定文件里的实际发布版本号/tag。
fn probe_release_pin_ref(
    root: &Path,
    entry: &UpstreamEntry,
    lang: Lang,
) -> std::result::Result<String, (String, String)> {
    let rel_path = entry.path.as_deref().unwrap_or("");
    let pat = entry.pattern.as_deref().unwrap_or("");
    let target = root.join(rel_path);
    if !target.is_file() {
        let (detail, remedy) = match lang {
            Lang::Zh => (
                format!("release-pin 目标文件不存在: {rel_path}"),
                format!(
                    "检查 {MIGRATION_WATERMARK_REL} 中 {} 的 path 配置",
                    entry.name
                ),
            ),
            Lang::En => (
                format!("release-pin target file not found: {rel_path}"),
                format!("check path for {} in {MIGRATION_WATERMARK_REL}", entry.name),
            ),
        };
        return Err((detail, remedy));
    }

    let text = std::fs::read_to_string(&target).map_err(|e| {
        let (detail, remedy) = match lang {
            Lang::Zh => (
                format!("无法读取 {rel_path}: {e}"),
                format!("检查 {rel_path} 的文件读取权限"),
            ),
            Lang::En => (
                format!("cannot read {rel_path}: {e}"),
                format!("check file permissions for {rel_path}"),
            ),
        };
        (detail, remedy)
    })?;

    let regex = MiniRegex::compile(pat).map_err(|e| {
        let detail = match lang {
            Lang::Zh => format!("正则表达式无效: {e}"),
            Lang::En => format!("invalid regular expression: {e}"),
        };
        let remedy = match lang {
            Lang::Zh => format!(
                "修正 {MIGRATION_WATERMARK_REL} 中 {} 的 pattern",
                entry.name
            ),
            Lang::En => format!(
                "fix pattern for {} in {MIGRATION_WATERMARK_REL}",
                entry.name
            ),
        };
        (detail, remedy)
    })?;

    if let Some(matched) = regex.extract_first(&text) {
        let trimmed = matched.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }

    let (detail, remedy) = match lang {
        Lang::Zh => (
            format!("在 {rel_path} 中未匹配到 pattern `{pat}`"),
            format!(
                "确认 {rel_path} 中的版本格式未变更，或更新 {MIGRATION_WATERMARK_REL} 中 {} 的 pattern",
                entry.name
            ),
        ),
        Lang::En => (
            format!("pattern `{pat}` did not match anything in {rel_path}"),
            format!(
                "verify the version format in {rel_path} or update pattern for {} in {MIGRATION_WATERMARK_REL}",
                entry.name
            ),
        ),
    };
    Err((detail, remedy))
}

// ---------------------------------------------------------------------------
// 通用辅助函数
// ---------------------------------------------------------------------------

fn trim_non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn normalize_id_list(values: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(values.len());
    for raw in values {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn is_valid_owner_repo(value: &str) -> bool {
    let mut parts = value.split('/');
    let Some(owner) = parts.next() else {
        return false;
    };
    let Some(repo) = parts.next() else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    !owner.is_empty()
        && !repo.is_empty()
        && !owner.chars().any(char::is_whitespace)
        && !repo.chars().any(char::is_whitespace)
}

/// 判断一个 git URL（HTTPS 或 SSH）是否指向指定的 `owner/repo`（大小写不敏感）。
fn git_url_matches_repo(url: &str, target_repo: &str) -> bool {
    let cleaned = url.trim().trim_end_matches('/');
    let cleaned = cleaned.strip_suffix(".git").unwrap_or(cleaned);
    let path_part = if let Some(rest) = cleaned.split_once("://").map(|(_, r)| r) {
        // 去掉 host 部分（如 github.com/owner/repo -> owner/repo）
        rest.split_once('/').map(|(_, p)| p).unwrap_or("")
    } else if let Some((_, p)) = cleaned.split_once(':') {
        // SSH scp 语法（如 git@github.com:owner/repo -> owner/repo）
        p
    } else {
        cleaned
    };
    path_part
        .trim_matches('/')
        .eq_ignore_ascii_case(target_repo.trim_matches('/'))
}

/// 判断两个引用是否等价：支持精确匹配以及长度 >= 7 的十六进制短/全 SHA 前缀匹配。
pub fn refs_match(a: &str, b: &str) -> bool {
    let a = a.trim();
    let b = b.trim();
    if a == b {
        return true;
    }
    if is_hex_sha(a) && is_hex_sha(b) {
        let al = a.to_ascii_lowercase();
        let bl = b.to_ascii_lowercase();
        return al.starts_with(&bl) || bl.starts_with(&al);
    }
    false
}

fn is_hex_sha(s: &str) -> bool {
    s.len() >= 7 && s.len() <= 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn short_ref(r: &str) -> &str {
    if is_hex_sha(r) && r.len() > 8 {
        &r[..8]
    } else {
        r
    }
}

fn normalize_rel_path(path: &str) -> String {
    let p = path.replace('\\', "/");
    let p = p.trim_start_matches("./");
    p.trim_end_matches('/').to_string()
}

fn git_output(dir: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn absolute(path: &Path, lang: Lang) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        let cwd = std::env::current_dir().map_err(|e| {
            let msg = match lang {
                Lang::Zh => format!("无法读取当前工作目录: {e}"),
                Lang::En => format!("cannot determine current working directory: {e}"),
            };
            CoreError::MigrationWatermark(msg)
        })?;
        Ok(cwd.join(path))
    }
}

fn display_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

// ---------------------------------------------------------------------------
// 零第三方依赖轻量级正则引擎（专用于 release-pin 版本号/tag 确定性提取）
//
// 支持语法：`^`、`$`、`.`、`\d`/`\D`/`\w`/`\W`/`\s`/`\S`、字面转义、
// 字符类 `[...]`/`[^...]`（含范围）、捕获组 `(...)`、非捕获组 `(?:...)`、
// 分支 `|`、贪婪与懒惰量词 `*`/`+`/`?`/`*?`/`+?`/`??`/`{m}`/`{m,}`/`{m,n}`。
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct MiniRegex {
    root: RegexNode,
    group_count: usize,
}

#[derive(Debug, Clone)]
enum RegexNode {
    Alt(Vec<RegexNode>),
    Seq(Vec<RegexNode>),
    Group {
        index: Option<usize>,
        inner: Box<RegexNode>,
    },
    Repeat {
        inner: Box<RegexNode>,
        min: usize,
        max: Option<usize>,
        lazy: bool,
    },
    Atom(Atom),
}

#[derive(Debug, Clone)]
enum Atom {
    Literal(char),
    Any,
    AnchorStart,
    AnchorEnd,
    Class {
        negated: bool,
        items: Vec<ClassItem>,
    },
}

#[derive(Debug, Clone)]
enum ClassItem {
    Single(char),
    Range(char, char),
    Digit,
    NotDigit,
    Word,
    NotWord,
    Space,
    NotSpace,
}

impl ClassItem {
    fn matches(&self, c: char) -> bool {
        match *self {
            ClassItem::Single(ch) => c == ch,
            ClassItem::Range(lo, hi) => c >= lo && c <= hi,
            ClassItem::Digit => c.is_ascii_digit(),
            ClassItem::NotDigit => !c.is_ascii_digit(),
            ClassItem::Word => c.is_ascii_alphanumeric() || c == '_',
            ClassItem::NotWord => !(c.is_ascii_alphanumeric() || c == '_'),
            ClassItem::Space => c.is_whitespace(),
            ClassItem::NotSpace => !c.is_whitespace(),
        }
    }
}

impl Atom {
    fn matches_char(&self, c: char) -> bool {
        match self {
            Atom::Literal(ch) => c == *ch,
            Atom::Any => c != '\n',
            Atom::Class { negated, items } => {
                let hit = items.iter().any(|item| item.matches(c));
                if *negated { !hit } else { hit }
            }
            Atom::AnchorStart | Atom::AnchorEnd => false,
        }
    }
}

struct RegexParser {
    chars: Vec<char>,
    pos: usize,
    next_group: usize,
}

impl RegexParser {
    fn new(pattern: &str) -> Self {
        Self {
            chars: pattern.chars().collect(),
            pos: 0,
            next_group: 1,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += 1;
        Some(ch)
    }

    fn parse_alt(&mut self) -> std::result::Result<RegexNode, String> {
        let mut branches = vec![self.parse_seq()?];
        while self.peek() == Some('|') {
            self.bump();
            branches.push(self.parse_seq()?);
        }
        if branches.len() == 1 {
            Ok(branches.remove(0))
        } else {
            Ok(RegexNode::Alt(branches))
        }
    }

    fn parse_seq(&mut self) -> std::result::Result<RegexNode, String> {
        let mut nodes = Vec::new();
        while let Some(ch) = self.peek() {
            if ch == '|' || ch == ')' {
                break;
            }
            let base = self.parse_atom()?;
            let quantified = self.parse_quantifier(base)?;
            nodes.push(quantified);
        }
        if nodes.len() == 1 {
            Ok(nodes.remove(0))
        } else {
            Ok(RegexNode::Seq(nodes))
        }
    }

    fn parse_atom(&mut self) -> std::result::Result<RegexNode, String> {
        let Some(ch) = self.bump() else {
            return Err("意外的正则结束".to_string());
        };
        match ch {
            '^' => Ok(RegexNode::Atom(Atom::AnchorStart)),
            '$' => Ok(RegexNode::Atom(Atom::AnchorEnd)),
            '.' => Ok(RegexNode::Atom(Atom::Any)),
            '(' => {
                let index = if self.peek() == Some('?') {
                    self.bump();
                    if self.bump() != Some(':') {
                        return Err("仅支持非捕获组 (?:...)".to_string());
                    }
                    None
                } else {
                    let idx = self.next_group;
                    self.next_group += 1;
                    Some(idx)
                };
                let inner = self.parse_alt()?;
                if self.bump() != Some(')') {
                    return Err("缺少右括号 ')'".to_string());
                }
                Ok(RegexNode::Group {
                    index,
                    inner: Box::new(inner),
                })
            }
            '[' => self.parse_class(),
            '\\' => self.parse_escape(),
            '*' | '+' | '?' | ')' => Err(format!("非法出现的量词或括号 '{ch}'")),
            lit => Ok(RegexNode::Atom(Atom::Literal(lit))),
        }
    }

    fn parse_escape(&mut self) -> std::result::Result<RegexNode, String> {
        let Some(ch) = self.bump() else {
            return Err("正则末尾存在孤立的反斜杠 '\\'".to_string());
        };
        let node = match ch {
            'd' => RegexNode::Atom(Atom::Class {
                negated: false,
                items: vec![ClassItem::Digit],
            }),
            'D' => RegexNode::Atom(Atom::Class {
                negated: false,
                items: vec![ClassItem::NotDigit],
            }),
            'w' => RegexNode::Atom(Atom::Class {
                negated: false,
                items: vec![ClassItem::Word],
            }),
            'W' => RegexNode::Atom(Atom::Class {
                negated: false,
                items: vec![ClassItem::NotWord],
            }),
            's' => RegexNode::Atom(Atom::Class {
                negated: false,
                items: vec![ClassItem::Space],
            }),
            'S' => RegexNode::Atom(Atom::Class {
                negated: false,
                items: vec![ClassItem::NotSpace],
            }),
            't' => RegexNode::Atom(Atom::Literal('\t')),
            'n' => RegexNode::Atom(Atom::Literal('\n')),
            'r' => RegexNode::Atom(Atom::Literal('\r')),
            other => RegexNode::Atom(Atom::Literal(other)),
        };
        Ok(node)
    }

    fn parse_class(&mut self) -> std::result::Result<RegexNode, String> {
        let negated = if self.peek() == Some('^') {
            self.bump();
            true
        } else {
            false
        };
        let mut items = Vec::new();
        let mut first = true;
        while let Some(ch) = self.bump() {
            if ch == ']' && !first {
                return Ok(RegexNode::Atom(Atom::Class { negated, items }));
            }
            first = false;
            let item = if ch == '\\' {
                let Some(esc) = self.bump() else {
                    return Err("字符类内存在孤立的反斜杠 '\\'".to_string());
                };
                match esc {
                    'd' => ClassItem::Digit,
                    'D' => ClassItem::NotDigit,
                    'w' => ClassItem::Word,
                    'W' => ClassItem::NotWord,
                    's' => ClassItem::Space,
                    'S' => ClassItem::NotSpace,
                    't' => ClassItem::Single('\t'),
                    'n' => ClassItem::Single('\n'),
                    'r' => ClassItem::Single('\r'),
                    other => ClassItem::Single(other),
                }
            } else {
                ClassItem::Single(ch)
            };

            if let ClassItem::Single(lo) = item
                && self.peek() == Some('-')
                && self.chars.get(self.pos + 1).copied() != Some(']')
            {
                self.bump(); // '-'
                let Some(hi_raw) = self.bump() else {
                    return Err("字符类未闭合 ']'".to_string());
                };
                let hi = if hi_raw == '\\' {
                    self.bump().ok_or_else(|| "字符类转义未闭合".to_string())?
                } else {
                    hi_raw
                };
                if lo > hi {
                    return Err(format!("字符类范围倒置: {lo}-{hi}"));
                }
                items.push(ClassItem::Range(lo, hi));
            } else {
                items.push(item);
            }
        }
        Err("字符类缺少闭合 ']'".to_string())
    }

    fn parse_quantifier(&mut self, base: RegexNode) -> std::result::Result<RegexNode, String> {
        let (min, max) = match self.peek() {
            Some('*') => {
                self.bump();
                (0, None)
            }
            Some('+') => {
                self.bump();
                (1, None)
            }
            Some('?') => {
                self.bump();
                (0, Some(1))
            }
            Some('{') => self.parse_brace_quantifier()?,
            _ => return Ok(base),
        };
        let lazy = if self.peek() == Some('?') {
            self.bump();
            true
        } else {
            false
        };
        Ok(RegexNode::Repeat {
            inner: Box::new(base),
            min,
            max,
            lazy,
        })
    }

    fn parse_brace_quantifier(&mut self) -> std::result::Result<(usize, Option<usize>), String> {
        self.bump(); // '{'
        let min = self.parse_usize()?;
        match self.peek() {
            Some('}') => {
                self.bump();
                Ok((min, Some(min)))
            }
            Some(',') => {
                self.bump();
                if self.peek() == Some('}') {
                    self.bump();
                    Ok((min, None))
                } else {
                    let max = self.parse_usize()?;
                    if self.bump() != Some('}') {
                        return Err("量词缺少闭合 '}'".to_string());
                    }
                    if max < min {
                        return Err(format!("量词上界小于下界: {{{min},{max}}}"));
                    }
                    Ok((min, Some(max)))
                }
            }
            _ => Err("量词花括号语法非法".to_string()),
        }
    }

    fn parse_usize(&mut self) -> std::result::Result<usize, String> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() {
                self.bump();
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err("量词花括号内缺少数字".to_string());
        }
        let s: String = self.chars[start..self.pos].iter().collect();
        s.parse::<usize>().map_err(|_| format!("量词数字溢出: {s}"))
    }
}

impl MiniRegex {
    fn compile(pattern: &str) -> std::result::Result<Self, String> {
        if pattern.is_empty() {
            return Err("正则表达式不能为空".to_string());
        }
        let mut parser = RegexParser::new(pattern);
        let root = parser.parse_alt()?;
        if parser.pos != parser.chars.len() {
            return Err(format!(
                "位置 {} 存在多余字符 '{}'",
                parser.pos, parser.chars[parser.pos]
            ));
        }
        Ok(Self {
            root,
            group_count: parser.next_group,
        })
    }

    /// 提取首个匹配：优先逐行匹配（兼容 `^`/`$` 行锚点），未命中再尝试全文匹配；
    /// 若存在第 1 捕获组则返回捕获组内容，否则返回整段匹配。
    fn extract_first(&self, text: &str) -> Option<String> {
        for line in text.lines() {
            if let Some(m) = self.match_in_str(line) {
                return Some(m);
            }
        }
        self.match_in_str(text)
    }

    fn match_in_str(&self, input: &str) -> Option<String> {
        let chars: Vec<char> = input.chars().collect();
        for start in 0..=chars.len() {
            let mut caps = vec![None; self.group_count];
            let states = eval_node(&self.root, &chars, start, &caps);
            if let Some((end, final_caps)) = states.into_iter().next() {
                caps = final_caps;
                let (s, e) = caps.get(1).and_then(|g| *g).unwrap_or((start, end));
                return Some(chars[s..e].iter().collect());
            }
        }
        None
    }
}

type CaptureState = (usize, Vec<Option<(usize, usize)>>);

fn eval_node(
    node: &RegexNode,
    chars: &[char],
    pos: usize,
    caps: &[Option<(usize, usize)>],
) -> Vec<CaptureState> {
    match node {
        RegexNode::Atom(Atom::AnchorStart) => {
            if pos == 0 {
                vec![(pos, caps.to_vec())]
            } else {
                Vec::new()
            }
        }
        RegexNode::Atom(Atom::AnchorEnd) => {
            if pos == chars.len() {
                vec![(pos, caps.to_vec())]
            } else {
                Vec::new()
            }
        }
        RegexNode::Atom(atom) => {
            if let Some(&ch) = chars.get(pos)
                && atom.matches_char(ch)
            {
                vec![(pos + 1, caps.to_vec())]
            } else {
                Vec::new()
            }
        }
        RegexNode::Seq(nodes) => eval_seq(nodes, chars, pos, caps),
        RegexNode::Alt(branches) => {
            let mut out = Vec::new();
            for branch in branches {
                out.extend(eval_node(branch, chars, pos, caps));
            }
            out
        }
        RegexNode::Group { index, inner } => {
            let mut out = Vec::new();
            for (end, mut next_caps) in eval_node(inner, chars, pos, caps) {
                if let Some(idx) = *index
                    && idx < next_caps.len()
                {
                    next_caps[idx] = Some((pos, end));
                }
                out.push((end, next_caps));
            }
            out
        }
        RegexNode::Repeat {
            inner,
            min,
            max,
            lazy,
        } => eval_repeat(inner, *min, *max, *lazy, chars, pos, caps, 0),
    }
}

fn eval_seq(
    nodes: &[RegexNode],
    chars: &[char],
    pos: usize,
    caps: &[Option<(usize, usize)>],
) -> Vec<CaptureState> {
    let Some((first, rest)) = nodes.split_first() else {
        return vec![(pos, caps.to_vec())];
    };
    let mut out = Vec::new();
    for (mid, mid_caps) in eval_node(first, chars, pos, caps) {
        out.extend(eval_seq(rest, chars, mid, &mid_caps));
    }
    out
}

#[expect(clippy::too_many_arguments, reason = "正则量词递归求值需要传递匹配范围与捕获状态")]
fn eval_repeat(
    inner: &RegexNode,
    min: usize,
    max: Option<usize>,
    lazy: bool,
    chars: &[char],
    pos: usize,
    caps: &[Option<(usize, usize)>],
    count: usize,
) -> Vec<CaptureState> {
    let can_stop = count >= min;
    let can_more = max.is_none_or(|m| count < m);

    let mut out = Vec::new();
    if lazy && can_stop {
        out.push((pos, caps.to_vec()));
    }

    if can_more {
        for (next_pos, next_caps) in eval_node(inner, chars, pos, caps) {
            // 防止零宽匹配在无上限量词中死循环
            if next_pos == pos && count >= min {
                continue;
            }
            out.extend(eval_repeat(
                inner,
                min,
                max,
                lazy,
                chars,
                next_pos,
                &next_caps,
                count + 1,
            ));
        }
    }

    if !lazy && can_stop {
        out.push((pos, caps.to_vec()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n_audit::contains_han;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "pg-migration-wm-{label}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建临时目录应成功");
        dir
    }

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .expect("执行 git 应成功");
        assert!(
            out.status.success(),
            "git {:?} 失败: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn init_git_repo(dir: &Path) {
        git(dir, &["init", "-b", "main"]);
        git(dir, &["config", "user.name", "Test"]);
        git(dir, &["config", "user.email", "test@example.com"]);
    }

    #[test]
    fn parses_all_three_upstream_kinds() {
        let text = r#"
# PENGJ_TEMPLATE_START
# managed header
# PENGJ_TEMPLATE_END

[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
kind = "submodule"
path = "submodules/unbound-ui"
last_migrated_ref = "97f406cb"
applied_ids = ["2026-12-16-motion-policy"]
dismissed_ids = ["2026-12-10-old-note"]

[[upstream]]
name = "unbound-updater"
repo = "unbound-ui/unbound-updater"
kind = "cargo-git"
manifest_path = "crates/cli/Cargo.toml"
last_migrated_ref = "19b83ae576640fa7be99b897aaf58cd42ea5c5ca"

[[upstream]]
name = "unbound-installer"
repo = "unbound-ui/unbound-installer"
kind = "release-pin"
path = ".github/workflows/release.yml"
pattern = 'INSTALLER_TAG:\s*(v[0-9]+\.[0-9]+\.[0-9]+)'
last_migrated_ref = "v0.2.0"
"#;
        let reg = MigrationWatermarkRegistry::parse(text).expect("应能解析完整配置");
        assert_eq!(reg.entries.len(), 3);
        let ui = reg.find("unbound-ui").expect("应找到 unbound-ui");
        assert_eq!(ui.kind, UpstreamKind::Submodule);
        assert_eq!(ui.applied_ids, vec!["2026-12-16-motion-policy"]);
        assert_eq!(ui.dismissed_ids, vec!["2026-12-10-old-note"]);
        let updater = reg.find("unbound-updater").expect("应找到 unbound-updater");
        assert_eq!(updater.kind, UpstreamKind::CargoGit);
        assert_eq!(
            updater.manifest_path.as_deref(),
            Some("crates/cli/Cargo.toml")
        );
        let installer = reg
            .find("unbound-installer")
            .expect("应找到 unbound-installer");
        assert_eq!(installer.kind, UpstreamKind::ReleasePin);
    }

    #[test]
    fn rejects_invalid_kind_and_missing_required_fields() {
        // 非法 kind
        let err = MigrationWatermarkRegistry::parse(
            r#"
[[upstream]]
name = "bad"
repo = "owner/repo"
kind = "npm"
path = "vendor/bad"
"#,
        )
        .expect_err("非法 kind 应报错");
        assert!(err.to_string().contains("未知的依赖接入形态"));

        // submodule 缺 path
        let err = MigrationWatermarkRegistry::parse(
            r#"
[[upstream]]
name = "sub"
repo = "owner/repo"
kind = "submodule"
"#,
        )
        .expect_err("submodule 缺 path 应报错");
        assert!(err.to_string().contains("path"));

        // cargo-git 缺 manifest_path
        let err = MigrationWatermarkRegistry::parse(
            r#"
[[upstream]]
name = "cg"
repo = "owner/repo"
kind = "cargo-git"
"#,
        )
        .expect_err("cargo-git 缺 manifest_path 应报错");
        assert!(err.to_string().contains("manifest_path"));

        // release-pin 缺 pattern
        let err = MigrationWatermarkRegistry::parse(
            r#"
[[upstream]]
name = "rp"
repo = "owner/repo"
kind = "release-pin"
path = "release.yml"
"#,
        )
        .expect_err("release-pin 缺 pattern 应报错");
        assert!(err.to_string().contains("pattern"));

        // release-pin 非法正则
        let err = MigrationWatermarkRegistry::parse(
            r#"
[[upstream]]
name = "rp"
repo = "owner/repo"
kind = "release-pin"
path = "release.yml"
pattern = "(unclosed"
"#,
        )
        .expect_err("非法正则应报错");
        assert!(err.to_string().contains("正则"));

        // 非法 repo
        let err = MigrationWatermarkRegistry::parse(
            r#"
[[upstream]]
name = "bad-repo"
repo = "not-a-slug"
kind = "cargo-git"
manifest_path = "Cargo.toml"
"#,
        )
        .expect_err("非法 repo 应报错");
        assert!(err.to_string().contains("owner/repo"));
    }

    #[test]
    fn probes_cargo_git_from_manifest_rev_and_cargo_lock() {
        let root = temp_dir("cargo-git");
        std::fs::create_dir_all(root.join(".pengj-templates")).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            r#"
[package]
name = "demo"
version = "0.1.0"

[dependencies]
dep-pinned = { git = "https://github.com/unbound-ui/unbound-updater.git", rev = "19b83ae576640fa7be99b897aaf58cd42ea5c5ca" }
dep-branch = { git = "https://github.com/unbound-ui/unbound-3d.git", branch = "main" }
"#,
        )
        .unwrap();
        std::fs::write(
            root.join("Cargo.lock"),
            r#"
version = 3

[[package]]
name = "unbound-3d"
version = "0.1.0"
source = "git+https://github.com/unbound-ui/unbound-3d.git?branch=main#abcdef1234567890abcdef1234567890abcdef12"
"#,
        )
        .unwrap();
        std::fs::write(
            root.join(MIGRATION_WATERMARK_REL),
            r#"
[[upstream]]
name = "unbound-updater"
repo = "unbound-ui/unbound-updater"
kind = "cargo-git"
manifest_path = "Cargo.toml"
last_migrated_ref = "19b83ae5"

[[upstream]]
name = "unbound-3d"
repo = "unbound-ui/unbound-3d"
kind = "cargo-git"
manifest_path = "Cargo.toml"
last_migrated_ref = "11111111"
"#,
        )
        .unwrap();

        let report = check_migration_watermarks(&root).expect("应可完成检查");
        assert_eq!(report.items.len(), 2);
        assert_eq!(report.items[0].level, CheckLevel::Pass);
        assert_eq!(report.items[1].level, CheckLevel::Warn);
        assert_eq!(
            report.items[1].current_ref.as_deref(),
            Some("abcdef1234567890abcdef1234567890abcdef12")
        );
        assert_eq!(report.exit_code(), 2);

        let en = check_migration_watermarks_with_lang(&root, Lang::En).expect("英文报告应成功");
        for item in &en.items {
            assert!(
                !contains_han(&item.detail),
                "en detail 含汉字: {}",
                item.detail
            );
            if let Some(rem) = &item.remedy {
                assert!(!contains_han(rem), "en remedy 含汉字: {rem}");
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn probes_release_pin_pass_drift_and_no_match() {
        let root = temp_dir("release-pin");
        std::fs::create_dir_all(root.join(".pengj-templates")).unwrap();
        std::fs::create_dir_all(root.join("packaging")).unwrap();
        std::fs::write(
            root.join("packaging/install.ps1"),
            "$InstallerVersion = \"v0.3.2\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join(MIGRATION_WATERMARK_REL),
            r#"
[[upstream]]
name = "installer-ok"
repo = "unbound-ui/unbound-installer"
kind = "release-pin"
path = "packaging/install.ps1"
pattern = 'InstallerVersion\s*=\s*"(v[0-9]+\.[0-9]+\.[0-9]+)"'
last_migrated_ref = "v0.3.2"

[[upstream]]
name = "installer-drift"
repo = "unbound-ui/unbound-installer"
kind = "release-pin"
path = "packaging/install.ps1"
pattern = 'InstallerVersion\s*=\s*"(v[0-9]+\.[0-9]+\.[0-9]+)"'
last_migrated_ref = "v0.2.0"
"#,
        )
        .unwrap();

        let report = check_migration_watermarks(&root).expect("release-pin 检查应成功");
        assert_eq!(report.items[0].level, CheckLevel::Pass);
        assert_eq!(report.items[0].current_ref.as_deref(), Some("v0.3.2"));
        assert_eq!(report.items[1].level, CheckLevel::Warn);
        assert_eq!(report.exit_code(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn probes_submodule_drift_and_filters_applied_migrations() {
        let root = temp_dir("submodule");
        let sub = root.join("submodules/unbound-ui");
        std::fs::create_dir_all(sub.join("docs/migrations")).unwrap();
        init_git_repo(&sub);
        std::fs::write(sub.join("README.md"), "v1\n").unwrap();
        git(&sub, &["add", "."]);
        git(&sub, &["commit", "-m", "init"]);
        let sha1 = git(&sub, &["rev-parse", "HEAD"]);

        std::fs::write(
            sub.join("docs/migrations/2026-12-15-applied.md"),
            "---\nid: 2026-12-15-applied\n---\n",
        )
        .unwrap();
        std::fs::write(
            sub.join("docs/migrations/2026-12-16-pending.md"),
            "---\nid: 2026-12-16-pending\n---\n",
        )
        .unwrap();
        git(&sub, &["add", "."]);
        git(&sub, &["commit", "-m", "add migrations"]);
        let sha2 = git(&sub, &["rev-parse", "HEAD"]);

        std::fs::create_dir_all(root.join(".pengj-templates")).unwrap();
        std::fs::write(
            root.join(MIGRATION_WATERMARK_REL),
            format!(
                r#"
[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
kind = "submodule"
path = "submodules/unbound-ui"
last_migrated_ref = "{sha1}"
applied_ids = ["2026-12-15-applied"]
"#
            ),
        )
        .unwrap();

        let report = check_migration_watermarks(&root).expect("submodule 检查应成功");
        assert_eq!(report.exit_code(), 2);
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.items[0].level, CheckLevel::Warn);
        assert_eq!(report.items[0].current_ref.as_deref(), Some(sha2.as_str()));
        assert_eq!(
            report.items[0].pending_migrations,
            vec!["docs/migrations/2026-12-16-pending.md"]
        );

        // 推进水位线后应全部通过（退出码 0）
        std::fs::write(
            root.join(MIGRATION_WATERMARK_REL),
            format!(
                r#"
[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
kind = "submodule"
path = "submodules/unbound-ui"
last_migrated_ref = "{sha2}"
applied_ids = ["2026-12-15-applied", "2026-12-16-pending"]
"#
            ),
        )
        .unwrap();
        let clean = check_migration_watermarks(&root).expect("对齐后检查应成功");
        assert_eq!(clean.exit_code(), 0);
        assert_eq!(clean.items[0].level, CheckLevel::Pass);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn fails_on_overlapping_applied_and_dismissed_ids() {
        let root = temp_dir("overlap");
        std::fs::create_dir_all(root.join(".pengj-templates")).unwrap();
        std::fs::write(
            root.join(MIGRATION_WATERMARK_REL),
            r#"
[[upstream]]
name = "unbound-ui"
repo = "unbound-ui/unbound-ui"
kind = "submodule"
path = "submodules/unbound-ui"
last_migrated_ref = "abcdef1"
applied_ids = ["2026-12-10-a", "2026-12-15-b"]
dismissed_ids = ["2026-12-15-b", "2026-12-16-c"]
"#,
        )
        .unwrap();

        let zh = check_migration_watermarks(&root).expect("重叠检查（中文）应返回报告");
        assert_eq!(zh.exit_code(), 1);
        assert_eq!(zh.items.len(), 1);
        assert_eq!(zh.items[0].level, CheckLevel::Fail);
        assert!(zh.items[0].detail.contains("2026-12-15-b"));
        assert!(zh.items[0].remedy.is_some());

        let en =
            check_migration_watermarks_with_lang(&root, Lang::En).expect("重叠检查（英文）应返回报告");
        assert_eq!(en.exit_code(), 1);
        assert_eq!(en.items[0].level, CheckLevel::Fail);
        assert!(en.items[0].detail.contains("2026-12-15-b"));
        assert!(!contains_han(&en.items[0].detail));
        if let Some(rem) = &en.items[0].remedy {
            assert!(!contains_han(rem));
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
