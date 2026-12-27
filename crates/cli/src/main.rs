#![allow(unknown_lints)]
#![allow(clippy::large_unopt_stack_frames)]
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;
use clap::{Parser, Subcommand};

mod fleet;
mod self_update;
mod update;

#[derive(Parser)]
#[command(
    name = "pengj-templates-cli",
    version,
    about = "分层模板生成与更新工具"
)]
struct Cli {
    #[arg(
        long,
        global = true,
        help = "模板根目录（默认定位 PENGJ_TEMPLATES > 可执行文件旁 templates > 当前目录 templates）"
    )]
    templates: Option<PathBuf>,
    #[arg(
        long = "no-update-check",
        global = true,
        help = "跳过 CLI 自身的更新检查（等效于设置环境变量 PENGJ_NO_UPDATE_CHECK=1）"
    )]
    no_update_check: bool,
    #[command(subcommand)]
    command: Command,
}

fn load_templates(templates: &Option<PathBuf>) -> anyhow::Result<pengj_core::Templates> {
    let dir = match templates {
        Some(p) => p.clone(),
        None => pengj_core::default_templates_dir()
            .context("无法自动定位模板目录，请用 --templates 指定")?,
    };
    if !dir.is_dir() {
        anyhow::bail!("模板目录不存在: {}", dir.display());
    }
    Ok(pengj_core::Templates::new(dir))
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "列出所有可用层")]
    ListLayers {
        #[arg(long, help = "以 JSON 数组输出（供脚本消费）")]
        json: bool,
    },
    #[command(about = "列出所有内置项目原型预设及其开源/私有展开层清单")]
    ListArchetypes {
        #[arg(long, help = "以 JSON 数组输出（供脚本消费）")]
        json: bool,
    },
    #[command(about = "生成新项目（支持项目原型预设或选层组合输出）")]
    Create {
        #[arg(help = "项目名")]
        name: String,
        #[arg(
            long,
            help = "项目原型预设（rust-cli / rust-lib-workspace / rust-desktop-app），与 --visibility 正交组合并自动展开标准原子层"
        )]
        archetype: Option<String>,
        #[arg(
            long,
            help = "仓库可见性轨道（public / private），与 --archetype 配合使用"
        )]
        visibility: Option<String>,
        #[arg(
            short,
            long,
            value_delimiter = ',',
            help = "选择的层，逗号分隔，如 rust,gate（与 --archetype 同用时作为额外叠加层，如 unbound-ui,subrepo）"
        )]
        layers: Vec<String>,
        #[arg(
            long,
            default_value = "2024",
            help = "Rust edition（仅 rust 层生效；允许 2015/2018/2021/2024）"
        )]
        edition: String,
        #[arg(
            long,
            default_value = "nightly-2026-12-15",
            help = "Rust toolchain channel（仅 rust 层生效；允许 stable/beta/nightly 或版本号如 1.82.0）"
        )]
        channel: String,
        #[arg(
            long,
            default_value_t = false,
            help = "使用 sccache 编译缓存（默认关；传 --sccache 开启）"
        )]
        sccache: bool,
        #[arg(long = "no-lld", action = clap::ArgAction::SetFalse, default_value_t = true, help = "使用 lld 链接器（默认开；传 --no-lld 关闭）")]
        lld: bool,
        #[arg(
            long,
            help = "中文编程（仅 rust 层生效）：允许中文标识符/字面量，关闭相关命名 lint"
        )]
        chinese: bool,
        #[arg(
            long = "repo-lang",
            help = "仓库主语言：zh 中文 / en 英文（统一驱动模板文案、提交主题语言与 CI 工作流语言门禁）"
        )]
        repo_lang: Option<String>,
        #[arg(
            long = "skill-lang",
            hide = true,
            help = "[兼容旧参数] 等价于 --repo-lang"
        )]
        skill_lang: Option<String>,
        #[arg(long = "no-commit-zh", action = clap::ArgAction::SetFalse, default_value_t = true, hide = true, help = "[兼容旧参数] 若未显式传 --repo-lang / --skill-lang，则将仓库主语言设为 en")]
        commit_zh: bool,
        #[arg(
            long = "commit-and-push",
            default_value_t = false,
            help = "阶段性完工与收尾时是否要求自动提交并推送（仅 agent 层生效；默认关，传 --commit-and-push 开启）"
        )]
        commit_and_push: bool,
        #[arg(
            long,
            value_delimiter = ',',
            help = "选择的技能（仅 agent 层生效），逗号分隔如 commit,caveman,grill-me；默认全部"
        )]
        skills: Option<Vec<String>>,
        #[arg(short, long, default_value = ".", help = "输出父目录（默认当前目录）")]
        output: PathBuf,
    },
    #[command(about = "同步模板更新到已生成的项目")]
    Update {
        #[arg(short, long, default_value = ".", help = "项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(
            long,
            value_delimiter = ',',
            help = "批量更新多个项目目录（逗号分隔，如 dir1,dir2）"
        )]
        dirs: Option<Vec<PathBuf>>,
        #[arg(
            long,
            help = "纯受管技能资产与脚本直接对齐覆盖（即使无托管块也不判定为冲突）"
        )]
        sync_skills: bool,
        #[arg(
            long,
            help = "重置 options[\"skills\"] 为当前已启用层的默认技能集合，并清理磁盘上未修改的冗余技能"
        )]
        reset_skills: bool,
    },
    #[command(about = "给已纳管项目增量加层（合并层清单后按新层重渲染，不做全量重纳管）")]
    AddLayer {
        #[arg(short, long, default_value = ".", help = "项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(
            short,
            long,
            value_delimiter = ',',
            help = "要追加的层，逗号分隔，如 just,bque"
        )]
        layers: Vec<String>,
        #[arg(
            long,
            help = "纯受管技能资产与脚本直接对齐覆盖（即使无托管块也不判定为冲突）"
        )]
        sync_skills: bool,
    },
    #[command(
        about = "枚举当前 GitHub 凭证可访问的全部仓库，汇总模板版本、Matt setup 与受管标签状态"
    )]
    Fleet(fleet::FleetArgs),
    #[command(about = "巡检项目的模板对齐状态（只读诊断受管文件与托管块漂移）")]
    Audit {
        #[arg(
            short,
            long,
            default_value = ".",
            help = "目标项目目录（默认当前目录）"
        )]
        dir: PathBuf,
        #[arg(
            long,
            value_delimiter = ',',
            help = "批量巡检多个项目目录（逗号分隔，如 dir1,dir2）"
        )]
        dirs: Option<Vec<PathBuf>>,
        #[arg(long, help = "显示详细差异对比（diff）")]
        diff: bool,
        #[arg(long, help = "以 JSON 格式输出（供脚本/自动化消费）")]
        json: bool,
    },
    #[command(
        about = "校验已生成项目的文档语言：en 项目零汉字，zh 项目文案必须含中文",
        long_about = "校验已生成项目的文档语言：en 项目零汉字，zh 项目文案必须含中文\n\n按项目 manifest 的 skill_lang 判定，可用 --lang 覆盖；只检查模板托管文件。 与 `audit`（查模板对齐漂移）互补，专查「文案没跟着语言轴走」这类基础错误。"
    )]
    CheckLang {
        #[arg(
            short,
            long,
            default_value = ".",
            help = "目标项目目录（默认当前目录）"
        )]
        dir: PathBuf,
        #[arg(long, help = "覆盖语言判定：zh / en")]
        lang: Option<String>,
        #[arg(long, help = "以 JSON 格式输出（供脚本/自动化消费）")]
        json: bool,
    },
    #[command(about = "纳管存量已有项目（初始化 .pengj-templates/manifest.json 并建立基线）")]
    Adopt {
        #[arg(
            short,
            long,
            default_value = ".",
            help = "目标项目目录（默认当前目录）"
        )]
        dir: PathBuf,
        #[arg(
            long,
            help = "项目原型预设（rust-cli / rust-lib-workspace / rust-desktop-app），与 --visibility 正交组合并自动展开标准原子层"
        )]
        archetype: Option<String>,
        #[arg(
            long,
            help = "仓库可见性轨道（public / private），与 --archetype 配合使用"
        )]
        visibility: Option<String>,
        #[arg(
            short,
            long,
            value_delimiter = ',',
            help = "选择的层，逗号分隔，如 common,gate,agent,rust-workspace（与 --archetype 同用时作为额外叠加层）"
        )]
        layers: Vec<String>,
        #[arg(short, long, help = "强制覆盖已有 manifest")]
        force: bool,
        #[arg(
            long,
            default_value = "2024",
            help = "Rust edition（仅 rust/rust-workspace 层生效；允许 2015/2018/2021/2024）"
        )]
        edition: String,
        #[arg(
            long,
            default_value = "nightly-2026-12-15",
            help = "Rust toolchain channel（允许 stable/beta/nightly 或版本号）"
        )]
        channel: String,
        #[arg(
            long,
            default_value_t = false,
            help = "使用 sccache 编译缓存（默认关；传 --sccache 开启）"
        )]
        sccache: bool,
        #[arg(long = "no-lld", action = clap::ArgAction::SetFalse, default_value_t = true, help = "使用 lld 链接器（默认开；传 --no-lld 关闭）")]
        lld: bool,
        #[arg(long, help = "中文编程：允许中文标识符/字面量，关闭相关命名 lint")]
        chinese: bool,
        #[arg(
            long = "repo-lang",
            help = "仓库主语言：zh 中文 / en 英文（统一驱动模板文案、提交主题语言与 CI 工作流语言门禁）"
        )]
        repo_lang: Option<String>,
        #[arg(
            long = "skill-lang",
            hide = true,
            help = "[兼容旧参数] 等价于 --repo-lang"
        )]
        skill_lang: Option<String>,
        #[arg(long = "no-commit-zh", action = clap::ArgAction::SetFalse, default_value_t = true, hide = true, help = "[兼容旧参数] 若未显式传 --repo-lang / --skill-lang，则将仓库主语言设为 en")]
        commit_zh: bool,
        #[arg(
            long = "commit-and-push",
            default_value_t = false,
            help = "阶段性完工与收尾时是否要求自动提交并推送（默认关，传 --commit-and-push 开启）"
        )]
        commit_and_push: bool,
        #[arg(
            long,
            value_delimiter = ',',
            help = "选择的技能，逗号分隔如 commit,caveman；默认全部"
        )]
        skills: Option<Vec<String>>,
    },
    #[command(
        about = "仓库级初始化：工作区链接、仓库级 Git 配置与子模块补缺",
        long_about = "仓库级初始化：工作区链接、仓库级 Git 配置与子模块补缺\n\n不依赖模板目录；供 `just doctor --fix` 调用，也可单独使用。"
    )]
    Repo {
        #[command(subcommand)]
        cmd: RepoCommand,
    },
    #[command(about = "安装与配置 MCP 服务器（机器级，跨项目共用）")]
    Mcp {
        #[command(subcommand)]
        cmd: McpCommand,
    },
    #[command(
        about = "提交门禁：约定式提交校验、禁止代码注释门禁与 git 钩子安装",
        long_about = "提交门禁：约定式提交校验、禁止代码注释门禁与 git 钩子安装\n\n门禁内置于本 CLI，无独立二进制；参数原样透传： `audit`（默认）、`fmt`、`commit-msg <文件>`、`check-comments`、`hook pre-commit|commit-msg|pre-push`、 `hooks install`、`selftest`。"
    )]
    Gate {
        #[arg(
            trailing_var_arg = true,
            allow_hyphen_values = true,
            help = "透传给门禁的参数"
        )]
        args: Vec<String>,
    },
    #[command(
        about = "子仓库：读取机器可读的登记表，渲染清单或做健康体检",
        long_about = "子仓库：读取机器可读的登记表，渲染清单或做健康体检\n\n登记表是子仓库的唯一事实源，与子仓库同步技能读的是同一份文件。"
    )]
    Subrepo {
        #[command(subcommand)]
        cmd: SubrepoCommand,
    },
    #[command(
        about = "依赖迁移水位线：检查 .pengj-templates/migrations.toml 与当前实际依赖指针的一致性",
        long_about = "依赖迁移水位线：检查 .pengj-templates/migrations.toml 与当前实际依赖指针的一致性\n\n不依赖模板目录；退出码分级与 subrepo check 一致：0 全部通过，1 有失败项，2 仅有警告项。"
    )]
    Migration {
        #[command(subcommand)]
        cmd: MigrationCommand,
    },
    #[command(
        about = "工作树：共享编译目录的推导与校验、按名新建工作树",
        long_about = "工作树：共享编译目录的推导与校验、按名新建工作树\n\n共享目录就是主工作树的 `target/`（取 `git worktree list` 第一条）， 同一仓库的所有工作树推出同一个值，构建配方与自检读同一个值。"
    )]
    Worktree {
        #[command(subcommand)]
        cmd: WorktreeCommand,
    },
    #[command(
        about = "Rust 编译产物修剪（target prune）：按龄与自适应低盘压回收陈旧产物，保留近期已编译依赖",
        long_about = "Rust 编译产物修剪（target prune）：按龄与自适应低盘压回收陈旧产物，保留近期已编译依赖\n\n不依赖模板目录；启用 worktree 层时自动作用于主工作树的共享编译目录。"
    )]
    Target {
        #[command(subcommand)]
        cmd: TargetCommand,
    },

    #[command(about = "声明式测试分区规划与执行（读取 .pengj-templates/test-partitions.toml）")]
    TestPart {
        #[command(subcommand)]
        cmd: TestPartCommand,
    },
    #[command(
        about = "项目环境自检：按 manifest 启用的层与原型检查工具链、原型缺层、Cargo 编译基线、提交钩子、工作区链接、子仓库与共享编译目录",
        long_about = "项目环境自检：按 manifest 启用的层与原型检查工具链、原型缺层、Cargo 编译基线、提交钩子、工作区链接、子仓库与共享编译目录\n\n不依赖模板目录；以 `.pengj-templates/manifest.json` 为唯一事实源。 退出码：0 无错误（允许存在警告），1 存在错误。"
    )]
    Doctor {
        #[arg(short, long, default_value = ".", help = "项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(
            long,
            help = "本地修复模式：激活提交钩子、补齐工作区链接与共享编译目录，并以只增不改方式补齐缺失的 Cargo 编译基线（永不联网）"
        )]
        fix: bool,
        #[arg(
            long,
            help = "覆盖输出语言：zh / en（默认取 manifest.options.repo_lang，缺省 zh）"
        )]
        lang: Option<String>,
        #[arg(long, help = "以 JSON 格式输出结构化报告（键名恒为英文）")]
        json: bool,
    },
    #[command(
        about = "一键装机：按 manifest 启用的层安装缺失工具链、拉齐子模块并完成本地初始化",
        long_about = "一键装机：按 manifest 启用的层安装缺失工具链、拉齐子模块并完成本地初始化\n\n不依赖模板目录；以 `.pengj-templates/manifest.json` 为唯一事实源。 退出码：0 全部就绪或仅含告警，1 存在失败步骤。"
    )]
    Setup {
        #[arg(short, long, default_value = ".", help = "项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(
            long = "dry-run",
            help = "仅计算并打印装机计划，不执行任何下载、安装或写入"
        )]
        dry_run: bool,
        #[arg(
            long,
            alias = "ci",
            conflicts_with = "no_ephemeral",
            help = "强制按临时受限环境执行（自动关闭 Rust 增量编译）"
        )]
        ephemeral: bool,
        #[arg(
            long = "no-ephemeral",
            conflicts_with = "ephemeral",
            help = "禁止临时受限环境优化（覆盖 CI 与磁盘空间自动探测）"
        )]
        no_ephemeral: bool,
        #[arg(
            long,
            help = "覆盖输出语言：zh / en（默认取 manifest.options.repo_lang，缺省 zh）"
        )]
        lang: Option<String>,
        #[arg(long, help = "以 JSON 格式输出结构化报告（键名恒为英文）")]
        json: bool,
    },
    #[command(
        about = "立即检查 CLI 是否有新版本（同步联网，不写提示状态之外的任何东西）",
        long_about = "立即检查 CLI 是否有新版本（同步联网，不写提示状态之外的任何东西）\n\n日常运行时由后台异步检查代替，这条命令用于脚本或想立刻知道答案的场合。"
    )]
    CheckUpdate {
        #[arg(long, help = "以 JSON 格式输出（供脚本/自动化消费）")]
        json: bool,
        #[arg(long, help = "联网超时（秒，默认 8）")]
        timeout: Option<u64>,
    },
    #[command(
        name = "__update-check",
        hide = true,
        about = "后台更新检查本体（内部使用，不由用户直接调用）"
    )]
    BackgroundUpdateCheck,
    #[command(
        name = "self",
        about = "更新本工具自身（二进制 + 运行时模板）",
        long_about = "更新本工具自身（二进制 + 运行时模板）\n\n与 `update` 是两层事：`update` 把模板同步进项目，`self update` 换的是 装在机器上的这个程序。默认取 GitHub Releases 的最新版，`--from-source` 用当前工作区的构建产物（拿得到未发布的改动）。"
    )]
    SelfCmd {
        #[command(subcommand)]
        cmd: SelfCommand,
    },
}

