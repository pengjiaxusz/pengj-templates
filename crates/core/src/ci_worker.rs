//! `.pengj-templates/ci-worker.toml` 静态校验（供 `doctor` 离线体检使用）。
//!
//! 仅做纯离线配置结构与约束校验（不发起任何网络请求），确保目标私有仓库的
//! 代理作业清单（Worker Manifest）在推送给上游零差异 `ci-worker` 前语法正确、字段齐全。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Deserialize;

use crate::doctor::{DoctorDetail, DoctorItem, DoctorLevel};
use crate::i18n_audit::Lang;
use crate::test_partitions::TEST_PARTITIONS_REL;

/// 代理作业清单在项目仓库中的标准相对路径
pub const CI_WORKER_REL: &str = ".pengj-templates/ci-worker.toml";

const VALID_SUBMODULES: &[&str] = &["none", "shallow", "recursive"];
const VALID_SUITES: &[&str] = &["all", "fast", "linux", "windows"];
const VALID_DELTA_COMPRESSIONS: &[&str] = &["none", "lz"];
const VALID_PUBLIC_NOTES_MODES: &[&str] =
    &["curated_or_sanitized", "curated_only", "sanitized_auto"];
const VALID_AUTO_RELEASE_GATES: &[&str] = &["head", "full_sweep"];
const MAX_DELTA_WINDOW: u32 = 10;

/// `.pengj-templates/ci-worker.toml` 顶层结构
#[derive(Debug, Clone, Deserialize)]
pub struct CiWorkerConfig {
    /// 配置版本号（当前仅支持 1）
    #[serde(default = "default_version")]
    pub version: u32,
    /// 可选 Rust 工具链覆盖（未填时由 worker 自动读取 `rust-toolchain.toml`）
    #[serde(default)]
    pub toolchain: Option<String>,
    /// 子模块检出策略：`none` | `shallow` | `recursive`
    #[serde(default = "default_submodules")]
    pub submodules: String,
    /// 可选依赖守卫命令
    #[serde(default)]
    pub dep_guard: Option<String>,
    /// 可选默认分支名覆盖（未填时自动读取 GitHub 仓库默认分支）
    #[serde(default)]
    pub default_branch: Option<String>,
    /// 可选允许写入 CI 缓存的分支名列表（默认仅 `[default_branch]`）
    #[serde(default)]
    pub save_cache_branches: Vec<String>,
    /// 可选强制触发全量 CI（跳过 `job.paths` 过滤）的路径/glob 列表
    #[serde(default)]
    pub full_run_paths: Vec<String>,
    /// 门禁作业配置
    #[serde(default)]
    pub gate: CiWorkerGate,
    /// 远程作业清单
    #[serde(default, rename = "job")]
    pub jobs: Vec<CiWorkerJob>,
    /// 可选云端手动发版配置（供 `release-run.yml` 使用）
    #[serde(default)]
    pub release: Option<CiWorkerRelease>,
}

fn default_version() -> u32 {
    1
}

fn default_submodules() -> String {
    "none".to_string()
}

fn default_true() -> bool {
    true
}

fn default_timeout_minutes() -> u32 {
    30
}

fn default_delta_window() -> u32 {
    3
}

fn default_delta_patch_threshold() -> f64 {
    0.70
}

fn default_delta_compression() -> String {
    "lz".to_string()
}

fn default_delta_manifest_prefix() -> String {
    "update-manifest".to_string()
}

fn default_notes_curated_dir() -> String {
    "docs/release-notes".to_string()
}

fn default_notes_filename_template() -> String {
    "v{version}.md".to_string()
}

fn default_notes_public_mode() -> String {
    "curated_or_sanitized".to_string()
}

fn default_auto_release_gate() -> String {
    "head".to_string()
}

fn default_auto_min_commits() -> u32 {
    3
}

fn default_auto_max_wait_minutes() -> u32 {
    90
}

fn default_auto_quiet_minutes() -> u32 {
    15
}

fn default_auto_cooldown_minutes() -> u32 {
    60
}

/// 门禁开关配置
#[derive(Debug, Clone, Deserialize)]
pub struct CiWorkerGate {
    /// 是否运行 `gate` 作业（默认 true）
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 是否在 `gate` 中运行 `cargo fmt --check`（默认 true）
    #[serde(default = "default_true")]
    pub rustfmt: bool,
    /// 可选：PR 轻量门禁附加执行的自定义命令列表（适用于非 Rust 或自定义校验）
    #[serde(default)]
    pub commands: Vec<String>,
}

impl Default for CiWorkerGate {
    fn default() -> Self {
        Self {
            enabled: true,
            rustfmt: true,
            commands: Vec::new(),
        }
    }
}

/// 额外缓存目录条目
#[derive(Debug, Clone, Deserialize)]
pub struct CiWorkerExtraCache {
    /// 需要缓存的目录路径
    pub path: String,
    /// 缓存 key 前缀
    pub key_prefix: String,
}

/// 单个远程代理作业定义
#[derive(Debug, Clone, Deserialize)]
pub struct CiWorkerJob {
    /// 作业唯一标识（ASCII `[a-z0-9_-]`，回写为 `ci/<id>`）
    pub id: String,
    /// 可选显示名称（默认同 `id`）
    #[serde(default)]
    pub name: Option<String>,
    /// GitHub-hosted runner 标签（如 `ubuntu-24.04`、`windows-latest`）
    pub runs_on: String,
    /// 归属 suite 列表（默认根据 `runs_on` 推导）
    #[serde(default)]
    pub suite: Vec<String>,
    /// 超时分钟数（默认 30）
    #[serde(default = "default_timeout_minutes")]
    pub timeout_minutes: u32,
    /// Linux 前置安装的 apt 包
    #[serde(default)]
    pub apt_packages: Vec<String>,
    /// 是否启用 `Swatinem/rust-cache`
    #[serde(default = "default_true")]
    pub rust_cache: bool,
    /// 可选 `Swatinem/rust-cache` 共享缓存 key 后缀
    #[serde(default)]
    pub cache_shared_key: Option<String>,
    /// 可选单作业缓存写入开关覆盖
    #[serde(default)]
    pub save_cache: Option<bool>,
    /// 是否启用 `sccache`
    #[serde(default)]
    pub sccache: bool,
    /// 是否安装 `cargo-nextest`
    #[serde(default)]
    pub nextest: bool,
    /// 是否直接展开 `.pengj-templates/test-partitions.toml`
    #[serde(default)]
    pub use_test_partitions: bool,
    /// 可选非默认分支按路径过滤触发的路径/glob 列表
    #[serde(default)]
    pub paths: Vec<String>,
    /// 主命令前的环境准备命令
    #[serde(default)]
    pub setup_commands: Vec<String>,
    /// 顺序执行的主命令列表
    #[serde(default)]
    pub commands: Vec<String>,
    /// 注入的环境变量
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// 额外缓存配置
    #[serde(default)]
    pub extra_cache: Vec<CiWorkerExtraCache>,
}

