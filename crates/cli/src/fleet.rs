use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Args;
use pengj_core::manifest::{MANIFEST_FILE, ProjectManifest};
use serde::{Deserialize, Serialize};

const DEFAULT_API_BASE: &str = "https://api.github.com";
const USER_AGENT: &str = concat!("pengj-templates-cli/", env!("CARGO_PKG_VERSION"));

const MANAGED_LABELS: &[&str] = &[
    "spec",
    "ticket:feat",
    "ticket:fix",
    "ticket:refactor",
    "ticket:perf",
    "ticket:test",
    "ticket:docs",
    "ticket:chore",
    "wayfinder:map",
    "wayfinder:research",
    "wayfinder:prototype",
    "wayfinder:grilling",
    "wayfinder:task",
    "bug",
    "ready-for-human",
    "needs-info",
    "needs-triage",
];

const DEPRECATED_LABELS: &[&str] = &[
    "enhancement",
    "documentation",
    "duplicate",
    "invalid",
    "question",
    "good first issue",
    "help wanted",
    "accessibility",
    "wontfix",
    "ready-for-agent",
];

#[derive(Debug, Clone, Args)]
pub struct FleetArgs {
    #[arg(
        long,
        help = "GitHub Token（默认依次读取 GITHUB_TOKEN / GH_TOKEN / ~/.config/gh_token / `gh auth token`）"
    )]
    pub token: Option<String>,
    #[arg(
        long,
        value_delimiter = ',',
        help = "仅筛选指定 owner 或组织（逗号分隔，如 pengjiaxusz,DuntingProject）"
    )]
    pub owner: Option<Vec<String>>,
    #[arg(
        long,
        default_value_t = false,
        help = "包含已归档仓库（默认跳过归档仓库）"
    )]
    pub include_archived: bool,
    #[arg(
        long,
        default_value_t = false,
        help = "包含 Fork 仓库（默认跳过 Fork，避免 template-sync 污染下游镜像分叉）"
    )]
    pub include_forks: bool,
    #[arg(
        long,
        default_value_t = false,
        help = "列出全部可访问仓库（默认仅列出含 `.pengj-templates/manifest.json` 的纳管仓库）"
    )]
    pub all: bool,
    #[arg(
        long,
        default_value_t = false,
        help = "仅列出模板版本落后于当前 CLI 版本的纳管仓库"
    )]
    pub only_outdated: bool,
    #[arg(
        long,
        default_value_t = false,
        help = "仅列出已启用 `agent` 层但尚未完成 `setup-matt-pocock-skills` 的仓库"
    )]
    pub only_missing_setup: bool,
    #[arg(
        long,
        default_value_t = false,
        help = "跳过 GitHub 标签巡检（减少 API 请求数）"
    )]
    pub skip_labels: bool,
    #[arg(
        long,
        default_value_t = false,
        help = "以 JSON 格式输出（供 `template-sync` 技能与脚本直接消费）"
    )]
    pub json: bool,
    #[arg(long, default_value = DEFAULT_API_BASE, help = "GitHub REST API 基址（默认 https://api.github.com）")]
    pub api_base: String,
    #[arg(long, default_value_t = 15, help = "单次 HTTP 请求超时秒数（默认 15）")]
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MattSetupStatus {
    Done,
    Missing,
    Na,
}

impl MattSetupStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Missing => "missing",
            Self::Na => "n/a",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelsStatus {
    Clean,
    NeedsSync,
    Skipped,
}

