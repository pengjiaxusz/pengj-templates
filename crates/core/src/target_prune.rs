use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Serialize;

use crate::error::Result;
use crate::i18n_audit::Lang;
use crate::manifest::ProjectManifest;
use crate::setup::{DiskSpace, probe_system_disk_space};
use crate::worktree::shared_target_dir;

pub const DEFAULT_KEEP_DAYS: u64 = 14;
pub const DEFAULT_INCREMENTAL_KEEP_DAYS: u64 = 3;
pub const DEFAULT_COOLDOWN_DAYS: u64 = 1;
pub const CRITICAL_DISK_FREE_BYTES: u64 = 20 * 1024 * 1024 * 1024;
pub const DEFAULT_CRITICAL_HOT_PROTECT_HOURS: u64 = 1;
pub const DEFAULT_MAX_SIZE_BYTES: u64 = 20 * 1024 * 1024 * 1024;
pub const DEFAULT_HOT_PROTECT_HOURS: u64 = 24;
pub const DEFAULT_INCREMENTAL_HOT_PROTECT_HOURS: u64 = 2;
pub const DEFAULT_DISK_FREE_CAP_BYTES: u64 = 50 * 1024 * 1024 * 1024;
pub const DEFAULT_DISK_FREE_PERCENT: u64 = 15;

pub const PRUNE_STAMP_FILE: &str = ".pengj-target-prune.stamp";
pub const CARGO_LOCK_FILE: &str = ".cargo-lock";

#[derive(Debug, Clone, Default)]
pub struct TargetPruneOptions {
    pub auto: bool,
    pub dry_run: bool,
    pub keep_days: Option<u64>,
    pub incremental_keep_days: Option<u64>,
    pub max_size_bytes: Option<u64>,
    pub cooldown_days: Option<u64>,
    pub hot_protect_hours: Option<u64>,
    pub incremental_hot_protect_hours: Option<u64>,
    pub extra_dirs: Vec<String>,
    pub lang: Option<Lang>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PruneOutcome {
    Pruned,
    DryRun,
    NoTarget,
    Disabled,
    CiSkipped,
    CooldownSkipped,
    LockBusy,
    NothingToPrune,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PruneTrigger {
    Manual,
    Cooldown,
    DiskPressure,
    MaxSize,
    None,
}

#[derive(Debug, Clone, Serialize)]
pub struct TargetPruneReport {
    pub target_dir: String,
    pub outcome: PruneOutcome,
    pub trigger: PruneTrigger,
    pub dry_run: bool,
    pub reclaimed_bytes: u64,
    pub removed_incremental: usize,
    pub removed_units: usize,
    pub target_size_before: u64,
    pub target_size_after: u64,
    pub disk_available_bytes: Option<u64>,
    pub disk_total_bytes: Option<u64>,
    pub disk_pressure_threshold_bytes: Option<u64>,
    pub lang: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TargetHealthSnapshot {
    pub target_dir: PathBuf,
    pub exists: bool,
    pub target_size_bytes: u64,
    pub max_size_bytes: u64,
    pub disk: Option<DiskSpace>,
    pub disk_pressure_threshold_bytes: Option<u64>,
    pub disk_under_pressure: bool,
    pub exceeds_max_size: bool,
}

pub fn disk_pressure_threshold(total_bytes: u64) -> u64 {
    let pct = total_bytes.saturating_mul(DEFAULT_DISK_FREE_PERCENT) / 100;
    pct.min(DEFAULT_DISK_FREE_CAP_BYTES)
}

pub fn is_disk_under_pressure(space: DiskSpace) -> bool {
    space.total_bytes > 0 && space.available_bytes < disk_pressure_threshold(space.total_bytes)
}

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

pub fn resolve_target_dir(project_dir: &Path) -> PathBuf {
    shared_target_dir(project_dir).path
}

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

    let mut lru_incremental: Vec<IncrementalCandidate> = Vec::new();
    let mut emergency_incremental: Vec<IncrementalCandidate> = Vec::new();
    let mut lru_units: Vec<UnitCandidate> = Vec::new();
    let mut emergency_units: Vec<UnitCandidate> = Vec::new();

    for profile in &profiles {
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

                let mut pruned_session_bytes: u64 = 0;
                for (sess_paths, sess_size) in collect_superseded_incremental_sessions(&path) {
                    if opts.dry_run || remove_unit_paths(&sess_paths) {
                        reclaimed_bytes = reclaimed_bytes.saturating_add(sess_size);
                        pruned_session_bytes = pruned_session_bytes.saturating_add(sess_size);
                        removed_incremental += 1;
                    }
                }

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

pub fn format_prune_auto_line(report: &TargetPruneReport, lang: Lang) -> Option<String> {
    if report.outcome != PruneOutcome::Pruned || report.reclaimed_bytes == 0 {
        return None;
    }
    Some(format_prune_report(report, lang))
}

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

fn collect_fingerprint_units(profile_dir: &Path) -> Vec<UnitCandidate> {
    let fp_dir = profile_dir.join(".fingerprint");
    let Ok(fp_entries) = fs::read_dir(&fp_dir) else {
        return Vec::new();
    };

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
        .map(|m| Lang::from_repo_lang(Some(m.repo_lang())))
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

#[derive(Debug, Clone, Serialize)]
pub struct TargetSweepReport {
    pub roots: Vec<String>,
    pub discovered: usize,
    pub pruned_count: usize,
    pub skipped_count: usize,
    pub total_reclaimed_bytes: u64,
    pub total_removed_incremental: usize,
    pub total_removed_units: usize,
    pub reports: Vec<TargetPruneReport>,
    pub lang: String,
}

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

            if name == ".dagu-verify" || name == "dagu-verify" {
                collect_dagu_target_root(
                    &child.join("target"),
                    follow_links,
                    &mut seen,
                    &mut targets,
                );
                continue;
            }

            if looks_like_cargo_target_dir(&child) {
                push_unique_target(&mut seen, &mut targets, child);
                continue;
            }

            let repo_target = child.join("target");
            if repo_target.is_dir() && (follow_links || !is_symlink_entry(&repo_target)) {
                push_unique_target(&mut seen, &mut targets, repo_target);
            }
        }
    }

    targets
}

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

        write_aged_file(
            &debug.join("incremental/old_crate-1111/s-old.bin"),
            &vec![b'a'; 2048],
            old_5d,
        );
        write_aged_file(
            &debug.join("incremental/hot_crate-2222/s-hot.bin"),
            &vec![b'b'; 1024],
            recent_1h,
        );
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
        assert_eq!(disk_pressure_threshold(1024 * GIB), 50 * GIB);
        assert_eq!(disk_pressure_threshold(100 * GIB), 15 * GIB);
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
        let t_old = now - Duration::from_secs(1800);
        let t_new = now - Duration::from_secs(60);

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

        write_aged_file(
            &debug.join("incremental/stale_4h-1111/s-aaa/data.bin"),
            &vec![b'a'; 8192],
            t_4h,
        );
        write_aged_file(
            &debug.join("incremental/hot_1h-2222/s-bbb/data.bin"),
            &vec![b'b'; 2048],
            t_1h,
        );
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