fn default_tag_prefix() -> String {
    "v".to_string()
}

fn default_name_template() -> String {
    "{tag}".to_string()
}

fn default_release_timeout_minutes() -> u32 {
    45
}

/// `[release]` 云端手动发版顶层配置
#[derive(Debug, Clone, Deserialize)]
pub struct CiWorkerRelease {
    /// Git Tag 前缀（默认 `"v"`）
    #[serde(default = "default_tag_prefix")]
    pub tag_prefix: String,
    /// GitHub Release 标题模板（默认 `"{tag}"`）
    #[serde(default = "default_name_template")]
    pub name_template: String,
    /// 构建前是否同步更新根 `Cargo.toml` 的 `[package].version`（默认 true）
    #[serde(default = "default_true")]
    pub stamp_cargo_version: bool,
    /// 可选公开镜像发版仓库（`owner/repo`）
    #[serde(default)]
    pub public_release_repo: Option<String>,
    /// 可选增量更新发布配置（`[release.delta]`）
    #[serde(default)]
    pub delta: Option<CiWorkerReleaseDelta>,
    /// 可选更新日志策展与公开镜像硬脱敏门禁配置（`[release.notes]`）
    #[serde(default)]
    pub notes: Option<CiWorkerReleaseNotes>,
    /// 可选定时自动发版哨兵配置（`[release.auto]`）
    #[serde(default)]
    pub auto: Option<CiWorkerReleaseAuto>,
    /// 发版全局环境变量
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// 发版目标矩阵列表
    #[serde(default, rename = "target")]
    pub targets: Vec<CiWorkerReleaseTarget>,
}

/// `[release.delta]` 增量更新清单与滑动窗口差分配置
#[derive(Debug, Clone, Deserialize)]
pub struct CiWorkerReleaseDelta {
    /// 是否启用增量更新清单与差分补丁生成（默认 false）
    #[serde(default)]
    pub enabled: bool,
    /// 历史基线滑动窗口大小 K（默认 3，合法范围 1..=10）
    #[serde(default = "default_delta_window")]
    pub window: u32,
    /// 差分补丁相对目标压缩包体积的最大比例阈值（默认 0.70，合法范围 `(0.0, 1.0]`）
    #[serde(default = "default_delta_patch_threshold")]
    pub patch_threshold: f64,
    /// 压缩算法：`lz`（默认）| `none`
    #[serde(default = "default_delta_compression")]
    pub compression: String,
    /// 内容未变时跨版本复用历史不可变 URL 的组件或相对路径前缀列表
    #[serde(default)]
    pub immutable_components: Vec<String>,
    /// 可选参与二进制差分补丁生成的相对文件路径列表
    #[serde(default)]
    pub delta_targets: Vec<String>,
    /// 生成清单文件名前缀（默认 `"update-manifest"`）
    #[serde(default = "default_delta_manifest_prefix")]
    pub manifest_prefix: String,
    /// 可选 `unbound-updater` 仓库覆盖（`owner/repo`）
    #[serde(default)]
    pub updater_repo: Option<String>,
    /// 可选 `unbound-updater` Git 提交或标签锁定
    #[serde(default)]
    pub updater_rev: Option<String>,
}

/// `[release.auto]` 定时自动发版哨兵配置
#[derive(Debug, Clone, Deserialize)]
pub struct CiWorkerReleaseAuto {
    /// 是否启用定时自动发版（默认 false）
    #[serde(default)]
    pub enabled: bool,
    /// 候选提交门禁：`head`（默认）| `full_sweep`
    #[serde(default = "default_auto_release_gate")]
    pub gate: String,
    /// 触发自动发版的最小未发布提交数（默认 3，须 >= 1）
    #[serde(default = "default_auto_min_commits")]
    pub min_commits: u32,
    /// 首个未发布提交的最长等待兜底分钟数（默认 90，0 表示禁用）
    #[serde(default = "default_auto_max_wait_minutes")]
    pub max_wait_minutes: u32,
    /// 距最新提交的静默防抖分钟数（默认 15）
    #[serde(default = "default_auto_quiet_minutes")]
    pub quiet_minutes: u32,
    /// 两次发版之间的最小冷却分钟数（默认 60）
    #[serde(default = "default_auto_cooldown_minutes")]
    pub cooldown_minutes: u32,
    /// 是否将自动发版标记为 GitHub prerelease（默认 false）
    #[serde(default)]
    pub prerelease: bool,
    /// 仅命中这些路径/glob 时跳过发版
    #[serde(default)]
    pub ignore_paths: Vec<String>,
    /// 可选指定构建的 `release.target` id 列表（留空则全量构建）
    #[serde(default)]
    pub targets: Vec<String>,
}

/// `[release.notes]` 更新日志策展与公开镜像硬脱敏门禁配置
#[derive(Debug, Clone, Deserialize)]
pub struct CiWorkerReleaseNotes {
    /// 策展更新日志相对目录（默认 `"docs/release-notes"`）
    #[serde(default = "default_notes_curated_dir")]
    pub curated_dir: String,
    /// 策展文件名模板，支持 `{version}` 与 `{tag}`（默认 `"v{version}.md"`）
    #[serde(default = "default_notes_filename_template")]
    pub filename_template: String,
    /// 公开镜像仓正文策略：`curated_or_sanitized`（默认）| `curated_only` | `sanitized_auto`
    #[serde(default = "default_notes_public_mode")]
    pub public_mode: String,
    /// 可选布尔简写，为 true 时等同 `public_mode = "curated_only"`
    #[serde(default)]
    pub require_curated: Option<bool>,
    /// 是否对公开镜像仓启用自动清洗归类（默认 true）
    #[serde(default = "default_true")]
    pub sanitize_public: bool,
    /// 是否剥离 `by @<handle>` 与独立 `@<handle>`（默认 true）
    #[serde(default = "default_true")]
    pub strip_authors: bool,
    /// 是否剥离私有仓 URL 与 `<owner>/<private_repo>` 引用（默认 true）
    #[serde(default = "default_true")]
    pub strip_private_urls: bool,
    /// 是否剥离 `**Full Changelog**: ...` 整行（默认 true）
    #[serde(default = "default_true")]
    pub strip_full_changelog: bool,
    /// 是否剥离内部 PR/Issue 单号（默认 true）
    #[serde(default = "default_true")]
    pub strip_issue_refs: bool,
    /// 项目自定义禁用正则列表（命中即触发硬门禁阻断）
    #[serde(default)]
    pub forbidden_patterns: Vec<String>,
    /// 硬门禁总开关（默认 true，命中未消除敏感模式时直接中止公开 Release）
    #[serde(default = "default_true")]
    pub fail_on_leak: bool,
}

