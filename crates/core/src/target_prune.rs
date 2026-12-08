//! 跨平台 Cargo 产物修剪（Target Prune）引擎（ADR 0008）
//!
//! 聚焦项目 `target/`（启用 `worktree` 层时自动解析为主工作树的共享编译目录），
//! 采用三层保守策略回收陈旧产物，避免 `cargo clean` 一把清光已编译依赖库：
//!
//! 1. **过期增量会话优先**：清理超过保留期（默认 3 天）的 `<profile>/incremental/<crate>`；
//! 2. **指纹单元成组按龄淘汰**：以 `<profile>/.fingerprint/<unit>` 的活跃时间为准，
//!    成组删除超期（默认 14 天）的 `.fingerprint/<unit>`、`deps/` 与 `build/` 对应产物；
//! 3. **容量水位线与低盘压 LRU**：单仓体积超上限（默认 20 GiB）或所在卷剩余空间低于
//!    `min(50 GiB, 卷总容量 × 15%)` 时，按最久未用顺序淘汰旧单元，且始终硬保护最近
//!    24 小时内的热产物。
//!
//! 并发安全：真正删除前对 `target/.cargo-lock` 做非阻塞独占锁探测（`File::try_lock`）；
//! 若锁被其他 `cargo` / `rust-analyzer` / 并行工作树占用，立即静默跳过，绝不阻塞也不强删。

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Serialize;

use crate::error::Result;
use crate::i18n_audit::Lang;
use crate::manifest::ProjectManifest;
use crate::setup::{DiskSpace, probe_system_disk_space};
use crate::worktree::shared_target_dir;

/// 默认保留活跃依赖产物的天数
pub const DEFAULT_KEEP_DAYS: u64 = 14;
/// 默认保留 `incremental/` 增量会话的天数
pub const DEFAULT_INCREMENTAL_KEEP_DAYS: u64 = 3;
/// `--auto` 常规冷却周期（天）：缩短为 1 天，避免高频多工作树开发时单仓水位线被长冷却期屏蔽
pub const DEFAULT_COOLDOWN_DAYS: u64 = 1;
/// 极端低盘压阈值（20 GiB）：低于该余量时二阶段紧急 LRU 进一步收窄热保护窗至 1 小时
pub const CRITICAL_DISK_FREE_BYTES: u64 = 20 * 1024 * 1024 * 1024;
/// 极端低盘压下的最小热保护窗口（小时）
pub const DEFAULT_CRITICAL_HOT_PROTECT_HOURS: u64 = 1;
/// 默认单仓 `target/` 容量水位线（20 GiB）
pub const DEFAULT_MAX_SIZE_BYTES: u64 = 20 * 1024 * 1024 * 1024;
/// 硬保护热产物窗口（小时）：绝不删除该窗口内被触碰过的第三方依赖单元（`.fingerprint/` + `deps/`）
pub const DEFAULT_HOT_PROTECT_HOURS: u64 = 24;
/// 增量编译目录热保护窗口（小时）：超水位线/低盘压 LRU 时对 `incremental/` 启用更短保护窗
pub const DEFAULT_INCREMENTAL_HOT_PROTECT_HOURS: u64 = 2;
/// 低盘压绝对上限（50 GiB）：与总容量百分比取较小值以适配大小盘
pub const DEFAULT_DISK_FREE_CAP_BYTES: u64 = 50 * 1024 * 1024 * 1024;
/// 低盘压相对比例（卷总容量的 15%）
pub const DEFAULT_DISK_FREE_PERCENT: u64 = 15;

/// 记录上次成功修剪时间的时间戳文件名（置于 `target/` 内，天然被 `.gitignore` 忽略）
pub const PRUNE_STAMP_FILE: &str = ".pengj-target-prune.stamp";
/// Cargo 在 `target/` 内使用的并发构建锁文件名
pub const CARGO_LOCK_FILE: &str = ".cargo-lock";

/// 产物修剪选项
#[derive(Debug, Clone, Default)]
pub struct TargetPruneOptions {
    /// 自动模式：走冷却期 + 自适应盘压快路径，遇 `CI=true` / `PENGJ_TARGET_PRUNE=0` / 锁忙均静默跳过
    pub auto: bool,
    /// 预览模式：仅统计可回收空间与条目数，不删除任何文件
    pub dry_run: bool,
    /// 活跃依赖产物保留天数（缺省取环境变量 `PENGJ_TARGET_KEEP_DAYS` 或 14 天）
    pub keep_days: Option<u64>,
    /// `incremental/` 会话保留天数（缺省 3 天）
    pub incremental_keep_days: Option<u64>,
    /// 单仓 `target/` 容量上限字节数（缺省取环境变量 `PENGJ_TARGET_MAX_GB` 或 20 GiB）
    pub max_size_bytes: Option<u64>,
    /// `--auto` 常规冷却天数（缺省 7 天）
    pub cooldown_days: Option<u64>,
    /// 热产物硬保护窗口（小时，缺省 24 小时，保护 `.fingerprint/` 与 `deps/`）
    pub hot_protect_hours: Option<u64>,
    /// `incremental/` 热保护窗口（小时，缺省 2 小时，不超过 `hot_protect_hours`）
    pub incremental_hot_protect_hours: Option<u64>,
    /// 项目自定义可回收子目录（相对 `target/`，如 `debug/test-data`），支持环境变量 `PENGJ_TARGET_EXTRA_DIRS`
    pub extra_dirs: Vec<String>,
    /// 输出语言覆盖（缺省按 manifest `skill_lang` 或 `zh`）
    pub lang: Option<Lang>,
}

/// 产物修剪结果状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PruneOutcome {
    /// 已执行修剪并回收了空间
    Pruned,
    /// 预览模式完成（未删除文件）
    DryRun,
    /// 目标 `target/` 目录不存在
    NoTarget,
    /// 通过 `PENGJ_TARGET_PRUNE=0` 显式关闭了自动修剪
    Disabled,
    /// 检测到 CI 环境，跳过自动修剪
    CiSkipped,
    /// 距上次修剪未满冷却期且磁盘空间充足，跳过自动修剪
    CooldownSkipped,
    /// `target/.cargo-lock` 正被其他构建或 `rust-analyzer` 占用，非阻塞跳过
    LockBusy,
    /// 已扫描且无符合淘汰条件的陈旧产物
    NothingToPrune,
}

/// 触发本次修剪的原因
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PruneTrigger {
    /// 手动按需调用（`just clean-stale` / `target prune`）或 `doctor --fix`
    Manual,
    /// `--auto` 达到常规冷却周期
    Cooldown,
    /// `--auto` 触发自适应磁盘低余量压力
    DiskPressure,
    /// `--auto` 检测到单仓体积超水位线
    MaxSize,
    /// 未触发修剪
    None,
}

/// 产物修剪结构化报告
#[derive(Debug, Clone, Serialize)]
pub struct TargetPruneReport {
    /// 实际作用的 `target/` 目录路径
    pub target_dir: String,
    /// 执行结果
    pub outcome: PruneOutcome,
    /// 触发原因
    pub trigger: PruneTrigger,
    /// 是否为预览模式
    pub dry_run: bool,
    /// 实际回收（或预览预计回收）的字节数
    pub reclaimed_bytes: u64,
    /// 移除（或预览预计移除）的过期 `incremental/` 会话数
    pub removed_incremental: usize,
    /// 移除（或预览预计移除）的 `.fingerprint/` 产物单元组数
    pub removed_units: usize,
    /// 修剪前 `target/` 总字节数（快路径跳过时为 0）
    pub target_size_before: u64,
    /// 修剪后 `target/` 总字节数（快路径跳过时为 0）
    pub target_size_after: u64,
    /// 所在卷可用字节数
    pub disk_available_bytes: Option<u64>,
    /// 所在卷总字节数
    pub disk_total_bytes: Option<u64>,
    /// 自适应低盘压阈值字节数：`min(50 GiB, total * 15%)`
    pub disk_pressure_threshold_bytes: Option<u64>,
    /// 输出语言代码（`zh` / `en`）
    pub lang: String,
}

/// 供 `doctor` 体检消费的只读健康快照
#[derive(Debug, Clone, Serialize)]
pub struct TargetHealthSnapshot {
    /// 实际 `target/` 路径
    pub target_dir: PathBuf,
    /// 目录是否存在
    pub exists: bool,
    /// `target/` 当前总字节数
    pub target_size_bytes: u64,
    /// 生效的容量水位线字节数
    pub max_size_bytes: u64,
    /// 所在卷空间信息
    pub disk: Option<DiskSpace>,
    /// 自适应低盘压阈值字节数
    pub disk_pressure_threshold_bytes: Option<u64>,
    /// 是否处于低盘压状态
    pub disk_under_pressure: bool,
    /// 是否超过单仓容量水位线
    pub exceeds_max_size: bool,
}

/// 计算自适应低盘压阈值：`min(50 GiB, total_bytes × 15%)`
pub fn disk_pressure_threshold(total_bytes: u64) -> u64 {
    let pct = total_bytes.saturating_mul(DEFAULT_DISK_FREE_PERCENT) / 100;
    pct.min(DEFAULT_DISK_FREE_CAP_BYTES)
}