#[derive(Subcommand, Clone)]
enum McpCommand {
    #[command(about = "列出配方目录中的服务器及其在本机的状态")]
    List {
        #[arg(long, help = "以 JSON 数组输出（供脚本消费）")]
        json: bool,
    },
    #[command(about = "安装主体并注册到客户端全局配置")]
    Add {
        #[arg(help = "服务器名（见 `mcp list`）")]
        name: String,
        #[arg(
            long,
            value_delimiter = ',',
            help = "目标客户端，逗号分隔；默认全部（workbuddy,opencode,claude-code,agy,trae）"
        )]
        clients: Vec<String>,
        #[arg(long, help = "只写配置，跳过主体安装")]
        skip_install: bool,
        #[arg(long, help = "只打印计划，不落盘")]
        dry_run: bool,
        #[arg(long, help = "附属产物的源目录（对应仓库副本的根目录）")]
        source_root: Option<PathBuf>,
        #[arg(long, help = "同时拷贝附属产物（如 RenderDoc UI 扩展）")]
        with_side: bool,
        #[arg(
            long = "enable-app",
            help = "同时改写第三方程序配置以启用（如 RenderDoc AlwaysLoad_Extensions）"
        )]
        enable_app: bool,
    },
    #[command(about = "从所有客户端配置中移除")]
    Remove {
        name: String,
        #[arg(long, help = "同时卸载主体（uv tool uninstall）")]
        purge: bool,
    },
    #[command(about = "打印某客户端可粘贴的配置片段")]
    Print {
        name: String,
        #[arg(long, help = "客户端 id（默认 workbuddy）")]
        client: Option<String>,
    },
    #[command(about = "巡检客户端配置并做真实握手")]
    Doctor {
        #[arg(long, help = "只检查指定服务器")]
        server: Option<String>,
        #[arg(long, default_value_t = 8, help = "单步握手超时（秒）")]
        timeout: u64,
        #[arg(long = "static-only", help = "只做静态检查，不起进程")]
        static_only: bool,
        #[arg(long, help = "就地清理死链条目")]
        fix: bool,
        #[arg(long, help = "以 JSON 输出（供脚本消费）")]
        json: bool,
    },
}

#[derive(Subcommand, Clone)]
enum SubrepoCommand {
    #[command(
        about = "把登记表渲染成人类可读的清单（名称、相对路径、依赖模式、上游跟踪分支）",
        long_about = "把登记表渲染成人类可读的清单（名称、相对路径、依赖模式、上游跟踪分支）\n\n登记表为空或条目缺少必填字段时直接报错退出，不输出半成品。"
    )]
    List {
        #[arg(short, long, default_value = ".", help = "项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(long, help = "以 JSON 格式输出（供脚本/自动化消费）")]
        json: bool,
    },
    #[command(
        about = "对项目做子仓库体检：嵌套工作区红线、子模块就绪状态、依赖模式自洽",
        long_about = "对项目做子仓库体检：嵌套工作区红线、子模块就绪状态、依赖模式自洽\n\n退出码分级：0 全部通过，1 有失败项，2 只有警告项。"
    )]
    Check {
        #[arg(short, long, default_value = ".", help = "项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(long, help = "以 JSON 格式输出（供脚本/自动化消费）")]
        json: bool,
    },
}

#[derive(Subcommand, Clone)]
enum MigrationCommand {
    #[command(
        about = "检查当前依赖实际引用与 .pengj-templates/migrations.toml 水位线是否一致",
        long_about = "检查当前依赖实际引用与 .pengj-templates/migrations.toml 水位线是否一致\n\n退出码分级：0 全部通过，1 有失败项，2 仅有警告项。"
    )]
    Check {
        #[arg(short, long, default_value = ".", help = "项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(long, help = "以 JSON 格式输出（供脚本/自动化消费）")]
        json: bool,
    },
}

#[derive(Subcommand, Clone)]
enum WorktreeCommand {
    #[command(about = "打印共享编译目录的绝对路径（构建配方与自检都读这个值，不各自推导）")]
    TargetDir {
        #[arg(short, long, default_value = ".", help = "项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(long, help = "目录缺失时顺手创建（只补缺、不覆盖）")]
        ensure: bool,
        #[arg(long, help = "以 JSON 格式输出（供脚本消费）")]
        json: bool,
    },
    #[command(
        about = "校验共享编译目录：存在、可写、没有指向别处的覆盖值",
        long_about = "校验共享编译目录：存在、可写、没有指向别处的覆盖值\n\n退出码：0 就绪，1 缺失或不可写，2 就绪但被环境变量指向了别处。"
    )]
    Check {
        #[arg(short, long, default_value = ".", help = "项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(long, help = "修复模式：创建缺失的目录（只补缺、不覆盖）")]
        fix: bool,
        #[arg(long, help = "以 JSON 格式输出（供脚本消费）")]
        json: bool,
    },
    #[command(
        about = "新建工作树：分支 + 目录一次做完，接线共享编译目录并补齐子模块",
        long_about = "新建工作树：分支 + 目录一次做完，接线共享编译目录并补齐子模块\n\n目录建在主仓同级、以主仓目录名为前缀；目标已存在时明确报错。"
    )]
    Create {
        #[arg(help = "工作树名称（同时作为分支名与目录后缀）")]
        name: String,
        #[arg(short, long, default_value = ".", help = "主仓目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(long, help = "以 JSON 格式输出（供脚本消费）")]
        json: bool,
    },
}

#[derive(Subcommand, Clone)]
enum TestPartCommand {
    #[command(about = "列出所有声明式测试分区及其包含的 crate")]
    List {
        #[arg(long, default_value = ".", help = "目标项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(long, help = "输出 JSON")]
        json: bool,
    },
    #[command(about = "根据 git diff 与 Cargo 反向依赖图计算受影响的测试分区")]
    Plan {
        #[arg(long, default_value = ".", help = "目标项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(long, help = "对比基线（commit SHA 或分支名）")]
        base: Option<String>,
        #[arg(long, default_value = "HEAD", help = "目标提交（默认 HEAD）")]
        head: String,
        #[arg(long, help = "纳入本机工作区未提交变动")]
        include_working_tree: bool,
        #[arg(
            long = "changed-files-file",
            value_name = "PATH",
            help = "从文件逐行读取变更路径计算受影响分区（无需调用 git diff）"
        )]
        changed_files_file: Option<PathBuf>,
        #[arg(long, help = "强制选择全部分区")]
        force_all: bool,
        #[arg(
            long,
            default_value = "json",
            help = "输出格式：json / gha-matrix / names"
        )]
        format: String,
    },
    #[command(about = "执行单个命名测试分区")]
    Run {
        #[arg(long, default_value = ".", help = "目标项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(long, help = "分区名称")]
        partition: String,
        #[arg(
            long,
            default_value = "default",
            help = "cargo-nextest 配置档（default / fast / ci）"
        )]
        profile: String,
        #[arg(long, help = "同步运行该分区库包的文档测试（cargo test --doc）")]
        with_doc: bool,
        #[arg(long, help = "通过 bque run -- 排队执行 cargo 命令")]
        bque: bool,
        #[arg(long, help = "仅打印待执行命令，不真正运行")]
        dry_run: bool,
        #[arg(last = true, help = "透传给 cargo nextest run 的额外参数")]
        extra_args: Vec<String>,
    },
    #[command(
        about = "本机按需测试：自动计算并默认按精确受影响 crate（及模块映射）运行，PR 档自动放行改动测试"
    )]
    Affected {
        #[arg(long, default_value = ".", help = "目标项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(long, help = "对比基线（默认自动探测 origin/main / main / HEAD~1）")]
        base: Option<String>,
        #[arg(
            long,
            default_value = "pr",
            help = "cargo-nextest 配置档（pr / fast / default / ci）"
        )]
        profile: String,
        #[arg(
            long = "partition-level",
            default_value_t = false,
            help = "回退到整分区运行（关闭默认精确 crate 级裁剪）"
        )]
        partition_level: bool,
        #[arg(long, help = "同步运行受影响分区库包的文档测试")]
        with_doc: bool,
        #[arg(long, help = "通过 bque run -- 排队执行 cargo 命令")]
        bque: bool,
        #[arg(long, help = "仅预览受影响分区与命令，不真正运行")]
        dry_run: bool,
        #[arg(last = true, help = "透传给 cargo nextest run 的额外参数")]
        extra_args: Vec<String>,
    },
    #[command(about = "本机按需静态检查：自动计算并仅对受影响 crate 运行 cargo clippy --no-deps")]
    ClippyAffected {
        #[arg(long, default_value = ".", help = "目标项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(long, help = "对比基线（默认自动探测 origin/main / main / HEAD~1）")]
        base: Option<String>,
        #[arg(long, help = "通过 bque run -- 排队执行 cargo 命令")]
        bque: bool,
        #[arg(long, help = "仅预览受影响包与命令，不真正运行")]
        dry_run: bool,
        #[arg(last = true, help = "透传给 clippy lint 的额外参数")]
        extra_args: Vec<String>,
    },
}

