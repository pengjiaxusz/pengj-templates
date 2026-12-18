//! `self update`：把装在机器上的这个工具本身换成新版本。
//!
//! 与 `update` 的分工是刻意分成两层的：
//!
//! - `self update` 换的是**生产工具**：安装根（`%LOCALAPPDATA%\pengj-templates`
//!   或 `$XDG_DATA_HOME/pengj-templates`）下的 `bin/pengj-templates-cli` 与
//!   `templates/`。两者必须同版本一起换 —— engine 是运行时读模板的，只换可执
//!   行文件会得到「新程序 + 旧模板」的错配。
//! - `update` 换的是**被生产物**：已纳管项目里的受管产物。工具升级后项目不会
//!   自动跟进，要同步得自己跑 `update`（命令结束时会提醒这一句）。
//!
//! 两条通道：
//!
//! - 默认走 GitHub Releases：先校验目标 Release 的 `assets` 列表真实包含当前平台
//!   压缩包与 `SHA256SUMS.txt`（避免发版编译中途误报更新或 404），再将版本比较、
//!   SHA-256 校验、归档安全解压、可执行文件与 `templates/` 同版本原子切换、
//!   失败自动回滚与旧备份清理统一委托给公共自更新引擎 `unbound-updater-core`。
//! - `--from-source` 走本机构建：`cargo build --release` 后同样通过
//!   `unbound-updater-core` 的 `BinaryWithAssets` 布局原子切换安装。
//!
//! 平台细节：
//!
//! - PATH 上可能同时躺着好几份副本（scoop 的 `.cargo/bin`、`~/.cargo/bin`、
//!   安装目录），排在前面的会抢占。装完顺手把它们一起刷成新版本，否则会出现
//!   「升了，但敲命令还是旧的」。

use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context, anyhow, bail};
use unbound_updater_core::{
    ArchiveExtractor, CHECKSUM_MANIFEST_NAME, InstallLayout, MemoryArchiveExtractor,
    MemoryReleaseSource, PlatformTarget, ReleaseMetadata, ReleaseSource, SemVer,
    SystemArchiveExtractor, UpdateConfig, UpdateError, UpdateReport, UpdateResult, UpdaterEngine,
    VersionPolicy, normalize_tag,
};

use crate::update::{self, Version};

const REPO: &str = "pengjiaxusz/pengj-templates";
/// 便携包里的顶层目录名（release.yml 打包时固定这一层）。
const BUNDLE_DIR: &str = "pengj-templates";
#[cfg(windows)]
const EXE_NAME: &str = "pengj-templates-cli.exe";
#[cfg(not(windows))]
const EXE_NAME: &str = "pengj-templates-cli";

/// 查版本用的超时：和被动检查保持一致，失败得快一点。
const VERSION_TIMEOUT: Duration = Duration::from_secs(8);
/// 下载超时：便携包十几 MB，弱网也得给够。
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

pub struct Options {
    /// 从当前工作区源码构建后安装，而不是下载发布包。
    pub from_source: bool,
    /// 指定版本（回滚用）；缺省取最新发布版。
    pub version: Option<String>,
    /// 同版本也重装、允许降级。
    pub force: bool,
    /// 只打印计划，不落盘。
    pub dry_run: bool,
    /// 不刷新 PATH 上的其它副本。
    pub no_path_refresh: bool,
    /// `--from-source` 的工作区根（缺省从当前目录向上找）。
    pub workspace: Option<PathBuf>,
    /// 查版本的联网超时（秒）。
    pub timeout: Option<u64>,
}

/// 安装布局：`<root>/bin/<exe>` + `<root>/templates`，与两个安装脚本一致。
struct Layout {
    root: PathBuf,
    exe: PathBuf,
    templates: PathBuf,
}

impl Layout {
    fn resolve() -> anyhow::Result<Self> {
        let root = install_root()?;
        Ok(Self::at(root))
    }

    fn at(root: PathBuf) -> Self {
        Self {
            exe: root.join("bin").join(EXE_NAME),
            templates: root.join("templates"),
            root,
        }
    }

    fn to_install_layout(&self) -> InstallLayout {
        InstallLayout::BinaryWithAssets {
            install_root: self.root.clone(),
            binary_rel_path: PathBuf::from("bin").join(EXE_NAME),
            binary_name: String::from(EXE_NAME),
            assets_dir_name: String::from("templates"),
            bundle_subdir: Some(String::from(BUNDLE_DIR)),
        }
    }
}

/// 安装根：与 engine 找模板用的是同一个位置，测试与 CI 可用 `PENGJ_INSTALL_ROOT` 改指。
fn install_root() -> anyhow::Result<PathBuf> {
    if let Some(dir) = env::var_os("PENGJ_INSTALL_ROOT") {
        return Ok(PathBuf::from(dir));
    }
    pengj_core::platform_data_dir().ok_or_else(|| {
        anyhow!(
            "无法推导安装根目录（缺少 LOCALAPPDATA / XDG_DATA_HOME），可用 PENGJ_INSTALL_ROOT 指定"
        )
    })
}