/// 判断所在卷是否处于低盘压状态
pub fn is_disk_under_pressure(space: DiskSpace) -> bool {
    space.total_bytes > 0 && space.available_bytes < disk_pressure_threshold(space.total_bytes)
}

/// 解析容量字符串（如 `20G`、`20GiB`、`512M`、`1024`）为字节数
pub fn parse_size_bytes(input: &str) -> Option<u64> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let split_idx = trimmed
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(trimmed.len());
    let num: u64 = trimmed[..split_idx].parse().ok()?;
    let unit = trimmed[split_idx..].trim().to_ascii_lowercase();
    let mult: u64 = match unit.as_str() {
        "" | "b" => 1,
        "k" | "kb" | "kib" => 1024,
        "m" | "mb" | "mib" => 1024 * 1024,
        "g" | "gb" | "gib" => 1024 * 1024 * 1024,
        "t" | "tb" | "tib" => 1024 * 1024 * 1024 * 1024,
        _ => return None,
    };
    num.checked_mul(mult)
}

/// 推导当前仓库应修剪的 `target/` 目录（与 `worktree` 共享编译目录共用唯一推导）
pub fn resolve_target_dir(project_dir: &Path) -> PathBuf {
    shared_target_dir(project_dir).path
}

/// 执行只读健康扫描（供 `doctor` 体检判断体积与盘压告警）
pub fn inspect_target_health(project_dir: &Path) -> TargetHealthSnapshot {
    let target_dir = resolve_target_dir(project_dir);
    let max_size_bytes = resolve_max_size_bytes(None);
    let exists = target_dir.is_dir();
    let probe_path = if exists {
        target_dir.as_path()
    } else {
        project_dir
    };
    let disk = probe_system_disk_space(probe_path);
    let threshold = disk.map(|d| disk_pressure_threshold(d.total_bytes));
    let disk_under_pressure = disk.is_some_and(is_disk_under_pressure);
    let target_size_bytes = if exists { dir_size(&target_dir) } else { 0 };
    let exceeds_max_size = target_size_bytes > max_size_bytes;

    TargetHealthSnapshot {
        target_dir,
        exists,
        target_size_bytes,
        max_size_bytes,
        disk,
        disk_pressure_threshold_bytes: threshold,
        disk_under_pressure,
        exceeds_max_size,
    }
}

/// 对项目执行产物修剪（自动解析共享编译目录、语言、环境变量与系统磁盘空间）
pub fn prune_target(project_dir: &Path, opts: &TargetPruneOptions) -> Result<TargetPruneReport> {
    let target_dir = resolve_target_dir(project_dir);
    let lang = resolve_lang(project_dir, opts.lang);
    let disk = probe_system_disk_space(if target_dir.is_dir() {
        target_dir.as_path()
    } else {
        project_dir
    });
    let env_disabled = is_env_falsy("PENGJ_TARGET_PRUNE");
    let env_ci = is_env_truthy("CI");

    prune_target_with_context(
        &target_dir,
        opts,
        lang,
        SystemTime::now(),
        disk,
        env_disabled,
        env_ci,
    )
}