#[derive(Subcommand, Clone)]
enum TargetCommand {
    #[command(about = "按龄与自适应低盘压修剪 target/ 陈旧产物（绝不误删近期已编译依赖）")]
    Prune {
        #[arg(
            short,
            long,
            default_value = ".",
            help = "项目目录（默认当前目录；传入 --target-dir 时忽略）"
        )]
        dir: PathBuf,
        #[arg(
            long = "target-dir",
            value_name = "PATH",
            help = "直接指定独立的 Cargo target/ 目录路径（用于 .dagu-verify/target/<repo> 等独立共享缓存）"
        )]
        target_dir: Option<PathBuf>,
        #[arg(
            long,
            help = "自动模式：走冷却期（默认 1 天）与低盘压快路径；遇 CI / 锁忙静默跳过"
        )]
        auto: bool,
        #[arg(
            long = "dry-run",
            help = "预览模式：仅统计预计可回收空间，不删除任何文件"
        )]
        dry_run: bool,
        #[arg(
            long = "keep-days",
            help = "活跃依赖产物保留天数（默认 14，可由 PENGJ_TARGET_KEEP_DAYS 覆盖）"
        )]
        keep_days: Option<u64>,
        #[arg(
            long = "incremental-keep-days",
            help = "incremental/ 增量会话保留天数（默认 3）"
        )]
        incremental_keep_days: Option<u64>,
        #[arg(
            long = "max-size",
            help = "单仓 target/ 容量上限（如 20G、512M；默认 20G，可由 PENGJ_TARGET_MAX_GB 覆盖）"
        )]
        max_size: Option<String>,
        #[arg(
            long = "cooldown-days",
            help = "`--auto` 冷却周期天数（默认 1，可由 PENGJ_TARGET_COOLDOWN_DAYS 覆盖）"
        )]
        cooldown_days: Option<u64>,
        #[arg(
            long = "hot-protect-hours",
            help = "常规热产物保护窗口小时数（默认 24，可由 PENGJ_TARGET_HOT_HOURS 覆盖）"
        )]
        hot_protect_hours: Option<u64>,
        #[arg(
            long = "extra-dir",
            value_name = "RELPATH",
            help = "额外纳入按龄/LRU 回收的 target/ 相对子目录（如 debug/test-data，可重复，亦可由 PENGJ_TARGET_EXTRA_DIRS 指定）"
        )]
        extra_dirs: Vec<String>,
        #[arg(
            long,
            help = "覆盖输出语言：zh / en（默认取 manifest.options.repo_lang，缺省 zh）"
        )]
        lang: Option<String>,
        #[arg(long, help = "以 JSON 格式输出结构化报告（键名恒为英文）")]
        json: bool,
    },
    #[command(
        about = "跨仓批量清扫工作区根目录下所有项目 target/ 及 .dagu-verify/target/*（默认跳过符号链接防跨盘重复）"
    )]
    Sweep {
        #[arg(
            long = "root",
            value_name = "DIR",
            help = "待扫描的工作区根目录（可重复传入，默认当前目录）"
        )]
        roots: Vec<PathBuf>,
        #[arg(long = "follow-links", help = "是否穿透符号链接目录（默认 false）")]
        follow_links: bool,
        #[arg(
            long,
            help = "自动模式：走冷却期与低盘压快路径；仅在实际回收空间时打印单行摘要"
        )]
        auto: bool,
        #[arg(
            long = "dry-run",
            help = "预览模式：仅统计预计可回收空间，不删除任何文件"
        )]
        dry_run: bool,
        #[arg(long = "keep-days", help = "活跃依赖产物保留天数（默认 14）")]
        keep_days: Option<u64>,
        #[arg(
            long = "incremental-keep-days",
            help = "incremental/ 增量会话保留天数（默认 3）"
        )]
        incremental_keep_days: Option<u64>,
        #[arg(
            long = "max-size",
            help = "单仓 target/ 容量上限（如 20G、512M；默认 20G）"
        )]
        max_size: Option<String>,
        #[arg(long = "cooldown-days", help = "`--auto` 冷却周期天数（默认 1）")]
        cooldown_days: Option<u64>,
        #[arg(
            long = "hot-protect-hours",
            help = "常规热产物保护窗口小时数（默认 24）"
        )]
        hot_protect_hours: Option<u64>,
        #[arg(
            long = "extra-dir",
            value_name = "RELPATH",
            help = "额外纳入回收的相对子目录（可重复）"
        )]
        extra_dirs: Vec<String>,
        #[arg(long, help = "覆盖输出语言：zh / en（默认 zh）")]
        lang: Option<String>,
        #[arg(long, help = "以 JSON 格式输出结构化报告")]
        json: bool,
    },
    #[command(
        about = "管理本机 OS 级无人值守定时清扫（Windows Task Scheduler / Linux systemd --user / crontab）"
    )]
    Schedule {
        #[command(subcommand)]
        command: TargetScheduleCommand,
    },
}

#[derive(Subcommand, Clone)]
enum TargetScheduleCommand {
    #[command(
        about = "安装或更新本机定时清扫任务（默认每 6 小时后台静默执行 target sweep --auto）"
    )]
    Install {
        #[arg(
            long = "root",
            value_name = "DIR",
            required = true,
            help = "待定时清扫的工作区根目录（可重复传入）"
        )]
        roots: Vec<PathBuf>,
        #[arg(long = "interval-hours", default_value_t = pengj_core::DEFAULT_SCHEDULE_INTERVAL_HOURS, help = "调度间隔小时数（1..=24，默认 6）")]
        interval_hours: u32,
        #[arg(long = "follow-links", help = "是否穿透符号链接目录（默认 false）")]
        follow_links: bool,
        #[arg(long = "max-size", help = "可选覆盖单仓容量上限（如 20G）")]
        max_size: Option<String>,
        #[arg(long = "keep-days", help = "可选覆盖活跃产物保留天数")]
        keep_days: Option<u64>,
        #[arg(long = "cooldown-days", help = "可选覆盖自动冷却天数")]
        cooldown_days: Option<u64>,
        #[arg(long, help = "覆盖输出语言：zh / en（默认 zh）")]
        lang: Option<String>,
        #[arg(long, help = "以 JSON 格式输出状态")]
        json: bool,
    },
    #[command(about = "查看本机定时清扫任务状态与最近一次执行记录")]
    Status {
        #[arg(long, help = "覆盖输出语言：zh / en（默认 zh）")]
        lang: Option<String>,
        #[arg(long, help = "以 JSON 格式输出状态")]
        json: bool,
    },
    #[command(about = "卸载本机定时清扫任务与包装脚本")]
    Remove {
        #[arg(long, help = "覆盖输出语言：zh / en（默认 zh）")]
        lang: Option<String>,
        #[arg(long, help = "以 JSON 格式输出状态")]
        json: bool,
    },
}

#[derive(Subcommand, Clone)]
enum RepoCommand {
    #[command(about = "检查工作区链接与仓库级配置（缺失或冲突时退出码非 0）")]
    Status {
        #[arg(short, long, default_value = ".", help = "项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(
            long = "link",
            value_name = "LINK=TARGET",
            help = "追加或覆盖链接，格式 <link>=<target>（相对项目根，可重复）"
        )]
        links: Vec<String>,
        #[arg(long, help = "以 JSON 格式输出（供脚本/自动化消费）")]
        json: bool,
    },
    #[command(about = "创建缺失的工作区链接并补齐仓库级配置（幂等，不覆盖已有内容）")]
    Init {
        #[arg(short, long, default_value = ".", help = "项目目录（默认当前目录）")]
        dir: PathBuf,
        #[arg(
            long = "link",
            value_name = "LINK=TARGET",
            help = "追加或覆盖链接，格式 <link>=<target>（相对项目根，可重复）"
        )]
        links: Vec<String>,
        #[arg(
            long,
            help = "跳过子模块补缺（默认在存在 .gitmodules 时只初始化未初始化的子模块）"
        )]
        no_submodules: bool,
        #[arg(long, help = "以 JSON 格式输出（供脚本/自动化消费）")]
        json: bool,
    },
}

#[derive(Subcommand, Clone)]
enum SelfCommand {
    #[command(about = "升级安装根下的 CLI 与模板（默认最新发布版；--from-source 用本机构建）")]
    Update {
        #[arg(
            long = "from-source",
            help = "用当前工作区的源码构建后安装，而不是下载发布包"
        )]
        from_source: bool,
        #[arg(
            long,
            value_name = "VERSION",
            help = "指定版本（回滚用；缺省取最新发布版）"
        )]
        version: Option<String>,
        #[arg(long, help = "同版本也重装、允许降级")]
        force: bool,
        #[arg(long = "dry-run", help = "只打印计划，不落盘")]
        dry_run: bool,
        #[arg(long = "no-path-refresh", help = "不刷新 PATH 上的其它副本")]
        no_path_refresh: bool,
        #[arg(
            long,
            value_name = "DIR",
            help = "--from-source 的工作区根（缺省从当前目录向上找）"
        )]
        workspace: Option<PathBuf>,
        #[arg(
            long,
            value_name = "SECONDS",
            help = "查询版本的联网超时（秒，默认 8）"
        )]
        timeout: Option<u64>,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    if matches!(cli.command, Command::BackgroundUpdateCheck) {
        std::process::exit(update::run_background());
    }
    let skip = cli.no_update_check
        || matches!(
            cli.command,
            Command::Gate { .. }
                | Command::CheckUpdate { .. }
                | Command::SelfCmd { .. }
                | Command::Target { .. }
                | Command::TestPart { .. }
        );
    update::begin(skip);
    let result = run(cli);
    update::finish();
    result
}