pub fn run(options: &Options) -> anyhow::Result<()> {
    let layout = Layout::resolve()?;
    let current = SemVer::parse(update::CURRENT_VERSION)
        .map_err(|_| anyhow!("内置版本号无法解析: {}", update::CURRENT_VERSION))?;
    if options.from_source {
        return from_source(&layout, options);
    }
    from_release(&layout, &current, options)
}

// ---------------------------------------------------------------------------
// 通道一：GitHub Releases（委托给 unbound-updater-core）
// ---------------------------------------------------------------------------

/// 基于 `update::agent` 的发布源实现，保留代理环境变量与 `PENGJ_UPDATE_API` 兼容，
/// 并缓存单次命令内的发布列表（含真实 `assets`），避免重复占用 GitHub API 配额。
struct UreqReleaseSource {
    version_timeout: Duration,
    download_timeout: Duration,
    cached_releases: Mutex<Option<Vec<ReleaseMetadata>>>,
}

impl UreqReleaseSource {
    fn new(version_timeout: Duration, download_timeout: Duration) -> Self {
        Self {
            version_timeout,
            download_timeout,
            cached_releases: Mutex::new(None),
        }
    }
}

impl ReleaseSource for UreqReleaseSource {
    fn list_releases(&self, _repo: &str) -> UpdateResult<Vec<ReleaseMetadata>> {
        if let Some(cached) = self
            .cached_releases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
        {
            return Ok(cached.clone());
        }
        let releases =
            update::fetch_releases(self.version_timeout).map_err(UpdateError::Transport)?;
        *self
            .cached_releases
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(releases.clone());
        Ok(releases)
    }

    fn fetch_release_by_tag(&self, repo: &str, raw_tag: &str) -> UpdateResult<ReleaseMetadata> {
        let (normalized, ver) = normalize_tag(raw_tag)?;
        if let Ok(releases) = self.list_releases(repo)
            && let Some(found) = releases
                .into_iter()
                .find(|release| release.tag == normalized || release.version == ver)
        {
            return Ok(found);
        }
        match update::fetch_release_by_tag(&normalized, self.version_timeout)
            .map_err(UpdateError::Transport)?
        {
            Some(found) => Ok(found),
            None => Err(UpdateError::ReleaseNotFound(format!(
                "未找到发布版本 {normalized}"
            ))),
        }
    }

    fn download_bytes(&self, url: &str) -> UpdateResult<Vec<u8>> {
        let agent = update::agent(self.download_timeout);
        let response = agent
            .get(url)
            .call()
            .map_err(|err| UpdateError::Transport(format!("下载失败: {err}")))?;
        let mut bytes = Vec::new();
        response
            .into_reader()
            .read_to_end(&mut bytes)
            .map_err(|err| UpdateError::Transport(format!("读取下载内容失败: {err}")))?;
        if bytes.is_empty() {
            return Err(UpdateError::Transport(String::from(
                "下载到的文件是空的，请稍后重试",
            )));
        }
        Ok(bytes)
    }
}

/// 确认目标发布在 `assets` 列表中真实包含当前平台压缩包与 `SHA256SUMS.txt`。
fn ensure_required_assets(
    release: &ReleaseMetadata,
    required_assets: &[&str],
) -> anyhow::Result<()> {
    let missing: Vec<&str> = required_assets
        .iter()
        .copied()
        .filter(|asset| !release.has_asset(asset))
        .collect();
    if !missing.is_empty() {
        bail!(
            "版本 {} 缺少当前平台必需发布资产：{}（发版编译可能尚未完成，请稍后重试）",
            release.tag,
            missing.join("、")
        );
    }
    Ok(())
}