/// 可注入时间、磁盘空间与环境标志的核心修剪入口（便于离线确定性测试）
#[allow(clippy::too_many_arguments)]
pub fn prune_target_with_context(
    target_dir: &Path,
    opts: &TargetPruneOptions,
    lang: Lang,
    now: SystemTime,
    disk: Option<DiskSpace>,
    env_disabled: bool,
    env_ci: bool,
) -> Result<TargetPruneReport> {
    let threshold = disk.map(|d| disk_pressure_threshold(d.total_bytes));
    let base_report = |outcome: PruneOutcome, trigger: PruneTrigger| TargetPruneReport {
        target_dir: target_dir.display().to_string(),
        outcome,
        trigger,
        dry_run: opts.dry_run,
        reclaimed_bytes: 0,
        removed_incremental: 0,
        removed_units: 0,
        target_size_before: 0,
        target_size_after: 0,
        disk_available_bytes: disk.map(|d| d.available_bytes),
        disk_total_bytes: disk.map(|d| d.total_bytes),
        disk_pressure_threshold_bytes: threshold,
        lang: lang.as_str().to_string(),
    };

    if opts.auto {
        if env_disabled {
            return Ok(base_report(PruneOutcome::Disabled, PruneTrigger::None));
        }
        if env_ci {
            return Ok(base_report(PruneOutcome::CiSkipped, PruneTrigger::None));
        }
    }

    if !target_dir.is_dir() {
        return Ok(base_report(PruneOutcome::NoTarget, PruneTrigger::None));
    }

    let keep_days = resolve_keep_days(opts.keep_days);
    let inc_keep_days = opts
        .incremental_keep_days
        .unwrap_or(DEFAULT_INCREMENTAL_KEEP_DAYS);
    let max_size_bytes = resolve_max_size_bytes(opts.max_size_bytes);
    let cooldown_days = resolve_cooldown_days(opts.cooldown_days);
    let hot_protect_hours = resolve_hot_protect_hours(opts.hot_protect_hours);
    let inc_hot_protect_hours = opts
        .incremental_hot_protect_hours
        .unwrap_or(DEFAULT_INCREMENTAL_HOT_PROTECT_HOURS)
        .min(hot_protect_hours);
    let extra_dirs = resolve_extra_dirs(&opts.extra_dirs);

    let disk_under_pressure = disk.is_some_and(is_disk_under_pressure);

    // --auto 快路径：仅检查盘压与时间戳文件（不遍历整个 target/），毫秒级返回
    let trigger = if opts.auto {
        if disk_under_pressure {
            PruneTrigger::DiskPressure
        } else if is_cooldown_due(target_dir, now, cooldown_days) {
            PruneTrigger::Cooldown
        } else {
            return Ok(base_report(
                PruneOutcome::CooldownSkipped,
                PruneTrigger::None,
            ));
        }
    } else {
        PruneTrigger::Manual
    };

    // 非阻塞独占锁探测：遇并行 cargo / rust-analyzer 正在写入时立刻避让
    let _lock_guard = match try_acquire_cargo_lock(target_dir) {
        LockAcquire::Acquired(file) => Some(file),
        LockAcquire::Busy => {
            return Ok(base_report(PruneOutcome::LockBusy, trigger));
        }
        LockAcquire::Unavailable => None,
    };

    let target_size_before = dir_size(target_dir);
    let trigger =
        if opts.auto && trigger == PruneTrigger::Cooldown && target_size_before > max_size_bytes {
            PruneTrigger::MaxSize
        } else {
            trigger
        };

    let hot_cutoff = now
        .checked_sub(Duration::from_secs(hot_protect_hours.saturating_mul(3600)))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let inc_hot_cutoff = now
        .checked_sub(Duration::from_secs(
            inc_hot_protect_hours.saturating_mul(3600),
        ))
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let inc_cutoff = now
        .checked_sub(Duration::from_secs(inc_keep_days.saturating_mul(86_400)))
        .unwrap_or(SystemTime::UNIX_EPOCH)
        .min(inc_hot_cutoff);
    let unit_cutoff = now
        .checked_sub(Duration::from_secs(keep_days.saturating_mul(86_400)))
        .unwrap_or(SystemTime::UNIX_EPOCH)
        .min(hot_cutoff);
    // 极端低盘压（< 20 GiB）下最小热保护窗收窄至 1 小时，其余低盘压场景收窄至增量热保护窗（默认 2 小时）
    let emergency_hot_hours = if disk.is_some_and(|d| d.available_bytes < CRITICAL_DISK_FREE_BYTES)
    {
        DEFAULT_CRITICAL_HOT_PROTECT_HOURS.min(inc_hot_protect_hours)
    } else {
        inc_hot_protect_hours
    };
    let emergency_hot_cutoff = now
        .checked_sub(Duration::from_secs(
            emergency_hot_hours.saturating_mul(3600),
        ))
        .unwrap_or(SystemTime::UNIX_EPOCH);

    let profiles = discover_profile_dirs(target_dir);

    let mut reclaimed_bytes: u64 = 0;
    let mut removed_incremental: usize = 0;
    let mut removed_units: usize = 0;

    // 保留用于第 3 阶段（LRU 水位线/低盘压）淘汰的候选条目（常规窗口与盘压紧急降级窗口分层存放）
    let mut lru_incremental: Vec<IncrementalCandidate> = Vec::new();
    let mut emergency_incremental: Vec<IncrementalCandidate> = Vec::new();
    let mut lru_units: Vec<UnitCandidate> = Vec::new();
    let mut emergency_units: Vec<UnitCandidate> = Vec::new();

    for profile in &profiles {
        // 第 1 层：优先清理过期 incremental/ 会话（并按 crate 精修被取代的旧 s-* 会话）
        let inc_dir = profile.join("incremental");
        if inc_dir.is_dir()
            && let Ok(entries) = fs::read_dir(&inc_dir)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let mtime = latest_mtime_incremental(&path);
                if mtime < inc_cutoff {
                    let size = dir_size(&path);
                    if opts.dry_run || remove_path_best_effort(&path) {
                        reclaimed_bytes = reclaimed_bytes.saturating_add(size);
                        removed_incremental += 1;
                    }
                    continue;
                }

                // 同一 crate 目录内若存在多个 `s-*` 增量会话，保留最新 1 个，立即回收其余旧会话
                let mut pruned_session_bytes: u64 = 0;
                for (sess_paths, sess_size) in collect_superseded_incremental_sessions(&path) {
                    if opts.dry_run || remove_unit_paths(&sess_paths) {
                        reclaimed_bytes = reclaimed_bytes.saturating_add(sess_size);
                        pruned_session_bytes = pruned_session_bytes.saturating_add(sess_size);
                        removed_incremental += 1;
                    }
                }

                // 剩余目录若超过增量热保护窗（默认 2h），纳入第 3 层 LRU 候选池；
                // 介于紧急热窗（1h）与 2h 之间的目录纳入盘压紧急降级池
                if mtime < inc_hot_cutoff || mtime < emergency_hot_cutoff {
                    let remaining_size = if opts.dry_run {
                        dir_size(&path).saturating_sub(pruned_session_bytes)
                    } else {
                        dir_size(&path)
                    };
                    if remaining_size > 0 {
                        let cand = IncrementalCandidate {
                            path,
                            mtime,
                            size: remaining_size,
                        };
                        if mtime < inc_hot_cutoff {
                            lru_incremental.push(cand);
                        } else {
                            emergency_incremental.push(cand);
                        }
                    }
                }
            }
        }

        // 第 2 层：同时覆盖 Cargo 旧版 `.fingerprint/` 布局与新版 `build/<crate>/<hash>/` 布局
        let mut units = collect_fingerprint_units(profile);
        units.extend(collect_new_layout_build_units(profile));
        for unit in units {
            if unit.mtime >= hot_cutoff {
                if unit.mtime < emergency_hot_cutoff {
                    emergency_units.push(unit);
                }
                continue;
            }
            if unit.mtime < unit_cutoff {
                if opts.dry_run || remove_unit_paths(&unit.paths) {
                    reclaimed_bytes = reclaimed_bytes.saturating_add(unit.size);
                    removed_units += 1;
                }
            } else {
                lru_units.push(unit);
            }
        }
    }

    // 项目声明的额外可回收子目录（如 `debug/test-data`）：按增量保留期淘汰超期项，较旧项优先进入 LRU
    for rel_dir in &extra_dirs {
        let extra_root = target_dir.join(rel_dir);
        if !extra_root.is_dir() {
            continue;
        }
        if let Ok(entries) = fs::read_dir(&extra_root) {
            for entry in entries.flatten() {
                let path = entry.path();
                let mtime = if path.is_dir() {
                    latest_mtime_shallow(&path)
                } else {
                    entry
                        .metadata()
                        .and_then(|m| m.modified())
                        .unwrap_or(SystemTime::UNIX_EPOCH)
                };
                if mtime < inc_cutoff {
                    let size = dir_size(&path);
                    if opts.dry_run || remove_path_best_effort(&path) {
                        reclaimed_bytes = reclaimed_bytes.saturating_add(size);
                        removed_units += 1;
                    }
                } else if mtime < inc_hot_cutoff {
                    let size = dir_size(&path);
                    if size > 0 {
                        lru_incremental.push(IncrementalCandidate { path, mtime, size });
                    }
                } else if mtime < emergency_hot_cutoff {
                    let size = dir_size(&path);
                    if size > 0 {
                        emergency_incremental.push(IncrementalCandidate { path, mtime, size });
                    }
                }
            }
        }
    }

    // 第 3 层：若剩余体积仍超容量水位线或处于低盘压，按最久未用顺序淘汰非热窗口产物
    let mut current_size = target_size_before.saturating_sub(reclaimed_bytes);
    let need_lru_bytes = compute_lru_need_bytes(current_size, max_size_bytes, disk, threshold);
    if need_lru_bytes > 0 {
        let mut remaining_need = need_lru_bytes;

        lru_incremental.sort_by_key(|c| c.mtime);
        for cand in lru_incremental {
            if remaining_need == 0 {
                break;
            }
            if opts.dry_run || remove_path_best_effort(&cand.path) {
                reclaimed_bytes = reclaimed_bytes.saturating_add(cand.size);
                current_size = current_size.saturating_sub(cand.size);
                remaining_need = remaining_need.saturating_sub(cand.size);
                removed_incremental += 1;
            }
        }

        lru_units.sort_by_key(|u| u.mtime);
        for unit in lru_units {
            if remaining_need == 0 {
                break;
            }
            if opts.dry_run || remove_unit_paths(&unit.paths) {
                reclaimed_bytes = reclaimed_bytes.saturating_add(unit.size);
                current_size = current_size.saturating_sub(unit.size);
                remaining_need = remaining_need.saturating_sub(unit.size);
                removed_units += 1;
            }
        }

        // 第 3b 层（低盘压紧急降级）：仅在真实低盘压且常规 24h 热窗淘汰后仍未达标时，
        // 将热保护窗收窄至紧急窗口（1~2 小时），按最久未用顺序继续释放空间
        if disk_under_pressure && remaining_need > 0 {
            emergency_incremental.sort_by_key(|c| c.mtime);
            for cand in emergency_incremental {
                if remaining_need == 0 {
                    break;
                }
                if opts.dry_run || remove_path_best_effort(&cand.path) {
                    reclaimed_bytes = reclaimed_bytes.saturating_add(cand.size);
                    current_size = current_size.saturating_sub(cand.size);
                    remaining_need = remaining_need.saturating_sub(cand.size);
                    removed_incremental += 1;
                }
            }

            emergency_units.sort_by_key(|u| u.mtime);
            for unit in emergency_units {
                if remaining_need == 0 {
                    break;
                }
                if opts.dry_run || remove_unit_paths(&unit.paths) {
                    reclaimed_bytes = reclaimed_bytes.saturating_add(unit.size);
                    current_size = current_size.saturating_sub(unit.size);
                    remaining_need = remaining_need.saturating_sub(unit.size);
                    removed_units += 1;
                }
            }
        }
    }

    if !opts.dry_run {
        let _ = write_stamp_file(target_dir);
    }

    let outcome = if opts.dry_run {
        PruneOutcome::DryRun
    } else if reclaimed_bytes > 0 || removed_incremental > 0 || removed_units > 0 {
        PruneOutcome::Pruned
    } else {
        PruneOutcome::NothingToPrune
    };

    Ok(TargetPruneReport {
        target_dir: target_dir.display().to_string(),
        outcome,
        trigger,
        dry_run: opts.dry_run,
        reclaimed_bytes,
        removed_incremental,
        removed_units,
        target_size_before,
        target_size_after: current_size,
        disk_available_bytes: disk.map(|d| d.available_bytes),
        disk_total_bytes: disk.map(|d| d.total_bytes),
        disk_pressure_threshold_bytes: threshold,
        lang: lang.as_str().to_string(),
    })
}

/// 格式化人类可读的完整修剪报告（严格双语，`en` 模式零汉字）
pub fn format_prune_report(report: &TargetPruneReport, lang: Lang) -> String {
    let reclaimed = format_bytes(report.reclaimed_bytes);
    let before = format_bytes(report.target_size_before);
    let after = format_bytes(report.target_size_after);
    match lang {
        Lang::En => match report.outcome {
            PruneOutcome::Pruned => format!(
                "[target-prune] Reclaimed {reclaimed} ({before} -> {after}) in {} (removed {} incremental sessions, {} stale artifact units).",
                report.target_dir, report.removed_incremental, report.removed_units
            ),
            PruneOutcome::DryRun => format!(
                "[target-prune] Dry run in {}: would reclaim {reclaimed} ({before} -> {after}; {} incremental sessions, {} stale artifact units).",
                report.target_dir, report.removed_incremental, report.removed_units
            ),
            PruneOutcome::NoTarget => format!(
                "[target-prune] Target directory does not exist yet: {}",
                report.target_dir
            ),
            PruneOutcome::Disabled => {
                "[target-prune] Skipped (disabled via PENGJ_TARGET_PRUNE=0).".to_string()
            }
            PruneOutcome::CiSkipped => "[target-prune] Skipped in CI environment.".to_string(),
            PruneOutcome::CooldownSkipped => {
                "[target-prune] Skipped (within cooldown and disk space is healthy).".to_string()
            }
            PruneOutcome::LockBusy => format!(
                "[target-prune] Skipped because {} is locked by an active Cargo build or IDE.",
                report.target_dir
            ),
            PruneOutcome::NothingToPrune => format!(
                "[target-prune] No stale artifacts to prune in {} (current size: {before}).",
                report.target_dir
            ),
        },
        Lang::Zh => match report.outcome {
            PruneOutcome::Pruned => format!(
                "[target-prune] 已在 {} 回收 {reclaimed}（{before} -> {after}；清理 {} 个旧增量会话、{} 组陈旧产物单元）。",
                report.target_dir, report.removed_incremental, report.removed_units
            ),
            PruneOutcome::DryRun => format!(
                "[target-prune] 预览 {}：预计回收 {reclaimed}（{before} -> {after}；{} 个旧增量会话、{} 组陈旧产物单元）。",
                report.target_dir, report.removed_incremental, report.removed_units
            ),
            PruneOutcome::NoTarget => {
                format!("[target-prune] 目标目录尚不存在：{}", report.target_dir)
            }
            PruneOutcome::Disabled => {
                "[target-prune] 已跳过（PENGJ_TARGET_PRUNE=0 关闭了自动修剪）。".to_string()
            }
            PruneOutcome::CiSkipped => {
                "[target-prune] 已跳过（CI 环境不执行自动修剪）。".to_string()
            }
            PruneOutcome::CooldownSkipped => {
                "[target-prune] 已跳过（未满冷却周期且磁盘余量充足）。".to_string()
            }
            PruneOutcome::LockBusy => format!(
                "[target-prune] 已跳过（{} 正被其他 Cargo 构建或 IDE 持锁占用）。",
                report.target_dir
            ),
            PruneOutcome::NothingToPrune => format!(
                "[target-prune] {} 暂无可回收的陈旧产物（当前体积：{before}）。",
                report.target_dir
            ),
        },
    }
}