fn run(cli: Cli) -> anyhow::Result<()> {
    if let Command::CheckUpdate { json, timeout } = &cli.command {
        let options = update::CheckOptions {
            json: *json,
            timeout: *timeout,
        };
        update::run_check(&options)?;
        return Ok(());
    }
    if let Command::Repo { cmd } = &cli.command {
        return cmd_repo(cmd.clone());
    }
    if let Command::Fleet(args) = &cli.command {
        return fleet::cmd_fleet(args);
    }
    if let Command::SelfCmd { cmd } = &cli.command {
        return cmd_self(cmd.clone());
    }
    if let Command::Mcp { cmd } = &cli.command {
        return cmd_mcp(cmd.clone());
    }
    if let Command::Gate { args } = &cli.command {
        let code =
            pengj_gate::cli::run(args).map_err(|message| anyhow::anyhow!("[gate] {message}"))?;
        if code != 0 {
            update::exit(i32::from(code));
        }
        return Ok(());
    }
    if let Command::Subrepo { cmd } = &cli.command {
        return cmd_subrepo(cmd.clone());
    }
    if let Command::Migration { cmd } = &cli.command {
        return cmd_migration(cmd.clone());
    }
    if let Command::Worktree { cmd } = &cli.command {
        return cmd_worktree(cmd.clone());
    }
    if let Command::Target { cmd } = &cli.command {
        return cmd_target(cmd.clone());
    }
    if let Command::TestPart { cmd } = &cli.command {
        return cmd_test_part(cmd.clone());
    }
    if let Command::Doctor {
        dir,
        fix,
        lang,
        json,
    } = &cli.command
    {
        return cmd_doctor(dir, *fix, lang.as_deref(), *json);
    }
    if let Command::Setup {
        dir,
        dry_run,
        ephemeral,
        no_ephemeral,
        lang,
        json,
    } = &cli.command
    {
        return cmd_setup(
            dir,
            *dry_run,
            *ephemeral,
            *no_ephemeral,
            lang.as_deref(),
            *json,
        );
    }
    if let Command::ListArchetypes { json } = &cli.command {
        return cmd_list_archetypes(*json);
    }
    let templates = load_templates(&cli.templates)?;
    match cli.command {
        Command::ListLayers { json } => cmd_list_layers(&templates, json),
        Command::ListArchetypes { .. } => {
            unreachable!("list-archetypes 子命令已在加载模板前分发")
        }
        Command::Create {
            name,
            archetype,
            visibility,
            layers,
            edition,
            channel,
            sccache,
            lld,
            chinese,
            repo_lang,
            skill_lang,
            commit_zh,
            commit_and_push,
            skills,
            output,
        } => {
            let effective_repo_lang = resolve_cli_repo_lang(repo_lang, skill_lang, commit_zh)?;
            let archetype_selection =
                resolve_cli_archetype_selection(archetype.as_deref(), visibility.as_deref())?;
            cmd_create(
                &templates,
                &name,
                archetype_selection,
                &layers,
                &edition,
                &channel,
                sccache,
                lld,
                chinese,
                &effective_repo_lang,
                commit_and_push,
                skills.as_deref(),
                &output,
            )
        }
        Command::Update {
            dir,
            dirs,
            sync_skills,
            reset_skills,
        } => {
            let targets = match dirs {
                Some(ds) if !ds.is_empty() => ds,
                _ => vec![dir],
            };
            for d in &targets {
                if targets.len() > 1 {
                    println!(
                        "\n==================== 更新项目: {} ====================",
                        d.display()
                    );
                }
                cmd_update(&templates, d, sync_skills, reset_skills)?;
            }
            Ok(())
        }
        Command::AddLayer {
            dir,
            layers,
            sync_skills,
        } => cmd_add_layer(&templates, &dir, &layers, sync_skills),
        Command::Audit {
            dir,
            dirs,
            diff,
            json,
        } => {
            let targets = match dirs {
                Some(ds) if !ds.is_empty() => ds,
                _ => vec![dir],
            };
            let mut any_violations = false;
            for d in &targets {
                if targets.len() > 1 && !json {
                    println!(
                        "\n==================== 巡检项目: {} ====================",
                        d.display()
                    );
                }
                let has_violations = cmd_audit(&templates, d, diff, json)?;
                if has_violations {
                    any_violations = true;
                }
            }
            if any_violations {
                update::exit(1);
            }
            Ok(())
        }
        Command::CheckLang { dir, lang, json } => {
            let override_lang = match lang.as_deref() {
                None => None,
                Some("zh") => Some(pengj_core::Lang::Zh),
                Some("en") => Some(pengj_core::Lang::En),
                Some(other) => anyhow::bail!("无效语言：{other}（可选 zh/en）"),
            };
            let has_violations = cmd_check_lang(&dir, override_lang, json)?;
            if has_violations {
                update::exit(1);
            }
            Ok(())
        }
        Command::Adopt {
            dir,
            archetype,
            visibility,
            layers,
            force,
            edition,
            channel,
            sccache,
            lld,
            chinese,
            repo_lang,
            skill_lang,
            commit_zh,
            commit_and_push,
            skills,
        } => {
            let effective_repo_lang = resolve_cli_repo_lang(repo_lang, skill_lang, commit_zh)?;
            let archetype_selection =
                resolve_cli_archetype_selection(archetype.as_deref(), visibility.as_deref())?;
            cmd_adopt(
                &templates,
                &dir,
                archetype_selection,
                &layers,
                force,
                &edition,
                &channel,
                sccache,
                lld,
                chinese,
                &effective_repo_lang,
                commit_and_push,
                skills.as_deref(),
            )
        }
        Command::Repo { .. } => unreachable!("repo 子命令已在加载模板前分发"),
        Command::Fleet(_) => unreachable!("fleet 子命令已在加载模板前分发"),
        Command::Mcp { .. } => unreachable!("mcp 子命令已在加载模板前分发"),
        Command::Gate { .. } => unreachable!("gate 子命令已在加载模板前分发"),
        Command::Subrepo { .. } => unreachable!("subrepo 子命令已在加载模板前分发"),
        Command::Migration { .. } => unreachable!("migration 子命令已在加载模板前分发"),
        Command::Target { .. } => unreachable!("target 子命令已在加载模板前分发"),
        Command::TestPart { .. } => unreachable!("test-part 子命令已在加载模板前分发"),
        Command::Worktree { .. } => unreachable!("worktree 子命令已在加载模板前分发"),
        Command::Doctor { .. } => unreachable!("doctor 子命令已在加载模板前分发"),
        Command::Setup { .. } => unreachable!("setup 子命令已在加载模板前分发"),
        Command::CheckUpdate { .. } => unreachable!("check-update 子命令已在加载模板前分发"),
        Command::SelfCmd { .. } => unreachable!("self 子命令已在加载模板前分发"),
        Command::BackgroundUpdateCheck => unreachable!("后台更新检查已在入口处分发"),
    }
}

fn cmd_list_layers(templates: &pengj_core::Templates, json: bool) -> anyhow::Result<()> {
    let layers = templates.list_layers().context("读取层列表失败")?;
    if json {
        println!("{}", serde_json::to_string_pretty(&layers)?);
        return Ok(());
    }
    if layers.is_empty() {
        if json {
            println!("[]");
            return Ok(());
        }
        anyhow::bail!(
            "模板根 {} 下没有任何层目录（含 layer.toml 的子目录）——--templates 要指向 templates/ 本身，而不是仓库根",
            templates.root().display()
        );
    }
    println!("{:<10} {:<16} {:<40} 文件数", "ID", "名称", "描述");
    for l in layers {
        let deps = if l.depends.is_empty() {
            "-".to_string()
        } else {
            l.depends.join(",")
        };
        let skills = if l.skills.is_empty() {
            "-".to_string()
        } else {
            l.skills.join(",")
        };
        println!(
            "{:<10} {:<16} {:<40} {}  (依赖: {}  配套技能: {})",
            l.id, l.name, l.description, l.file_count, deps, skills
        );
    }
    Ok(())
}

fn cmd_list_archetypes(json: bool) -> anyhow::Result<()> {
    let archetypes = pengj_core::list_archetypes();
    if json {
        println!("{}", serde_json::to_string_pretty(&archetypes)?);
        return Ok(());
    }
    println!("{:<20} {:<24} 说明", "ID", "名称");
    for a in archetypes {
        println!("{:<20} {:<24} {}", a.id, a.name, a.description);
        println!("  public : {}", a.public_layers.join(", "));
        println!("  private: {}", a.private_layers.join(", "));
    }
    Ok(())
}

fn resolve_cli_archetype_selection(
    archetype: Option<&str>,
    visibility: Option<&str>,
) -> anyhow::Result<Option<(pengj_core::Archetype, pengj_core::Visibility)>> {
    match (archetype, visibility) {
        (Some(arch_raw), Some(vis_raw)) => {
            let arch = pengj_core::Archetype::parse(arch_raw)?;
            let vis = pengj_core::Visibility::parse(vis_raw)?;
            Ok(Some((arch, vis)))
        }
        (Some(_), None) => {
            anyhow::bail!("指定 --archetype 时必须显式指定 --visibility（可选 public / private）")
        }
        (None, Some(_)) => {
            anyhow::bail!("--visibility 仅与 --archetype 配合使用")
        }
        (None, None) => Ok(None),
    }
}

fn resolve_cli_repo_lang(
    repo_lang: Option<String>,
    skill_lang: Option<String>,
    commit_zh: bool,
) -> anyhow::Result<String> {
    let raw = match (repo_lang, skill_lang) {
        (Some(v), _) => v,
        (None, Some(v)) => v,
        (None, None) => {
            if !commit_zh {
                "en".to_string()
            } else {
                "zh".to_string()
            }
        }
    };
    let normalized = raw.trim().to_ascii_lowercase();
    if !matches!(normalized.as_str(), "zh" | "en") {
        anyhow::bail!("无效 repo-lang：{raw}（可选 zh/en）");
    }
    Ok(normalized)
}