/// 单个 `[[release.target]]` 发布目标定义
#[derive(Debug, Clone, Deserialize)]
pub struct CiWorkerReleaseTarget {
    /// 发布目标唯一标识（ASCII `[a-z0-9_-]`）
    pub id: String,
    /// 可选显示名称（默认同 `id`）
    #[serde(default)]
    pub name: Option<String>,
    /// GitHub-hosted runner 标签（如 `windows-latest`、`ubuntu-24.04`）
    pub runs_on: String,
    /// 超时分钟数（默认 45）
    #[serde(default = "default_release_timeout_minutes")]
    pub timeout_minutes: u32,
    /// Linux 前置安装的 apt 包
    #[serde(default)]
    pub apt_packages: Vec<String>,
    /// 是否启用 `Swatinem/rust-cache`
    #[serde(default = "default_true")]
    pub rust_cache: bool,
    /// 可选共享缓存 key（`resolve_release.py` 自动并入 `CARGO_*`/`RUST*` 环境变量短哈希实现 profile 隔离）
    #[serde(default)]
    pub cache_shared_key: Option<String>,
    /// 是否保留发版工作区 crate 的 `Swatinem/rust-cache` 编译产物（默认 true）
    #[serde(default = "default_true")]
    pub cache_workspace_crates: bool,
    /// 是否启用 `sccache`
    #[serde(default = "default_true")]
    pub sccache: bool,
    /// 主命令前的环境准备命令
    #[serde(default)]
    pub setup_commands: Vec<String>,
    /// 顺序执行的构建、校验与打包命令列表
    #[serde(default)]
    pub commands: Vec<String>,
    /// 待收集并上传至 GitHub Release 的产物 glob 列表
    #[serde(default)]
    pub assets: Vec<String>,
    /// 可选打包后扁平应用根目录相对路径（供 `[release.delta]` 消费）
    #[serde(default)]
    pub delta_root: Option<String>,
    /// 注入的环境变量
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// 额外缓存配置
    #[serde(default)]
    pub extra_cache: Vec<CiWorkerExtraCache>,
}

/// 校验项目根目录下的 `.pengj-templates/ci-worker.toml`，返回供 `doctor` 汇总的检查项。
pub fn validate_ci_worker_file(root: &Path, lang: Lang) -> DoctorItem {
    let path = root.join(CI_WORKER_REL);
    if !path.is_file() {
        return DoctorItem {
            id: "ci-worker".to_string(),
            category: "ci".to_string(),
            level: DoctorLevel::Error,
            summary: match lang {
                Lang::Zh => format!("缺少代理作业清单 {CI_WORKER_REL}"),
                Lang::En => format!("missing worker manifest {CI_WORKER_REL}"),
            },
            details: vec![DoctorDetail {
                level: DoctorLevel::Error,
                name: CI_WORKER_REL.to_string(),
                message: match lang {
                    Lang::Zh => "已启用 ci-worker 层但未找到配置文件".to_string(),
                    Lang::En => "ci-worker layer is enabled but the manifest file does not exist"
                        .to_string(),
                },
                remedy: Some(match lang {
                    Lang::Zh => "运行 pengj-templates-cli update 重新生成默认配置".to_string(),
                    Lang::En => {
                        "run `pengj-templates-cli update` to regenerate the default manifest"
                            .to_string()
                    }
                }),
            }],
            output: None,
        };
    }

    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(err) => {
            return DoctorItem {
                id: "ci-worker".to_string(),
                category: "ci".to_string(),
                level: DoctorLevel::Error,
                summary: match lang {
                    Lang::Zh => format!("读取 {CI_WORKER_REL} 失败：{err}"),
                    Lang::En => format!("failed to read {CI_WORKER_REL}: {err}"),
                },
                details: Vec::new(),
                output: None,
            };
        }
    };

    let config: CiWorkerConfig = match toml::from_str(&content) {
        Ok(cfg) => cfg,
        Err(err) => {
            return DoctorItem {
                id: "ci-worker".to_string(),
                category: "ci".to_string(),
                level: DoctorLevel::Error,
                summary: match lang {
                    Lang::Zh => format!("{CI_WORKER_REL} TOML 语法或字段无效"),
                    Lang::En => format!("invalid TOML syntax or schema in {CI_WORKER_REL}"),
                },
                details: vec![DoctorDetail {
                    level: DoctorLevel::Error,
                    name: CI_WORKER_REL.to_string(),
                    message: err.message().to_string(),
                    remedy: Some(match lang {
                        Lang::Zh => "参照文件顶部受管说明块修正字段类型与 TOML 语法".to_string(),
                        Lang::En => {
                            "fix the TOML syntax or field types using the managed header block"
                                .to_string()
                        }
                    }),
                }],
                output: None,
            };
        }
    };

    validate_ci_worker_config(root, &config, lang)
}