fn from_release(layout: &Layout, current: &SemVer, options: &Options) -> anyhow::Result<()> {
    let platform = current_platform()?;
    let required = update::required_assets_for(&platform);
    let asset = required[0].as_str();
    let required_assets = [required[0].as_str(), required[1].as_str()];

    let timeout = Duration::from_secs(options.timeout.unwrap_or(VERSION_TIMEOUT.as_secs()).max(1));
    let source = UreqReleaseSource::new(timeout, DOWNLOAD_TIMEOUT);
    let target_release = match &options.version {
        Some(raw) => {
            let parsed = SemVer::parse(raw).map_err(|_| anyhow!("无法解析版本号: {raw}"))?;
            let release = source
                .fetch_release_by_tag(REPO, &parsed.to_tag())
                .map_err(format_update_error)
                .with_context(|| format!("查询指定版本 {raw} 失败"))?;
            ensure_required_assets(&release, &required_assets)?;
            release
        }
        None => {
            let Some(release) = source
                .fetch_latest_ready_release(REPO, &VersionPolicy::stable(), &required_assets)
                .context("查询最新版本失败（网络或代理？也可用 --version 指定）")?
            else {
                println!("当前版本: {current}");
                println!(
                    "已是最新（暂无当前平台已就绪的发布版本，发版编译可能正在进行，请稍后重试）。"
                );
                return Ok(());
            };
            release
        }
    };
    let target = target_release.version.clone();

    println!("当前版本: {current}");
    println!("目标版本: {target}");

    if target == *current && !options.force {
        println!("已是最新，无需升级（--force 可强制重装同一版本）。");
        return Ok(());
    }
    if target < *current && !options.force {
        println!("目标版本低于当前版本，默认不降级（确实要回滚请加 --force）。");
        return Ok(());
    }

    let url = target_release.asset_url(asset);

    println!("安装根: {}", layout.root.display());
    println!("下载: {url}");

    let report = execute_release_update(
        source,
        SystemArchiveExtractor,
        layout,
        current,
        &target,
        asset,
        options,
    )?;

    if report.dry_run {
        println!(
            "[dry-run] 将替换 {} 与 {}",
            layout.exe.display(),
            layout.templates.display()
        );
        return Ok(());
    }

    if let Some(sha256) = &report.sha256 {
        println!("SHA-256 校验通过: {sha256}");
    }
    println!("安装 CLI: {}", layout.exe.display());
    println!("安装模板: {}", layout.templates.display());
    if options.no_path_refresh {
        println!("跳过 PATH 副本刷新（--no-path-refresh）");
    } else {
        refresh_path_copies(layout);
    }

    verify(layout, Some(&target))?;
    record_installed_semver(&target);
    closing_hint();
    Ok(())
}

/// 委托 `unbound_updater_core::UpdaterEngine` 执行资产预检、校验、解压与 `bin/<exe>` + `templates/` 原子切换。
fn execute_release_update<S: ReleaseSource, E: ArchiveExtractor>(
    source: S,
    extractor: E,
    layout: &Layout,
    current: &SemVer,
    target: &SemVer,
    asset: &str,
    options: &Options,
) -> anyhow::Result<UpdateReport> {
    let release = source
        .fetch_release_by_tag(REPO, &target.to_tag())
        .map_err(format_update_error)?;
    ensure_required_assets(&release, &[asset, CHECKSUM_MANIFEST_NAME])?;

    let mut config = UpdateConfig::new(
        REPO,
        current.to_version_string(),
        asset.to_string(),
        layout.to_install_layout(),
    );
    config.target_version = Some(target.to_tag());
    config.policy = VersionPolicy::stable().with_force(options.force);
    config.dry_run = options.dry_run;
    config.verify_checksum = true;
    config.cleanup_old_files = true;

    UpdaterEngine::new(source, extractor)
        .update(&config)
        .map_err(format_update_error)
}

fn current_platform() -> anyhow::Result<PlatformTarget> {
    PlatformTarget::current()
        .map_err(|_| anyhow!("暂不支持当前操作系统或架构，请用 tools/install 脚本手工安装"))
}

fn format_update_error(err: UpdateError) -> anyhow::Error {
    match err {
        UpdateError::MissingArtifact(name) if name == EXE_NAME => {
            anyhow!("便携包里没有 {EXE_NAME}，包可能损坏")
        }
        UpdateError::MissingArtifact(name) if name == "templates" => {
            anyhow!("便携包里没有 templates/，拒绝装半套（engine 运行时依赖它）")
        }
        UpdateError::MissingChecksum(asset) => {
            anyhow!("校验清单 SHA256SUMS.txt 缺少 {asset} 的校验条目")
        }
        UpdateError::ChecksumMismatch {
            asset,
            expected,
            actual,
        } => anyhow!("便携包 {asset} 的 SHA-256 校验失败：期望 {expected}，实际 {actual}"),
        UpdateError::UnsafePath(path) => anyhow!("便携包含不安全路径，已拒绝解压: {path}"),
        UpdateError::InstallFailed {
            message,
            rolled_back: true,
        } => anyhow!("原子切换失败，已自动回滚至原版本: {message}"),
        UpdateError::InstallFailed {
            message,
            rolled_back: false,
        } => anyhow!("原子切换失败且回滚不完整: {message}"),
        other => anyhow!("{other}"),
    }
}

// ---------------------------------------------------------------------------
// 通道二：本机构建
// ---------------------------------------------------------------------------

/// 将本机构建产物与工作区 `templates/` 装载至 `UpdaterEngine` 暂存目录的本地解压器。
struct LocalSourceExtractor {
    built_exe: PathBuf,
    templates_dir: PathBuf,
}

