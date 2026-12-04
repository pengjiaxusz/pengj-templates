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

/// 门禁开关配置
#[derive(Debug, Clone, Deserialize)]
pub struct CiWorkerGate {
    /// 是否运行 `gate` 作业（默认 true）
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 是否在 `gate` 中运行 `cargo fmt --check`（默认 true）
    #[serde(default = "default_true")]
    pub rustfmt: bool,
}

impl Default for CiWorkerGate {
    fn default() -> Self {
        Self {
            enabled: true,
            rustfmt: true,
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
    /// 是否启用 `sccache`
    #[serde(default)]
    pub sccache: bool,
    /// 是否安装 `cargo-nextest`
    #[serde(default)]
    pub nextest: bool,
    /// 是否直接展开 `.pengj-templates/test-partitions.toml`
    #[serde(default)]
    pub use_test_partitions: bool,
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
    /// 发版全局环境变量
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// 发版目标矩阵列表
    #[serde(default, rename = "target")]
    pub targets: Vec<CiWorkerReleaseTarget>,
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
    /// 可选共享缓存 key
    #[serde(default)]
    pub cache_shared_key: Option<String>,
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

[gate]
enabled = true
rustfmt = true

[[job]]
id = "linux-check"
runs_on = "ubuntu-24.04"
suite = ["all", "linux"]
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

[[release.target]]
id = "windows-x64"
runs_on = "windows-latest"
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
}