/// 校验已反序列化的 [`CiWorkerConfig`]，供文件入口与单元测试共用。
pub fn validate_ci_worker_config(root: &Path, config: &CiWorkerConfig, lang: Lang) -> DoctorItem {
    let mut details = Vec::new();

    if config.version != 1 {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "version".to_string(),
            message: match lang {
                Lang::Zh => format!("不支持的 version={}（当前仅支持 1）", config.version),
                Lang::En => format!(
                    "unsupported version={} (only 1 is supported)",
                    config.version
                ),
            },
            remedy: None,
        });
    }

    if !VALID_SUBMODULES.contains(&config.submodules.as_str()) {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "submodules".to_string(),
            message: match lang {
                Lang::Zh => format!(
                    "无效的 submodules 值 '{}'（允许：none / shallow / recursive）",
                    config.submodules
                ),
                Lang::En => format!(
                    "invalid submodules value '{}' (allowed: none / shallow / recursive)",
                    config.submodules
                ),
            },
            remedy: None,
        });
    }

    if let Some(branch) = &config.default_branch
        && branch.trim().is_empty()
    {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "default_branch".to_string(),
            message: match lang {
                Lang::Zh => "default_branch 不能为空白字符串".to_string(),
                Lang::En => "default_branch cannot be empty or whitespace".to_string(),
            },
            remedy: None,
        });
    }

    if config
        .save_cache_branches
        .iter()
        .any(|b| b.trim().is_empty())
    {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "save_cache_branches".to_string(),
            message: match lang {
                Lang::Zh => "save_cache_branches 不能包含空白分支名".to_string(),
                Lang::En => "save_cache_branches cannot contain empty branch names".to_string(),
            },
            remedy: None,
        });
    }

    if config.full_run_paths.iter().any(|p| p.trim().is_empty()) {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "full_run_paths".to_string(),
            message: match lang {
                Lang::Zh => "full_run_paths 不能包含空白路径模式".to_string(),
                Lang::En => "full_run_paths cannot contain empty path patterns".to_string(),
            },
            remedy: None,
        });
    }

    if config.jobs.is_empty() {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "job".to_string(),
            message: match lang {
                Lang::Zh => "未声明任何 [[job]] 作业条目".to_string(),
                Lang::En => "no [[job]] entries defined".to_string(),
            },
            remedy: Some(match lang {
                Lang::Zh => "至少定义一个 [[job]] 条目供 ci-worker 调度".to_string(),
                Lang::En => "define at least one [[job]] entry for ci-worker".to_string(),
            }),
        });
    }

    let mut seen_ids = BTreeSet::new();
    for (idx, job) in config.jobs.iter().enumerate() {
        let label = if job.id.trim().is_empty() {
            format!("job[{idx}]")
        } else {
            format!("job.{}", job.id)
        };

        if !is_valid_job_id(&job.id) {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: label.clone(),
                message: match lang {
                    Lang::Zh => format!(
                        "作业 id '{}' 非法（仅允许小写 ASCII 字母、数字、'-' 与 '_'，且须以字母或数字开头）",
                        job.id
                    ),
                    Lang::En => format!(
                        "invalid job id '{}' (must match ASCII [a-z0-9][a-z0-9_-]*)",
                        job.id
                    ),
                },
                remedy: None,
            });
        } else if !seen_ids.insert(job.id.clone()) {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: label.clone(),
                message: match lang {
                    Lang::Zh => format!("作业 id '{}' 重复", job.id),
                    Lang::En => format!("duplicate job id '{}'", job.id),
                },
                remedy: None,
            });
        }

        if job.runs_on.trim().is_empty() {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: label.clone(),
                message: match lang {
                    Lang::Zh => "runs_on 不能为空".to_string(),
                    Lang::En => "runs_on cannot be empty".to_string(),
                },
                remedy: None,
            });
        }

        if job.timeout_minutes == 0 {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: label.clone(),
                message: match lang {
                    Lang::Zh => "timeout_minutes 必须大于 0".to_string(),
                    Lang::En => "timeout_minutes must be greater than 0".to_string(),
                },
                remedy: None,
            });
        }

        for s in &job.suite {
            if !VALID_SUITES.contains(&s.as_str()) {
                details.push(DoctorDetail {
                    level: DoctorLevel::Error,
                    name: label.clone(),
                    message: match lang {
                        Lang::Zh => {
                            format!("未知 suite '{}'（允许：all / fast / linux / windows）", s)
                        }
                        Lang::En => format!(
                            "unknown suite '{}' (allowed: all / fast / linux / windows)",
                            s
                        ),
                    },
                    remedy: None,
                });
            }
        }

        if let Some(key) = &job.cache_shared_key
            && key.trim().is_empty()
        {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: format!("{label}.cache_shared_key"),
                message: match lang {
                    Lang::Zh => "cache_shared_key 不能为空白字符串".to_string(),
                    Lang::En => "cache_shared_key cannot be empty or whitespace".to_string(),
                },
                remedy: None,
            });
        }

        if job.paths.iter().any(|p| p.trim().is_empty()) {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: format!("{label}.paths"),
                message: match lang {
                    Lang::Zh => "paths 不能包含空白路径模式".to_string(),
                    Lang::En => "paths cannot contain empty path patterns".to_string(),
                },
                remedy: None,
            });
        }

        if !job.use_test_partitions && job.commands.is_empty() {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: label.clone(),
                message: match lang {
                    Lang::Zh => "未启用 use_test_partitions 时 commands 不能为空".to_string(),
                    Lang::En => {
                        "commands cannot be empty when use_test_partitions is false".to_string()
                    }
                },
                remedy: None,
            });
        }

        if job.use_test_partitions && !root.join(TEST_PARTITIONS_REL).is_file() {
            details.push(DoctorDetail {
                level: DoctorLevel::Warn,
                name: label.clone(),
                message: match lang {
                    Lang::Zh => format!(
                        "启用了 use_test_partitions = true，但仓库中未找到 {TEST_PARTITIONS_REL}"
                    ),
                    Lang::En => format!(
                        "use_test_partitions = true is set, but {TEST_PARTITIONS_REL} was not found"
                    ),
                },
                remedy: Some(match lang {
                    Lang::Zh => {
                        "运行 pengj-templates-cli add-layer --layers rust-ci 或手动创建分区表"
                            .to_string()
                    }
                    Lang::En => {
                        "run `pengj-templates-cli add-layer --layers rust-ci` or create the partition file"
                            .to_string()
                    }
                }),
            });
        }

        for (cidx, cache) in job.extra_cache.iter().enumerate() {
            if cache.path.trim().is_empty() || cache.key_prefix.trim().is_empty() {
                details.push(DoctorDetail {
                    level: DoctorLevel::Error,
                    name: format!("{label}.extra_cache[{cidx}]"),
                    message: match lang {
                        Lang::Zh => "extra_cache 的 path 与 key_prefix 均不能为空".to_string(),
                        Lang::En => {
                            "extra_cache path and key_prefix must both be non-empty".to_string()
                        }
                    },
                    remedy: None,
                });
            }
        }
    }

    if let Some(release) = &config.release {
        if let Some(repo) = &release.public_release_repo
            && !is_valid_repo_slug(repo)
        {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: "release.public_release_repo".to_string(),
                message: match lang {
                    Lang::Zh => format!(
                        "无效的 public_release_repo '{}'（格式须为 owner/repo）",
                        repo
                    ),
                    Lang::En => format!(
                        "invalid public_release_repo '{}' (expected 'owner/repo')",
                        repo
                    ),
                },
                remedy: None,
            });
        }

        if let Some(delta) = &release.delta {
            validate_release_delta(delta, lang, &mut details);
        }

        if let Some(notes) = &release.notes {
            validate_release_notes(notes, lang, &mut details);
        }

        if release.targets.is_empty() {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: "release.target".to_string(),
                message: match lang {
                    Lang::Zh => "已声明 [release] 但未定义任何 [[release.target]] 目标".to_string(),
                    Lang::En => {
                        "[release] is configured but no [[release.target]] entries are defined"
                            .to_string()
                    }
                },
                remedy: None,
            });
        }
        let mut seen_target_ids = BTreeSet::new();
        for (idx, target) in release.targets.iter().enumerate() {
            let label = if target.id.trim().is_empty() {
                format!("release.target[{idx}]")
            } else {
                format!("release.target.{}", target.id)
            };

            if !is_valid_job_id(&target.id) {
                details.push(DoctorDetail {
                    level: DoctorLevel::Error,
                    name: label.clone(),
                    message: match lang {
                        Lang::Zh => format!(
                            "发版目标 id '{}' 非法（仅允许小写 ASCII 字母、数字、'-' 与 '_'，且须以字母或数字开头）",
                            target.id
                        ),
                        Lang::En => format!(
                            "invalid release target id '{}' (must match ASCII [a-z0-9][a-z0-9_-]*)",
                            target.id
                        ),
                    },
                    remedy: None,
                });
            } else if !seen_target_ids.insert(target.id.clone()) {
                details.push(DoctorDetail {
                    level: DoctorLevel::Error,
                    name: label.clone(),
                    message: match lang {
                        Lang::Zh => format!("发版目标 id '{}' 重复", target.id),
                        Lang::En => format!("duplicate release target id '{}'", target.id),
                    },
                    remedy: None,
                });
            }

            if target.runs_on.trim().is_empty() {
                details.push(DoctorDetail {
                    level: DoctorLevel::Error,
                    name: label.clone(),
                    message: match lang {
                        Lang::Zh => "runs_on 不能为空".to_string(),
                        Lang::En => "runs_on cannot be empty".to_string(),
                    },
                    remedy: None,
                });
            }

            if target.timeout_minutes == 0 {
                details.push(DoctorDetail {
                    level: DoctorLevel::Error,
                    name: label.clone(),
                    message: match lang {
                        Lang::Zh => "timeout_minutes 必须大于 0".to_string(),
                        Lang::En => "timeout_minutes must be greater than 0".to_string(),
                    },
                    remedy: None,
                });
            }

            if target.commands.is_empty() {
                details.push(DoctorDetail {
                    level: DoctorLevel::Error,
                    name: label.clone(),
                    message: match lang {
                        Lang::Zh => "release.target 的 commands 不能为空".to_string(),
                        Lang::En => "release.target commands cannot be empty".to_string(),
                    },
                    remedy: None,
                });
            }

            if target.assets.is_empty() {
                details.push(DoctorDetail {
                    level: DoctorLevel::Error,
                    name: label.clone(),
                    message: match lang {
                        Lang::Zh => "release.target 的 assets 不能为空".to_string(),
                        Lang::En => "release.target assets cannot be empty".to_string(),
                    },
                    remedy: None,
                });
            }

            if let Some(delta_root) = &target.delta_root {
                if delta_root.trim().is_empty() {
                    details.push(DoctorDetail {
                        level: DoctorLevel::Error,
                        name: format!("{label}.delta_root"),
                        message: match lang {
                            Lang::Zh => "delta_root 不能为空白字符串".to_string(),
                            Lang::En => "delta_root cannot be empty or whitespace".to_string(),
                        },
                        remedy: None,
                    });
                } else if !is_safe_relative_path(delta_root) {
                    details.push(DoctorDetail {
                        level: DoctorLevel::Error,
                        name: format!("{label}.delta_root"),
                        message: match lang {
                            Lang::Zh => format!(
                                "delta_root '{}' 必须为不含 '..' 的安全相对路径",
                                delta_root
                            ),
                            Lang::En => format!(
                                "delta_root '{}' must be a safe relative path without '..'",
                                delta_root
                            ),
                        },
                        remedy: None,
                    });
                }
            }
        }
        if let Some(auto) = &release.auto {
            if !VALID_AUTO_RELEASE_GATES.contains(&auto.gate.as_str()) {
                details.push(DoctorDetail {
                    level: DoctorLevel::Error,
                    name: "release.auto.gate".to_string(),
                    message: match lang {
                        Lang::Zh => format!(
                            "未知 release.auto.gate '{}'（允许：head / full_sweep）",
                            auto.gate
                        ),
                        Lang::En => format!(
                            "unknown release.auto.gate '{}' (allowed: head / full_sweep)",
                            auto.gate
                        ),
                    },
                    remedy: None,
                });
            }
            if auto.min_commits == 0 {
                details.push(DoctorDetail {
                    level: DoctorLevel::Error,
                    name: "release.auto.min_commits".to_string(),
                    message: match lang {
                        Lang::Zh => "release.auto.min_commits 必须大于 0".to_string(),
                        Lang::En => "release.auto.min_commits must be greater than 0".to_string(),
                    },
                    remedy: None,
                });
            }
            if auto.ignore_paths.iter().any(|p| p.trim().is_empty()) {
                details.push(DoctorDetail {
                    level: DoctorLevel::Error,
                    name: "release.auto.ignore_paths".to_string(),
                    message: match lang {
                        Lang::Zh => "release.auto.ignore_paths 不能包含空白路径模式".to_string(),
                        Lang::En => {
                            "release.auto.ignore_paths cannot contain empty path patterns"
                                .to_string()
                        }
                    },
                    remedy: None,
                });
            }
            for target_id in &auto.targets {
                if !seen_target_ids.contains(target_id) {
                    details.push(DoctorDetail {
                        level: DoctorLevel::Error,
                        name: "release.auto.targets".to_string(),
                        message: match lang {
                            Lang::Zh => format!(
                                "release.auto.targets 引用了未声明的发版目标 '{}'",
                                target_id
                            ),
                            Lang::En => format!(
                                "release.auto.targets references undeclared release target '{}'",
                                target_id
                            ),
                        },
                        remedy: None,
                    });
                }
            }
        }
    }

    let has_error = details.iter().any(|d| d.level == DoctorLevel::Error);
    let has_warn = details.iter().any(|d| d.level == DoctorLevel::Warn);
    let level = if has_error {
        DoctorLevel::Error
    } else if has_warn {
        DoctorLevel::Warn
    } else {
        DoctorLevel::Ok
    };

    let summary = match (level, lang) {
        (DoctorLevel::Ok, Lang::Zh) => {
            format!("{CI_WORKER_REL} 校验通过（{} 个作业）", config.jobs.len())
        }
        (DoctorLevel::Ok, Lang::En) => {
            format!("{CI_WORKER_REL} valid ({} job(s))", config.jobs.len())
        }
        (DoctorLevel::Warn, Lang::Zh) => {
            format!("{CI_WORKER_REL} 存在告警（{} 项）", details.len())
        }
        (DoctorLevel::Warn, Lang::En) => {
            format!("{CI_WORKER_REL} has {} warning(s)", details.len())
        }
        (DoctorLevel::Error, Lang::Zh) => {
            format!("{CI_WORKER_REL} 校验失败（{} 项问题）", details.len())
        }
        (DoctorLevel::Error, Lang::En) => {
            format!(
                "{CI_WORKER_REL} validation failed ({} issue(s))",
                details.len()
            )
        }
    };

    DoctorItem {
        id: "ci-worker".to_string(),
        category: "ci".to_string(),
        level,
        summary,
        details,
        output: None,
    }
}