impl ArchiveExtractor for LocalSourceExtractor {
    fn extract(&self, _archive_path: &Path, dest_dir: &Path) -> UpdateResult<()> {
        fs::create_dir_all(dest_dir)?;
        fs::copy(&self.built_exe, dest_dir.join(EXE_NAME))?;
        copy_dir(&self.templates_dir, &dest_dir.join("templates"))?;
        Ok(())
    }
}

fn from_source(layout: &Layout, options: &Options) -> anyhow::Result<()> {
    let workspace = match &options.workspace {
        Some(dir) => dir.clone(),
        None => find_workspace().ok_or_else(|| {
            anyhow!(
                "没找到工作区根（含 crates/cli 的 Cargo.toml），请在仓库内运行或用 --workspace 指定"
            )
        })?,
    };
    let templates = workspace.join("templates");
    if !templates.is_dir() {
        bail!(
            "{} 不存在：--from-source 需要工作区自带模板树",
            templates.display()
        );
    }

    println!("工作区: {}", workspace.display());
    println!("编译: cargo build --release -p pengj-templates-cli");
    if options.dry_run {
        println!("[dry-run] 将安装构建产物到 {}", layout.exe.display());
        return Ok(());
    }

    let built = build(&workspace)?;
    println!("构建产物: {}", built.display());

    let release = ReleaseMetadata::github(REPO, "v999.0.0", false)
        .map_err(|err| anyhow!("构造本地安装元数据失败: {err}"))?;
    let source = MemoryReleaseSource::new()
        .with_release(release.clone())
        .with_asset(release.asset_url("local-source.bundle"), Vec::new());
    let extractor = LocalSourceExtractor {
        built_exe: built,
        templates_dir: templates,
    };
    let mut config = UpdateConfig::new(
        REPO,
        "0.0.0",
        "local-source.bundle",
        layout.to_install_layout(),
    );
    config.target_version = Some(release.tag);
    config.verify_checksum = false;
    config.cleanup_old_files = true;

    UpdaterEngine::new(source, extractor)
        .update(&config)
        .map_err(format_update_error)?;

    println!("安装 CLI: {}", layout.exe.display());
    println!("安装模板: {}", layout.templates.display());
    if options.no_path_refresh {
        println!("跳过 PATH 副本刷新（--no-path-refresh）");
    } else {
        refresh_path_copies(layout);
    }

    // 本机构建的版本号来自 Cargo.toml，可能和已发布版本相同而内容不同，
    // 所以这里以实际装上的为准，不拿 current 作比较。
    match probe_version(&layout.exe) {
        Some(version) => {
            println!("验证: 已安装 {version}（本机构建）");
            record_installed_semver(&version);
        }
        None => eprintln!("警告: 装好后无法读出 --version，请手工确认"),
    }
    closing_hint();
    Ok(())
}

fn build(workspace: &Path) -> anyhow::Result<PathBuf> {
    let output = Command::new("cargo")
        .args([
            "build",
            "--release",
            "-p",
            "pengj-templates-cli",
            "--message-format=json-render-diagnostics",
        ])
        .current_dir(workspace)
        .stdout(Stdio::piped())
        // 编译进度照常打到终端，别让人对着黑屏等两分钟
        .stderr(Stdio::inherit())
        .output()
        .context("无法启动 cargo（未安装或不在 PATH）")?;

    if !output.status.success() {
        bail!(
            "cargo build 失败（退出码 {:?}），先修掉编译错误再升级",
            output.status.code()
        );
    }
    if let Some(path) = artifact_from_messages(&output.stdout) {
        return Ok(path);
    }
    // 兜底：cargo 的 JSON 格式变过，拿不到就按默认布局猜
    let fallback = workspace.join("target").join("release").join(EXE_NAME);
    if fallback.is_file() {
        return Ok(fallback);
    }
    bail!("找不到构建产物：cargo 输出里没有可执行文件路径");
}

/// 从 `cargo build --message-format=json` 的流里捞出 bin 的绝对路径。
///
/// 比猜 `target/release` 稳：`CARGO_TARGET_DIR`、`--target` 一改，猜的路径就落空。
fn artifact_from_messages(stdout: &[u8]) -> Option<PathBuf> {
    let text = String::from_utf8_lossy(stdout);
    let mut found = None;
    for line in text.lines() {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if value.get("reason").and_then(|reason| reason.as_str()) != Some("compiler-artifact") {
            continue;
        }
        if value["target"]["name"].as_str() != Some("pengj-templates-cli") {
            continue;
        }
        if let Some(path) = value.get("executable").and_then(|path| path.as_str()) {
            found = Some(PathBuf::from(path));
        }
    }
    found
}