#[allow(clippy::too_many_arguments)]
fn cmd_create(
    templates: &pengj_core::Templates,
    name: &str,
    archetype_selection: Option<(pengj_core::Archetype, pengj_core::Visibility)>,
    layers: &[String],
    edition: &str,
    channel: &str,
    sccache: bool,
    lld: bool,
    chinese: bool,
    repo_lang: &str,
    commit_and_push: bool,
    skills: Option<&[String]>,
    output: &Path,
) -> anyhow::Result<()> {
    if archetype_selection.is_none() && layers.is_empty() {
        anyhow::bail!(
            "至少需要指定 --archetype <原型> --visibility <public|private> 或 --layers <层列表>，例如 --layers rust"
        );
    }
    if !["2015", "2018", "2021", "2024"].contains(&edition) {
        anyhow::bail!("无效 edition：{edition}（可选 2015/2018/2021/2024）");
    }
    if channel.is_empty() {
        anyhow::bail!("channel 不能为空（如 stable/nightly/1.82.0）");
    }
    if !["zh", "en"].contains(&repo_lang) {
        anyhow::bail!("无效 repo-lang：{repo_lang}（可选 zh/en）");
    }
    let selected_skills: Vec<String> = skills
        .map(|s| s.iter().filter(|x| !x.is_empty()).cloned().collect())
        .unwrap_or_default();
    if !selected_skills.is_empty() {
        let available: Vec<String> = templates
            .list_skills()?
            .into_iter()
            .map(|s| s.name)
            .collect();
        let unknown: Vec<&String> = selected_skills
            .iter()
            .filter(|s| !available.contains(s))
            .collect();
        if !unknown.is_empty() {
            let avail_str = if available.is_empty() {
                "（无）".to_string()
            } else {
                available.join(", ")
            };
            anyhow::bail!(
                "未知技能: {}（可用技能: {}）",
                unknown
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                avail_str
            );
        }
    }
    let mut options: std::collections::BTreeMap<String, serde_json::Value> = [
        ("edition", serde_json::Value::String(edition.to_string())),
        ("channel", serde_json::Value::String(channel.to_string())),
        ("use_sccache", serde_json::Value::Bool(sccache)),
        ("use_lld", serde_json::Value::Bool(lld)),
        ("chinese_programming", serde_json::Value::Bool(chinese)),
        (
            "repo_lang",
            serde_json::Value::String(repo_lang.to_string()),
        ),
        ("commit_and_push", serde_json::Value::Bool(commit_and_push)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    if !selected_skills.is_empty() {
        options.insert("skills".to_string(), serde_json::json!(selected_skills));
    }
    let report = match archetype_selection {
        Some((archetype, visibility)) => pengj_core::generate_with_archetype(
            templates, name, archetype, visibility, layers, options, output,
        ),
        None => pengj_core::generate(templates, name, layers, options, output),
    }
    .with_context(|| format!("生成项目 {name} 失败"))?;
    println!("已生成: {}", report.project_dir);
    if let Some(arch) = &report.archetype {
        let vis = report.visibility.as_deref().unwrap_or("-");
        println!("项目原型: {arch} ({vis})");
    }
    println!("层顺序: {}", report.layers.join(" -> "));
    println!("文件数: {}", report.files.len());
    for f in &report.files {
        println!("  {f}");
    }
    Ok(())
}

fn cmd_update(
    templates: &pengj_core::Templates,
    dir: &Path,
    sync_skills: bool,
    reset_skills: bool,
) -> anyhow::Result<()> {
    let opts = pengj_core::UpdateOptions {
        sync_skills,
        reset_skills,
    };
    let report = pengj_core::update_project_with_options(templates, dir, &opts)
        .with_context(|| format!("更新项目 {} 失败", dir.display()))?;
    println!(
        "项目: {}（层: {}）",
        report.project_name,
        report.layers.join(" -> ")
    );
    println!(
        "更新 {} 个文件，新增 {} 个，未变 {} 个",
        report.updated.len(),
        report.created.len(),
        report.unchanged
    );
    for f in &report.updated {
        println!("  [更新] {f}");
    }
    for f in &report.created {
        println!("  [新增] {f}");
    }
    for c in &report.conflicted {
        println!("  [冲突] {} — {}", c.path, c.reason);
    }
    for f in &report.needs_review {
        println!("  [待复核] {f}");
    }
    for f in &report.removed {
        println!("  [移除] {f}");
    }
    for f in &report.docs_synced {
        println!("  [说明刷新] {f}（只换了模板说明块，你的配置值未被改动）");
    }
    for name in &report.dropped_skills {
        println!("  [清理] 技能 {name}（模板中已无此技能，已从技能清单移除）");
    }
    print_migrations(&report.migrations);
    Ok(())
}

fn print_migrations(notes: &[pengj_core::MigrationNote]) {
    if notes.is_empty() {
        return;
    }
    println!();
    println!("迁移提示 —— 这次更新跨过了破坏性变更，模板不会替你改，请确认：");
    for note in notes {
        println!("  * v{}：{}", note.version, note.summary);
        println!("    → {}", note.action);
    }
}

fn cmd_add_layer(
    templates: &pengj_core::Templates,
    dir: &Path,
    layers: &[String],
    sync_skills: bool,
) -> anyhow::Result<()> {
    if layers.is_empty() {
        anyhow::bail!("必须指定至少一个层，如 --layers just,bque");
    }
    let opts = pengj_core::UpdateOptions {
        sync_skills,
        ..Default::default()
    };
    let report = pengj_core::add_layers_to_project(templates, dir, layers, &opts)
        .with_context(|| format!("增量加层 {} 失败", dir.display()))?;

    println!(
        "项目: {}（层: {}）",
        report.project_name,
        report.layers.join(" -> ")
    );
    if !report.added_layers.is_empty() {
        println!("新增层: {}", report.added_layers.join(", "));
    }
    if !report.added_skills.is_empty() {
        println!("联动补齐技能: {}", report.added_skills.join(", "));
    }
    let u = &report.update;
    println!(
        "更新 {} 个文件，新增 {} 个，未变 {} 个",
        u.updated.len(),
        u.created.len(),
        u.unchanged
    );
    for f in &u.updated {
        println!("  [更新] {f}");
    }
    for f in &u.created {
        println!("  [新增] {f}");
    }
    for c in &u.conflicted {
        println!("  [冲突] {} — {}", c.path, c.reason);
    }
    for f in &u.needs_review {
        println!("  [待复核] {f}");
    }
    for f in &u.docs_synced {
        println!("  [说明刷新] {f}（只换了模板说明块，你的配置值未被改动）");
    }
    for name in &u.dropped_skills {
        println!("  [清理] 技能 {name}（模板中已无此技能，已从技能清单移除）");
    }
    print_migrations(&u.migrations);
    Ok(())
}

fn cmd_audit(
    templates: &pengj_core::Templates,
    dir: &Path,
    show_diff: bool,
    json: bool,
) -> anyhow::Result<bool> {
    let report =
        pengj_core::audit_project(templates, dir, show_diff).context("审计项目模板对齐状态失败")?;

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(report.has_violations);
    }

    println!(
        "项目: {}（层: {}）",
        report.project_name,
        report.layers.join(" -> ")
    );
    println!("------------------------------------------------------------");

    let mut in_sync_count = 0;
    let mut custom_count = 0;
    let mut upstream_newer_count = 0;
    let mut missing_count = 0;
    let mut orphan_count = 0;
    let mut violations = Vec::new();

    for item in &report.items {
        match item.status {
            pengj_core::AuditFileStatus::InSync => in_sync_count += 1,
            pengj_core::AuditFileStatus::ProjectCustomized => {
                custom_count += 1;
                println!("  [项目专属定制] {}", item.path);
            }
            pengj_core::AuditFileStatus::UpstreamNewer => {
                upstream_newer_count += 1;
                println!("  [上游有更新]   {} (可安全运行 update)", item.path);
            }
            pengj_core::AuditFileStatus::ViolatedManagedBlock => {
                violations.push(item);
                println!(
                    "  [托管块被篡改] {} (严重漂移: 受管区间内代码被下游修改)",
                    item.path
                );
            }
            pengj_core::AuditFileStatus::LocallyModifiedFile => {
                violations.push(item);
                println!(
                    "  [受管文件被改] {} (严重漂移: 模板托管文件被下游私自修改)",
                    item.path
                );
            }
            pengj_core::AuditFileStatus::MissingOnDisk => {
                missing_count += 1;
                println!("  [本地文件缺失] {} (可运行 update 补回)", item.path);
            }
            pengj_core::AuditFileStatus::OrphanInManifest => {
                orphan_count += 1;
                println!("  [上游已废弃]   {}", item.path);
            }
        }
    }

    println!("------------------------------------------------------------");
    println!(
        "统计: {} 个一致, {} 个项目合规定制, {} 个待更新, {} 个本地缺失, {} 个上游已废弃, {} 个违规漂移",
        in_sync_count,
        custom_count,
        upstream_newer_count,
        missing_count,
        orphan_count,
        violations.len()
    );
    if !report.warnings.is_empty() {
        println!("------------------------------------------------------------");
        for w in &report.warnings {
            println!("  [配置提示] {w}");
        }
    }

    if show_diff && !violations.is_empty() {
        println!("\n================== 详细漂移差异 (Diff) ==================");
        for v in &violations {
            if let Some(d) = &v.diff {
                println!("\n--- 差异: {} ---", v.path);
                print!("{d}");
            }
        }
        println!("=========================================================");
    }

    if report.has_violations {
        eprintln!("\n[警告] 检测到项目存在违规篡改模板内容！请遵循规范：");
        eprintln!("  1. 若改动具备通用价值，应反馈至上游 pengj-templates 模板；");
        eprintln!("  2. 若为项目特化环境，应迁移至托管块外「项目专属区」声明配置；");
        eprintln!("  3. 严禁下游私自保留对模板托管脚本及托管块内的 hack。\n");
    }

    Ok(report.has_violations)
}

fn cmd_check_lang(
    dir: &Path,
    override_lang: Option<pengj_core::Lang>,
    json: bool,
) -> anyhow::Result<bool> {
    let report = pengj_core::audit_project_lang(dir, override_lang)
        .context("校验项目文档语言失败（请先确认已生成项目并有 .pengj-templates/manifest.json）")?;

    if json {
        let violations = pengj_core::format_findings(&report);
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "lang": report.lang.as_str(),
                "filesChecked": report.files_checked,
                "violations": violations,
            }))?
        );
        return Ok(report.has_violations());
    }

    println!(
        "项目 {} 文档语言校验（{}）：检查 {} 个模板托管文件",
        dir.display(),
        report.lang.as_str(),
        report.files_checked
    );
    if !report.has_violations() {
        println!("通过：文案与语言轴一致。");
        return Ok(false);
    }
    eprintln!(
        "发现 {} 处文案语言违规（en 项目不得含汉字；zh 项目文案必须含中文）：",
        report.findings.len()
    );
    for line in pengj_core::format_findings(&report) {
        eprintln!("{line}");
    }
    eprintln!(
        "提示：到模板源补上 {{% if options[\"skill_lang\"] == \"en\" %}}…{{% else %}}…{{% endif %}} 双语分支，再对项目执行 update。"
    );
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
fn cmd_adopt(
    templates: &pengj_core::Templates,
    dir: &Path,
    archetype_selection: Option<(pengj_core::Archetype, pengj_core::Visibility)>,
    layers: &[String],
    force: bool,
    edition: &str,
    channel: &str,
    sccache: bool,
    lld: bool,
    chinese: bool,
    repo_lang: &str,
    commit_and_push: bool,
    skills: Option<&[String]>,
) -> anyhow::Result<()> {
    if archetype_selection.is_none() && layers.is_empty() {
        anyhow::bail!(
            "必须指定 --archetype <原型> --visibility <public|private> 或至少一个层，如 --layers common,gate,agent"
        );
    }
    let mut selected_skills: Vec<String> = Vec::new();
    if let Some(s_list) = skills {
        let available = templates.list_skills().context("读取可用技能列表失败")?;
        let avail_set: std::collections::HashSet<&str> =
            available.iter().map(|s| s.name.as_str()).collect();
        for s in s_list {
            let s_trimmed = s.trim();
            if s_trimmed.is_empty() {
                continue;
            }
            if avail_set.contains(s_trimmed) {
                selected_skills.push(s_trimmed.to_string());
            } else {
                let avail_str = available
                    .iter()
                    .map(|k| k.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                anyhow::bail!("未知的技能: \"{}\"。当前可用技能: {}", s_trimmed, avail_str);
            }
        }
    }
    let mut options: std::collections::BTreeMap<String, serde_json::Value> = [
        ("edition", serde_json::Value::String(edition.to_string())),
        ("channel", serde_json::Value::String(channel.to_string())),
        ("use_sccache", serde_json::Value::Bool(sccache)),
        ("use_lld", serde_json::Value::Bool(lld)),
        ("chinese_programming", serde_json::Value::Bool(chinese)),
        (
            "repo_lang",
            serde_json::Value::String(repo_lang.to_string()),
        ),
        ("commit_and_push", serde_json::Value::Bool(commit_and_push)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    if !selected_skills.is_empty() {
        options.insert("skills".to_string(), serde_json::json!(selected_skills));
    }

    let report = match archetype_selection {
        Some((archetype, visibility)) => pengj_core::adopt_project_with_archetype(
            templates, dir, archetype, visibility, layers, options, force,
        ),
        None => pengj_core::adopt_project(templates, dir, layers, options, force),
    }
    .context("纳管存量项目失败")?;

    println!("项目已纳管: {}", report.project_name);
    if let Some(arch) = &report.archetype {
        let vis = report.visibility.as_deref().unwrap_or("-");
        println!("项目原型: {arch} ({vis})");
    }
    println!("层顺序: {}", report.layers.join(" -> "));
    println!(
        "新增 {} 个模板文件，纳管 {} 个已有文件",
        report.created.len(),
        report.adopted.len()
    );
    for f in &report.created {
        println!("  [新增] {f}");
    }
    for f in &report.adopted {
        println!("  [纳管] {f}");
    }
    for c in &report.conflicted {
        println!("  [冲突] {} — {}", c.path, c.reason);
    }
    for f in &report.needs_review {
        println!("  [待复核] {f}");
    }
    Ok(())
}

fn load_catalog() -> anyhow::Result<pengj_mcp::Catalog> {
    let dir = std::env::var_os("PENGJ_MCP_CATALOG")
        .map(PathBuf::from)
        .or_else(|| {
            pengj_mcp::paths::config_dir()
                .ok()
                .map(|d| d.join("catalog"))
        });
    pengj_mcp::Catalog::load(dir.as_deref()).context("加载 MCP 配方目录失败")
}

fn cmd_self(cmd: SelfCommand) -> anyhow::Result<()> {
    match cmd {
        SelfCommand::Update {
            from_source,
            version,
            force,
            dry_run,
            no_path_refresh,
            workspace,
            timeout,
        } => self_update::run(&self_update::Options {
            from_source,
            version,
            force,
            dry_run,
            no_path_refresh,
            workspace,
            timeout,
        }),
    }
}

fn cmd_mcp(cmd: McpCommand) -> anyhow::Result<()> {
    let catalog = load_catalog()?;
    match cmd {
        McpCommand::List { json } => cmd_mcp_list(&catalog, json),
        McpCommand::Add {
            name,
            clients,
            skip_install,
            dry_run,
            source_root,
            with_side,
            enable_app,
        } => {
            let opts = pengj_mcp::AddOptions {
                clients,
                skip_install,
                dry_run,
                source_root,
                with_side,
                enable_app,
            };
            cmd_mcp_add(&catalog, &name, &opts)
        }
        McpCommand::Remove { name, purge } => cmd_mcp_remove(&catalog, &name, purge),
        McpCommand::Print { name, client } => cmd_mcp_print(&catalog, &name, client.as_deref()),
        McpCommand::Doctor {
            server,
            timeout,
            static_only,
            fix,
            json,
        } => cmd_mcp_doctor(server, timeout, static_only, fix, json),
    }
}

fn cmd_mcp_list(catalog: &pengj_mcp::Catalog, json: bool) -> anyhow::Result<()> {
    let list = pengj_mcp::status_list(catalog)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&list)?);
        return Ok(());
    }
    if list.is_empty() {
        println!("(配方目录为空)");
        return Ok(());
    }
    for s in list {
        println!(
            "{}  {} · {}",
            s.name,
            if s.installed {
                "主体已就绪"
            } else {
                "主体未安装"
            },
            s.install_kind
        );
        println!("  {}", s.summary);
        println!(
            "  已注册 {} 个客户端: {}",
            s.clients.len(),
            pengj_mcp::join_ids(&s.clients)
        );
    }
    Ok(())
}