fn validate_release_delta(
    delta: &CiWorkerReleaseDelta,
    lang: Lang,
    details: &mut Vec<DoctorDetail>,
) {
    if delta.window == 0 || delta.window > MAX_DELTA_WINDOW {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "release.delta.window".to_string(),
            message: match lang {
                Lang::Zh => format!(
                    "无效的 window={}（允许范围：1..={MAX_DELTA_WINDOW}）",
                    delta.window
                ),
                Lang::En => format!(
                    "invalid window={} (allowed range: 1..={MAX_DELTA_WINDOW})",
                    delta.window
                ),
            },
            remedy: None,
        });
    }

    if !delta.patch_threshold.is_finite()
        || delta.patch_threshold <= 0.0
        || delta.patch_threshold > 1.0
    {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "release.delta.patch_threshold".to_string(),
            message: match lang {
                Lang::Zh => format!(
                    "无效的 patch_threshold={}（须满足 0.0 < patch_threshold <= 1.0）",
                    delta.patch_threshold
                ),
                Lang::En => format!(
                    "invalid patch_threshold={} (must satisfy 0.0 < patch_threshold <= 1.0)",
                    delta.patch_threshold
                ),
            },
            remedy: None,
        });
    }

    if !VALID_DELTA_COMPRESSIONS.contains(&delta.compression.as_str()) {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "release.delta.compression".to_string(),
            message: match lang {
                Lang::Zh => format!(
                    "无效的 compression '{}'（允许：lz / none）",
                    delta.compression
                ),
                Lang::En => format!(
                    "invalid compression '{}' (allowed: lz / none)",
                    delta.compression
                ),
            },
            remedy: None,
        });
    }

    if delta.manifest_prefix.trim().is_empty()
        || delta.manifest_prefix.contains('/')
        || delta.manifest_prefix.contains('\\')
    {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "release.delta.manifest_prefix".to_string(),
            message: match lang {
                Lang::Zh => format!(
                    "无效的 manifest_prefix '{}'（不能为空且不得包含路径分隔符）",
                    delta.manifest_prefix
                ),
                Lang::En => format!(
                    "invalid manifest_prefix '{}' (must be non-empty without path separators)",
                    delta.manifest_prefix
                ),
            },
            remedy: None,
        });
    }

    if delta
        .immutable_components
        .iter()
        .any(|c| c.trim().is_empty())
    {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "release.delta.immutable_components".to_string(),
            message: match lang {
                Lang::Zh => "immutable_components 不能包含空白条目".to_string(),
                Lang::En => "immutable_components cannot contain empty entries".to_string(),
            },
            remedy: None,
        });
    }

    if delta.delta_targets.iter().any(|t| t.trim().is_empty()) {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "release.delta.delta_targets".to_string(),
            message: match lang {
                Lang::Zh => "delta_targets 不能包含空白条目".to_string(),
                Lang::En => "delta_targets cannot contain empty entries".to_string(),
            },
            remedy: None,
        });
    }

    if let Some(repo) = &delta.updater_repo
        && !is_valid_repo_slug(repo)
    {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "release.delta.updater_repo".to_string(),
            message: match lang {
                Lang::Zh => format!("无效的 updater_repo '{}'（格式须为 owner/repo）", repo),
                Lang::En => format!("invalid updater_repo '{}' (expected 'owner/repo')", repo),
            },
            remedy: None,
        });
    }

    if let Some(rev) = &delta.updater_rev
        && rev.trim().is_empty()
    {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "release.delta.updater_rev".to_string(),
            message: match lang {
                Lang::Zh => "updater_rev 不能为空白字符串".to_string(),
                Lang::En => "updater_rev cannot be empty or whitespace".to_string(),
            },
            remedy: None,
        });
    }
}

