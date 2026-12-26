use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use unbound_updater_core::{
    CHECKSUM_MANIFEST_NAME, PlatformTarget, ReleaseMetadata, VersionPolicy,
    parse_github_releases_json,
};

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = "pengjiaxusz/pengj-templates";
pub(crate) const ASSET_PREFIX: &str = "pengj-templates-cli";
const RELEASES_API_URL: &str =
    "https://api.github.com/repos/pengjiaxusz/pengj-templates/releases?per_page=20";
const RELEASE_TAG_API_PREFIX: &str =
    "https://api.github.com/repos/pengjiaxusz/pengj-templates/releases/tags";
const STATE_FILE: &str = "update-check.json";
const USER_AGENT: &str = concat!("pengj-templates-cli/", env!("CARGO_PKG_VERSION"));

pub const CHILD_ARG: &str = "__update-check";
const CHILD_ENV: &str = "PENGJ_UPDATE_CHECK_CHILD";

const DEFAULT_CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const DEFAULT_NOTICE_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Vec<String>,
}

impl Version {
    pub fn parse(raw: &str) -> Option<Self> {
        let text = raw.trim();
        let text = text
            .strip_prefix('v')
            .or_else(|| text.strip_prefix('V'))
            .unwrap_or(text);
        let text = text.split('+').next().unwrap_or(text);
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, pre),
            None => (text, ""),
        };
        let mut parts = core.split('.');
        let major = number(parts.next()?)?;
        let minor = match parts.next() {
            Some(text) => number(text)?,
            None => 0,
        };
        let patch = match parts.next() {
            Some(text) => number(text)?,
            None => 0,
        };
        if parts.next().is_some() {
            return None;
        }
        let pre = if pre.is_empty() {
            Vec::new()
        } else {
            pre.split('.').map(|part| part.to_string()).collect()
        };
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