/// `--auto` 模式下的静默/单行摘要：仅在真正回收了空间时返回单行提示
pub fn format_prune_auto_line(report: &TargetPruneReport, lang: Lang) -> Option<String> {
    if report.outcome != PruneOutcome::Pruned || report.reclaimed_bytes == 0 {
        return None;
    }
    Some(format_prune_report(report, lang))
}

/// 格式化字节数为人类可读字符串（如 `3.4 GiB`、`512.0 MiB`）
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.1} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

struct IncrementalCandidate {
    path: PathBuf,
    mtime: SystemTime,
    size: u64,
}

struct UnitCandidate {
    paths: Vec<PathBuf>,
    mtime: SystemTime,
    size: u64,
}

enum LockAcquire {
    Acquired(File),
    Busy,
    Unavailable,
}

fn try_acquire_cargo_lock(target_dir: &Path) -> LockAcquire {
    let lock_path = target_dir.join(CARGO_LOCK_FILE);
    let Ok(file) = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
    else {
        return LockAcquire::Unavailable;
    };
    match file.try_lock() {
        Ok(()) => LockAcquire::Acquired(file),
        Err(std::fs::TryLockError::WouldBlock) => LockAcquire::Busy,
        Err(std::fs::TryLockError::Error(_)) => LockAcquire::Unavailable,
    }
}

fn is_cooldown_due(target_dir: &Path, now: SystemTime, cooldown_days: u64) -> bool {
    let stamp = target_dir.join(PRUNE_STAMP_FILE);
    let Ok(meta) = fs::metadata(&stamp) else {
        return true;
    };
    let Ok(modified) = meta.modified() else {
        return true;
    };
    let elapsed = now.duration_since(modified).unwrap_or(Duration::ZERO);
    elapsed >= Duration::from_secs(cooldown_days.saturating_mul(86_400))
}

fn write_stamp_file(target_dir: &Path) -> std::io::Result<()> {
    let stamp = target_dir.join(PRUNE_STAMP_FILE);
    fs::write(stamp, b"ok\n")
}

fn compute_lru_need_bytes(
    current_size: u64,
    max_size_bytes: u64,
    disk: Option<DiskSpace>,
    threshold: Option<u64>,
) -> u64 {
    let over_cap = current_size.saturating_sub(max_size_bytes);
    let disk_deficit = match (disk, threshold) {
        (Some(d), Some(th)) if d.total_bytes > 0 && d.available_bytes < th => {
            th.saturating_sub(d.available_bytes)
        }
        _ => 0,
    };
    over_cap.max(disk_deficit)
}

/// 发现 `target/` 下最多两层深度的 profile 目录（如 `debug/`、`release/`、`<triple>/debug/`）
fn discover_profile_dirs(target_dir: &Path) -> Vec<PathBuf> {
    let mut profiles = Vec::new();
    let Ok(level1) = fs::read_dir(target_dir) else {
        return profiles;
    };
    for entry in level1.flatten() {
        let p1 = entry.path();
        if !p1.is_dir() {
            continue;
        }
        if is_profile_dir(&p1) {
            profiles.push(p1);
            continue;
        }
        if let Ok(level2) = fs::read_dir(&p1) {
            for sub in level2.flatten() {
                let p2 = sub.path();
                if p2.is_dir() && is_profile_dir(&p2) {
                    profiles.push(p2);
                }
            }
        }
    }
    profiles
}

fn is_profile_dir(dir: &Path) -> bool {
    dir.join(".fingerprint").is_dir()
        || dir.join("incremental").is_dir()
        || dir.join("build").is_dir()
}

/// 收集 Cargo 新版 `build-dir` 布局下的编译单元：`<profile>/build/<crate>/<hex_hash>/{fingerprint,out}`。
/// 该布局下每个 `<hex_hash>` 目录天然封装了指纹与全部输出，可整目录原子淘汰且与旧版 `build/<crate>-<hash>/` 零重叠。
fn collect_new_layout_build_units(profile_dir: &Path) -> Vec<UnitCandidate> {
    let build_dir = profile_dir.join("build");
    let Ok(crate_entries) = fs::read_dir(&build_dir) else {
        return Vec::new();
    };
    let mut units = Vec::new();
    for crate_entry in crate_entries.flatten() {
        let crate_path = crate_entry.path();
        if !crate_path.is_dir() {
            continue;
        }
        let Ok(hash_entries) = fs::read_dir(&crate_path) else {
            continue;
        };
        for hash_entry in hash_entries.flatten() {
            let hash_path = hash_entry.path();
            if !hash_path.is_dir() {
                continue;
            }
            let Some(hash_name) = hash_path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_hex_unit_hash(hash_name) {
                continue;
            }
            let fp_dir = hash_path.join("fingerprint");
            let out_dir = hash_path.join("out");
            if !fp_dir.is_dir() && !out_dir.is_dir() {
                continue;
            }
            let mtime = if fp_dir.is_dir() {
                latest_mtime_shallow(&fp_dir)
            } else {
                latest_mtime_shallow(&hash_path)
            };
            let size = dir_size(&hash_path);
            units.push(UnitCandidate {
                paths: vec![hash_path],
                mtime,
                size,
            });
        }
    }
    units
}

fn is_hex_unit_hash(name: &str) -> bool {
    name.len() >= 8 && name.chars().all(|c| c.is_ascii_hexdigit())
}

/// 收集某个 profile 目录下的 `.fingerprint/<unit>` 单元及其关联的 `deps/`、`build/` 路径
fn collect_fingerprint_units(profile_dir: &Path) -> Vec<UnitCandidate> {
    let fp_dir = profile_dir.join(".fingerprint");
    let Ok(fp_entries) = fs::read_dir(&fp_dir) else {
        return Vec::new();
    };

    // 预扫描 deps/ 文件列表（文件名 + 路径 + 大小），避免每个 unit 重复 read_dir
    let deps_dir = profile_dir.join("deps");
    let mut deps_files: Vec<(String, PathBuf, u64)> = Vec::new();
    if let Ok(entries) = fs::read_dir(&deps_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                deps_files.push((name.to_string(), path, size));
            }
        }
    }

    let build_dir = profile_dir.join("build");
    let mut units = Vec::new();

    for entry in fp_entries.flatten() {
        let unit_fp_path = entry.path();
        if !unit_fp_path.is_dir() {
            continue;
        }
        let Some(unit_name) = unit_fp_path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let mtime = latest_mtime_shallow(&unit_fp_path);
        let mut paths = vec![unit_fp_path.clone()];
        let mut size = dir_size(&unit_fp_path);

        // 提取尾部 16 位十六进制哈希后缀（如 `serde-0123456789abcdef` -> `-0123456789abcdef`）
        if let Some(hash_suffix) = extract_unit_hash_suffix(unit_name) {
            for (fname, fpath, fsize) in &deps_files {
                if fname.contains(hash_suffix) {
                    paths.push(fpath.clone());
                    size = size.saturating_add(*fsize);
                }
            }
        }

        let unit_build_path = build_dir.join(unit_name);
        if unit_build_path.is_dir() {
            size = size.saturating_add(dir_size(&unit_build_path));
            paths.push(unit_build_path);
        }

        units.push(UnitCandidate { paths, mtime, size });
    }

    units
}

fn extract_unit_hash_suffix(unit_name: &str) -> Option<&str> {
    let idx = unit_name.rfind('-')?;
    let suffix = &unit_name[idx + 1..];
    if suffix.len() >= 8 && suffix.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(&unit_name[idx..])
    } else {
        None
    }
}