fn validate_release_notes(
    notes: &CiWorkerReleaseNotes,
    lang: Lang,
    details: &mut Vec<DoctorDetail>,
) {
    if !is_safe_relative_path(&notes.curated_dir) {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "release.notes.curated_dir".to_string(),
            message: match lang {
                Lang::Zh => format!(
                    "无效的 curated_dir '{}'（必须为不含 '..' 的安全相对路径）",
                    notes.curated_dir
                ),
                Lang::En => format!(
                    "invalid curated_dir '{}' (must be a safe relative path without '..')",
                    notes.curated_dir
                ),
            },
            remedy: None,
        });
    }

    if !is_safe_relative_path(&notes.filename_template) {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "release.notes.filename_template".to_string(),
            message: match lang {
                Lang::Zh => format!(
                    "无效的 filename_template '{}'（必须为不含 '..' 的安全相对路径）",
                    notes.filename_template
                ),
                Lang::En => format!(
                    "invalid filename_template '{}' (must be a safe relative path without '..')",
                    notes.filename_template
                ),
            },
            remedy: None,
        });
    }

    if !VALID_PUBLIC_NOTES_MODES.contains(&notes.public_mode.as_str()) {
        details.push(DoctorDetail {
            level: DoctorLevel::Error,
            name: "release.notes.public_mode".to_string(),
            message: match lang {
                Lang::Zh => format!(
                    "无效的 public_mode '{}'（允许：curated_or_sanitized / curated_only / sanitized_auto）",
                    notes.public_mode
                ),
                Lang::En => format!(
                    "invalid public_mode '{}' (allowed: curated_or_sanitized / curated_only / sanitized_auto)",
                    notes.public_mode
                ),
            },
            remedy: None,
        });
    }

    for (idx, pattern) in notes.forbidden_patterns.iter().enumerate() {
        if !is_valid_regex_pattern(pattern) {
            details.push(DoctorDetail {
                level: DoctorLevel::Error,
                name: format!("release.notes.forbidden_patterns[{idx}]"),
                message: match lang {
                    Lang::Zh => format!("无效的 forbidden_patterns[{idx}] 正则表达式 '{pattern}'"),
                    Lang::En => {
                        format!("invalid regex pattern in forbidden_patterns[{idx}]: '{pattern}'")
                    }
                },
                remedy: None,
            });
        }
    }
}