impl LabelsStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::NeedsSync => "needs_sync",
            Self::Skipped => "skipped",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FleetRepoStatus {
    pub repo: String,
    pub default_branch: String,
    pub private: bool,
    pub archived: bool,
    pub managed: bool,
    pub template_version: Option<String>,
    pub outdated: bool,
    pub layers: Vec<String>,
    pub skill_lang: Option<String>,
    pub skills_count: usize,
    pub has_agent_layer: bool,
    pub matt_setup: MattSetupStatus,
    pub labels_status: LabelsStatus,
    pub missing_labels: Vec<String>,
    pub noise_labels: Vec<String>,
    pub html_url: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct FleetSummary {
    pub total_accessible: usize,
    pub managed: usize,
    pub outdated: usize,
    pub missing_setup: usize,
    pub labels_need_sync: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct FleetReport {
    pub current_cli_version: String,
    pub summary: FleetSummary,
    pub repos: Vec<FleetRepoStatus>,
}

#[derive(Debug, Deserialize)]
struct GhRepo {
    full_name: String,
    default_branch: String,
    private: bool,
    archived: bool,
    #[serde(default)]
    fork: bool,
    html_url: String,
}

#[derive(Debug, Deserialize)]
struct GhContentFile {
    content: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GhContentDirItem {
    name: String,
}

#[derive(Debug, Deserialize)]
struct GhLabel {
    name: String,
}

fn should_skip_repo(repo: &GhRepo, include_archived: bool, include_forks: bool) -> bool {
    (repo.archived && !include_archived) || (repo.fork && !include_forks)
}

pub fn cmd_fleet(args: &FleetArgs) -> Result<()> {
    let token = resolve_github_token(args.token.as_deref())?;
    let current_ver = env!("CARGO_PKG_VERSION");
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(args.timeout_secs.max(3)))
        .build();
    let api_base = args.api_base.trim_end_matches('/');

    let owner_filter: Option<BTreeSet<String>> = args
        .owner
        .as_ref()
        .map(|list| list.iter().map(|s| s.to_ascii_lowercase()).collect());

    let raw_repos = fetch_accessible_repos(&agent, api_base, &token)?;
    let mut total_accessible = 0usize;
    let mut all_statuses = Vec::new();

    for repo in raw_repos {
        if should_skip_repo(&repo, args.include_archived, args.include_forks) {
            continue;
        }
        if let Some(ref allowed) = owner_filter {
            let owner = repo
                .full_name
                .split('/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            if !allowed.contains(&owner) {
                continue;
            }
        }
        total_accessible += 1;

        let manifest = fetch_manifest(
            &agent,
            api_base,
            &token,
            &repo.full_name,
            &repo.default_branch,
        )?;
        let Some(manifest) = manifest else {
            if args.all && !args.only_outdated && !args.only_missing_setup {
                all_statuses.push(FleetRepoStatus {
                    repo: repo.full_name,
                    default_branch: repo.default_branch,
                    private: repo.private,
                    archived: repo.archived,
                    managed: false,
                    template_version: None,
                    outdated: false,
                    layers: Vec::new(),
                    skill_lang: None,
                    skills_count: 0,
                    has_agent_layer: false,
                    matt_setup: MattSetupStatus::Na,
                    labels_status: LabelsStatus::Skipped,
                    missing_labels: Vec::new(),
                    noise_labels: Vec::new(),
                    html_url: repo.html_url,
                });
            }
            continue;
        };

        let outdated = is_version_outdated(&manifest.version, current_ver);
        let has_agent_layer = manifest.layers.iter().any(|l| l == "agent");
        let skill_lang = Some(manifest.repo_lang().to_string());
        let skills_count = manifest
            .options
            .get("skills")
            .and_then(|v| v.as_array())
            .map_or(0, Vec::len);

        let matt_setup = if has_agent_layer {
            check_matt_setup(
                &agent,
                api_base,
                &token,
                &repo.full_name,
                &repo.default_branch,
            )
        } else {
            MattSetupStatus::Na
        };

        let (labels_status, missing_labels, noise_labels) = if args.skip_labels {
            (LabelsStatus::Skipped, Vec::new(), Vec::new())
        } else {
            check_repo_labels(&agent, api_base, &token, &repo.full_name)
        };

        all_statuses.push(FleetRepoStatus {
            repo: repo.full_name,
            default_branch: repo.default_branch,
            private: repo.private,
            archived: repo.archived,
            managed: true,
            template_version: Some(manifest.version),
            outdated,
            layers: manifest.layers,
            skill_lang,
            skills_count,
            has_agent_layer,
            matt_setup,
            labels_status,
            missing_labels,
            noise_labels,
            html_url: repo.html_url,
        });
    }

    let summary = summarize(&all_statuses, total_accessible);
    let filtered = apply_filters(all_statuses, args.only_outdated, args.only_missing_setup);

    let report = FleetReport {
        current_cli_version: current_ver.to_string(),
        summary,
        repos: filtered,
    };

    if args.json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_table(&report);
    }
    Ok(())
}

fn resolve_github_token(explicit: Option<&str>) -> Result<String> {
    if let Some(t) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(t.to_string());
    }
    for env_key in ["GITHUB_TOKEN", "GH_TOKEN"] {
        if let Ok(val) = std::env::var(env_key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }
    }
    if let Some(path) = default_gh_token_file()
        && let Ok(content) = std::fs::read_to_string(path)
    {
        let trimmed = content.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }
    if let Ok(output) = Command::new("gh").args(["auth", "token"]).output()
        && output.status.success()
    {
        let token = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !token.is_empty() {
            return Ok(token);
        }
    }
    anyhow::bail!(
        "未找到 GitHub Token：请传入 --token，或设置 GITHUB_TOKEN/GH_TOKEN，或运行 `gh auth login`"
    )
}