/// 收集单个 `incremental/<crate>-<hash>/` 目录内已被更新会话取代的旧 `s-*` 会话及其 `.lock` 文件。
/// 始终保留最新 1 个 `s-*` 会话目录，仅当存在 2 个及以上会话目录时返回待回收项。
fn collect_superseded_incremental_sessions(crate_dir: &Path) -> Vec<(Vec<PathBuf>, u64)> {
    let Ok(entries) = fs::read_dir(crate_dir) else {
        return Vec::new();
    };
    let mut sessions: Vec<(PathBuf, String, SystemTime)> = Vec::new();
    let mut lock_files: Vec<(String, PathBuf, u64)> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(String::from) else {
            continue;
        };
        if path.is_dir() && name.starts_with("s-") {
            let mtime = latest_mtime_shallow(&path);
            sessions.push((path, name, mtime));
        } else if path.is_file() && name.starts_with("s-") && name.ends_with(".lock") {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            lock_files.push((name, path, size));
        }
    }

    if sessions.len() <= 1 {
        return Vec::new();
    }

    // 按修改时间降序，索引 0 为最新会话，予以保留
    sessions.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| b.1.cmp(&a.1)));

    let mut superseded = Vec::new();
    for (sess_path, sess_name, _) in sessions.into_iter().skip(1) {
        let mut paths = vec![sess_path.clone()];
        let mut size = dir_size(&sess_path);
        let lock_prefix = sess_name.strip_suffix("-working").unwrap_or(&sess_name);
        let expected_lock = format!("{lock_prefix}.lock");
        for (lname, lpath, lsize) in &lock_files {
            if lname == &expected_lock {
                paths.push(lpath.clone());
                size = size.saturating_add(*lsize);
            }
        }
        superseded.push((paths, size));
    }
    superseded
}

/// 计算 `incremental/<crate>-<hash>/` 的活跃时间：
/// 若存在 `s-*` 会话子目录，取各会话子目录内部文件的最新修改时间；否则回退到浅层目录扫描。
fn latest_mtime_incremental(crate_dir: &Path) -> SystemTime {
    let mut latest_session: Option<SystemTime> = None;
    if let Ok(entries) = fs::read_dir(crate_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("s-"))
            {
                let m = latest_mtime_shallow(&p);
                latest_session = Some(match latest_session {
                    Some(prev) if prev >= m => prev,
                    _ => m,
                });
            }
        }
    }
    latest_session.unwrap_or_else(|| latest_mtime_shallow(crate_dir))
}

fn latest_mtime_shallow(dir: &Path) -> SystemTime {
    let mut latest: Option<SystemTime> = None;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
                latest = Some(match latest {
                    Some(prev) if prev >= modified => prev,
                    _ => modified,
                });
            }
        }
    }
    latest.unwrap_or_else(|| {
        fs::metadata(dir)
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH)
    })
}

fn dir_size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    let mut total: u64 = 0;
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            total = total.saturating_add(dir_size(&entry.path()));
        }
    }
    total
}

fn remove_path_best_effort(path: &Path) -> bool {
    if path.is_dir() {
        fs::remove_dir_all(path).is_ok()
    } else if path.exists() {
        fs::remove_file(path).is_ok()
    } else {
        false
    }
}

fn remove_unit_paths(paths: &[PathBuf]) -> bool {
    let mut any_removed = false;
    for path in paths {
        if remove_path_best_effort(path) {
            any_removed = true;
        }
    }
    any_removed
}

fn resolve_lang(project_dir: &Path, override_lang: Option<Lang>) -> Lang {
    if let Some(l) = override_lang {
        return l;
    }
    ProjectManifest::load(project_dir)
        .ok()
        .and_then(|m| {
            m.options
                .get("skill_lang")
                .and_then(|v| v.as_str())
                .map(String::from)
        })
        .and_then(|s| Lang::parse(&s))
        .unwrap_or(Lang::Zh)
}

fn resolve_keep_days(cli_val: Option<u64>) -> u64 {
    cli_val
        .or_else(|| {
            std::env::var("PENGJ_TARGET_KEEP_DAYS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
        })
        .unwrap_or(DEFAULT_KEEP_DAYS)
}

fn resolve_max_size_bytes(cli_val: Option<u64>) -> u64 {
    cli_val
        .or_else(|| {
            std::env::var("PENGJ_TARGET_MAX_GB")
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
                .and_then(|gb| gb.checked_mul(1024 * 1024 * 1024))
        })
        .unwrap_or(DEFAULT_MAX_SIZE_BYTES)
}

fn resolve_cooldown_days(cli_val: Option<u64>) -> u64 {
    cli_val
        .or_else(|| {
            std::env::var("PENGJ_TARGET_COOLDOWN_DAYS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
        })
        .unwrap_or(DEFAULT_COOLDOWN_DAYS)
}

fn resolve_hot_protect_hours(cli_val: Option<u64>) -> u64 {
    cli_val
        .or_else(|| {
            std::env::var("PENGJ_TARGET_HOT_HOURS")
                .ok()
                .and_then(|v| v.trim().parse().ok())
        })
        .unwrap_or(DEFAULT_HOT_PROTECT_HOURS)
}

fn resolve_extra_dirs(cli_vals: &[String]) -> Vec<PathBuf> {
    let mut raw: Vec<String> = cli_vals.to_vec();
    if let Ok(env_val) = std::env::var("PENGJ_TARGET_EXTRA_DIRS") {
        for part in env_val.split([',', ';']) {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                raw.push(trimmed.to_string());
            }
        }
    }
    let mut out = Vec::new();
    for item in raw {
        if let Some(clean) = sanitize_relative_subpath(&item)
            && !out.contains(&clean)
        {
            out.push(clean);
        }
    }
    out
}

/// 仅接受严格落在 `target/` 内部的相对子路径，拒绝绝对路径与 `..` 路径穿越
fn sanitize_relative_subpath(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return None;
    }
    let mut clean = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::Normal(seg) => clean.push(seg),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => return None,
        }
    }
    if clean.as_os_str().is_empty() {
        None
    } else {
        Some(clean)
    }
}

fn is_env_falsy(key: &str) -> bool {
    std::env::var(key).ok().is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        )
    })
}

fn is_env_truthy(key: &str) -> bool {
    std::env::var(key).ok().is_some_and(|v| {
        let s = v.trim().to_ascii_lowercase();
        !s.is_empty() && !matches!(s.as_str(), "0" | "false" | "off" | "no")
    })
}

/// 跨仓批量清扫（`target sweep`）汇总报告
#[derive(Debug, Clone, Serialize)]
pub struct TargetSweepReport {
    /// 传入的扫描根目录列表
    pub roots: Vec<String>,
    /// 实际发现并参与扫描的 `target/` 目录数量
    pub discovered: usize,
    /// 真正执行修剪并回收了空间的目录数
    pub pruned_count: usize,
    /// 被跳过（冷却/锁忙/无陈旧产物等）的目录数
    pub skipped_count: usize,
    /// 总回收（或预览预计回收）字节数
    pub total_reclaimed_bytes: u64,
    /// 总清理旧增量会话数
    pub total_removed_incremental: usize,
    /// 总清理陈旧产物单元组数
    pub total_removed_units: usize,
    /// 每个被扫描目录的独立修剪报告
    pub reports: Vec<TargetPruneReport>,
    /// 输出语言代码（`zh` / `en`）
    pub lang: String,
}

/// 直接对指定 Cargo `target/` 目录执行产物修剪（不依赖项目根或 git worktree 推导）
pub fn prune_target_dir(target_dir: &Path, opts: &TargetPruneOptions) -> Result<TargetPruneReport> {
    let lang = opts.lang.unwrap_or(Lang::Zh);
    let probe_path = if target_dir.is_dir() {
        target_dir
    } else {
        target_dir.parent().unwrap_or(target_dir)
    };
    let disk = probe_system_disk_space(probe_path);
    let env_disabled = is_env_falsy("PENGJ_TARGET_PRUNE");
    let env_ci = is_env_truthy("CI");

    prune_target_with_context(
        target_dir,
        opts,
        lang,
        SystemTime::now(),
        disk,
        env_disabled,
        env_ci,
    )
}

/// 判断目录是否具备 Cargo `target/` 目录特征（用于独立缓存目录如 `.dagu-verify/target/<repo>` 识别）
fn looks_like_cargo_target_dir(path: &Path) -> bool {
    if !path.is_dir() {
        return false;
    }
    if path.join("CACHEDIR.TAG").is_file() || path.join(".rustc_info.json").is_file() {
        return true;
    }
    for profile in ["debug", "release"] {
        let p = path.join(profile);
        if p.join(".fingerprint").is_dir()
            || p.join("build").is_dir()
            || p.join("incremental").is_dir()
        {
            return true;
        }
    }
    false
}