/// 零第三方依赖的轻量正则表达式结构校验（拦截空串、未闭合分组/字符类、悬空转义与非法前导量词）。
fn is_valid_regex_pattern(pattern: &str) -> bool {
    if pattern.trim().is_empty() {
        return false;
    }
    let mut escaped = false;
    let mut in_char_class = false;
    let mut paren_depth: i32 = 0;
    let mut prev_can_quantify = false;
    let mut after_open_paren = false;

    for ch in pattern.chars() {
        if escaped {
            escaped = false;
            prev_can_quantify = true;
            after_open_paren = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            after_open_paren = false;
            continue;
        }
        if in_char_class {
            if ch == ']' {
                in_char_class = false;
                prev_can_quantify = true;
            }
            continue;
        }
        match ch {
            '[' => {
                in_char_class = true;
                prev_can_quantify = false;
                after_open_paren = false;
            }
            '(' => {
                paren_depth += 1;
                prev_can_quantify = false;
                after_open_paren = true;
            }
            ')' => {
                if paren_depth == 0 {
                    return false;
                }
                paren_depth -= 1;
                prev_can_quantify = true;
                after_open_paren = false;
            }
            '?' if after_open_paren => {
                // 允许正则扩展分组前缀（如 `(?:...)`、`(?i)`、`(?=...)`）
                prev_can_quantify = false;
                after_open_paren = false;
            }
            '*' | '+' | '?' => {
                if !prev_can_quantify {
                    return false;
                }
                // 允许非贪婪后缀（如 `*?`、`+?`、`??`）
                prev_can_quantify = ch != '?';
                after_open_paren = false;
            }
            '|' => {
                prev_can_quantify = false;
                after_open_paren = false;
            }
            _ => {
                prev_can_quantify = true;
                after_open_paren = false;
            }
        }
    }

    !escaped && !in_char_class && paren_depth == 0
}