fn cmd_mcp_add(
    catalog: &pengj_mcp::Catalog,
    name: &str,
    opts: &pengj_mcp::AddOptions,
) -> anyhow::Result<()> {
    let report = pengj_mcp::add(catalog, name, opts)?;
    println!("配方: {} — {}", report.name, report.summary);
    println!("安装: {}", report.install_state);
    println!("命令: {}", report.command);
    if !report.skipped_clients.is_empty() {
        println!("按配方跳过: {}", report.skipped_clients.join(", "));
    }
    println!("客户端:");
    for w in &report.writes {
        let tag = if report.dry_run {
            "预演"
        } else if w.changed {
            "写入"
        } else {
            "未变"
        };
        println!("  [{tag}] {:<12} {}", w.label, w.path);
    }
    if !report.steps.is_empty() {
        println!("附属动作:");
        for s in &report.steps {
            println!(
                "  [{}] {} — {}",
                if s.ok { "完成" } else { "跳过" },
                s.what,
                s.detail
            );
        }
    }

    let mut post: Vec<String> = Vec::new();
    for w in &report.writes {
        if let Ok(client) = pengj_mcp::find_client(&w.client) {
            for step in client.post_steps() {
                post.push(format!("{}: {step}", client.label()));
            }
        }
    }
    for step in &report.manual_steps {
        post.push(step.clone());
    }
    if !post.is_empty() {
        println!("待人工动作:");
        for (i, step) in post.iter().enumerate() {
            println!("  {}. {step}", i + 1);
        }
    }
    if report.dry_run {
        println!("（预演模式：未落盘、未安装）");
    }
    Ok(())
}

fn cmd_mcp_remove(catalog: &pengj_mcp::Catalog, name: &str, purge: bool) -> anyhow::Result<()> {
    let report = pengj_mcp::remove(catalog, name, purge)?;
    let removed: Vec<_> = report.writes.iter().filter(|w| w.changed).collect();
    if removed.is_empty() {
        println!("{name}: 没有在任何客户端配置里找到");
    } else {
        for w in removed {
            println!("  [移除] {:<12} {}", w.label, w.path);
        }
    }
    if report.purged {
        println!("已卸载主体: {name}");
    }
    if report.cache_removed {
        println!("已清理源码缓存: ~/.pengj-mcp/src/{name}");
    }
    Ok(())
}

fn cmd_mcp_print(
    catalog: &pengj_mcp::Catalog,
    name: &str,
    client: Option<&str>,
) -> anyhow::Result<()> {
    let client_id = client.unwrap_or("workbuddy");
    let adapter = pengj_mcp::find_client(client_id)?;
    let recipe = catalog.require(name)?;
    let command = pengj_mcp::resolve_command(&recipe.run.command)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| recipe.run.command.clone());
    let spec = pengj_mcp::ServerSpec {
        name: recipe.name.clone(),
        command: Some(command),
        args: recipe.run.args.clone(),
        env: recipe.run.env.clone(),
        url: recipe.run.url.clone(),
    };
    let entry = adapter.render(&spec)?;
    println!("# 客户端: {}", adapter.label());
    println!("# 文件: {}", adapter.config_path()?.display());
    println!("{}", serde_json::to_string_pretty(&entry)?);
    Ok(())
}

fn cmd_mcp_doctor(
    server: Option<String>,
    timeout: u64,
    static_only: bool,
    fix: bool,
    json: bool,
) -> anyhow::Result<()> {
    let opts = pengj_mcp::DoctorOptions {
        server,
        timeout: Duration::from_secs(timeout.max(1)),
        static_only,
        fix,
    };
    let report = pengj_mcp::doctor(&opts)?;

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        if report.problems() > 0 {
            update::exit(1);
        }
        return Ok(());
    }

    if report.checks.is_empty() {
        println!("(没有找到任何 MCP 配置条目)");
    } else {
        println!("== 客户端配置 ==");
        for c in &report.checks {
            let name = if c.name == "-" {
                "(整份配置)"
            } else {
                c.name.as_str()
            };
            println!(
                "  [{}] {:<12} {:<14} {}",
                c.status.label(),
                c.client,
                name,
                c.detail
            );
        }
    }
    if !report.fixed.is_empty() {
        println!("已清理死链: {}", report.fixed.join(", "));
    }
    if !report.handshakes.is_empty() {
        println!("== 握手校验 ==");
        for h in &report.handshakes {
            if h.ok {
                let version = h.server_version.clone().unwrap_or_default();
                println!(
                    "  [正常] {} — {} {} · {} 个工具 · {}ms",
                    h.target,
                    h.server_name.as_deref().unwrap_or("?"),
                    version,
                    h.tools,
                    h.elapsed_ms
                );
                if let Some(note) = &h.note {
                    println!("         注意: {note}");
                }
            } else {
                println!(
                    "  [失败] {} — {}",
                    h.target,
                    h.note.as_deref().unwrap_or("未知错误")
                );
            }
        }
    }

    let problems = report.problems();
    println!(
        "统计: {} 条配置, {} 个握手, {} 个问题",
        report.checks.len(),
        report.handshakes.len(),
        problems
    );
    if problems > 0 {
        update::exit(1);
    }
    Ok(())
}

fn cmd_migration(cmd: MigrationCommand) -> anyhow::Result<()> {
    match cmd {
        MigrationCommand::Check { dir, json } => cmd_migration_check(&dir, json),
    }
}

fn cmd_migration_check(dir: &Path, json: bool) -> anyhow::Result<()> {
    let report = pengj_core::check_migration_watermarks(dir)
        .context("迁移水位线检查失败（配置文件不存在，或内容不是合法的 migrations.toml）")?;

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "依赖迁移水位线检查（{}，来源: {}）",
            report.root, report.config_path
        );
        println!("------------------------------------------------------------");
        for item in &report.items {
            let label = match item.level {
                pengj_core::CheckLevel::Pass => "通过",
                pengj_core::CheckLevel::Warn => "警告",
                pengj_core::CheckLevel::Fail => "失败",
            };
            println!("[{}] {}：{}", label, item.name, item.detail);
            if let Some(remedy) = &item.remedy {
                println!("        → {remedy}");
            }
        }
        let failures = report
            .items
            .iter()
            .filter(|i| i.level == pengj_core::CheckLevel::Fail)
            .count();
        let warnings = report
            .items
            .iter()
            .filter(|i| i.level == pengj_core::CheckLevel::Warn)
            .count();
        println!("------------------------------------------------------------");
        println!(
            "共 {} 项检查：{} 个失败，{} 个警告",
            report.items.len(),
            failures,
            warnings
        );
    }

    let code = report.exit_code();
    if code != 0 {
        update::exit(code);
    }
    Ok(())
}

fn cmd_subrepo(cmd: SubrepoCommand) -> anyhow::Result<()> {
    match cmd {
        SubrepoCommand::List { dir, json } => cmd_subrepo_list(&dir, json),
        SubrepoCommand::Check { dir, json } => cmd_subrepo_check(&dir, json),
    }
}

fn cmd_subrepo_list(dir: &Path, json: bool) -> anyhow::Result<()> {
    let registry = pengj_core::SubrepoRegistry::load(dir)
        .context("读取子仓库登记表失败（登记表不存在，或内容不是合法的 TOML）")?
        .ok_or_else(|| {
            anyhow::anyhow!(
                "未找到子仓库登记表: {}（该项目可能未勾选「子仓库」层）",
                pengj_core::SUBREPO_REGISTRY_REL
            )
        })?;

    if registry.entries.is_empty() {
        anyhow::bail!(
            "子仓库登记表为空: {}（请先登记 [[subrepo]] 条目，再渲染清单）",
            pengj_core::SUBREPO_REGISTRY_REL
        );
    }

    if json {
        println!("{}", serde_json::to_string_pretty(&registry)?);
        return Ok(());
    }

    println!(
        "子仓库清单（{} 条，来源: {}）",
        registry.entries.len(),
        pengj_core::SUBREPO_REGISTRY_REL
    );
    println!("------------------------------------------------------------");
    for entry in &registry.entries {
        println!("名称: {}", entry.name);
        println!("  相对路径: {}", entry.path);
        println!(
            "  依赖模式: {}（{}）",
            entry.mode.as_str(),
            entry.mode.describe()
        );
        match entry.mode {
            pengj_core::DependencyMode::Submodule => {
                println!(
                    "  上游跟踪分支: {}",
                    entry.upstream.as_deref().unwrap_or("-")
                );
            }
            pengj_core::DependencyMode::Local => {
                println!(
                    "  本地同级目录: {}",
                    entry.local_dir.as_deref().unwrap_or("-")
                );
            }
            pengj_core::DependencyMode::Fetch => {
                println!("  上游跟踪分支: -（按版本拉取，版本锁定在宿主构建系统里）");
            }
        }
        if entry.has_workspace {
            println!("  自带工作区定义: 是（宿主工作区必须排除它）");
        }
    }
    Ok(())
}

fn cmd_subrepo_check(dir: &Path, json: bool) -> anyhow::Result<()> {
    let report = pengj_core::check_project(dir)
        .context("子仓库体检失败（登记表不存在，或内容不是合法的登记表）")?;

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!("子仓库体检（{}）", report.root);
        println!("------------------------------------------------------------");
        for item in &report.items {
            let label = match item.level {
                pengj_core::CheckLevel::Pass => "通过",
                pengj_core::CheckLevel::Warn => "警告",
                pengj_core::CheckLevel::Fail => "失败",
            };
            println!("[{}] {}：{}", label, item.name, item.detail);
            if let Some(remedy) = &item.remedy {
                println!("        → {remedy}");
            }
        }
        let failures = report
            .items
            .iter()
            .filter(|i| i.level == pengj_core::CheckLevel::Fail)
            .count();
        let warnings = report
            .items
            .iter()
            .filter(|i| i.level == pengj_core::CheckLevel::Warn)
            .count();
        println!("------------------------------------------------------------");
        println!(
            "共 {} 项检查：{} 个失败，{} 个警告",
            report.items.len(),
            failures,
            warnings
        );
    }

    let code = report.exit_code();
    if code != 0 {
        update::exit(code);
    }
    Ok(())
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

fn parse_optional_lang(lang: Option<String>) -> anyhow::Result<Option<pengj_core::Lang>> {
    match lang {
        Some(raw) => Ok(Some(pengj_core::Lang::parse(&raw).ok_or_else(|| {
            anyhow::anyhow!("不支持的语言: {raw}（可选 zh / en）")
        })?)),
        None => Ok(None),
    }
}