fn number(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        use std::cmp::Ordering;
        let core =
            (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch));
        if core != Ordering::Equal {
            return core;
        }
        match (self.pre.is_empty(), other.pre.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => {
                for (left, right) in self.pre.iter().zip(other.pre.iter()) {
                    let ordering = match (number(left), number(right)) {
                        (Some(a), Some(b)) => a.cmp(&b),
                        (Some(_), None) => Ordering::Less,
                        (None, Some(_)) => Ordering::Greater,
                        (None, None) => left.cmp(right),
                    };
                    if ordering != Ordering::Equal {
                        return ordering;
                    }
                }
                self.pre.len().cmp(&other.pre.len())
            }
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
struct State {
    #[serde(default)]
    last_check: Option<u64>,
    #[serde(default)]
    latest_version: Option<String>,
    #[serde(default)]
    notified_version: Option<String>,
    #[serde(default)]
    notified_at: Option<u64>,
}

fn state_path() -> Option<PathBuf> {
    pengj_core::platform_data_dir().map(|dir| dir.join(STATE_FILE))
}

fn load_state(path: &Path) -> State {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_state(path: &Path, state: &State) {
    let Some(dir) = path.parent() else { return };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let Ok(text) = serde_json::to_string_pretty(state) else {
        return;
    };
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_err() {
        return;
    }
    if std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

fn env_string(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn env_flag(name: &str) -> bool {
    match env_string(name) {
        Some(value) => !matches!(
            value.to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        ),
        None => false,
    }
}

fn is_disabled() -> bool {
    if env_flag("PENGJ_NO_UPDATE_CHECK") || env_flag("CI") || env_flag(CHILD_ENV) {
        return true;
    }
    matches!(
        env_string("PENGJ_UPDATE_CHECK_INTERVAL")
            .map(|value| value.to_ascii_lowercase())
            .as_deref(),
        Some("off") | Some("none") | Some("never")
    )
}

fn check_interval() -> Duration {
    env_string("PENGJ_UPDATE_CHECK_INTERVAL")
        .as_deref()
        .and_then(parse_interval)
        .unwrap_or(DEFAULT_CHECK_INTERVAL)
}

fn notice_interval() -> Duration {
    env_string("PENGJ_NOTICE_INTERVAL")
        .as_deref()
        .and_then(parse_interval)
        .unwrap_or(DEFAULT_NOTICE_INTERVAL)
}

fn parse_interval(raw: &str) -> Option<Duration> {
    let text = raw.trim().to_ascii_lowercase();
    let (digits, factor) = match text.strip_suffix('h') {
        Some(rest) => (rest, 60 * 60),
        None => match text.strip_suffix('d') {
            Some(rest) => (rest, 24 * 60 * 60),
            None => match text.strip_suffix('m') {
                Some(rest) => (rest, 60),
                None => (text.as_str(), 1),
            },
        },
    };
    let seconds = number(digits.trim())?;
    Some(Duration::from_secs(seconds.saturating_mul(factor)))
}

fn due(now: u64, last: Option<u64>, interval: Duration) -> bool {
    match last {
        None => true,
        Some(last) => now.saturating_sub(last) >= interval.as_secs(),
    }
}

fn notice_due(state: &State, now: u64, latest: &Version, interval: Duration) -> bool {
    let latest_text = latest.to_string();
    if state.notified_version.as_deref() != Some(latest_text.as_str()) {
        return true;
    }
    due(now, state.notified_at, interval)
}

fn proxy_from_env() -> Option<ureq::Proxy> {
    let raw = [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ]
    .iter()
    .find_map(|name| env_string(name))?;
    let url = if raw.contains("://") {
        raw
    } else {
        format!("http://{raw}")
    };
    ureq::Proxy::new(&url).ok()
}

pub(crate) fn agent(timeout: Duration) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .user_agent(USER_AGENT)
        .timeout_connect(timeout.min(Duration::from_secs(3)))
        .timeout(timeout);
    if let Some(proxy) = proxy_from_env() {
        builder = builder.proxy(proxy);
    }
    builder.build()
}

pub(crate) fn required_assets_for(platform: &PlatformTarget) -> [String; 2] {
    [
        platform.asset_name(ASSET_PREFIX),
        CHECKSUM_MANIFEST_NAME.to_string(),
    ]
}

fn current_required_assets() -> Result<[String; 2], String> {
    let platform = PlatformTarget::current()
        .map_err(|_| "暂不支持当前操作系统或架构，无法校验平台发布资产".to_string())?;
    Ok(required_assets_for(&platform))
}

pub(crate) fn fetch_releases(timeout: Duration) -> Result<Vec<ReleaseMetadata>, String> {
    let url = env_string("PENGJ_UPDATE_API").unwrap_or_else(|| RELEASES_API_URL.to_string());
    fetch_releases_from_api(&url, timeout)
}

pub(crate) fn fetch_release_by_tag(
    tag: &str,
    timeout: Duration,
) -> Result<Option<ReleaseMetadata>, String> {
    let url = format!("{RELEASE_TAG_API_PREFIX}/{tag}");
    let response = match agent(timeout)
        .get(&url)
        .set("Accept", "application/vnd.github+json")
        .set("X-GitHub-Api-Version", "2022-11-28")
        .call()
    {
        Ok(resp) => resp,
        Err(ureq::Error::Status(404, _)) => return Ok(None),
        Err(error) => return Err(format!("请求失败: {error}")),
    };
    let body = response
        .into_string()
        .map_err(|error| format!("读取响应失败: {error}"))?;
    let releases = parse_releases_body(&body)?;
    Ok(releases.into_iter().next())
}

fn fetch_releases_from_api(url: &str, timeout: Duration) -> Result<Vec<ReleaseMetadata>, String> {
    let response = match agent(timeout)
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .set("X-GitHub-Api-Version", "2022-11-28")
        .call()
    {
        Ok(resp) => resp,
        Err(ureq::Error::Status(404, _)) => return Ok(Vec::new()),
        Err(error) => return Err(format!("请求失败: {error}")),
    };
    let body = response
        .into_string()
        .map_err(|error| format!("读取响应失败: {error}"))?;
    parse_releases_body(&body)
}

fn parse_releases_body(body: &str) -> Result<Vec<ReleaseMetadata>, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|error| format!("解析响应失败: {error}"))?;
    if !value.is_array() && !value.is_object() {
        return Err("响应既不是发布列表也不是发布对象".to_string());
    }
    parse_github_releases_json(REPO, body).map_err(|error| format!("解析发布列表失败: {error}"))
}

fn select_latest_ready_version(
    releases: &[ReleaseMetadata],
    required_assets: &[&str],
) -> Option<Version> {
    let selected = VersionPolicy::stable().select_latest_with_assets(releases, required_assets)?;
    Version::parse(&selected.version.to_version_string())
}

fn fetch_latest_ready(timeout: Duration) -> Result<Option<Version>, String> {
    let required = current_required_assets()?;
    let required_refs = [required[0].as_str(), required[1].as_str()];
    let releases = fetch_releases(timeout)?;
    Ok(select_latest_ready_version(&releases, &required_refs))
}

pub fn record_installed(version: &Version) {
    let Some(path) = state_path() else {
        return;
    };
    let mut state = load_state(&path);
    state.latest_version = Some(version.to_string());
    state.notified_version = Some(version.to_string());
    state.notified_at = Some(unix_now());
    save_state(&path, &state);
}

struct Session {
    notice: Option<String>,
    latest: Option<Version>,
    path: Option<PathBuf>,
    now: u64,
}

static SESSION: OnceLock<Mutex<Option<Session>>> = OnceLock::new();

fn session() -> MutexGuard<'static, Option<Session>> {
    SESSION
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn begin(disabled_by_flag: bool) {
    if disabled_by_flag || is_disabled() {
        return;
    }
    let Some(path) = state_path() else { return };
    let now = unix_now();
    let mut state = load_state(&path);

    if due(now, state.last_check, check_interval()) {
        state.last_check = Some(now);
        save_state(&path, &state);
        spawn_child();
    }

    let current = Version::parse(CURRENT_VERSION);
    let latest = state
        .latest_version
        .as_deref()
        .and_then(Version::parse)
        .filter(|latest| current.as_ref().is_some_and(|current| latest > current));

    let quiet = !std::io::stderr().is_terminal();
    let notice = match (&latest, quiet) {
        (Some(latest), false) => {
            if notice_due(&state, now, latest, notice_interval()) {
                current
                    .as_ref()
                    .map(|current| render_notice(latest, current))
            } else {
                None
            }
        }
        _ => None,
    };

    *session() = Some(Session {
        notice,
        latest,
        path: Some(path),
        now,
    });
}

pub fn finish() {
    let Some(session) = session().take() else {
        return;
    };
    let Some(text) = session.notice else { return };
    eprintln!("{text}");
    if let (Some(path), Some(latest)) = (session.path, session.latest) {
        let mut state = load_state(&path);
        state.notified_version = Some(latest.to_string());
        state.notified_at = Some(session.now);
        save_state(&path, &state);
    }
}

pub fn exit(code: i32) -> ! {
    finish();
    std::process::exit(code);
}

fn spawn_child() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut command = std::process::Command::new(exe);
    command
        .arg(CHILD_ARG)
        .env(CHILD_ENV, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = command.spawn();
}

pub fn run_background() -> i32 {
    let Some(path) = state_path() else {
        return 0;
    };
    let latest = fetch_latest_ready(DEFAULT_TIMEOUT).ok().flatten();
    let mut state = load_state(&path);
    state.last_check = Some(unix_now());
    if let Some(latest) = latest {
        state.latest_version = Some(latest.to_string());
    }
    save_state(&path, &state);
    0
}

pub struct CheckOptions {
    pub json: bool,
    pub timeout: Option<u64>,
}

pub fn run_check(options: &CheckOptions) -> anyhow::Result<bool> {
    let timeout = Duration::from_secs(options.timeout.unwrap_or(DEFAULT_TIMEOUT.as_secs()).max(1));
    let current = Version::parse(CURRENT_VERSION);

    let outcome = fetch_latest_ready(timeout);
    if let Some(path) = state_path() {
        let mut state = load_state(&path);
        state.last_check = Some(unix_now());
        if let Ok(Some(latest)) = &outcome {
            state.latest_version = Some(latest.to_string());
        }
        save_state(&path, &state);
    }

    let latest = outcome.as_ref().ok().and_then(|opt| opt.clone());
    let error = outcome.as_ref().err().cloned();
    let update_available = match (&current, &latest) {
        (Some(current), Some(latest)) => latest > current,
        _ => false,
    };

    if options.json {
        let payload = serde_json::json!({
            "current": CURRENT_VERSION,
            "latest": latest.as_ref().map(ToString::to_string),
            "updateAvailable": update_available,
            "error": error,
        });
        println!("{}", serde_json::to_string_pretty(&payload)?);
    } else {
        println!("当前版本: {CURRENT_VERSION}");
        match (&latest, &error) {
            (Some(latest), _) => println!("最新版本: {latest}"),
            (None, Some(_)) => println!("最新版本: 未知（检查失败，可稍后重试）"),
            (None, None) => println!("最新版本: 暂无当前平台已就绪发布"),
        }
        if update_available {
            println!("状态: 有新版本可用");
            println!("{}", upgrade_hint());
        } else if error.is_none() {
            println!("状态: 已是最新");
        }
    }

    if let Some(error) = error {
        anyhow::bail!("检查更新失败: {error}");
    }
    Ok(update_available)
}

fn upgrade_hint() -> String {
    let legacy = if cfg!(windows) {
        format!("irm https://github.com/{REPO}/releases/latest/download/install.ps1 | iex")
    } else {
        format!("curl -fsSL https://github.com/{REPO}/releases/latest/download/install.sh | sh")
    };
    format!("升级: pengj-templates-cli self update\n  旧版本不认这个命令时: {legacy}")
}

fn render_notice(latest: &Version, current: &Version) -> String {
    format!(
        "[pengj-templates-cli] 新版本 {latest} 可用（当前 {current}）\n  {}\n  不再提示: 加 --no-update-check，或设 PENGJ_NO_UPDATE_CHECK=1",
        upgrade_hint()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(raw: &str) -> Version {
        Version::parse(raw).unwrap_or_else(|| panic!("无法解析版本号 {raw}"))
    }

    #[test]
    fn 解析常见版本号写法() {
        assert_eq!(version("0.71.0").to_string(), "0.71.0");
        assert_eq!(version("v0.72.0").to_string(), "0.72.0");
        assert_eq!(version(" 1.2 ").to_string(), "1.2.0");
        assert_eq!(version("0.72.0-beta.1").to_string(), "0.72.0-beta.1");
        assert_eq!(version("0.72.0+build.5").to_string(), "0.72.0");
        assert!(Version::parse("").is_none());
        assert!(Version::parse("abc").is_none());
        assert!(Version::parse("1.2.3.4").is_none());
        assert!(Version::parse("1.x.0").is_none());
    }

    #[test]
    fn 版本号按语义化比较() {
        assert!(version("0.72.0") > version("0.71.9"));
        assert!(version("0.10.0") > version("0.9.9"));
        assert!(version("1.0.0") > version("0.99.99"));
        assert!(version("0.71.0") > version("0.71.0-beta.2"));
        assert!(version("0.71.0-beta.2") > version("0.71.0-beta.1"));
        assert!(version("0.71.0-beta.1") > version("0.71.0-beta"));
        assert!(version("0.71.0-rc.1") > version("0.71.0-beta.9"));
        assert_eq!(version("v0.71.0"), version("0.71.0"));
    }

    #[test]
    fn 检查节奏按间隔节流() {
        let day = DEFAULT_CHECK_INTERVAL;
        let now = 10 * day.as_secs();
        assert!(due(now, None, day), "首次运行应当检查");
        assert!(!due(now, Some(now - 60), day), "刚查过不该再查");
        assert!(due(now, Some(now - day.as_secs()), day), "到点应当再查");
        assert!(due(now, Some(1), day), "隔了很久也应当再查");
    }

    #[test]
    fn 提示对新版本立即出现且按天节流() {
        let now = 1_000_000u64;
        let day = DEFAULT_NOTICE_INTERVAL;
        let latest = version("0.72.0");
        let state = State::default();
        assert!(notice_due(&state, now, &latest, day), "首次发现应当提示");

        let notified = State {
            notified_version: Some("0.72.0".to_string()),
            notified_at: Some(now - 60),
            ..State::default()
        };
        assert!(
            !notice_due(&notified, now, &latest, day),
            "同一天不重复提示"
        );
        assert!(
            notice_due(&notified, now + day.as_secs(), &latest, day),
            "过了一天再提示一次"
        );

        let newer = version("0.73.0");
        assert!(
            notice_due(&notified, now, &newer, day),
            "换了个新版本要立刻提示"
        );
    }

    #[test]
    fn 间隔配置支持秒与带单位写法() {
        assert_eq!(parse_interval("3600"), Some(Duration::from_secs(3600)));
        assert_eq!(parse_interval("12h"), Some(Duration::from_secs(12 * 3600)));
        assert_eq!(parse_interval("1d"), Some(Duration::from_secs(24 * 3600)));
        assert_eq!(parse_interval("30m"), Some(Duration::from_secs(30 * 60)));
        assert_eq!(parse_interval("off"), None);
        assert_eq!(parse_interval("abc"), None);
    }

    #[test]
    fn 解析发布列表时跳过草稿预发布与缺资产版本() {
        let json = r#"[
            {
                "tag_name": "v0.99.0",
                "draft": true,
                "prerelease": false,
                "assets": [
                    {"name": "pengj-templates-cli-linux-x86_64.tar.gz", "browser_download_url": "https://example.com/0.99.tar.gz", "size": 100},
                    {"name": "SHA256SUMS.txt", "browser_download_url": "https://example.com/0.99.sums", "size": 64}
                ]
            },
            {
                "tag_name": "v0.98.0-rc.1",
                "draft": false,
                "prerelease": true,
                "assets": [
                    {"name": "pengj-templates-cli-linux-x86_64.tar.gz", "browser_download_url": "https://example.com/0.98-rc.tar.gz", "size": 100},
                    {"name": "SHA256SUMS.txt", "browser_download_url": "https://example.com/0.98-rc.sums", "size": 64}
                ]
            },
            {
                "tag_name": "v0.97.0",
                "draft": false,
                "prerelease": false,
                "assets": [
                    {"name": "pengj-templates-cli-windows-x86_64.zip", "browser_download_url": "https://example.com/0.97-win.zip", "size": 100},
                    {"name": "SHA256SUMS.txt", "browser_download_url": "https://example.com/0.97.sums", "size": 64}
                ]
            },
            {
                "tag_name": "v0.96.0",
                "draft": false,
                "prerelease": false,
                "assets": [
                    {"name": "pengj-templates-cli-linux-x86_64.tar.gz", "browser_download_url": "https://example.com/0.96.tar.gz", "size": 100}
                ]
            },
            {
                "tag_name": "v0.95.0",
                "draft": false,
                "prerelease": false,
                "assets": [
                    {"name": "pengj-templates-cli-linux-x86_64.tar.gz", "browser_download_url": "https://example.com/0.95.tar.gz", "size": 100},
                    {"name": "SHA256SUMS.txt", "browser_download_url": "https://example.com/0.95.sums", "size": 64}
                ]
            }
        ]"#;
        let releases = parse_releases_body(json).expect("解析发布列表");
        let linux = PlatformTarget {
            os: "linux",
            arch: "x86_64",
            archive_ext: "tar.gz",
            binary_ext: "",
        };
        let linux_required = required_assets_for(&linux);
        let linux_refs = [linux_required[0].as_str(), linux_required[1].as_str()];
        assert_eq!(
            select_latest_ready_version(&releases, &linux_refs),
            Some(version("0.95.0"))
        );

        let windows = PlatformTarget {
            os: "windows",
            arch: "x86_64",
            archive_ext: "zip",
            binary_ext: ".exe",
        };
        let win_required = required_assets_for(&windows);
        let win_refs = [win_required[0].as_str(), win_required[1].as_str()];
        assert_eq!(
            select_latest_ready_version(&releases, &win_refs),
            Some(version("0.97.0"))
        );

        let macos = PlatformTarget {
            os: "macos",
            arch: "arm64",
            archive_ext: "tar.gz",
            binary_ext: "",
        };
        let mac_required = required_assets_for(&macos);
        let mac_refs = [mac_required[0].as_str(), mac_required[1].as_str()];
        assert_eq!(select_latest_ready_version(&releases, &mac_refs), None);
    }

    #[test]
    fn 发布响应格式非法时返回错误() {
        assert!(parse_releases_body("not json").is_err());
        assert!(parse_releases_body("123").is_err());
        assert_eq!(parse_releases_body("[]").expect("空数组应合法").len(), 0);
    }

    #[test]
    fn 状态文件缺字段也能读() {
        let state: State =
            serde_json::from_str(r#"{"latest_version":"0.72.0"}"#).unwrap_or_default();
        assert_eq!(state.latest_version.as_deref(), Some("0.72.0"));
        assert_eq!(state.last_check, None);
    }

    #[test]
    fn 状态文件可往返读写且容忍损坏内容() {
        let dir = std::env::temp_dir().join(format!("pengj-update-test-{}", std::process::id()));
        let path = dir.join(STATE_FILE);
        let state = State {
            last_check: Some(7),
            latest_version: Some("0.72.0".to_string()),
            ..State::default()
        };
        save_state(&path, &state);
        let loaded = load_state(&path);
        assert_eq!(loaded.last_check, Some(7));
        assert_eq!(loaded.latest_version.as_deref(), Some("0.72.0"));

        if let Err(error) = std::fs::write(&path, "{ not json") {
            panic!("写入损坏文件失败: {error}");
        }
        let broken = load_state(&path);
        assert_eq!(broken.last_check, None);
        assert_eq!(broken.latest_version, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 提示文案给出新版本与升级命令() {
        let text = render_notice(&version("0.72.0"), &version("0.71.0"));
        assert!(text.contains("0.72.0"), "缺少新版本号: {text}");
        assert!(text.contains("0.71.0"), "缺少当前版本号: {text}");
        assert!(
            text.contains("releases/latest/download/install"),
            "缺少升级命令: {text}"
        );
        assert!(
            text.contains("PENGJ_NO_UPDATE_CHECK=1"),
            "缺少关闭提示的办法: {text}"
        );
    }
}