fn default_gh_token_file() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config").join("gh_token"))
}

fn gh_get_json<T: serde::de::DeserializeOwned>(
    agent: &ureq::Agent,
    url: &str,
    token: &str,
) -> Result<Option<T>> {
    let resp = agent
        .get(url)
        .set("Authorization", &format!("Bearer {token}"))
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", USER_AGENT)
        .call();
    match resp {
        Ok(r) => {
            let text = r.into_string().context("读取 GitHub API 响应失败")?;
            let parsed = serde_json::from_str(&text)
                .with_context(|| format!("解析 GitHub API JSON 失败: {url}"))?;
            Ok(Some(parsed))
        }
        Err(ureq::Error::Status(404, _)) => Ok(None),
        Err(ureq::Error::Status(code, r)) => {
            let body = r.into_string().unwrap_or_default();
            anyhow::bail!("GitHub API 返回 HTTP {code} ({url}): {body}");
        }
        Err(e) => Err(e).with_context(|| format!("请求 GitHub API 失败: {url}")),
    }
}

fn fetch_accessible_repos(agent: &ureq::Agent, api_base: &str, token: &str) -> Result<Vec<GhRepo>> {
    let mut repos = Vec::new();
    for page in 1..=10 {
        let url = format!(
            "{api_base}/user/repos?per_page=100&page={page}&sort=updated&affiliation=owner,organization_member"
        );
        let Some(mut batch) = gh_get_json::<Vec<GhRepo>>(agent, &url, token)? else {
            break;
        };
        let len = batch.len();
        repos.append(&mut batch);
        if len < 100 {
            break;
        }
    }
    Ok(repos)
}