fn cmd_target(cmd: TargetCommand) -> anyhow::Result<()> {
    match cmd {
        TargetCommand::Prune {
            dir,
            target_dir,
            auto,
            dry_run,
            keep_days,
            incremental_keep_days,
            max_size,
            cooldown_days,
            hot_protect_hours,
            extra_dirs,
            lang,
            json,
        } => {
            let max_size_bytes = match max_size {
                Some(raw) => Some(
                    pengj_core::parse_size_bytes(&raw)
                        .ok_or_else(|| anyhow::anyhow!("无法解析 --max-size 容量值: {raw}"))?,
                ),
                None => None,
            };
            let parsed_lang = parse_optional_lang(lang)?;
            let opts = pengj_core::TargetPruneOptions {
                auto,
                dry_run,
                keep_days,
                incremental_keep_days,
                max_size_bytes,
                cooldown_days,
                hot_protect_hours,
                extra_dirs,
                lang: parsed_lang,
                ..Default::default()
            };
            let report = if let Some(explicit_target) = target_dir {
                pengj_core::prune_target_dir(&explicit_target, &opts)?
            } else {
                pengj_core::prune_target(&dir, &opts)?
            };
            let out_lang = pengj_core::Lang::parse(&report.lang).unwrap_or(pengj_core::Lang::Zh);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else if auto {
                if let Some(line) = pengj_core::format_prune_auto_line(&report, out_lang) {
                    println!("{line}");
                }
            } else {
                println!("{}", pengj_core::format_prune_report(&report, out_lang));
            }
            Ok(())
        }
        TargetCommand::Sweep {
            roots,
            follow_links,
            auto,
            dry_run,
            keep_days,
            incremental_keep_days,
            max_size,
            cooldown_days,
            hot_protect_hours,
            extra_dirs,
            lang,
            json,
        } => {
            let max_size_bytes = match max_size {
                Some(raw) => Some(
                    pengj_core::parse_size_bytes(&raw)
                        .ok_or_else(|| anyhow::anyhow!("无法解析 --max-size 容量值: {raw}"))?,
                ),
                None => None,
            };
            let parsed_lang = parse_optional_lang(lang)?;
            let effective_roots = if roots.is_empty() {
                vec![PathBuf::from(".")]
            } else {
                roots
            };
            let opts = pengj_core::TargetPruneOptions {
                auto,
                dry_run,
                keep_days,
                incremental_keep_days,
                max_size_bytes,
                cooldown_days,
                hot_protect_hours,
                extra_dirs,
                lang: parsed_lang,
                ..Default::default()
            };
            let report = pengj_core::sweep_targets(&effective_roots, follow_links, &opts)?;
            let out_lang = pengj_core::Lang::parse(&report.lang).unwrap_or(pengj_core::Lang::Zh);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else if auto {
                if let Some(line) = pengj_core::format_sweep_auto_line(&report, out_lang) {
                    println!("{line}");
                }
            } else {
                println!("{}", pengj_core::format_sweep_report(&report, out_lang));
            }
            Ok(())
        }
        TargetCommand::Schedule { command } => match command {
            TargetScheduleCommand::Install {
                roots,
                interval_hours,
                follow_links,
                max_size,
                keep_days,
                cooldown_days,
                lang,
                json,
            } => {
                if let Some(raw) = &max_size {
                    pengj_core::parse_size_bytes(raw)
                        .ok_or_else(|| anyhow::anyhow!("无法解析 --max-size 容量值: {raw}"))?;
                }
                let out_lang = parse_optional_lang(lang)?.unwrap_or(pengj_core::Lang::Zh);
                let status =
                    pengj_core::install_target_schedule(&pengj_core::TargetScheduleOptions {
                        roots,
                        interval_hours,
                        cli_path: None,
                        follow_links,
                        max_size,
                        keep_days,
                        cooldown_days,
                        lang: out_lang,
                    })?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&status)?);
                } else {
                    println!("{}", pengj_core::format_schedule_status(&status, out_lang));
                }
                Ok(())
            }
            TargetScheduleCommand::Status { lang, json } => {
                let out_lang = parse_optional_lang(lang)?.unwrap_or(pengj_core::Lang::Zh);
                let status = pengj_core::query_target_schedule_status(out_lang)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&status)?);
                } else {
                    println!("{}", pengj_core::format_schedule_status(&status, out_lang));
                }
                Ok(())
            }
            TargetScheduleCommand::Remove { lang, json } => {
                let out_lang = parse_optional_lang(lang)?.unwrap_or(pengj_core::Lang::Zh);
                let status = pengj_core::remove_target_schedule(out_lang)?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&status)?);
                } else {
                    println!("{}", pengj_core::format_schedule_status(&status, out_lang));
                }
                Ok(())
            }
        },
    }
}

fn cmd_worktree(cmd: WorktreeCommand) -> anyhow::Result<()> {
    match cmd {
        WorktreeCommand::TargetDir { dir, ensure, json } => {
            cmd_worktree_target_dir(&dir, ensure, json)
        }
        WorktreeCommand::Check { dir, fix, json } => cmd_worktree_check(&dir, fix, json),
        WorktreeCommand::Create { name, dir, json } => cmd_worktree_create(&dir, &name, json),
    }
}

fn cmd_worktree_target_dir(dir: &Path, ensure: bool, json: bool) -> anyhow::Result<()> {
    let root = repo_root(dir)?;
    let (target, state) = if ensure {
        pengj_core::ensure_shared_target(&root)?
    } else {
        pengj_core::check_shared_target(&root)
    };
    if json {
        println!(
            "{}",
            serde_json::json!({
                "path": target.path.to_string_lossy(),
                "main_worktree": display_path(&target.main_worktree),
                "state": state.as_str(),
            })
        );
        return Ok(());
    }
    println!("{}", target.path.display());
    Ok(())
}

fn cmd_worktree_check(dir: &Path, fix: bool, json: bool) -> anyhow::Result<()> {
    let root = repo_root(dir)?;
    let (target, state) = if fix {
        pengj_core::ensure_shared_target(&root)?
    } else {
        pengj_core::check_shared_target(&root)
    };
    let override_path = pengj_core::conflicting_override(&target);

    if json {
        println!(
            "{}",
            serde_json::json!({
                "root": display_path(&root),
                "path": target.path.to_string_lossy(),
                "main_worktree": display_path(&target.main_worktree),
                "state": state.as_str(),
                "override_path": override_path,
            })
        );
    } else {
        println!("共享编译目录（{}）", display_path(&root));
        println!("------------------------------------------------------------");
        println!("  路径: {}", target.path.display());
        println!("  主工作树: {}", display_path(&target.main_worktree));
        println!("  状态: {}", state.describe());
        println!(
            "  说明: 所有工作树共用这一份产物；在主工作树里 cargo clean 会一并清掉\
             各工作树的中间产物（需全量重建）"
        );
        if let Some(path) = &override_path {
            println!(
                "  警告: 环境变量 CARGO_TARGET_DIR 指向 {path}，与本机推导值不一致；\
                 裸跑 cargo 会落到别处，请经由 just 配方构建或清掉这个覆盖值"
            );
        }
        if state == pengj_core::SharedTargetState::Missing {
            println!("  → 修复：pengj-templates-cli worktree check --dir . --fix");
        }
    }

    if state != pengj_core::SharedTargetState::Ready {
        update::exit(1);
    }
    if override_path.is_some() {
        update::exit(2);
    }
    Ok(())
}

fn cmd_worktree_create(dir: &Path, name: &str, json: bool) -> anyhow::Result<()> {
    let root = repo_root(dir)?;
    let report = pengj_core::create_worktree(&root, name)?;

    if json {
        let submodules: Vec<serde_json::Value> = report
            .submodules
            .iter()
            .map(|(name, ready)| serde_json::json!({ "name": name, "ready": ready }))
            .collect();
        println!(
            "{}",
            serde_json::json!({
                "path": report.path.to_string_lossy(),
                "branch": report.branch,
                "shared_target": report.shared_target.to_string_lossy(),
                "submodules": submodules,
            })
        );
        return Ok(());
    }

    println!("工作树已创建");
    println!("------------------------------------------------------------");
    println!("  路径: {}", report.path.display());
    println!("  分支: {}", report.branch);
    println!("  共享编译目录: {}", report.shared_target.display());
    if report.submodules.is_empty() {
        println!("  子模块: 无");
    } else {
        for (name, ready) in &report.submodules {
            println!(
                "  子模块 {name}: {}",
                if *ready { "就绪" } else { "未就绪" }
            );
        }
        if report.submodules.iter().any(|(_, ready)| !ready) {
            println!("  → 补齐：pengj-templates-cli repo init --dir .");
        }
    }
    Ok(())
}

fn cmd_repo(cmd: RepoCommand) -> anyhow::Result<()> {
    match cmd {
        RepoCommand::Status { dir, links, json } => {
            let root = repo_root(&dir)?;
            let specs = build_links(&root, &links)?;
            let report = pengj_core::repo_status(&root, &specs)?;
            print_repo_report(&report, json);
            if !report.ok {
                update::exit(1);
            }
            Ok(())
        }
        RepoCommand::Init {
            dir,
            links,
            no_submodules,
            json,
        } => {
            let root = repo_root(&dir)?;
            let specs = build_links(&root, &links)?;
            let report = pengj_core::repo_init(&root, &specs, !no_submodules)?;
            print_repo_report(&report, json);
            if !report.ok {
                update::exit(1);
            }
            Ok(())
        }
    }
}

fn repo_root(dir: &Path) -> anyhow::Result<PathBuf> {
    dir.canonicalize()
        .with_context(|| format!("目录不存在: {}", dir.display()))
}

fn build_links(root: &Path, raw: &[String]) -> anyhow::Result<Vec<pengj_core::LinkSpec>> {
    let mut links = pengj_core::default_links(root);
    for value in raw {
        let spec =
            pengj_core::LinkSpec::parse(value).map_err(|error| anyhow::anyhow!("{error}"))?;
        match links.iter_mut().find(|existing| existing.link == spec.link) {
            Some(existing) => *existing = spec,
            None => links.push(spec),
        }
    }
    Ok(links)
}

fn print_repo_report(report: &pengj_core::RepoReport, json: bool) {
    if json {
        match serde_json::to_string_pretty(report) {
            Ok(text) => println!("{text}"),
            Err(error) => eprintln!("[repo] JSON 序列化失败: {error}"),
        }
        return;
    }
    for item in &report.items {
        let label = match item.status {
            pengj_core::RepoStatus::Ok => "ok",
            pengj_core::RepoStatus::Missing => "missing",
            pengj_core::RepoStatus::Created => "created",
            pengj_core::RepoStatus::Conflict => "conflict",
            pengj_core::RepoStatus::Skipped => "skipped",
        };
        println!("[repo] {label:<8} {}: {}", item.name, item.detail);
    }
    println!("[repo] {}", if report.ok { "就绪" } else { "存在问题" });
}

fn cmd_doctor(dir: &Path, fix: bool, lang: Option<&str>, json: bool) -> anyhow::Result<()> {
    let override_lang = match lang {
        None => None,
        Some("zh") => Some(pengj_core::Lang::Zh),
        Some("en") => Some(pengj_core::Lang::En),
        Some(other) => anyhow::bail!("无效语言：{other}（可选 zh/en）"),
    };

    let opts = pengj_core::DoctorOptions {
        fix,
        lang: override_lang,
    };

    let report = match pengj_core::run_doctor(dir, &opts) {
        Ok(report) => report,
        Err(pengj_core::CoreError::MissingManifest(_)) => {
            anyhow::bail!(
                "未找到 .pengj-templates/manifest.json（{} 尚未由 pengj-templates 纳管）；\
                 请先运行 `pengj-templates-cli adopt --dir {} --layers <层清单>`",
                dir.display(),
                dir.display()
            );
        }
        Err(err) => return Err(err.into()),
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        let effective_lang = pengj_core::Lang::from_repo_lang(Some(report.lang.as_str()));
        print!(
            "{}",
            pengj_core::format_doctor_report(&report, effective_lang)
        );
    }

    let code = report.exit_code();
    if code != 0 {
        update::exit(code);
    }
    Ok(())
}

fn cmd_setup(
    dir: &Path,
    dry_run: bool,
    ephemeral: bool,
    no_ephemeral: bool,
    lang: Option<&str>,
    json: bool,
) -> anyhow::Result<()> {
    let override_lang = match lang {
        None => None,
        Some("zh") => Some(pengj_core::Lang::Zh),
        Some("en") => Some(pengj_core::Lang::En),
        Some(other) => anyhow::bail!("无效语言：{other}（可选 zh/en）"),
    };

    let ephemeral_override = if ephemeral {
        Some(true)
    } else if no_ephemeral {
        Some(false)
    } else {
        None
    };

    let opts = pengj_core::SetupOptions {
        dry_run,
        ephemeral: ephemeral_override,
        lang: override_lang,
    };

    let report = match pengj_core::run_setup(dir, &opts) {
        Ok(report) => report,
        Err(pengj_core::CoreError::MissingManifest(_)) => {
            anyhow::bail!(
                "未找到 .pengj-templates/manifest.json（{} 尚未由 pengj-templates 纳管）；\
                 请先运行 `pengj-templates-cli adopt --dir {} --layers <层清单>`",
                dir.display(),
                dir.display()
            );
        }
        Err(err) => return Err(err.into()),
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        let effective_lang = pengj_core::Lang::from_repo_lang(Some(report.lang.as_str()));
        print!(
            "{}",
            pengj_core::format_setup_report(&report, effective_lang)
        );
    }

    let code = report.exit_code();
    if code != 0 {
        update::exit(code);
    }
    Ok(())
}