fn is_symlink_entry(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

fn push_unique_target(
    seen: &mut std::collections::BTreeSet<PathBuf>,
    out: &mut Vec<PathBuf>,
    candidate: PathBuf,
) {
    let key = fs::canonicalize(&candidate).unwrap_or_else(|_| candidate.clone());
    if seen.insert(key) {
        out.push(candidate);
    }
}

fn collect_dagu_target_root(
    dagu_target_root: &Path,
    follow_links: bool,
    seen: &mut std::collections::BTreeSet<PathBuf>,
    targets: &mut Vec<PathBuf>,
) {
    if !dagu_target_root.is_dir() || (!follow_links && is_symlink_entry(dagu_target_root)) {
        return;
    }
    if looks_like_cargo_target_dir(dagu_target_root) {
        push_unique_target(seen, targets, dagu_target_root.to_path_buf());
        return;
    }
    if let Ok(sub_entries) = fs::read_dir(dagu_target_root) {
        let mut sub_dirs: Vec<PathBuf> = sub_entries.flatten().map(|e| e.path()).collect();
        sub_dirs.sort();
        for sub in sub_dirs {
            if !follow_links && is_symlink_entry(&sub) {
                continue;
            }
            if sub.is_dir() {
                push_unique_target(seen, targets, sub);
            }
        }
    }
}

/// 从一个或多个根目录自动发现全部待清扫的 Cargo `target/` 目录：
/// 1. 若根目录本身就是 Cargo `target/`，直接收录；
/// 2. 若根目录本身是 `.dagu-verify` 或 `dagu-verify` 容器，直接深入其 `target/*` 收录；
/// 3. 扫描一级子目录：收录 `<repo>/target`、直接是 Cargo `target/` 的子目录（如 `~/dagu-verify/target/<repo>`）；
/// 4. 自动深入 `<root>/.dagu-verify/target/*` 与 `<root>/dagu-verify/target/*` 收录独立共享构建缓存；
/// 5. 默认跳过符号链接目录（除非 `follow_links == true`），避免跨盘重复扫描或误判卷盘压。
pub fn discover_sweep_targets(roots: &[PathBuf], follow_links: bool) -> Vec<PathBuf> {
    let mut seen = std::collections::BTreeSet::new();
    let mut targets = Vec::new();

    for root in roots {
        if !root.is_dir() {
            continue;
        }
        if looks_like_cargo_target_dir(root) {
            push_unique_target(&mut seen, &mut targets, root.clone());
            continue;
        }

        // 若直接传入 ~/dagu-verify 或 <ROOT>/.dagu-verify，直接深入其 target/* 子目录
        let root_name = root.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if root_name == ".dagu-verify" || root_name == "dagu-verify" {
            collect_dagu_target_root(&root.join("target"), follow_links, &mut seen, &mut targets);
            continue;
        }

        let Ok(entries) = fs::read_dir(root) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();

        for child in children {
            if !follow_links && is_symlink_entry(&child) {
                continue;
            }
            if !child.is_dir() {
                continue;
            }
            let name = child.file_name().and_then(|n| n.to_str()).unwrap_or("");

            // 识别 Dagu 独立缓存容器：.dagu-verify/target/* 或 dagu-verify/target/*
            if name == ".dagu-verify" || name == "dagu-verify" {
                collect_dagu_target_root(
                    &child.join("target"),
                    follow_links,
                    &mut seen,
                    &mut targets,
                );
                continue;
            }

            // 若直接传入的是类似 ~/dagu-verify/target 的集合目录，一级子目录本身即 Cargo target
            if looks_like_cargo_target_dir(&child) {
                push_unique_target(&mut seen, &mut targets, child);
                continue;
            }

            // 常规项目仓：<root>/<repo>/target
            let repo_target = child.join("target");
            if repo_target.is_dir() && (follow_links || !is_symlink_entry(&repo_target)) {
                push_unique_target(&mut seen, &mut targets, repo_target);
            }
        }
    }

    targets
}

/// 对多个根目录下的全部 Cargo `target/` 目录执行批量非阻塞修剪
pub fn sweep_targets(
    roots: &[PathBuf],
    follow_links: bool,
    opts: &TargetPruneOptions,
) -> Result<TargetSweepReport> {
    let lang = opts.lang.unwrap_or(Lang::Zh);
    let targets = discover_sweep_targets(roots, follow_links);
    let mut reports = Vec::with_capacity(targets.len());
    let mut pruned_count = 0usize;
    let mut skipped_count = 0usize;
    let mut total_reclaimed_bytes = 0u64;
    let mut total_removed_incremental = 0usize;
    let mut total_removed_units = 0usize;

    for target_dir in targets {
        let rep = prune_target_dir(&target_dir, opts)?;
        match rep.outcome {
            PruneOutcome::Pruned | PruneOutcome::DryRun if rep.reclaimed_bytes > 0 => {
                pruned_count += 1;
                total_reclaimed_bytes = total_reclaimed_bytes.saturating_add(rep.reclaimed_bytes);
                total_removed_incremental =
                    total_removed_incremental.saturating_add(rep.removed_incremental);
                total_removed_units = total_removed_units.saturating_add(rep.removed_units);
            }
            _ => {
                skipped_count += 1;
            }
        }
        reports.push(rep);
    }

    Ok(TargetSweepReport {
        roots: roots.iter().map(|r| r.display().to_string()).collect(),
        discovered: reports.len(),
        pruned_count,
        skipped_count,
        total_reclaimed_bytes,
        total_removed_incremental,
        total_removed_units,
        reports,
        lang: lang.as_str().to_string(),
    })
}

/// 格式化人类可读的跨仓清扫汇总报告（严格双语，`en` 模式零汉字）
pub fn format_sweep_report(report: &TargetSweepReport, lang: Lang) -> String {
    let reclaimed = format_bytes(report.total_reclaimed_bytes);
    let header = match lang {
        Lang::En => format!(
            "[target-sweep] Scanned {} target dirs: reclaimed {reclaimed} across {} dirs ({} incremental sessions, {} stale units; {} skipped).",
            report.discovered,
            report.pruned_count,
            report.total_removed_incremental,
            report.total_removed_units,
            report.skipped_count
        ),
        Lang::Zh => format!(
            "[target-sweep] 共扫描 {} 个 target 目录：在 {} 个目录累计回收 {reclaimed}（清理 {} 个旧增量会话、{} 组陈旧产物单元；跳过 {} 个）。",
            report.discovered,
            report.pruned_count,
            report.total_removed_incremental,
            report.total_removed_units,
            report.skipped_count
        ),
    };

    let mut lines = vec![header];
    for rep in &report.reports {
        if rep.reclaimed_bytes > 0 || rep.outcome == PruneOutcome::LockBusy {
            lines.push(format!("  - {}", format_prune_report(rep, lang)));
        }
    }
    lines.join("\n")
}

/// `--auto` 模式下的跨仓清扫单行摘要：仅在真正回收了空间时返回非空提示
pub fn format_sweep_auto_line(report: &TargetSweepReport, lang: Lang) -> Option<String> {
    if report.total_reclaimed_bytes == 0 {
        return None;
    }
    let reclaimed = format_bytes(report.total_reclaimed_bytes);
    Some(match lang {
        Lang::En => format!(
            "[target-sweep] Reclaimed {reclaimed} across {}/{} target dirs ({} incremental sessions, {} stale units).",
            report.pruned_count,
            report.discovered,
            report.total_removed_incremental,
            report.total_removed_units
        ),
        Lang::Zh => format!(
            "[target-sweep] 已在 {}/{} 个 target 目录累计回收 {reclaimed}（清理 {} 个旧增量会话、{} 组陈旧产物单元）。",
            report.pruned_count,
            report.discovered,
            report.total_removed_incremental,
            report.total_removed_units
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::FileTimes;

    const GIB: u64 = 1024 * 1024 * 1024;

    fn set_mtime(path: &Path, time: SystemTime) {
        let file = OpenOptions::new().write(true).open(path).unwrap();
        file.set_times(FileTimes::new().set_modified(time)).unwrap();
    }

    fn write_aged_file(path: &Path, bytes: &[u8], mtime: SystemTime) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
        set_mtime(path, mtime);
    }

    fn make_synthetic_target(name: &str, now: SystemTime) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("pengj-target-prune-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let debug = root.join("debug");

        let old_20d = now - Duration::from_secs(20 * 86_400);
        let old_5d = now - Duration::from_secs(5 * 86_400);
        let recent_1h = now - Duration::from_secs(3600);

        // 1. 过期 incremental（5 天前 > 默认 3 天）
        write_aged_file(
            &debug.join("incremental/old_crate-1111/s-old.bin"),
            &vec![b'a'; 2048],
            old_5d,
        );
        // 2. 近期 incremental（1 小时前 < 24h 热保护）
        write_aged_file(
            &debug.join("incremental/hot_crate-2222/s-hot.bin"),
            &vec![b'b'; 1024],
            recent_1h,
        );
        // 3. 过期依赖单元（20 天前 > 默认 14 天）
        write_aged_file(
            &debug.join(".fingerprint/old_dep-0123456789abcdef/lib-old_dep"),
            &vec![b'c'; 256],
            old_20d,
        );
        write_aged_file(
            &debug.join("deps/libold_dep-0123456789abcdef.rlib"),
            &vec![b'd'; 4096],
            old_20d,
        );
        write_aged_file(
            &debug.join("build/old_dep-0123456789abcdef/out"),
            &vec![b'e'; 512],
            old_20d,
        );
        // 4. 较新但非热窗口依赖单元（5 天前，用于测试 LRU）
        write_aged_file(
            &debug.join(".fingerprint/mid_dep-aaaa1111bbbb2222/lib-mid_dep"),
            &vec![b'f'; 256],
            old_5d,
        );
        write_aged_file(
            &debug.join("deps/libmid_dep-aaaa1111bbbb2222.rlib"),
            &vec![b'g'; 8192],
            old_5d,
        );
        // 5. 热窗口依赖单元（1 小时前，绝不可误删）
        write_aged_file(
            &debug.join(".fingerprint/hot_dep-fedcba9876543210/lib-hot_dep"),
            &vec![b'h'; 256],
            recent_1h,
        );
        write_aged_file(
            &debug.join("deps/libhot_dep-fedcba9876543210.rlib"),
            &vec![b'i'; 4096],
            recent_1h,
        );

        root
    }

    #[test]
    fn adaptive_disk_pressure_handles_large_and_small_volumes() {
        // 1 TB 大盘 -> 封顶 50 GiB
        assert_eq!(disk_pressure_threshold(1024 * GIB), 50 * GIB);
        // 100 GiB 小盘 / WSL2 -> 15 GiB
        assert_eq!(disk_pressure_threshold(100 * GIB), 15 * GIB);
        // 20 GiB 临时虚拟机 -> 3 GiB
        assert_eq!(disk_pressure_threshold(20 * GIB), 3 * GIB);

        assert!(is_disk_under_pressure(DiskSpace {
            available_bytes: 10 * GIB,
            total_bytes: 100 * GIB,
        }));
        assert!(!is_disk_under_pressure(DiskSpace {
            available_bytes: 20 * GIB,
            total_bytes: 100 * GIB,
        }));
    }

    #[test]
    fn parse_size_bytes_supports_common_units() {
        assert_eq!(parse_size_bytes("20G"), Some(20 * GIB));
        assert_eq!(parse_size_bytes("20gib"), Some(20 * GIB));
        assert_eq!(parse_size_bytes("512M"), Some(512 * 1024 * 1024));
        assert_eq!(parse_size_bytes("4096"), Some(4096));
        assert_eq!(parse_size_bytes("bad"), None);
    }

    #[test]
    fn dry_run_and_tiered_prune_preserve_recent_deps() {
        let now = SystemTime::now();
        let target = make_synthetic_target("tiered", now);
        let healthy_disk = Some(DiskSpace {
            available_bytes: 200 * GIB,
            total_bytes: 500 * GIB,
        });

        // 先测 dry-run：统计待回收，但不删除磁盘文件
        let dry = prune_target_with_context(
            &target,
            &TargetPruneOptions {
                dry_run: true,
                ..Default::default()
            },
            Lang::En,
            now,
            healthy_disk,
            false,
            false,
        )
        .unwrap();
        assert_eq!(dry.outcome, PruneOutcome::DryRun);
        assert_eq!(dry.removed_incremental, 1);
        assert_eq!(dry.removed_units, 1);
        assert!(dry.reclaimed_bytes >= 2048 + 4096);
        assert!(
            target
                .join("debug/deps/libold_dep-0123456789abcdef.rlib")
                .exists()
        );
        let en_msg = format_prune_report(&dry, Lang::En);
        assert!(!crate::i18n_audit::contains_han(&en_msg));

        // 再测真实修剪：清旧增量与 20 天旧单元，保留 5 天与 1 小时依赖
        let real = prune_target_with_context(
            &target,
            &TargetPruneOptions::default(),
            Lang::Zh,
            now,
            healthy_disk,
            false,
            false,
        )
        .unwrap();
        assert_eq!(real.outcome, PruneOutcome::Pruned);
        assert!(!target.join("debug/incremental/old_crate-1111").exists());
        assert!(target.join("debug/incremental/hot_crate-2222").exists());
        assert!(
            !target
                .join("debug/deps/libold_dep-0123456789abcdef.rlib")
                .exists()
        );
        assert!(!target.join("debug/build/old_dep-0123456789abcdef").exists());
        assert!(
            target
                .join("debug/deps/libmid_dep-aaaa1111bbbb2222.rlib")
                .exists()
        );
        assert!(
            target
                .join("debug/deps/libhot_dep-fedcba9876543210.rlib")
                .exists()
        );
        assert!(target.join(PRUNE_STAMP_FILE).exists());

        let _ = fs::remove_dir_all(&target);
    }

    #[test]
    fn lru_evicts_mid_aged_units_but_protects_hot_window() {
        let now = SystemTime::now();
        let target = make_synthetic_target("lru", now);
        let healthy_disk = Some(DiskSpace {
            available_bytes: 200 * GIB,
            total_bytes: 500 * GIB,
        });

        // 设极小 max_size_bytes = 1024：应连同 5 天前的 mid_dep 一起按 LRU 淘汰，
        // 但 1 小时前的 hot_dep 与 hot_crate 仍受 24h 热窗硬保护
        let rep = prune_target_with_context(
            &target,
            &TargetPruneOptions {
                max_size_bytes: Some(1024),
                ..Default::default()
            },
            Lang::Zh,
            now,
            healthy_disk,
            false,
            false,
        )
        .unwrap();
        assert_eq!(rep.outcome, PruneOutcome::Pruned);
        assert!(
            !target
                .join("debug/deps/libmid_dep-aaaa1111bbbb2222.rlib")
                .exists()
        );
        assert!(
            target
                .join("debug/deps/libhot_dep-fedcba9876543210.rlib")
                .exists()
        );
        assert!(target.join("debug/incremental/hot_crate-2222").exists());

        let _ = fs::remove_dir_all(&target);
    }

    #[test]
    fn auto_mode_respects_cooldown_disk_pressure_and_lock_busy() {
        let now = SystemTime::now();
        let target = make_synthetic_target("auto", now);
        write_stamp_file(&target).unwrap();

        let healthy_disk = Some(DiskSpace {
            available_bytes: 200 * GIB,
            total_bytes: 500 * GIB,
        });
        let low_disk = Some(DiskSpace {
            available_bytes: 5 * GIB,
            total_bytes: 100 * GIB,
        });

        // 1. 刚修剪过且盘空间充足 -> 冷却跳过
        let skip = prune_target_with_context(
            &target,
            &TargetPruneOptions {
                auto: true,
                ..Default::default()
            },
            Lang::Zh,
            now,
            healthy_disk,
            false,
            false,
        )
        .unwrap();
        assert_eq!(skip.outcome, PruneOutcome::CooldownSkipped);

        // 2. 低盘压但 .cargo-lock 被占用 -> 非阻塞跳过
        let lock_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(target.join(CARGO_LOCK_FILE))
            .unwrap();
        lock_file.try_lock().unwrap();

        let busy = prune_target_with_context(
            &target,
            &TargetPruneOptions {
                auto: true,
                ..Default::default()
            },
            Lang::Zh,
            now,
            low_disk,
            false,
            false,
        )
        .unwrap();
        assert_eq!(busy.outcome, PruneOutcome::LockBusy);
        drop(lock_file);

        // 3. 释放锁后低盘压立即触发修剪
        let triggered = prune_target_with_context(
            &target,
            &TargetPruneOptions {
                auto: true,
                ..Default::default()
            },
            Lang::Zh,
            now,
            low_disk,
            false,
            false,
        )
        .unwrap();
        assert_eq!(triggered.outcome, PruneOutcome::Pruned);
        assert_eq!(triggered.trigger, PruneTrigger::DiskPressure);

        let _ = fs::remove_dir_all(&target);
    }

    #[test]
    fn prunes_superseded_incremental_sessions_within_hot_window() {
        let now = SystemTime::now();
        let root = std::env::temp_dir().join(format!(
            "pengj-target-prune-sessions-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let crate_inc = root.join("debug/incremental/my_crate-abcd1234");
        let t_old = now - Duration::from_secs(1800); // 30 分钟前
        let t_new = now - Duration::from_secs(60); // 1 分钟前

        write_aged_file(
            &crate_inc.join("s-1111-aaaa/dep-graph.bin"),
            &vec![b'x'; 4096],
            t_old,
        );
        write_aged_file(&crate_inc.join("s-1111-aaaa.lock"), b"", t_old);
        write_aged_file(
            &crate_inc.join("s-2222-bbbb-working/dep-graph.bin"),
            &vec![b'y'; 2048],
            t_new,
        );
        write_aged_file(&crate_inc.join("s-2222-bbbb.lock"), b"", t_new);

        let healthy_disk = Some(DiskSpace {
            available_bytes: 200 * GIB,
            total_bytes: 500 * GIB,
        });
        let rep = prune_target_with_context(
            &root,
            &TargetPruneOptions::default(),
            Lang::Zh,
            now,
            healthy_disk,
            false,
            false,
        )
        .unwrap();

        assert_eq!(rep.outcome, PruneOutcome::Pruned);
        assert_eq!(rep.removed_incremental, 1);
        assert!(!crate_inc.join("s-1111-aaaa").exists());
        assert!(!crate_inc.join("s-1111-aaaa.lock").exists());
        assert!(crate_inc.join("s-2222-bbbb-working").exists());
        assert!(crate_inc.join("s-2222-bbbb.lock").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn lru_evicts_incremental_older_than_2h_while_protecting_deps_24h() {
        let now = SystemTime::now();
        let root =
            std::env::temp_dir().join(format!("pengj-target-prune-inc-lru-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let debug = root.join("debug");
        let t_4h = now - Duration::from_secs(4 * 3600);
        let t_1h = now - Duration::from_secs(3600);

        // 4 小时前的 incremental（> 2h 增量热保护，超水位线时应被 LRU 淘汰）
        write_aged_file(
            &debug.join("incremental/stale_4h-1111/s-aaa/data.bin"),
            &vec![b'a'; 8192],
            t_4h,
        );
        // 1 小时前的 incremental（< 2h 增量热保护，应保留）
        write_aged_file(
            &debug.join("incremental/hot_1h-2222/s-bbb/data.bin"),
            &vec![b'b'; 2048],
            t_1h,
        );
        // 4 小时前的依赖单元（< 24h 依赖热保护，绝不可误删）
        write_aged_file(
            &debug.join(".fingerprint/dep_4h-0123456789abcdef/lib-dep_4h"),
            &vec![b'c'; 256],
            t_4h,
        );
        write_aged_file(
            &debug.join("deps/libdep_4h-0123456789abcdef.rlib"),
            &vec![b'd'; 4096],
            t_4h,
        );

        let healthy_disk = Some(DiskSpace {
            available_bytes: 200 * GIB,
            total_bytes: 500 * GIB,
        });
        let rep = prune_target_with_context(
            &root,
            &TargetPruneOptions {
                max_size_bytes: Some(1024),
                ..Default::default()
            },
            Lang::Zh,
            now,
            healthy_disk,
            false,
            false,
        )
        .unwrap();

        assert_eq!(rep.outcome, PruneOutcome::Pruned);
        assert!(!debug.join("incremental/stale_4h-1111").exists());
        assert!(debug.join("incremental/hot_1h-2222").exists());
        assert!(debug.join("deps/libdep_4h-0123456789abcdef.rlib").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn prunes_new_cargo_build_dir_layout_by_age_and_emergency_disk_pressure() {
        let now = SystemTime::now();
        let root = std::env::temp_dir().join(format!(
            "pengj-target-prune-new-layout-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let build = root.join("debug/build");

        let t_20d = now - Duration::from_secs(20 * 86_400);
        let t_6h = now - Duration::from_secs(6 * 3600);
        let t_30m = now - Duration::from_secs(1800);

        // 1. 20 天前的旧单元 -> 第 2 层按龄淘汰
        write_aged_file(
            &build.join("unbound-app/0000111122223333/fingerprint/invoked.timestamp"),
            b"old",
            t_20d,
        );
        write_aged_file(
            &build.join("unbound-app/0000111122223333/out/libunbound_app.rlib"),
            &vec![b'a'; 4096],
            t_20d,
        );
        // 2. 6 小时前的单元（< 24h 热窗，但 > 1h 极端盘压紧急热窗）
        write_aged_file(
            &build.join("unbound-app/aaaa1111bbbb2222/fingerprint/invoked.timestamp"),
            b"mid",
            t_6h,
        );
        write_aged_file(
            &build.join("unbound-app/aaaa1111bbbb2222/out/libunbound_app.rlib"),
            &vec![b'b'; 8192],
            t_6h,
        );
        // 3. 30 分钟前的最新活跃单元 -> 极端低盘压下仍受 1h 最小热窗保护
        write_aged_file(
            &build.join("unbound-app/fedcba9876543210/fingerprint/invoked.timestamp"),
            b"hot",
            t_30m,
        );
        write_aged_file(
            &build.join("unbound-app/fedcba9876543210/out/libunbound_app.rlib"),
            &vec![b'c'; 2048],
            t_30m,
        );

        let critical_disk = Some(DiskSpace {
            available_bytes: 10 * GIB,
            total_bytes: 500 * GIB,
        });
        let rep = prune_target_with_context(
            &root,
            &TargetPruneOptions {
                max_size_bytes: Some(4096),
                ..Default::default()
            },
            Lang::Zh,
            now,
            critical_disk,
            false,
            false,
        )
        .unwrap();

        assert_eq!(rep.outcome, PruneOutcome::Pruned);
        assert!(!build.join("unbound-app/0000111122223333").exists());
        assert!(!build.join("unbound-app/aaaa1111bbbb2222").exists());
        assert!(build.join("unbound-app/fedcba9876543210").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn prunes_declared_extra_dirs_and_rejects_path_traversal() {
        assert!(sanitize_relative_subpath("../outside").is_none());
        assert!(sanitize_relative_subpath("/abs/path").is_none());
        assert_eq!(
            sanitize_relative_subpath("debug/test-data"),
            Some(PathBuf::from("debug/test-data"))
        );

        let now = SystemTime::now();
        let root = std::env::temp_dir().join(format!(
            "pengj-target-prune-extra-dirs-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let test_data = root.join("debug/test-data");
        let t_5d = now - Duration::from_secs(5 * 86_400);
        let t_30m = now - Duration::from_secs(1800);

        write_aged_file(
            &test_data.join("pid-1001/blob.bin"),
            &vec![b'x'; 4096],
            t_5d,
        );
        write_aged_file(
            &test_data.join("pid-2002/blob.bin"),
            &vec![b'y'; 2048],
            t_30m,
        );

        let healthy_disk = Some(DiskSpace {
            available_bytes: 200 * GIB,
            total_bytes: 500 * GIB,
        });
        let rep = prune_target_with_context(
            &root,
            &TargetPruneOptions {
                extra_dirs: vec!["debug/test-data".to_string(), "../escape".to_string()],
                ..Default::default()
            },
            Lang::Zh,
            now,
            healthy_disk,
            false,
            false,
        )
        .unwrap();

        assert_eq!(rep.outcome, PruneOutcome::Pruned);
        assert!(!test_data.join("pid-1001").exists());
        assert!(test_data.join("pid-2002").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn discover_and_sweep_covers_repos_and_dagu_verify_targets() {
        let root = std::env::temp_dir().join(format!(
            "pengj-sweep-test-{}",
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let repo_target = root.join("alpha").join("target");
        let dagu_target = root.join(".dagu-verify").join("target").join("beta");
        let old = SystemTime::now() - Duration::from_secs(20 * 86_400);

        write_aged_file(
            &repo_target.join("debug/incremental/alpha-1/s-old/a.bin"),
            &vec![b'a'; 4096],
            old,
        );
        write_aged_file(
            &dagu_target.join("debug/build/beta/0123456789abcdef/out/b.bin"),
            &vec![b'b'; 8192],
            old,
        );
        write_aged_file(
            &dagu_target.join("debug/build/beta/0123456789abcdef/fingerprint/f"),
            b"fp",
            old,
        );

        let discovered = discover_sweep_targets(std::slice::from_ref(&root), false);
        assert_eq!(
            discovered.len(),
            2,
            "应同时发现常规仓库 target 与 .dagu-verify/target/*: {discovered:?}"
        );

        let report = sweep_targets(
            std::slice::from_ref(&root),
            false,
            &TargetPruneOptions {
                dry_run: true,
                lang: Some(Lang::En),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(report.discovered, 2);
        assert_eq!(report.pruned_count, 2);
        assert!(report.total_reclaimed_bytes >= 4096 + 8192);

        let en_text = format_sweep_report(&report, Lang::En);
        assert!(
            !en_text
                .chars()
                .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)),
            "英文汇总不应包含汉字: {en_text}"
        );
        let zh_text = format_sweep_report(&report, Lang::Zh);
        assert!(zh_text.contains("共扫描 2 个 target 目录"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn discover_sweep_targets_handles_direct_dagu_verify_root() {
        let base = std::env::temp_dir().join(format!(
            "pengj-sweep-direct-dagu-{}",
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dagu_root = base.join("dagu-verify");
        let alpha = dagu_root.join("target").join("alpha");
        let beta = dagu_root.join("target").join("beta");
        let old = SystemTime::now() - Duration::from_secs(20 * 86_400);

        write_aged_file(
            &alpha.join("debug/incremental/alpha-1/s-old/a.bin"),
            &vec![b'a'; 1024],
            old,
        );
        write_aged_file(
            &beta.join("debug/incremental/beta-1/s-old/b.bin"),
            &vec![b'b'; 1024],
            old,
        );

        let discovered = discover_sweep_targets(std::slice::from_ref(&dagu_root), false);
        assert_eq!(
            discovered.len(),
            2,
            "直接传入 dagu-verify 根目录应发现其 target/* 下全部仓库缓存: {discovered:?}"
        );

        let _ = fs::remove_dir_all(&base);
    }
}