fn find_workspace() -> Option<PathBuf> {
    let mut starts = Vec::new();
    if let Ok(cwd) = env::current_dir() {
        starts.push(cwd);
    }
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
    {
        starts.push(dir.to_path_buf());
    }
    for start in starts {
        for dir in start.ancestors() {
            if dir.join("crates").join("cli").join("Cargo.toml").is_file() {
                return Some(dir.to_path_buf());
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// 落盘与 PATH 副本刷新
// ---------------------------------------------------------------------------

/// 递归复制模板目录树至暂存目录（跳过符号链接以防安装目录指向外部敏感路径）。
fn copy_dir(source: &Path, dest: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            copy_dir(&from, &to)?;
        } else if file_type.is_symlink() {
            continue;
        } else {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// 委托 `unbound-updater-core` 的 `SingleBinary` 布局原子替换单个可执行文件副本并清理旧备份。
fn install_binary(source: &Path, dest: &Path) -> anyhow::Result<()> {
    let parent = dest
        .parent()
        .ok_or_else(|| anyhow!("目标路径没有父目录: {}", dest.display()))?;
    let name = dest
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(EXE_NAME)
        .to_string();
    let payload = fs::read(source).with_context(|| format!("读取 {} 失败", source.display()))?;

    let release = ReleaseMetadata::github(REPO, "v999.0.0", false)
        .map_err(|err| anyhow!("构造副本刷新元数据失败: {err}"))?;
    let release_source = MemoryReleaseSource::new()
        .with_release(release.clone())
        .with_asset(release.asset_url(&name), payload);
    let mut config = UpdateConfig::new(
        REPO,
        "0.0.0",
        name.clone(),
        InstallLayout::SingleBinary {
            install_dir: parent.to_path_buf(),
            binary_name: name,
            bundle_subdir: None,
            raw_binary_asset: true,
        },
    );
    config.target_version = Some(release.tag);
    config.verify_checksum = false;
    config.cleanup_old_files = true;

    UpdaterEngine::new(release_source, MemoryArchiveExtractor::new())
        .update(&config)
        .map_err(|err| anyhow!("替换 {} 失败: {err}", dest.display()))?;
    Ok(())
}

/// 把 PATH 上的其它副本一起换成新版本。
///
/// 不刷新的话，排在前面的旧副本会一直抢占命令名 —— 升级像是没生效。
fn refresh_path_copies(layout: &Layout) {
    let mut refreshed = 0usize;
    let mut failed = 0usize;
    for copy in path_copies() {
        if same_file(&copy, &layout.exe) {
            continue;
        }
        match install_binary(&layout.exe, &copy) {
            Ok(()) => {
                println!("刷新副本: {}", copy.display());
                refreshed += 1;
            }
            Err(error) => {
                eprintln!("警告: 副本 {} 刷新失败: {error}", copy.display());
                failed += 1;
            }
        }
    }
    if refreshed == 0 && failed == 0 {
        println!("PATH 上没有其它副本需要刷新");
    }
}

fn path_copies() -> Vec<PathBuf> {
    let Some(path) = env::var_os("PATH") else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = Vec::new();
    for dir in env::split_paths(&path) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(EXE_NAME);
        let Ok(meta) = fs::symlink_metadata(&candidate) else {
            continue;
        };
        // Unix 一键装常是软链，指向的就是安装根那一份；换成实体文件会把链路弄断
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        // `target/debug`、`target/release` 是编译产物，不是安装副本：覆盖它会让
        // cargo 的增量判断与实际内容对不上，下一次构建还以为是最新的
        if is_build_artifact(&candidate) {
            continue;
        }
        if out.iter().any(|known| same_file(known, &candidate)) {
            continue;
        }
        out.push(candidate);
    }
    out
}

/// 路径是否落在 `<...>/target/{debug,release}/` 里（含 `target/<triple>/release/`）。
fn is_build_artifact(path: &Path) -> bool {
    let mut current = path.parent();
    let mut saw_profile = false;
    for _ in 0..3 {
        let Some(dir) = current else {
            return false;
        };
        match dir.file_name().and_then(|name| name.to_str()) {
            Some("debug") | Some("release") => saw_profile = true,
            Some("target") => return saw_profile,
            _ => {}
        }
        current = dir.parent();
    }
    false
}

fn same_file(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(a), Ok(b)) => a == b,
        _ => left == right,
    }
}

// ---------------------------------------------------------------------------
// 收尾
// ---------------------------------------------------------------------------

fn verify(layout: &Layout, expected: Option<&SemVer>) -> anyhow::Result<()> {
    let probed = probe_version(&layout.exe);
    match (&probed, expected) {
        (Some(version), Some(expected)) => {
            println!("验证: 已安装 {version}");
            if version != expected {
                eprintln!(
                    "警告: 装上的版本是 {version}，目标是 {expected}；检查 PATH 上的旧副本是否还在抢占"
                );
            }
        }
        (Some(version), None) => println!("验证: 已安装 {version}"),
        (None, _) => eprintln!("警告: 无法从 {} 读出 --version", layout.exe.display()),
    }
    Ok(())
}

fn probe_version(exe: &Path) -> Option<SemVer> {
    let output = Command::new(exe).arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    SemVer::parse(text.split_whitespace().last()?).ok()
}

fn record_installed_semver(version: &SemVer) {
    if let Some(parsed) = Version::parse(&version.to_version_string()) {
        update::record_installed(&parsed);
    }
}

fn closing_hint() {
    println!(
        "提示: 工具升级不会改动已纳管项目的受管产物，需要跟进时在项目里跑 `pengj-templates-cli update --dir .`"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::update::ASSET_PREFIX;
    use std::time::{SystemTime, UNIX_EPOCH};
    use unbound_updater_core::{ChecksumVerifier, ReleaseAsset, sanitize_relative_path};

    struct TestDir(PathBuf);

    impl TestDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0);
            let path = env::temp_dir().join(format!("{prefix}-{}-{nanos}", std::process::id()));
            fs::create_dir_all(&path).expect("创建测试临时目录");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn semver(raw: &str) -> SemVer {
        SemVer::parse(raw).unwrap_or_else(|err| panic!("无法解析版本号 {raw}: {err}"))
    }

    fn release_with_assets(tag: &str, asset_names: &[&str]) -> ReleaseMetadata {
        let mut release = ReleaseMetadata::github(REPO, tag, false).expect("构造发布");
        for name in asset_names {
            let url = release.asset_url(name);
            release = release.with_asset(ReleaseAsset::new(*name, url, 128));
        }
        release
    }

    fn default_options() -> Options {
        Options {
            from_source: false,
            version: None,
            force: false,
            dry_run: false,
            no_path_refresh: true,
            workspace: None,
            timeout: None,
        }
    }

    #[test]
    fn 布局固定在安装根的_bin_与_templates() {
        let layout = Layout::at(PathBuf::from("/tmp/pengj"));
        assert_eq!(layout.exe, Path::new("/tmp/pengj/bin").join(EXE_NAME));
        assert_eq!(layout.templates, Path::new("/tmp/pengj/templates"));
    }

    #[test]
    fn 便携包名带系统与架构且扩展名按平台() {
        let target = PlatformTarget {
            os: "linux",
            arch: "arm64",
            archive_ext: "tar.gz",
            binary_ext: "",
        };
        assert_eq!(
            target.asset_name(ASSET_PREFIX),
            "pengj-templates-cli-linux-arm64.tar.gz"
        );
    }

    #[test]
    fn 拒绝解包出界的路径() {
        assert_eq!(
            sanitize_relative_path(Path::new("pengj-templates/a.txt")),
            Some(PathBuf::from("pengj-templates/a.txt"))
        );
        assert_eq!(
            sanitize_relative_path(Path::new("./a.txt")),
            Some(PathBuf::from("a.txt"))
        );
        assert_eq!(sanitize_relative_path(Path::new("../evil.txt")), None);
        assert_eq!(sanitize_relative_path(Path::new("/etc/passwd")), None);
        assert_eq!(sanitize_relative_path(Path::new("")), None);
    }

    #[test]
    fn 校验_sha256_并原子切换可执行文件与模板目录() {
        let dir = TestDir::new("pengj-self-update-ok");
        let layout = Layout::at(dir.path().to_path_buf());
        fs::create_dir_all(layout.root.join("bin")).expect("创建 bin 目录");
        fs::create_dir_all(&layout.templates).expect("创建旧 templates 目录");
        fs::write(&layout.exe, b"old-cli-0.96.0").expect("写旧 CLI");
        fs::write(layout.templates.join("layer.toml"), b"old-template").expect("写旧模板");
        fs::write(
            layout.root.join("bin").join(format!("{EXE_NAME}.old-1")),
            b"stale",
        )
        .expect("写残留备份");

        let asset = "pengj-templates-cli-linux-x86_64.tar.gz";
        let payload = b"fake-bundle-v0.98.0".to_vec();
        let hash = ChecksumVerifier::compute_hex(&payload);
        let sums = format!("{hash}  {asset}\n");
        let release = release_with_assets("v0.98.0", &[asset, CHECKSUM_MANIFEST_NAME]);
        let source = MemoryReleaseSource::new()
            .with_release(release.clone())
            .with_asset(release.asset_url(CHECKSUM_MANIFEST_NAME), sums.into_bytes())
            .with_asset(release.asset_url(asset), payload);
        let extractor = MemoryArchiveExtractor::new()
            .with_file(format!("{BUNDLE_DIR}/{EXE_NAME}"), b"new-cli-0.98.0")
            .with_file(
                format!("{BUNDLE_DIR}/templates/layer.toml"),
                b"new-template",
            );

        let report = execute_release_update(
            source,
            extractor,
            &layout,
            &semver("0.96.0"),
            &semver("0.98.0"),
            asset,
            &default_options(),
        )
        .expect("原子切换应成功");

        assert_eq!(report.sha256.as_deref(), Some(hash.as_str()));
        assert_eq!(fs::read(&layout.exe).expect("读新 CLI"), b"new-cli-0.98.0");
        assert_eq!(
            fs::read(layout.templates.join("layer.toml")).expect("读新模板"),
            b"new-template"
        );
        assert!(
            !layout
                .root
                .join("bin")
                .join(format!("{EXE_NAME}.old-1"))
                .exists()
        );
    }

    #[test]
    fn 校验和失败时拒绝安装并保留原有文件() {
        let dir = TestDir::new("pengj-self-update-bad-sha");
        let layout = Layout::at(dir.path().to_path_buf());
        fs::create_dir_all(layout.root.join("bin")).expect("创建 bin 目录");
        fs::create_dir_all(&layout.templates).expect("创建旧 templates 目录");
        fs::write(&layout.exe, b"intact-cli").expect("写旧 CLI");
        fs::write(layout.templates.join("layer.toml"), b"intact-tpl").expect("写旧模板");

        let asset = "pengj-templates-cli-linux-x86_64.tar.gz";
        let sums = format!(
            "{}  {asset}\n",
            "0000000000000000000000000000000000000000000000000000000000000000"
        );
        let release = release_with_assets("v0.98.0", &[asset, CHECKSUM_MANIFEST_NAME]);
        let source = MemoryReleaseSource::new()
            .with_release(release.clone())
            .with_asset(release.asset_url(CHECKSUM_MANIFEST_NAME), sums.into_bytes())
            .with_asset(release.asset_url(asset), b"tampered".to_vec());

        let err = execute_release_update(
            source,
            MemoryArchiveExtractor::new(),
            &layout,
            &semver("0.96.0"),
            &semver("0.98.0"),
            asset,
            &default_options(),
        )
        .expect_err("篡改包必须被拒绝");

        assert!(
            err.to_string().contains("SHA-256 校验失败"),
            "实际错误: {err}"
        );
        assert_eq!(fs::read(&layout.exe).expect("旧 CLI 完整"), b"intact-cli");
        assert_eq!(
            fs::read(layout.templates.join("layer.toml")).expect("旧模板完整"),
            b"intact-tpl"
        );
    }

    #[test]
    fn 缺失模板目录时拒绝装半套并保留旧版() {
        let dir = TestDir::new("pengj-self-update-no-tpl");
        let layout = Layout::at(dir.path().to_path_buf());
        fs::create_dir_all(layout.root.join("bin")).expect("创建 bin 目录");
        fs::create_dir_all(&layout.templates).expect("创建旧 templates 目录");
        fs::write(&layout.exe, b"old-cli").expect("写旧 CLI");
        fs::write(layout.templates.join("layer.toml"), b"old-tpl").expect("写旧模板");

        let asset = "pengj-templates-cli-linux-x86_64.tar.gz";
        let payload = b"half-bundle".to_vec();
        let hash = ChecksumVerifier::compute_hex(&payload);
        let sums = format!("{hash}  {asset}\n");
        let release = release_with_assets("v0.98.0", &[asset, CHECKSUM_MANIFEST_NAME]);
        let source = MemoryReleaseSource::new()
            .with_release(release.clone())
            .with_asset(release.asset_url(CHECKSUM_MANIFEST_NAME), sums.into_bytes())
            .with_asset(release.asset_url(asset), payload);
        let extractor =
            MemoryArchiveExtractor::new().with_file(format!("{BUNDLE_DIR}/{EXE_NAME}"), b"new-cli");

        let err = execute_release_update(
            source,
            extractor,
            &layout,
            &semver("0.96.0"),
            &semver("0.98.0"),
            asset,
            &default_options(),
        )
        .expect_err("缺模板目录必须拒绝安装");

        assert!(
            err.to_string().contains("便携包里没有 templates/"),
            "实际错误: {err}"
        );
        assert_eq!(fs::read(&layout.exe).expect("旧 CLI 未被覆盖"), b"old-cli");
        assert_eq!(
            fs::read(layout.templates.join("layer.toml")).expect("旧模板未被覆盖"),
            b"old-tpl"
        );
    }

    #[test]
    fn 目标发布缺少平台压缩包或校验清单时拒绝自更新() {
        let dir = TestDir::new("pengj-self-update-missing-assets");
        let layout = Layout::at(dir.path().to_path_buf());
        fs::create_dir_all(layout.root.join("bin")).expect("创建 bin 目录");
        fs::create_dir_all(&layout.templates).expect("创建旧 templates 目录");
        fs::write(&layout.exe, b"old-cli").expect("写旧 CLI");
        fs::write(layout.templates.join("layer.toml"), b"old-tpl").expect("写旧模板");

        let asset = "pengj-templates-cli-linux-x86_64.tar.gz";
        // 仅上传了压缩包，尚缺 SHA256SUMS.txt（典型发版编译窗口期）
        let release_no_sums = release_with_assets("v0.99.0", &[asset]);
        let source_no_sums = MemoryReleaseSource::new().with_release(release_no_sums);
        let err = execute_release_update(
            source_no_sums,
            MemoryArchiveExtractor::new(),
            &layout,
            &semver("0.98.0"),
            &semver("0.99.0"),
            asset,
            &default_options(),
        )
        .expect_err("缺少 SHA256SUMS.txt 必须拒绝下载");
        assert!(
            err.to_string().contains(CHECKSUM_MANIFEST_NAME),
            "实际错误: {err}"
        );

        // 仅上传了 Windows 包和 SHA256SUMS.txt，尚缺 Linux 包
        let release_no_linux = release_with_assets(
            "v0.99.0",
            &[
                "pengj-templates-cli-windows-x86_64.zip",
                CHECKSUM_MANIFEST_NAME,
            ],
        );
        let source_no_linux = MemoryReleaseSource::new().with_release(release_no_linux);
        let err = execute_release_update(
            source_no_linux,
            MemoryArchiveExtractor::new(),
            &layout,
            &semver("0.98.0"),
            &semver("0.99.0"),
            asset,
            &default_options(),
        )
        .expect_err("缺少当前平台压缩包必须拒绝下载");
        assert!(err.to_string().contains(asset), "实际错误: {err}");
        assert_eq!(fs::read(&layout.exe).expect("旧 CLI 保持完整"), b"old-cli");
    }

    #[test]
    fn 发现最新就绪版本时自动跳过发版中途缺资产版本() {
        let linux_asset = "pengj-templates-cli-linux-x86_64.tar.gz";
        let win_asset = "pengj-templates-cli-windows-x86_64.zip";
        let v99_building = release_with_assets("v0.99.0", &[win_asset, CHECKSUM_MANIFEST_NAME]);
        let v98_no_sums = release_with_assets("v0.98.0", &[linux_asset]);
        let v97_ready = release_with_assets("v0.97.0", &[linux_asset, CHECKSUM_MANIFEST_NAME]);

        let source = MemoryReleaseSource::new()
            .with_release(v99_building)
            .with_release(v98_no_sums)
            .with_release(v97_ready);

        let ready = source
            .fetch_latest_ready_release(
                REPO,
                &VersionPolicy::stable(),
                &[linux_asset, CHECKSUM_MANIFEST_NAME],
            )
            .expect("查询就绪版本不应报错")
            .expect("应回退选中 v0.97.0");
        assert_eq!(ready.tag, "v0.97.0");
    }

    #[test]
    fn 从_cargo_json_里认出构建产物() {
        let output = br#"{"reason":"compiler-artifact","target":{"name":"pengj-templates-cli"},"executable":"/w/target/release/pengj-templates-cli"}
{"reason":"compiler-artifact","target":{"name":"pengj-core"},"executable":null}
{"reason":"build-finished","success":true}"#;
        assert_eq!(
            artifact_from_messages(output),
            Some(PathBuf::from("/w/target/release/pengj-templates-cli"))
        );
    }

    #[test]
    fn 没有产物时返回_none() {
        assert_eq!(artifact_from_messages(b"not json"), None);
    }

    #[test]
    fn 编译产物不算安装副本() {
        assert!(is_build_artifact(Path::new(
            "/w/target/debug/pengj-templates-cli"
        )));
        assert!(is_build_artifact(Path::new(
            "D:/w/target/release/pengj-templates-cli.exe"
        )));
        assert!(!is_build_artifact(Path::new(
            "C:/Users/me/.cargo/bin/pengj-templates-cli.exe"
        )));
        // 带目标三元组目录的构建产物同样跳过
        assert!(is_build_artifact(Path::new(
            "/w/target/x86_64-pc-windows-msvc/release/x.exe"
        )));
    }

    #[test]
    fn 降级与同版本默认不动() {
        let current = semver("0.80.1");
        let older = semver("0.79.0");
        assert!(older < current);
        assert!(semver("0.81.0") > current);
        let policy = VersionPolicy::stable();
        assert!(!policy.should_update(&current, &current));
        assert!(!policy.should_update(&current, &older));
        assert!(policy.should_update(&current, &semver("0.81.0")));
    }
}