fn cmd_test_part(cmd: TestPartCommand) -> anyhow::Result<()> {
    match cmd {
        TestPartCommand::List { dir, json } => {
            let config = pengj_core::TestPartitionsConfig::load_or_default(&dir)?;
            let crates = pengj_core::discover_workspace(&dir)?;
            let (partitions, warnings) = pengj_core::resolve_partitions(&config, &crates);
            for w in &warnings {
                eprintln!("警告: {w}");
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&partitions)?);
            } else {
                for p in &partitions {
                    let apt = if p.apt_packages.is_empty() {
                        "none".to_string()
                    } else {
                        p.apt_packages.join(",")
                    };
                    println!(
                        "{:<14} [apt: {}] ({:2} crates): {}",
                        p.name,
                        apt,
                        p.packages.len(),
                        p.packages.join(", ")
                    );
                }
            }
            Ok(())
        }
        TestPartCommand::Plan {
            dir,
            base,
            head,
            include_working_tree,
            changed_files_file,
            force_all,
            format,
        } => {
            let plan = if let Some(path) = changed_files_file.as_deref() {
                pengj_core::plan_partitions_from_changed_files_file(&dir, path, force_all)?
            } else {
                pengj_core::plan_partitions(
                    &dir,
                    base.as_deref(),
                    &head,
                    include_working_tree,
                    force_all,
                )?
            };
            for w in &plan.warnings {
                eprintln!("警告: {w}");
            }
            match format.as_str() {
                "names" => {
                    for p in &plan.partitions {
                        println!("{}", p.name);
                    }
                }
                "gha-matrix" => {
                    let matrix = pengj_core::build_gha_matrix(&plan);
                    println!("{}", serde_json::to_string(&matrix)?);
                }
                "json" => {
                    println!("{}", serde_json::to_string_pretty(&plan)?);
                }
                other => {
                    anyhow::bail!("不支持的输出格式 '{other}'，可选: json / gha-matrix / names");
                }
            }
            Ok(())
        }
        TestPartCommand::Run {
            dir,
            partition,
            profile,
            with_doc,
            bque,
            dry_run,
            extra_args,
        } => {
            let config = pengj_core::TestPartitionsConfig::load_or_default(&dir)?;
            let crates = pengj_core::discover_workspace(&dir)?;
            let (partitions, warnings) = pengj_core::resolve_partitions(&config, &crates);
            for w in &warnings {
                eprintln!("警告: {w}");
            }
            let Some(target) = partitions.iter().find(|p| p.name == partition) else {
                let valid: Vec<&str> = partitions.iter().map(|p| p.name.as_str()).collect();
                anyhow::bail!(
                    "未知的测试分区 '{partition}'，可用分区: {}",
                    valid.join(", ")
                );
            };
            let opts = pengj_core::RunPartitionOptions {
                profile,
                with_doc,
                use_bque: bque,
                dry_run,
                extra_args,
            };
            pengj_core::run_partition(&dir, target, &crates, &opts)?;
            Ok(())
        }
        TestPartCommand::Affected {
            dir,
            base,
            profile,
            partition_level,
            with_doc,
            bque,
            dry_run,
            extra_args,
        } => {
            let resolved_base = base.or_else(|| pengj_core::detect_default_base(&dir));
            let plan =
                pengj_core::plan_partitions(&dir, resolved_base.as_deref(), "HEAD", true, false)?;
            for w in &plan.warnings {
                eprintln!("警告: {w}");
            }
            let names: Vec<&str> = plan.partitions.iter().map(|p| p.name.as_str()).collect();
            println!(
                "Affected plan (mode={:?}, reason={}, base={}, crate_level={}): partitions={:?}, crates={:?}",
                plan.mode,
                plan.reason,
                resolved_base.as_deref().unwrap_or("<none>"),
                !partition_level,
                names,
                plan.affected_packages
            );
            if plan.partitions.is_empty() {
                println!("No test partitions affected by current changes.");
                return Ok(());
            }
            let crates = pengj_core::discover_workspace(&dir)?;
            let affected_set: std::collections::BTreeSet<String> =
                plan.affected_packages.iter().cloned().collect();
            let has_user_filter = extra_args.iter().any(|a| a == "-E" || a == "--filter-expr");

            for part in &plan.partitions {
                let effective_part =
                    if plan.mode == pengj_core::PlanMode::Affected && !partition_level {
                        pengj_core::prune_partition_to_affected(part, &affected_set)
                    } else {
                        part.clone()
                    };
                if effective_part.packages.is_empty() {
                    continue;
                }
                let mut part_extra = extra_args.clone();
                if plan.mode == pengj_core::PlanMode::Affected
                    && !partition_level
                    && !has_user_filter
                    && effective_part
                        .packages
                        .iter()
                        .all(|p| plan.module_filters.contains_key(p))
                {
                    let combined: Vec<String> = effective_part
                        .packages
                        .iter()
                        .flat_map(|p| {
                            plan.module_filters
                                .get(p)
                                .into_iter()
                                .flatten()
                                .map(move |f| format!("(package({p}) & ({f}))"))
                        })
                        .collect();
                    if !combined.is_empty() {
                        part_extra.push("-E".to_string());
                        part_extra.push(combined.join(" | "));
                    }
                }
                let opts = pengj_core::RunPartitionOptions {
                    profile: profile.clone(),
                    with_doc,
                    use_bque: bque,
                    dry_run,
                    extra_args: part_extra,
                };
                pengj_core::run_partition(&dir, &effective_part, &crates, &opts)?;
            }

            if plan.mode == pengj_core::PlanMode::Affected
                && profile == "pr"
                && !plan.modified_test_filters.is_empty()
                && !has_user_filter
            {
                pengj_core::run_modified_tests(&dir, &plan.modified_test_filters, bque, dry_run)?;
            }
            Ok(())
        }
        TestPartCommand::ClippyAffected {
            dir,
            base,
            bque,
            dry_run,
            extra_args,
        } => {
            let resolved_base = base.or_else(|| pengj_core::detect_default_base(&dir));
            let config = pengj_core::TestPartitionsConfig::load_or_default(&dir)?;
            let plan =
                pengj_core::plan_partitions(&dir, resolved_base.as_deref(), "HEAD", true, false)?;
            for w in &plan.warnings {
                eprintln!("警告: {w}");
            }
            let excluded: std::collections::BTreeSet<&str> = config
                .exclude_from_tests
                .iter()
                .map(String::as_str)
                .collect();
            let pkgs: Vec<String> = plan
                .affected_packages
                .iter()
                .filter(|p| !excluded.contains(p.as_str()))
                .cloned()
                .collect();
            println!(
                "Clippy affected plan (mode={:?}, reason={}, base={}): {:?}",
                plan.mode,
                plan.reason,
                resolved_base.as_deref().unwrap_or("<none>"),
                pkgs
            );
            pengj_core::run_clippy_affected(&dir, &pkgs, bque, dry_run, &extra_args)?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod setup_cli_tests {
    use super::*;

    #[test]
    fn setup子命令参数解析支持dry_run与临时环境覆盖() {
        let cli = Cli::try_parse_from([
            "pengj-templates-cli",
            "setup",
            "--dir",
            "/tmp/demo",
            "--dry-run",
            "--ci",
            "--lang",
            "en",
            "--json",
        ])
        .expect("--ci 别名与 --dry-run/--lang/--json 应可解析");

        match cli.command {
            Command::Setup {
                dir,
                dry_run,
                ephemeral,
                no_ephemeral,
                lang,
                json,
            } => {
                assert_eq!(dir, PathBuf::from("/tmp/demo"));
                assert!(dry_run);
                assert!(ephemeral);
                assert!(!no_ephemeral);
                assert_eq!(lang.as_deref(), Some("en"));
                assert!(json);
            }
            _ => panic!("预期解析为 Command::Setup"),
        }

        let cli_no_eph = Cli::try_parse_from(["pengj-templates-cli", "setup", "--no-ephemeral"])
            .expect("--no-ephemeral 应可解析");
        match cli_no_eph.command {
            Command::Setup {
                ephemeral,
                no_ephemeral,
                ..
            } => {
                assert!(!ephemeral);
                assert!(no_ephemeral);
            }
            _ => panic!("预期解析为 Command::Setup"),
        }

        let conflict = Cli::try_parse_from([
            "pengj-templates-cli",
            "setup",
            "--ephemeral",
            "--no-ephemeral",
        ]);
        assert!(
            conflict.is_err(),
            "--ephemeral 与 --no-ephemeral 同时传入应报错"
        );
    }

    #[test]
    fn test_part_plan_支持_changed_files_file参数() {
        let cli = Cli::try_parse_from([
            "pengj-templates-cli",
            "test-part",
            "plan",
            "--dir",
            "/tmp/repo",
            "--changed-files-file",
            "/tmp/changed.txt",
            "--format",
            "gha-matrix",
        ])
        .expect("--changed-files-file 应可解析");

        match cli.command {
            Command::TestPart {
                cmd:
                    TestPartCommand::Plan {
                        dir,
                        changed_files_file,
                        format,
                        ..
                    },
            } => {
                assert_eq!(dir, PathBuf::from("/tmp/repo"));
                assert_eq!(changed_files_file, Some(PathBuf::from("/tmp/changed.txt")));
                assert_eq!(format, "gha-matrix");
            }
            _ => panic!("预期解析为 Command::TestPart(Plan)"),
        }
    }
}

#[cfg(test)]
mod migration_cli_tests {
    use super::*;

    #[test]
    fn migration_check子命令参数解析支持dir与json() {
        let cli = Cli::try_parse_from([
            "pengj-templates-cli",
            "migration",
            "check",
            "--dir",
            "/tmp/demo",
            "--json",
        ])
        .expect("应成功解析 migration check 参数");
        match cli.command {
            Command::Migration {
                cmd: MigrationCommand::Check { dir, json },
            } => {
                assert_eq!(dir, PathBuf::from("/tmp/demo"));
                assert!(json);
            }
            _ => panic!("应解析为 Command::Migration"),
        }
    }

    #[test]
    fn update子命令参数解析支持reset_skills() {
        let cli = Cli::try_parse_from([
            "pengj-templates-cli",
            "update",
            "--dir",
            "/tmp/demo",
            "--reset-skills",
            "--sync-skills",
        ])
        .expect("应成功解析 update --reset-skills 参数");
        match cli.command {
            Command::Update {
                dir,
                sync_skills,
                reset_skills,
                ..
            } => {
                assert_eq!(dir, PathBuf::from("/tmp/demo"));
                assert!(sync_skills);
                assert!(reset_skills);
            }
            _ => panic!("应解析为 Command::Update"),
        }

        let default_cli = Cli::try_parse_from(["pengj-templates-cli", "update"])
            .expect("应成功解析默认 update 参数");
        match default_cli.command {
            Command::Update {
                sync_skills,
                reset_skills,
                ..
            } => {
                assert!(!sync_skills);
                assert!(!reset_skills);
            }
            _ => panic!("应解析为 Command::Update"),
        }
    }
}

#[cfg(test)]
mod archetype_cli_tests {
    use super::*;

    #[test]
    fn list_archetypes_create_and_adopt_archetype_flags_parse() {
        let list_cli = Cli::try_parse_from(["pengj-templates-cli", "list-archetypes", "--json"])
            .expect("list-archetypes 应可解析");
        assert!(matches!(
            list_cli.command,
            Command::ListArchetypes { json: true }
        ));

        let create_cli = Cli::try_parse_from([
            "pengj-templates-cli",
            "create",
            "demo-desktop",
            "--archetype",
            "rust-desktop-app",
            "--visibility",
            "public",
            "--layers",
            "unbound-ui,subrepo",
        ])
        .expect("create --archetype 应可解析");
        match create_cli.command {
            Command::Create {
                name,
                archetype,
                visibility,
                layers,
                ..
            } => {
                assert_eq!(name, "demo-desktop");
                assert_eq!(archetype.as_deref(), Some("rust-desktop-app"));
                assert_eq!(visibility.as_deref(), Some("public"));
                assert_eq!(layers, vec!["unbound-ui", "subrepo"]);
            }
            _ => panic!("应解析为 Command::Create"),
        }

        let adopt_cli = Cli::try_parse_from([
            "pengj-templates-cli",
            "adopt",
            "--dir",
            "/tmp/demo",
            "--archetype",
            "rust-lib-workspace",
            "--visibility",
            "private",
        ])
        .expect("adopt --archetype 应可解析");
        match adopt_cli.command {
            Command::Adopt {
                dir,
                archetype,
                visibility,
                layers,
                ..
            } => {
                assert_eq!(dir, PathBuf::from("/tmp/demo"));
                assert_eq!(archetype.as_deref(), Some("rust-lib-workspace"));
                assert_eq!(visibility.as_deref(), Some("private"));
                assert!(layers.is_empty());
            }
            _ => panic!("应解析为 Command::Adopt"),
        }
    }

    #[test]
    fn resolve_cli_archetype_selection_enforces_explicit_visibility() {
        assert_eq!(
            resolve_cli_archetype_selection(Some("rust-cli"), Some("public")).unwrap(),
            Some((
                pengj_core::Archetype::RustCli,
                pengj_core::Visibility::Public
            ))
        );
        assert_eq!(resolve_cli_archetype_selection(None, None).unwrap(), None);
        assert!(resolve_cli_archetype_selection(Some("rust-cli"), None).is_err());
        assert!(resolve_cli_archetype_selection(None, Some("public")).is_err());
        assert!(resolve_cli_archetype_selection(Some("unknown"), Some("public")).is_err());
        assert!(resolve_cli_archetype_selection(Some("rust-cli"), Some("internal")).is_err());
    }
}