fn is_valid_job_id(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn is_valid_repo_slug(slug: &str) -> bool {
    let trimmed = slug.trim();
    if trimmed.is_empty() || trimmed != slug || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    let mut parts = trimmed.split('/');
    let Some(owner) = parts.next() else {
        return false;
    };
    let Some(repo) = parts.next() else {
        return false;
    };
    parts.next().is_none() && !owner.is_empty() && !repo.is_empty()
}

fn is_safe_relative_path(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return false;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }
    !trimmed.split(['/', '\\']).any(|seg| seg == "..")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n_audit::contains_han;

    fn parse_and_validate(root: &Path, raw: &str, lang: Lang) -> DoctorItem {
        let cfg: CiWorkerConfig = toml::from_str(raw).expect("解析测试 TOML 失败");
        validate_ci_worker_config(root, &cfg, lang)
    }

    #[test]
    fn 合法配置通过校验且英文模式零汉字() {
        let raw = r#"
version = 1
submodules = "shallow"
default_branch = "main"
save_cache_branches = ["main", "release"]
full_run_paths = ["Cargo.toml", "Cargo.lock"]

[gate]
enabled = true
rustfmt = true

[[job]]
id = "linux-check"
runs_on = "ubuntu-24.04"
suite = ["all", "linux"]
cache_shared_key = "linux-workspace"
save_cache = true
paths = ["crates/**", "Cargo.toml"]
apt_packages = ["lld"]
commands = ["cargo clippy --workspace --all-targets -- -D warnings"]
"#;
        let root = std::env::temp_dir();
        let zh = parse_and_validate(&root, raw, Lang::Zh);
        let en = parse_and_validate(&root, raw, Lang::En);
        assert_eq!(zh.level, DoctorLevel::Ok);
        assert_eq!(en.level, DoctorLevel::Ok);
        assert!(!contains_han(&en.summary));
    }

    #[test]
    fn 非法作业与重复标识被拦截() {
        let raw = r#"
version = 2
submodules = "invalid"

[[job]]
id = "BadId"
runs_on = ""
suite = ["unknown"]
commands = []

[[job]]
id = "dup"
runs_on = "ubuntu-24.04"
commands = ["echo ok"]

[[job]]
id = "dup"
runs_on = "windows-latest"
commands = ["echo ok"]
"#;
        let root = std::env::temp_dir();
        let en = parse_and_validate(&root, raw, Lang::En);
        assert_eq!(en.level, DoctorLevel::Error);
        assert!(en.details.len() >= 5);
        assert!(!contains_han(&en.summary));
        for d in &en.details {
            assert!(!contains_han(&d.message), "unexpected han in {}", d.message);
        }
    }

    #[test]
    fn 合法与非法云端发版配置校验均生效且英文模式零汉字() {
        let valid = r#"
version = 1
submodules = "shallow"

[[job]]
id = "linux-check"
runs_on = "ubuntu-24.04"
commands = ["cargo check"]

[release]
tag_prefix = "v"
name_template = "App v{version}"
stamp_cargo_version = true
public_release_repo = "example-org/myapp-releases"

[release.delta]
enabled = true
window = 3
patch_threshold = 0.70
compression = "lz"
immutable_components = ["runtime", "assets"]
delta_targets = ["myapp.exe"]
manifest_prefix = "update-manifest"
updater_repo = "unbound-ui/unbound-updater"
updater_rev = "ebfbed92023c789fb7eeedf9e9b903766f8e10a3"

[[release.target]]
id = "windows-x64"
runs_on = "windows-latest"
delta_root = "target/packaging/myapp-windows-x64"
commands = ["cargo build --release"]
assets = ["target/packaging/*.zip"]
"#;
        let root = std::env::temp_dir();
        assert_eq!(
            parse_and_validate(&root, valid, Lang::Zh).level,
            DoctorLevel::Ok
        );
        let en_ok = parse_and_validate(&root, valid, Lang::En);
        assert_eq!(en_ok.level, DoctorLevel::Ok);
        assert!(!contains_han(&en_ok.summary));

        let invalid = r#"
version = 1

[[job]]
id = "linux-check"
runs_on = "ubuntu-24.04"
commands = ["cargo check"]

[release]

[[release.target]]
id = "BadTarget"
runs_on = ""
commands = []
assets = []
"#;
        let en_err = parse_and_validate(&root, invalid, Lang::En);
        assert_eq!(en_err.level, DoctorLevel::Error);
        assert!(en_err.details.len() >= 4);
        assert!(!contains_han(&en_err.summary));
        for d in &en_err.details {
            assert!(!contains_han(&d.message), "unexpected han in {}", d.message);
        }
    }

    #[test]
    fn 增量发版与新增字段非法边界均被拦截且英文模式零汉字() {
        let raw = r#"
version = 1
default_branch = "   "
save_cache_branches = [""]
full_run_paths = ["  "]

[[job]]
id = "linux-check"
runs_on = "ubuntu-24.04"
cache_shared_key = " "
paths = [""]
commands = ["cargo check"]

[release]
public_release_repo = "invalid-slug"

[release.delta]
enabled = true
window = 0
patch_threshold = 1.25
compression = "zstd"
immutable_components = [" "]
delta_targets = [""]
manifest_prefix = "bad/prefix"
updater_repo = "not-a-slug"
updater_rev = "  "

[[release.target]]
id = "windows-x64"
runs_on = "windows-latest"
delta_root = "   "
commands = ["cargo build --release"]
assets = ["dist/*.zip"]

[[release.target]]
id = "linux-x64"
runs_on = "ubuntu-24.04"
delta_root = "../escape"
commands = ["cargo build --release"]
assets = ["dist/*.tar.gz"]
"#;
        let root = std::env::temp_dir();
        let zh = parse_and_validate(&root, raw, Lang::Zh);
        let en = parse_and_validate(&root, raw, Lang::En);
        assert_eq!(zh.level, DoctorLevel::Error);
        assert_eq!(en.level, DoctorLevel::Error);

        let names: BTreeSet<&str> = en.details.iter().map(|d| d.name.as_str()).collect();
        for expected in [
            "default_branch",
            "save_cache_branches",
            "full_run_paths",
            "job.linux-check.cache_shared_key",
            "job.linux-check.paths",
            "release.public_release_repo",
            "release.delta.window",
            "release.delta.patch_threshold",
            "release.delta.compression",
            "release.delta.immutable_components",
            "release.delta.delta_targets",
            "release.delta.manifest_prefix",
            "release.delta.updater_repo",
            "release.delta.updater_rev",
            "release.target.windows-x64.delta_root",
            "release.target.linux-x64.delta_root",
        ] {
            assert!(
                names.contains(expected),
                "missing expected validation error '{expected}', got: {names:?}"
            );
        }

        assert!(!contains_han(&en.summary));
        for d in &en.details {
            assert!(!contains_han(&d.message), "unexpected han in {}", d.message);
        }
    }

    #[test]
    fn 增量发版窗口上限与零阈值边界被拦截() {
        let raw = r#"
version = 1

[[job]]
id = "linux-check"
runs_on = "ubuntu-24.04"
commands = ["cargo check"]

[release]

[release.delta]
enabled = true
window = 11
patch_threshold = 0.0
compression = "none"

[[release.target]]
id = "linux-x64"
runs_on = "ubuntu-24.04"
delta_root = "/abs/path"
commands = ["cargo build --release"]
assets = ["dist/*.tar.gz"]
"#;
        let root = std::env::temp_dir();
        let en = parse_and_validate(&root, raw, Lang::En);
        assert_eq!(en.level, DoctorLevel::Error);
        let names: BTreeSet<&str> = en.details.iter().map(|d| d.name.as_str()).collect();
        assert!(names.contains("release.delta.window"));
        assert!(names.contains("release.delta.patch_threshold"));
        assert!(names.contains("release.target.linux-x64.delta_root"));
        assert!(!names.contains("release.delta.compression"));
    }

    #[test]
    fn 合法与非法发版更新日志策展与脱敏配置校验均生效且英文模式零汉字() {
        let valid = r#"
version = 1

[[job]]
id = "linux-check"
runs_on = "ubuntu-24.04"
commands = ["cargo check"]

[release]
public_release_repo = "example-org/myapp-releases"

[release.notes]
curated_dir = "docs/release-notes"
filename_template = "v{version}.md"
public_mode = "curated_or_sanitized"
require_curated = false
sanitize_public = true
strip_authors = true
strip_private_urls = true
strip_full_changelog = true
strip_issue_refs = true
forbidden_patterns = ["qa-accept", "(?i)internal-[0-9]+"]
fail_on_leak = true

[[release.target]]
id = "linux-x64"
runs_on = "ubuntu-24.04"
commands = ["cargo build --release"]
assets = ["dist/*.tar.gz"]
"#;
        let root = std::env::temp_dir();
        let zh_ok = parse_and_validate(&root, valid, Lang::Zh);
        let en_ok = parse_and_validate(&root, valid, Lang::En);
        assert_eq!(zh_ok.level, DoctorLevel::Ok);
        assert_eq!(en_ok.level, DoctorLevel::Ok);
        assert!(!contains_han(&en_ok.summary));

        let invalid = r#"
version = 1

[[job]]
id = "linux-check"
runs_on = "ubuntu-24.04"
commands = ["cargo check"]

[release]
public_release_repo = "example-org/myapp-releases"

[release.notes]
curated_dir = "../escape"
filename_template = "/abs/v{version}.md"
public_mode = "raw_passthrough"
forbidden_patterns = ["", "[unclosed", "trailing\\"]

[[release.target]]
id = "linux-x64"
runs_on = "ubuntu-24.04"
commands = ["cargo build --release"]
assets = ["dist/*.tar.gz"]
"#;
        let zh_err = parse_and_validate(&root, invalid, Lang::Zh);
        let en_err = parse_and_validate(&root, invalid, Lang::En);
        assert_eq!(zh_err.level, DoctorLevel::Error);
        assert_eq!(en_err.level, DoctorLevel::Error);
        let names: BTreeSet<&str> = en_err.details.iter().map(|d| d.name.as_str()).collect();
        for expected in [
            "release.notes.curated_dir",
            "release.notes.filename_template",
            "release.notes.public_mode",
            "release.notes.forbidden_patterns[0]",
            "release.notes.forbidden_patterns[1]",
            "release.notes.forbidden_patterns[2]",
        ] {
            assert!(
                names.contains(expected),
                "missing expected validation error '{expected}', got: {names:?}"
            );
        }
        assert!(!contains_han(&en_err.summary));
        for d in &en_err.details {
            assert!(!contains_han(&d.message), "unexpected han in {}", d.message);
        }
    }

    #[test]
    fn 发版目标工作区缓存开关默认开启且支持显式覆写() {
        let raw = r#"
version = 1

[[job]]
id = "linux-check"
runs_on = "ubuntu-24.04"
commands = ["cargo check"]

[release]

[[release.target]]
id = "linux-x64"
runs_on = "ubuntu-24.04"
commands = ["cargo build --release"]
assets = ["dist/*.tar.gz"]

[[release.target]]
id = "windows-x64"
runs_on = "windows-latest"
cache_workspace_crates = false
commands = ["cargo build --release"]
assets = ["dist/*.zip"]
"#;
        let parsed: CiWorkerConfig = toml::from_str(raw).expect("解析测试 TOML 失败");
        let release = parsed.release.as_ref().expect("缺少 release 配置");
        assert_eq!(release.targets.len(), 2);
        assert!(release.targets[0].cache_workspace_crates);
        assert!(!release.targets[1].cache_workspace_crates);

        let root = std::env::temp_dir();
        let zh_ok = parse_and_validate(&root, raw, Lang::Zh);
        let en_ok = parse_and_validate(&root, raw, Lang::En);
        assert_eq!(zh_ok.level, DoctorLevel::Ok);
        assert_eq!(en_ok.level, DoctorLevel::Ok);
        assert!(!contains_han(&en_ok.summary));
    }
}