fn fetch_file_text(
    agent: &ureq::Agent,
    api_base: &str,
    token: &str,
    full_name: &str,
    branch: &str,
    rel_path: &str,
) -> Result<Option<String>> {
    let url = format!("{api_base}/repos/{full_name}/contents/{rel_path}?ref={branch}");
    let Some(file) = gh_get_json::<GhContentFile>(agent, &url, token)? else {
        return Ok(None);
    };
    let Some(raw_b64) = file.content else {
        return Ok(None);
    };
    let bytes = decode_base64(&raw_b64)
        .with_context(|| format!("解码 {full_name}:{rel_path} Base64 内容失败"))?;
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

fn fetch_manifest(
    agent: &ureq::Agent,
    api_base: &str,
    token: &str,
    full_name: &str,
    branch: &str,
) -> Result<Option<ProjectManifest>> {
    let Some(text) = fetch_file_text(agent, api_base, token, full_name, branch, MANIFEST_FILE)?
    else {
        return Ok(None);
    };
    let parsed = serde_json::from_str::<ProjectManifest>(&text)
        .with_context(|| format!("解析 {full_name} 的 manifest.json 失败"))?;
    Ok(Some(parsed))
}

fn check_matt_setup(
    agent: &ureq::Agent,
    api_base: &str,
    token: &str,
    full_name: &str,
    branch: &str,
) -> MattSetupStatus {
    let mut has_section = false;
    for doc in ["CLAUDE.md", "AGENTS.md"] {
        if let Ok(Some(text)) = fetch_file_text(agent, api_base, token, full_name, branch, doc)
            && text.contains("## Agent skills")
        {
            has_section = true;
            break;
        }
    }
    if !has_section {
        return MattSetupStatus::Missing;
    }

    let url = format!("{api_base}/repos/{full_name}/contents/docs/agents?ref={branch}");
    let Ok(Some(items)) = gh_get_json::<Vec<GhContentDirItem>>(agent, &url, token) else {
        return MattSetupStatus::Missing;
    };
    let names: BTreeSet<String> = items.into_iter().map(|i| i.name).collect();
    if names.contains("issue-tracker.md") && names.contains("domain.md") {
        MattSetupStatus::Done
    } else {
        MattSetupStatus::Missing
    }
}

fn check_repo_labels(
    agent: &ureq::Agent,
    api_base: &str,
    token: &str,
    full_name: &str,
) -> (LabelsStatus, Vec<String>, Vec<String>) {
    let url = format!("{api_base}/repos/{full_name}/labels?per_page=100");
    let Ok(Some(labels)) = gh_get_json::<Vec<GhLabel>>(agent, &url, token) else {
        return (LabelsStatus::Skipped, Vec::new(), Vec::new());
    };
    let names: Vec<String> = labels.into_iter().map(|l| l.name).collect();
    evaluate_labels(&names)
}

fn evaluate_labels(existing: &[String]) -> (LabelsStatus, Vec<String>, Vec<String>) {
    let lower_set: BTreeSet<String> = existing.iter().map(|s| s.to_ascii_lowercase()).collect();
    let missing: Vec<String> = MANAGED_LABELS
        .iter()
        .filter(|m| !lower_set.contains(&m.to_ascii_lowercase()))
        .map(|s| (*s).to_string())
        .collect();
    let noise: Vec<String> = existing
        .iter()
        .filter(|name| {
            let lower = name.to_ascii_lowercase();
            !lower.starts_with("autorelease:") && DEPRECATED_LABELS.contains(&lower.as_str())
        })
        .cloned()
        .collect();
    let status = if missing.is_empty() && noise.is_empty() {
        LabelsStatus::Clean
    } else {
        LabelsStatus::NeedsSync
    };
    (status, missing, noise)
}

fn is_version_outdated(repo_version: &str, current_version: &str) -> bool {
    match (
        parse_semver_triple(repo_version),
        parse_semver_triple(current_version),
    ) {
        (Some(r), Some(c)) => r < c,
        _ => repo_version.trim() != current_version.trim(),
    }
}

fn parse_semver_triple(raw: &str) -> Option<(u64, u64, u64)> {
    let core = raw.trim().trim_start_matches('v').split('-').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

fn summarize(statuses: &[FleetRepoStatus], total_accessible: usize) -> FleetSummary {
    let mut summary = FleetSummary {
        total_accessible,
        ..FleetSummary::default()
    };
    for s in statuses {
        if s.managed {
            summary.managed += 1;
            if s.outdated {
                summary.outdated += 1;
            }
            if s.matt_setup == MattSetupStatus::Missing {
                summary.missing_setup += 1;
            }
            if s.labels_status == LabelsStatus::NeedsSync {
                summary.labels_need_sync += 1;
            }
        }
    }
    summary
}

fn apply_filters(
    statuses: Vec<FleetRepoStatus>,
    only_outdated: bool,
    only_missing_setup: bool,
) -> Vec<FleetRepoStatus> {
    statuses
        .into_iter()
        .filter(|s| {
            if only_outdated && !s.outdated {
                return false;
            }
            if only_missing_setup && s.matt_setup != MattSetupStatus::Missing {
                return false;
            }
            true
        })
        .collect()
}

fn print_table(report: &FleetReport) {
    println!(
        "pengj-templates fleet (CLI v{}) — 可访问 {} 个仓库，已纳管 {} 个（{} 个版本落后，{} 个未跑 Matt setup，{} 个标签待同步）",
        report.current_cli_version,
        report.summary.total_accessible,
        report.summary.managed,
        report.summary.outdated,
        report.summary.missing_setup,
        report.summary.labels_need_sync
    );
    if report.repos.is_empty() {
        println!("(无匹配仓库)");
        return;
    }
    println!();
    println!(
        "{:<36} {:<6} {:<10} {:<10} {:<8} {:<10} {:<10}",
        "仓库", "分支", "模板版本", "版本状态", "语言", "MattSetup", "标签"
    );
    println!("{}", "-".repeat(96));
    for r in &report.repos {
        let ver = r.template_version.as_deref().unwrap_or("-");
        let ver_state = if !r.managed {
            "unmanaged"
        } else if r.outdated {
            "outdated"
        } else {
            "up-to-date"
        };
        let lang = r.skill_lang.as_deref().unwrap_or("-");
        println!(
            "{:<36} {:<6} {:<10} {:<10} {:<8} {:<10} {:<10}",
            r.repo,
            r.default_branch,
            ver,
            ver_state,
            lang,
            r.matt_setup.label(),
            r.labels_status.label()
        );
    }
}

fn decode_base64(input: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut buf = [0u8; 4];
    let mut count = 0usize;
    let mut pad = 0usize;

    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad += 1;
                0
            }
            _ => anyhow::bail!("非法 Base64 字节: {b}"),
        };
        buf[count] = val;
        count += 1;
        if count == 4 {
            out.push((buf[0] << 2) | (buf[1] >> 4));
            if pad < 2 {
                out.push((buf[1] << 4) | (buf[2] >> 2));
            }
            if pad == 0 {
                out.push((buf[2] << 6) | buf[3]);
            }
            count = 0;
            pad = 0;
        }
    }
    if count != 0 {
        anyhow::bail!("Base64 长度不是 4 的倍数");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_decoder_handles_multiline_github_payload() {
        let encoded = "eyJ0b29sIjogInBl\nbmdqLXRlbXBsYXRl\ncyJ9\n";
        let decoded = decode_base64(encoded).expect("decode ok");
        assert_eq!(
            String::from_utf8(decoded).expect("utf8"),
            r#"{"tool": "pengj-templates"}"#
        );
    }

    #[test]
    fn version_outdated_comparison_uses_semver_order() {
        assert!(is_version_outdated("0.96.0", "0.97.0"));
        assert!(is_version_outdated("0.9.9", "0.10.0"));
        assert!(!is_version_outdated("0.97.0", "0.97.0"));
        assert!(!is_version_outdated("0.98.0", "0.97.0"));
    }

    #[test]
    fn evaluate_labels_detects_missing_and_noise_while_protecting_autorelease() {
        let mut labels: Vec<String> = MANAGED_LABELS.iter().map(|s| (*s).to_string()).collect();
        labels.push(String::from("autorelease: pending"));
        let (st, missing, noise) = evaluate_labels(&labels);
        assert_eq!(st, LabelsStatus::Clean);
        assert!(missing.is_empty());
        assert!(noise.is_empty());

        labels.pop();
        labels.retain(|l| l != "spec");
        labels.push(String::from("enhancement"));
        labels.push(String::from("autorelease: tagged"));
        let (st2, missing2, noise2) = evaluate_labels(&labels);
        assert_eq!(st2, LabelsStatus::NeedsSync);
        assert_eq!(missing2, vec![String::from("spec")]);
        assert_eq!(noise2, vec![String::from("enhancement")]);
    }

    #[test]
    fn should_skip_repo_excludes_forks_and_archived_by_default() {
        let base = GhRepo {
            full_name: String::from("ChahuProject/ci-worker"),
            default_branch: String::from("main"),
            private: false,
            archived: false,
            fork: true,
            html_url: String::from("https://github.com/ChahuProject/ci-worker"),
        };
        assert!(should_skip_repo(&base, false, false));
        assert!(!should_skip_repo(&base, false, true));

        let archived = GhRepo {
            archived: true,
            fork: false,
            ..base
        };
        assert!(should_skip_repo(&archived, false, false));
        assert!(!should_skip_repo(&archived, true, false));
    }
}
