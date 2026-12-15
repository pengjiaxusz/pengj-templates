//! 跨平台一键装机（setup）：以 `.pengj-templates/manifest.json` 为唯一事实源，
//! 按项目启用的层推导装机计划，并通过单一高层「环境探针与执行器」接缝（[`SetupEnv`]）
//! 隔离操作系统探测、磁盘空间查询、免密 `sudo` 探测与外部命令执行，支持离线单元测试与
//! `--dry-run` 预演。

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use serde::Serialize;

use crate::doctor::{
    DoctorLevel, DoctorOptions, DoctorReport, MIN_JUST_VERSION_STR, absolute, display_path,
    has_layer, is_just_version_supported, resolve_lang, run_doctor, uses_lld,
};
use crate::error::Result;
use crate::i18n_audit::{Lang, contains_han};
use crate::manifest::ProjectManifest;
use crate::setup_ephemeral::{
    detect_ephemeral, detect_no_build, execute_ephemeral_step, plan_ephemeral_step,
};

/// 临时受限环境自动判定的可用磁盘空间阈值（20 GiB）
pub const EPHEMERAL_AVAIL_THRESHOLD_BYTES: u64 = 20 * 1024 * 1024 * 1024;

/// 临时受限环境自动判定的分区总容量阈值（40 GiB）
pub const EPHEMERAL_TOTAL_THRESHOLD_BYTES: u64 = 40 * 1024 * 1024 * 1024;

/// 免编译环境自动判定的物理内存总容量阈值（4 GiB）
pub const NO_BUILD_TOTAL_MEM_THRESHOLD_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// 免编译环境自动判定的可用内存阈值（3 GiB）
pub const NO_BUILD_AVAIL_MEM_THRESHOLD_BYTES: u64 = 3 * 1024 * 1024 * 1024;

/// 目标操作系统类型（供装机计划按平台裁剪，并允许测试注入任意平台）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SetupOs {
    Linux,
    MacOs,
    Windows,
}

impl SetupOs {
    /// 获取当前编译目标的操作系统
    pub fn current() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            Self::Linux
        }
    }

    /// 平台对应的自定义扩展脚本后缀
    pub fn script_ext(self) -> &'static str {
        match self {
            Self::Windows => "ps1",
            Self::Linux | Self::MacOs => "sh",
        }
    }

    /// 平台对应的自定义扩展脚本通配符
    pub fn script_glob(self) -> &'static str {
        match self {
            Self::Windows => "*.ps1 / *.cmd / *.bat",
            Self::Linux | Self::MacOs => "*.sh",
        }
    }

    /// 判断文件名是否匹配当前平台支持的 `setup.d/` 扩展脚本后缀
    pub fn matches_setup_script(self, filename: &str) -> bool {
        let Some(ext) = Path::new(filename).extension().and_then(|e| e.to_str()) else {
            return false;
        };
        match self {
            Self::Windows => {
                ext.eq_ignore_ascii_case("ps1")
                    || ext.eq_ignore_ascii_case("cmd")
                    || ext.eq_ignore_ascii_case("bat")
            }
            Self::Linux | Self::MacOs => ext.eq_ignore_ascii_case("sh"),
        }
    }
}

/// 磁盘空间统计（字节）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DiskSpace {
    /// 可用字节数
    pub available_bytes: u64,
    /// 分区总字节数
    pub total_bytes: u64,
}

/// 系统内存统计（字节）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MemoryInfo {
    /// 可用内存字节数
    pub available_bytes: u64,
    /// 物理内存总字节数
    pub total_bytes: u64,
}

/// 外部命令执行规格
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSpec {
    /// 可执行程序名或路径
    pub program: String,
    /// 命令行参数
    pub args: Vec<String>,
    /// 可选工作目录
    pub cwd: Option<PathBuf>,
    /// 需要设置的环境变量
    pub env: Vec<(String, String)>,
    /// 需要移除的环境变量
    pub env_remove: Vec<String>,
}

impl CommandSpec {
    /// 构造一个基础外部命令规格
    pub fn new(program: impl Into<String>, args: &[&str]) -> Self {
        Self {
            program: program.into(),
            args: args.iter().map(|s| (*s).to_string()).collect(),
            cwd: None,
            env: Vec::new(),
            env_remove: Vec::new(),
        }
    }

    /// 设置工作目录
    pub fn cwd(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cwd = Some(dir.into());
        self
    }
}

/// 外部命令执行结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutput {
    /// 退出码（无法获取时为 -1）
    pub status_code: i32,
    /// 是否以 0 退出
    pub success: bool,
    /// 标准输出
    pub stdout: String,
    /// 标准错误
    pub stderr: String,
}

impl CommandOutput {
    /// 构造成功输出
    pub fn ok(stdout: impl Into<String>) -> Self {
        Self {
            status_code: 0,
            success: true,
            stdout: stdout.into(),
            stderr: String::new(),
        }
    }

    /// 构造失败输出
    pub fn fail(status_code: i32, stderr: impl Into<String>) -> Self {
        Self {
            status_code,
            success: false,
            stdout: String::new(),
            stderr: stderr.into(),
        }
    }
}

/// 装机模块唯一的「环境探针与执行器」接缝。
///
/// 覆盖目标平台、命令存在性/版本探测、磁盘空间查询、环境变量读取、免密 `sudo -n` 探测、
/// 文件读写与外部命令执行；生产代码使用 [`SystemSetupEnv`]，离线测试使用 [`FakeSetupEnv`]。
pub trait SetupEnv {
    /// 当前目标操作系统
    fn target_os(&self) -> SetupOs;

    /// 探测指定命令是否可用，并返回首行版本字符串
    fn probe_command_version(&self, program: &str, args: &[&str]) -> Option<String>;

    /// 探测指定命令是否存在于 `PATH` 中
    fn has_command(&self, program: &str) -> bool {
        self.probe_command_version(program, &["--version"])
            .is_some()
    }

    /// 查询指定路径所在分区的磁盘空间
    fn disk_space(&self, path: &Path) -> Option<DiskSpace>;

    /// 查询系统物理内存与可用内存
    fn memory_info(&self) -> Option<MemoryInfo> {
        None
    }

    /// 读取环境变量
    fn env_var(&self, key: &str) -> Option<String>;

    /// 获取用户主目录
    fn home_dir(&self) -> Option<PathBuf>;

    /// 探测当前环境是否具备免密 `sudo -n` 权限
    fn has_passwordless_sudo(&self) -> bool;

    /// 路径是否存在
    fn path_exists(&self, path: &Path) -> bool;

    /// 路径是否为目录
    fn is_dir(&self, path: &Path) -> bool;

    /// 读取文本文件
    fn read_file(&self, path: &Path) -> std::io::Result<String>;

    /// 写入文本文件（自动补建父目录）
    fn write_file(&self, path: &Path, content: &str) -> std::io::Result<()>;

    /// 列出目录下的直接子文件名（不含子目录）
    fn list_dir_files(&self, dir: &Path) -> std::io::Result<Vec<String>>;

    /// 执行外部命令
    fn run_command(&self, spec: &CommandSpec) -> std::io::Result<CommandOutput>;

    /// 进程内执行离线 `doctor --fix`（默认直调 [`crate::doctor::run_doctor`]，测试可按需注入结果）
    fn run_doctor_fix(&self, root: &Path, lang: Lang) -> Result<DoctorReport> {
        run_doctor(
            root,
            &DoctorOptions {
                fix: true,
                lang: Some(lang),
            },
        )
    }
}

/// 基于真实操作系统的 [`SetupEnv`] 默认实现
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemSetupEnv;

impl SetupEnv for SystemSetupEnv {
    fn target_os(&self) -> SetupOs {
        SetupOs::current()
    }

    fn probe_command_version(&self, program: &str, args: &[&str]) -> Option<String> {
        let output = Command::new(program).args(args).output().ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let line = stdout.lines().next().unwrap_or("").trim();
        if !line.is_empty() {
            return Some(line.to_string());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let err_line = stderr.lines().next().unwrap_or("").trim();
        Some(err_line.to_string())
    }

    fn disk_space(&self, path: &Path) -> Option<DiskSpace> {
        probe_system_disk_space(path)
    }

    fn memory_info(&self) -> Option<MemoryInfo> {
        probe_system_memory()
    }

    fn env_var(&self, key: &str) -> Option<String> {
        std::env::var(key).ok()
    }

    fn home_dir(&self) -> Option<PathBuf> {
        #[cfg(windows)]
        {
            std::env::var_os("USERPROFILE").map(PathBuf::from)
        }
        #[cfg(not(windows))]
        {
            std::env::var_os("HOME").map(PathBuf::from)
        }
    }

    fn has_passwordless_sudo(&self) -> bool {
        #[cfg(unix)]
        {
            // 部分沙盒/容器仅对包管理器开放免密 sudo（拒绝 `sudo -n true`），
            // 因此依次探测 `true` 与主流包管理器的无害 `--version` 调用。
            const PROBES: &[&[&str]] = &[
                &["-n", "true"],
                &["-n", "apt-get", "--version"],
                &["-n", "dnf", "--version"],
                &["-n", "pacman", "--version"],
            ];
            PROBES.iter().any(|args| {
                Command::new("sudo")
                    .args(*args)
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false)
            })
        }
        #[cfg(not(unix))]
        {
            false
        }
    }

    fn path_exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn read_file(&self, path: &Path) -> std::io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn write_file(&self, path: &Path, content: &str) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, content)
    }

    fn list_dir_files(&self, dir: &Path) -> std::io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_file()
                && let Some(name) = path.file_name().and_then(|s| s.to_str())
            {
                names.push(name.to_string());
            }
        }
        names.sort();
        Ok(names)
    }

    fn run_command(&self, spec: &CommandSpec) -> std::io::Result<CommandOutput> {
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args);
        if let Some(cwd) = &spec.cwd {
            cmd.current_dir(cwd);
        }
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        for k in &spec.env_remove {
            cmd.env_remove(k);
        }
        let out = cmd.output()?;
        Ok(CommandOutput {
            status_code: out.status.code().unwrap_or(-1),
            success: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }
}

pub(crate) fn probe_system_disk_space(path: &Path) -> Option<DiskSpace> {
    let probe_target = existing_ancestor(path);
    #[cfg(unix)]
    {
        let output = Command::new("df")
            .arg("-Pk")
            .arg(probe_target)
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        parse_posix_df_pk(&stdout)
    }
    #[cfg(windows)]
    {
        probe_windows_disk_space(probe_target)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = probe_target;
        None
    }
}

fn existing_ancestor(path: &Path) -> &Path {
    let mut cur = path;
    while !cur.exists() {
        match cur.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => cur = parent,
            _ => break,
        }
    }
    cur
}

#[cfg(windows)]
fn probe_windows_disk_space(path: &Path) -> Option<DiskSpace> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            lp_directory_name: *const u16,
            lp_free_bytes_available_to_caller: *mut u64,
            lp_total_number_of_bytes: *mut u64,
            lp_total_number_of_free_bytes: *mut u64,
        ) -> i32;
    }

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut avail: u64 = 0;
    let mut total: u64 = 0;
    let mut _total_free: u64 = 0;
    // SAFETY: `wide` 是 NUL 结尾的 UTF-16 缓冲区，三个输出指针均指向栈上有效对齐的 u64 变量。
    let ok =
        unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut _total_free) };
    if ok != 0 && total > 0 {
        Some(DiskSpace {
            available_bytes: avail,
            total_bytes: total,
        })
    } else {
        None
    }
}

/// 解析 `df -Pk <path>` 输出（1024 字节块），返回总容量与可用空间
#[cfg(any(unix, test))]
fn parse_posix_df_pk(stdout: &str) -> Option<DiskSpace> {
    let data_line = stdout.lines().nth(1)?;
    let cols: Vec<&str> = data_line.split_whitespace().collect();
    if cols.len() < 4 {
        return None;
    }
    // POSIX `df -Pk` 列序：Filesystem 1024-blocks Used Available Capacity Mounted_on
    let total_kib: u64 = cols[1].parse().ok()?;
    let avail_kib: u64 = cols[3].parse().ok()?;
    Some(DiskSpace {
        available_bytes: avail_kib.saturating_mul(1024),
        total_bytes: total_kib.saturating_mul(1024),
    })
}

pub(crate) fn probe_system_memory() -> Option<MemoryInfo> {
    #[cfg(target_os = "linux")]
    {
        let raw = std::fs::read_to_string("/proc/meminfo").ok()?;
        parse_linux_meminfo(&raw)
    }
    #[cfg(target_os = "macos")]
    {
        let output = Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let total: u64 = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .ok()?;
        Some(MemoryInfo {
            available_bytes: total,
            total_bytes: total,
        })
    }
    #[cfg(windows)]
    {
        probe_windows_memory()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        None
    }
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn parse_linux_meminfo(raw: &str) -> Option<MemoryInfo> {
    let mut total_kib: Option<u64> = None;
    let mut avail_kib: Option<u64> = None;
    let mut free_kib: Option<u64> = None;

    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else {
            continue;
        };
        let Some(val) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        match key {
            "MemTotal:" => total_kib = Some(val),
            "MemAvailable:" => avail_kib = Some(val),
            "MemFree:" => free_kib = Some(val),
            _ => {}
        }
    }

    let total = total_kib?.saturating_mul(1024);
    let avail = avail_kib.or(free_kib).unwrap_or(0).saturating_mul(1024);
    Some(MemoryInfo {
        available_bytes: avail,
        total_bytes: total,
    })
}

#[cfg(windows)]
fn probe_windows_memory() -> Option<MemoryInfo> {
    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(lp_buffer: *mut MemoryStatusEx) -> i32;
    }

    let mut status = MemoryStatusEx {
        dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
        dw_memory_load: 0,
        ull_total_phys: 0,
        ull_avail_phys: 0,
        ull_total_page_file: 0,
        ull_avail_page_file: 0,
        ull_total_virtual: 0,
        ull_avail_virtual: 0,
        ull_avail_extended_virtual: 0,
    };
    // SAFETY: `status` 已按 Win32 约定初始化 `dw_length`，指针指向有效栈上结构体。
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok != 0 && status.ull_total_phys > 0 {
        Some(MemoryInfo {
            available_bytes: status.ull_avail_phys,
            total_bytes: status.ull_total_phys,
        })
    } else {
        None
    }
}

/// 离线测试用内存替身（可注入任意操作系统、已装命令、磁盘余量、环境变量与虚拟文件）
#[derive(Debug)]
pub struct FakeSetupEnv {
    os: SetupOs,
    commands: BTreeMap<String, String>,
    disk: Option<DiskSpace>,
    memory: Option<MemoryInfo>,
    env_vars: BTreeMap<String, String>,
    home: Option<PathBuf>,
    passwordless_sudo: bool,
    files: Mutex<BTreeMap<PathBuf, String>>,
    dirs: Mutex<BTreeSet<PathBuf>>,
    command_outputs: Mutex<VecDeque<CommandOutput>>,
    executed: Mutex<Vec<CommandSpec>>,
    doctor_report: Mutex<Option<DoctorReport>>,
}

impl FakeSetupEnv {
    /// 构造指定操作系统的内存替身（默认无已装工具、无 CI 环境变量、磁盘空间充足）
    pub fn new(os: SetupOs) -> Self {
        let default_home = match os {
            SetupOs::Windows => PathBuf::from(r"C:\Users\demo"),
            SetupOs::Linux | SetupOs::MacOs => PathBuf::from("/home/demo"),
        };
        Self {
            os,
            commands: BTreeMap::new(),
            disk: Some(DiskSpace {
                available_bytes: 100 * 1024 * 1024 * 1024,
                total_bytes: 256 * 1024 * 1024 * 1024,
            }),
            memory: Some(MemoryInfo {
                available_bytes: 16 * 1024 * 1024 * 1024,
                total_bytes: 32 * 1024 * 1024 * 1024,
            }),
            env_vars: BTreeMap::new(),
            home: Some(default_home),
            passwordless_sudo: true,
            files: Mutex::new(BTreeMap::new()),
            dirs: Mutex::new(BTreeSet::new()),
            command_outputs: Mutex::new(VecDeque::new()),
            executed: Mutex::new(Vec::new()),
            doctor_report: Mutex::new(None),
        }
    }

    /// 注入一个已安装命令及其版本输出
    pub fn with_command(mut self, program: impl Into<String>, version: impl Into<String>) -> Self {
        self.commands.insert(program.into(), version.into());
        self
    }

    /// 设置磁盘空间查询结果
    pub fn with_disk_space(mut self, disk: Option<DiskSpace>) -> Self {
        self.disk = disk;
        self
    }

    /// 设置系统内存查询结果
    pub fn with_memory_info(mut self, memory: Option<MemoryInfo>) -> Self {
        self.memory = memory;
        self
    }

    /// 注入一个环境变量
    pub fn with_env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env_vars.insert(key.into(), value.into());
        self
    }

    /// 设置免密 `sudo -n` 探测结果
    pub fn with_passwordless_sudo(mut self, allowed: bool) -> Self {
        self.passwordless_sudo = allowed;
        self
    }

    /// 注入一个虚拟文件（同时登记其父目录）
    pub fn with_file(self, path: impl Into<PathBuf>, content: impl Into<String>) -> Self {
        let p = path.into();
        if let Some(parent) = p.parent()
            && let Ok(mut dirs) = self.dirs.lock()
        {
            dirs.insert(parent.to_path_buf());
        }
        if let Ok(mut files) = self.files.lock() {
            files.insert(p, content.into());
        }
        self
    }

    /// 预置一条外部命令返回结果（按 FIFO 顺序消费）
    pub fn push_command_output(&self, output: CommandOutput) {
        if let Ok(mut queue) = self.command_outputs.lock() {
            queue.push_back(output);
        }
    }

    /// 读取已记录的外部命令调用列表
    pub fn executed_commands(&self) -> Vec<CommandSpec> {
        self.executed.lock().map(|v| v.clone()).unwrap_or_default()
    }

    /// 设置模拟的用户主目录（传 `None` 模拟主目录不可用）
    pub fn with_home_dir(mut self, home: Option<PathBuf>) -> Self {
        self.home = home;
        self
    }

    /// 读取虚拟文件内容
    pub fn read_virtual_file(&self, path: &Path) -> Option<String> {
        self.files.lock().ok()?.get(path).cloned()
    }

    /// 列出所有已写入或预置的虚拟文件路径
    pub fn virtual_file_paths(&self) -> Vec<PathBuf> {
        self.files
            .lock()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// 注入预置的离线 `doctor --fix` 报告（未注入时默认真实执行 `crate::doctor::run_doctor`）
    pub fn with_doctor_report(self, report: DoctorReport) -> Self {
        if let Ok(mut slot) = self.doctor_report.lock() {
            *slot = Some(report);
        }
        self
    }
}

impl SetupEnv for FakeSetupEnv {
    fn target_os(&self) -> SetupOs {
        self.os
    }

    fn probe_command_version(&self, program: &str, _args: &[&str]) -> Option<String> {
        self.commands.get(program).cloned()
    }

    fn disk_space(&self, _path: &Path) -> Option<DiskSpace> {
        self.disk
    }

    fn memory_info(&self) -> Option<MemoryInfo> {
        self.memory
    }

    fn env_var(&self, key: &str) -> Option<String> {
        self.env_vars.get(key).cloned()
    }

    fn home_dir(&self) -> Option<PathBuf> {
        self.home.clone()
    }

    fn has_passwordless_sudo(&self) -> bool {
        self.passwordless_sudo
    }

    fn path_exists(&self, path: &Path) -> bool {
        if let Ok(files) = self.files.lock()
            && files.contains_key(path)
        {
            return true;
        }
        if let Ok(dirs) = self.dirs.lock()
            && dirs.contains(path)
        {
            return true;
        }
        path.exists()
    }

    fn is_dir(&self, path: &Path) -> bool {
        if let Ok(dirs) = self.dirs.lock()
            && dirs.contains(path)
        {
            return true;
        }
        path.is_dir()
    }

    fn read_file(&self, path: &Path) -> std::io::Result<String> {
        if let Ok(files) = self.files.lock()
            && let Some(content) = files.get(path)
        {
            return Ok(content.clone());
        }
        std::fs::read_to_string(path)
    }

    fn write_file(&self, path: &Path, content: &str) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && let Ok(mut dirs) = self.dirs.lock()
        {
            dirs.insert(parent.to_path_buf());
        }
        if let Ok(mut files) = self.files.lock() {
            files.insert(path.to_path_buf(), content.to_string());
        }
        Ok(())
    }

    fn list_dir_files(&self, dir: &Path) -> std::io::Result<Vec<String>> {
        let mut names = BTreeSet::new();
        let mut found_virtual = false;
        if let Ok(files) = self.files.lock() {
            for p in files.keys() {
                if p.parent() == Some(dir)
                    && let Some(name) = p.file_name().and_then(|s| s.to_str())
                {
                    names.insert(name.to_string());
                    found_virtual = true;
                }
            }
        }
        if !found_virtual && dir.is_dir() {
            for entry in std::fs::read_dir(dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.is_file()
                    && let Some(name) = path.file_name().and_then(|s| s.to_str())
                {
                    names.insert(name.to_string());
                }
            }
        }
        Ok(names.into_iter().collect())
    }

    fn run_command(&self, spec: &CommandSpec) -> std::io::Result<CommandOutput> {
        if let Ok(mut executed) = self.executed.lock() {
            executed.push(spec.clone());
        }
        if let Ok(mut queue) = self.command_outputs.lock()
            && let Some(out) = queue.pop_front()
        {
            return Ok(out);
        }
        Ok(CommandOutput::ok(""))
    }

    fn run_doctor_fix(&self, root: &Path, lang: Lang) -> Result<DoctorReport> {
        if let Ok(slot) = self.doctor_report.lock()
            && let Some(report) = slot.as_ref()
        {
            return Ok(report.clone());
        }
        run_doctor(
            root,
            &DoctorOptions {
                fix: true,
                lang: Some(lang),
            },
        )
    }
}

/// 装机运行选项
#[derive(Debug, Clone, Default)]
pub struct SetupOptions {
    /// 仅计算并输出装机计划，不执行任何下载、安装或写入
    pub dry_run: bool,
    /// 显式覆盖临时受限环境判定：`Some(true)` 对应 `--ephemeral`/`--ci`，
    /// `Some(false)` 对应 `--no-ephemeral`，`None` 按 CI 与磁盘空间自动探测
    pub ephemeral: Option<bool>,
    /// 可选的输出语言覆盖（优先级高于 `manifest.options.skill_lang`）
    pub lang: Option<Lang>,
}

/// 单步装机状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SetupStatus {
    /// 预演计划中待执行
    Planned,
    /// 已完成安装或写入
    Installed,
    /// 已满足或当前项目不需要，幂等跳过
    Skipped,
    /// 执行失败（阻断，退出码为 1）
    Failed,
    /// 非阻断告警（退出码仍为 0）
    Warn,
}

/// 装机报告中的单个步骤
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetupStep {
    /// 稳定步骤标识（如 `submodules`、`just`、`pwsh`、`bque`、`rust`、`nextest`、`lld`、`ephemeral`、`doctor-fix`、`setup-d`）
    pub id: String,
    /// 分类（如 `repo`、`tool`、`env`、`doctor`、`custom`）
    pub category: String,
    /// 步骤状态
    pub status: SetupStatus,
    /// 单行摘要说明
    pub summary: String,
    /// 可选详细信息（例如默认安装路径、体积参考、将写入的配置项等）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// 可选修复或手动操作建议
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remedy: Option<String>,
}

/// 一次装机（或 `--dry-run` 预演）的完整结构化报告
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetupReport {
    /// 项目根目录绝对路径
    pub root: String,
    /// 生效的输出语言（`zh` 或 `en`）
    pub lang: String,
    /// 是否为 `--dry-run` 预演模式
    pub dry_run: bool,
    /// manifest 中记录的已启用层列表
    pub layers: Vec<String>,
    /// 是否启用临时受限环境优化
    pub ephemeral: bool,
    /// 临时受限环境判定原因说明
    pub ephemeral_reason: String,
    /// 是否处于免编译环境（总内存 <= 4 GiB 或可用内存 < 3 GiB 且非 CI 运行器）
    pub no_build: bool,
    /// 免编译环境判定原因说明
    pub no_build_reason: String,
    /// 整体是否成功（无失败步骤即为 true）
    pub ok: bool,
    /// 总步骤数
    pub total: usize,
    /// 计划待执行步骤数
    pub planned: usize,
    /// 已安装/已写入步骤数
    pub installed: usize,
    /// 已跳过步骤数
    pub skipped: usize,
    /// 告警步骤数
    pub warnings: usize,
    /// 失败步骤数
    pub failed: usize,
    /// 逐项装机步骤
    pub steps: Vec<SetupStep>,
}

impl SetupReport {
    /// 统一退出码：存在失败步骤返回 `1`，否则返回 `0`（仅告警或预演仍返回 `0`）
    pub fn exit_code(&self) -> i32 {
        if self.failed > 0 { 1 } else { 0 }
    }
}

/// 使用真实系统环境执行装机（或 `--dry-run` 预演）。
///
/// 以 `.pengj-templates/manifest.json` 为唯一事实源；缺失时返回 `CoreError::MissingManifest`。
pub fn run_setup(project_dir: &Path, opts: &SetupOptions) -> Result<SetupReport> {
    let env = SystemSetupEnv;
    run_setup_with_env(project_dir, opts, &env)
}

/// 通过注入的 [`SetupEnv`] 接缝执行装机（或 `--dry-run` 预演），供核心逻辑与离线测试共用。
pub fn run_setup_with_env(
    project_dir: &Path,
    opts: &SetupOptions,
    env: &dyn SetupEnv,
) -> Result<SetupReport> {
    let root = absolute(project_dir)?;
    let manifest = ProjectManifest::load(&root)?;
    let lang = resolve_lang(&manifest, opts.lang);

    let (ephemeral, ephemeral_reason) = detect_ephemeral(&root, opts.ephemeral, env, lang);
    let (no_build, no_build_reason) = detect_no_build(env, lang);
    let planned_steps = build_setup_plan(
        &root,
        &manifest,
        env,
        ephemeral,
        &ephemeral_reason,
        no_build,
        &no_build_reason,
        lang,
    );

    let steps = if opts.dry_run {
        planned_steps
    } else {
        planned_steps
            .into_iter()
            .map(|step| {
                execute_planned_step(
                    &root,
                    &manifest,
                    ephemeral,
                    &ephemeral_reason,
                    env,
                    opts,
                    lang,
                    step,
                )
            })
            .collect()
    };

    let total = steps.len();
    let planned = steps
        .iter()
        .filter(|s| s.status == SetupStatus::Planned)
        .count();
    let installed = steps
        .iter()
        .filter(|s| s.status == SetupStatus::Installed)
        .count();
    let skipped = steps
        .iter()
        .filter(|s| s.status == SetupStatus::Skipped)
        .count();
    let warnings = steps
        .iter()
        .filter(|s| s.status == SetupStatus::Warn)
        .count();
    let failed = steps
        .iter()
        .filter(|s| s.status == SetupStatus::Failed)
        .count();

    Ok(SetupReport {
        root: display_path(&root),
        lang: lang.as_str().to_string(),
        dry_run: opts.dry_run,
        layers: manifest.layers,
        ephemeral,
        ephemeral_reason,
        no_build,
        no_build_reason,
        ok: failed == 0,
        total,
        planned,
        installed,
        skipped,
        warnings,
        failed,
        steps,
    })
}

// ---------------------------------------------------------------------------
// 装机计划推导（--dry-run 与执行模式共享同一份推导）
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn build_setup_plan(
    root: &Path,
    manifest: &ProjectManifest,
    env: &dyn SetupEnv,
    ephemeral: bool,
    ephemeral_reason: &str,
    no_build: bool,
    no_build_reason: &str,
    lang: Lang,
) -> Vec<SetupStep> {
    let os = env.target_os();
    let mut steps = Vec::new();

    // 1. 子模块拉齐
    if let Some(step) = plan_submodules(root, manifest, env, lang) {
        steps.push(step);
    }

    // 2. just 层（以及 Windows 下的 pwsh）
    if has_layer(manifest, "just") {
        steps.push(plan_just(os, env, lang));
        if os == SetupOs::Windows {
            steps.push(plan_pwsh(env, lang));
        }
    }

    // 3. bque 层
    if has_layer(manifest, "bque") {
        steps.push(plan_bque(os, env, lang));
    }

    // 3.5 gh CLI（启用 agent 层或检测到 GitHub 仓库时安装，免编译轻量沙箱同样装齐）
    if needs_gh(root, manifest, env) {
        steps.push(plan_gh(os, env, lang));
    }

    // 4. rust / rust-workspace 层（含强制测试运行器 nextest，以及 Linux 且启用 use_lld 时的 lld）
    // 在免编译（no_build）轻量云端沙箱环境下跳过重型工具链、nextest 与 lld 安装。
    let has_rust = has_layer(manifest, "rust") || has_layer(manifest, "rust-workspace");
    let has_hakari = root.join(".config").join("hakari.toml").is_file();
    if has_rust {
        if no_build {
            steps.push(skip_no_build_step("rust", "Rust", no_build_reason, lang));
            steps.push(skip_no_build_step(
                "nextest",
                "cargo-nextest",
                no_build_reason,
                lang,
            ));
            if has_hakari {
                steps.push(skip_no_build_step(
                    "hakari",
                    "cargo-hakari",
                    no_build_reason,
                    lang,
                ));
            }
            if os == SetupOs::Linux && uses_lld(manifest) {
                steps.push(skip_no_build_step("lld", "ld.lld", no_build_reason, lang));
            }
        } else {
            steps.push(plan_rust(root, os, env, lang));
            steps.push(plan_nextest(os, env, lang));
            if has_hakari {
                steps.push(plan_hakari(os, env, lang));
            }
            if os == SetupOs::Linux && uses_lld(manifest) {
                steps.push(plan_lld(env, lang));
            }
        }
    }

    // 5. 临时受限环境优化（见 setup_ephemeral.rs）
    steps.push(plan_ephemeral_step(
        has_rust,
        ephemeral,
        ephemeral_reason,
        os,
        env,
        lang,
    ));

    // 6. 本地离线初始化：进程内调用 doctor --fix
    steps.push(plan_doctor_fix(lang));

    // 7. 项目自定义扩展：.pengj-templates/scripts/setup.d/
    steps.push(plan_setup_d(root, os, env, lang));

    steps
}

fn plan_submodules(
    root: &Path,
    manifest: &ProjectManifest,
    env: &dyn SetupEnv,
    lang: Lang,
) -> Option<SetupStep> {
    let gitmodules_path = root.join(".gitmodules");
    let has_gitmodules = env
        .read_file(&gitmodules_path)
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let has_subrepo = has_layer(manifest, "subrepo");

    if !has_gitmodules && !has_subrepo {
        return None;
    }

    if !has_gitmodules {
        return Some(SetupStep {
            id: "submodules".to_string(),
            category: "repo".to_string(),
            status: SetupStatus::Skipped,
            summary: match lang {
                Lang::Zh => "未检测到非空 .gitmodules，跳过子模块拉齐".to_string(),
                Lang::En => "no non-empty .gitmodules found; skipping submodule sync".to_string(),
            },
            detail: None,
            remedy: None,
        });
    }

    Some(SetupStep {
        id: "submodules".to_string(),
        category: "repo".to_string(),
        status: SetupStatus::Planned,
        summary: match lang {
            Lang::Zh => "递归拉齐未初始化的 git 子模块".to_string(),
            Lang::En => "recursively initialize uninitialized git submodules".to_string(),
        },
        detail: Some(match lang {
            Lang::Zh => {
                "命令：git submodule update --init --recursive（按仓库子模块体积拉取）".to_string()
            }
            Lang::En => {
                "command: git submodule update --init --recursive (size depends on submodules)"
                    .to_string()
            }
        }),
        remedy: None,
    })
}

fn plan_just(os: SetupOs, env: &dyn SetupEnv, lang: Lang) -> SetupStep {
    let outdated = if let Some(ver) = env.probe_command_version("just", &["--version"]) {
        let trimmed = ver.strip_prefix("just ").unwrap_or(&ver).trim().to_string();
        if is_just_version_supported(&trimmed) {
            return SetupStep {
                id: "just".to_string(),
                category: "tool".to_string(),
                status: SetupStatus::Skipped,
                summary: match lang {
                    Lang::Zh => format!("just 已安装（{trimmed}），跳过"),
                    Lang::En => format!("just already installed ({trimmed}); skipped"),
                },
                detail: None,
                remedy: None,
            };
        }
        Some(trimmed)
    } else {
        None
    };

    let target = match os {
        SetupOs::Windows => r"%LOCALAPPDATA%\just\bin\just.exe",
        SetupOs::Linux | SetupOs::MacOs => "~/.local/bin/just",
    };

    SetupStep {
        id: "just".to_string(),
        category: "tool".to_string(),
        status: SetupStatus::Planned,
        summary: match (outdated.as_deref(), lang) {
            (Some(old), Lang::Zh) => {
                format!("检测到 just {old} 过旧（模板需要 >= {MIN_JUST_VERSION_STR}），将安装新版 just")
            }
            (Some(old), Lang::En) => format!(
                "just {old} is too old (template requires >= {MIN_JUST_VERSION_STR}); will install newer just"
            ),
            (None, Lang::Zh) => {
                format!("将安装 just（任务运行器，>= {MIN_JUST_VERSION_STR}）")
            }
            (None, Lang::En) => {
                format!("will install just (command runner, >= {MIN_JUST_VERSION_STR})")
            }
        },
        detail: Some(match lang {
            Lang::Zh => format!("默认路径：{target}；大致体积：约 3–5 MB"),
            Lang::En => format!("default path: {target}; approx size: ~3-5 MB"),
        }),
        remedy: Some(match lang {
            Lang::Zh => "手动安装参考：https://github.com/casey/just#installation（Linux 请避免使用旧版 apt）"
                .to_string(),
            Lang::En => "manual install: https://github.com/casey/just#installation (avoid outdated apt packages on Linux)"
                .to_string(),
        }),
    }
}

fn plan_pwsh(env: &dyn SetupEnv, lang: Lang) -> SetupStep {
    if let Some(ver) = env.probe_command_version("pwsh", &["--version"]) {
        return SetupStep {
            id: "pwsh".to_string(),
            category: "tool".to_string(),
            status: SetupStatus::Skipped,
            summary: match lang {
                Lang::Zh => format!("pwsh 已安装（{}），跳过", ver.trim()),
                Lang::En => format!("pwsh already installed ({}); skipped", ver.trim()),
            },
            detail: None,
            remedy: None,
        };
    }

    SetupStep {
        id: "pwsh".to_string(),
        category: "tool".to_string(),
        status: SetupStatus::Planned,
        summary: match lang {
            Lang::Zh => "将安装 pwsh（PowerShell 7，Windows 上的 just 配方需要）".to_string(),
            Lang::En => {
                "will install pwsh (PowerShell 7, required by just recipes on Windows)".to_string()
            }
        },
        detail: Some(match lang {
            Lang::Zh => {
                r"默认路径：%ProgramFiles%\PowerShell\7\pwsh.exe（通过 winget）；大致体积：约 100 MB"
                    .to_string()
            }
            Lang::En => {
                r"default path: %ProgramFiles%\PowerShell\7\pwsh.exe (via winget); approx size: ~100 MB"
                    .to_string()
            }
        }),
        remedy: Some(match lang {
            Lang::Zh => "手动安装命令：winget install Microsoft.PowerShell".to_string(),
            Lang::En => "manual install: winget install Microsoft.PowerShell".to_string(),
        }),
    }
}

fn plan_bque(os: SetupOs, env: &dyn SetupEnv, lang: Lang) -> SetupStep {
    if let Some(ver) = env.probe_command_version("bque", &["--version"]) {
        return SetupStep {
            id: "bque".to_string(),
            category: "tool".to_string(),
            status: SetupStatus::Skipped,
            summary: match lang {
                Lang::Zh => format!("bque 已安装（{}），跳过", ver.trim()),
                Lang::En => format!("bque already installed ({}); skipped", ver.trim()),
            },
            detail: None,
            remedy: None,
        };
    }

    let (target, manual_cmd) = match os {
        SetupOs::Windows => (
            r"%LOCALAPPDATA%\bque\bin\bque.exe",
            "irm https://github.com/pengjiaxusz/bque/releases/latest/download/install.ps1 | iex",
        ),
        SetupOs::Linux | SetupOs::MacOs => (
            "~/.local/bin/bque",
            "curl -fsSL https://github.com/pengjiaxusz/bque/releases/latest/download/install.sh | sh",
        ),
    };

    SetupStep {
        id: "bque".to_string(),
        category: "tool".to_string(),
        status: SetupStatus::Planned,
        summary: match lang {
            Lang::Zh => "将安装 bque（构建队列工具）".to_string(),
            Lang::En => "will install bque (build queue runner)".to_string(),
        },
        detail: Some(match lang {
            Lang::Zh => format!("默认路径：{target}；大致体积：约 3–5 MB"),
            Lang::En => format!("default path: {target}; approx size: ~3-5 MB"),
        }),
        remedy: Some(match lang {
            Lang::Zh => format!("手动安装命令：{manual_cmd}"),
            Lang::En => format!("manual install: {manual_cmd}"),
        }),
    }
}

fn needs_gh(root: &Path, manifest: &ProjectManifest, env: &dyn SetupEnv) -> bool {
    if has_layer(manifest, "agent") {
        return true;
    }
    if env.is_dir(&root.join(".github")) {
        return true;
    }
    env.read_file(&root.join(".git/config"))
        .map(|s| s.contains("github.com"))
        .unwrap_or(false)
}

fn plan_gh(os: SetupOs, env: &dyn SetupEnv, lang: Lang) -> SetupStep {
    if let Some(ver) = env.probe_command_version("gh", &["--version"]) {
        let trimmed = ver.strip_prefix("gh version ").unwrap_or(&ver).trim();
        return SetupStep {
            id: "gh".to_string(),
            category: "tool".to_string(),
            status: SetupStatus::Skipped,
            summary: match lang {
                Lang::Zh => format!("gh 已安装（{trimmed}），跳过"),
                Lang::En => format!("gh already installed ({trimmed}); skipped"),
            },
            detail: None,
            remedy: None,
        };
    }

    let (target, manual_cmd) = match os {
        SetupOs::Windows => (
            r"%ProgramFiles%\GitHub CLI\gh.exe",
            "winget install GitHub.cli --accept-package-agreements --accept-source-agreements",
        ),
        SetupOs::Linux | SetupOs::MacOs => (
            "~/.local/bin/gh",
            "https://github.com/cli/cli/releases/latest",
        ),
    };

    SetupStep {
        id: "gh".to_string(),
        category: "tool".to_string(),
        status: SetupStatus::Planned,
        summary: match lang {
            Lang::Zh => "将安装 gh（GitHub CLI）".to_string(),
            Lang::En => "will install gh (GitHub CLI)".to_string(),
        },
        detail: Some(match lang {
            Lang::Zh => format!("默认路径：{target}；大致体积：约 10–15 MB"),
            Lang::En => format!("default path: {target}; approx size: ~10-15 MB"),
        }),
        remedy: Some(match lang {
            Lang::Zh => format!("手动安装参考：{manual_cmd}"),
            Lang::En => format!("manual install: {manual_cmd}"),
        }),
    }
}

fn skip_no_build_step(id: &str, tool_name: &str, no_build_reason: &str, lang: Lang) -> SetupStep {
    SetupStep {
        id: id.to_string(),
        category: "tool".to_string(),
        status: SetupStatus::Skipped,
        summary: match lang {
            Lang::Zh => format!("免编译环境跳过重型 {tool_name} 安装"),
            Lang::En => format!("no-build environment: skipping heavy {tool_name} install"),
        },
        detail: Some(match lang {
            Lang::Zh => format!("触发原因：{no_build_reason}"),
            Lang::En => format!("reason: {no_build_reason}"),
        }),
        remedy: None,
    }
}

fn plan_rust(root: &Path, os: SetupOs, env: &dyn SetupEnv, lang: Lang) -> SetupStep {
    let rustup = env.probe_command_version("rustup", &["--version"]);
    let cargo = env.probe_command_version("cargo", &["--version"]);
    let rustc = env.probe_command_version("rustc", &["--version"]);
    let has_toolchain_file = env.path_exists(&root.join("rust-toolchain.toml"));

    let target = match os {
        SetupOs::Windows => r"%USERPROFILE%\.cargo\bin / %USERPROFILE%\.rustup",
        SetupOs::Linux | SetupOs::MacOs => "~/.cargo/bin / ~/.rustup",
    };

    if rustup.is_some() && cargo.is_some() && rustc.is_some() && !has_toolchain_file {
        let rustc_ver = rustc.unwrap_or_default();
        return SetupStep {
            id: "rust".to_string(),
            category: "tool".to_string(),
            status: SetupStatus::Skipped,
            summary: match lang {
                Lang::Zh => format!("Rust 工具链已就绪（{rustc_ver}），跳过"),
                Lang::En => format!("Rust toolchain already installed ({rustc_ver}); skipped"),
            },
            detail: None,
            remedy: None,
        };
    }

    if rustup.is_some() && has_toolchain_file {
        return SetupStep {
            id: "rust".to_string(),
            category: "tool".to_string(),
            status: SetupStatus::Planned,
            summary: match lang {
                Lang::Zh => "将通过 rustup 按 rust-toolchain.toml 同步工具链与组件".to_string(),
                Lang::En => {
                    "will sync Rust toolchain and components from rust-toolchain.toml via rustup"
                        .to_string()
                }
            },
            detail: Some(match lang {
                Lang::Zh => {
                    format!("默认路径：{target}；大致体积：按缺口组件约 50–400 MB")
                }
                Lang::En => {
                    format!(
                        "default path: {target}; approx size: ~50-400 MB depending on missing components"
                    )
                }
            }),
            remedy: None,
        };
    }

    SetupStep {
        id: "rust".to_string(),
        category: "tool".to_string(),
        status: SetupStatus::Planned,
        summary: match lang {
            Lang::Zh => {
                "将安装 rustup 与 Rust 工具链（cargo / rustc / rustfmt / clippy）".to_string()
            }
            Lang::En => "will install rustup and Rust toolchain (cargo / rustc / rustfmt / clippy)"
                .to_string(),
        },
        detail: Some(match lang {
            Lang::Zh => format!("默认路径：{target}；大致体积：约 400–800 MB"),
            Lang::En => format!("default path: {target}; approx size: ~400-800 MB"),
        }),
        remedy: Some(match lang {
            Lang::Zh => "手动安装参考：https://rustup.rs".to_string(),
            Lang::En => "manual install: https://rustup.rs".to_string(),
        }),
    }
}

fn plan_nextest(os: SetupOs, env: &dyn SetupEnv, lang: Lang) -> SetupStep {
    if let Some(ver) = env.probe_command_version("cargo-nextest", &["--version"]) {
        let trimmed = ver.strip_prefix("cargo-nextest ").unwrap_or(&ver).trim();
        return SetupStep {
            id: "nextest".to_string(),
            category: "tool".to_string(),
            status: SetupStatus::Skipped,
            summary: match lang {
                Lang::Zh => format!("cargo-nextest 已安装（{trimmed}），跳过"),
                Lang::En => format!("cargo-nextest already installed ({trimmed}); skipped"),
            },
            detail: None,
            remedy: None,
        };
    }

    let target = match os {
        SetupOs::Windows => r"%USERPROFILE%\.cargo\bin\cargo-nextest.exe",
        SetupOs::Linux | SetupOs::MacOs => "~/.cargo/bin/cargo-nextest",
    };
    let archive_url = crate::setup_tools::nextest_archive_url(os, env);

    SetupStep {
        id: "nextest".to_string(),
        category: "tool".to_string(),
        status: SetupStatus::Planned,
        summary: match lang {
            Lang::Zh => "将安装 cargo-nextest 0.9 预编译二进制（Rust 测试运行器）".to_string(),
            Lang::En => {
                "will install cargo-nextest 0.9 prebuilt binary (Rust test runner)".to_string()
            }
        },
        detail: Some(match lang {
            Lang::Zh => {
                format!("默认路径：{target}；预编译归档：{archive_url}；大致体积：约 5–10 MB")
            }
            Lang::En => {
                format!(
                    "default path: {target}; prebuilt archive: {archive_url}; approx size: ~5-10 MB"
                )
            }
        }),
        remedy: Some(match lang {
            Lang::Zh => {
                format!(
                    "手动安装：下载 {archive_url} 并解压到 {target} 所在目录（不走 cargo install 源码编译）"
                )
            }
            Lang::En => {
                format!(
                    "manual install: download {archive_url} and extract into the directory of {target} (do not build from source via cargo install)"
                )
            }
        }),
    }
}

fn plan_hakari(os: SetupOs, env: &dyn SetupEnv, lang: Lang) -> SetupStep {
    if let Some(ver) = env.probe_command_version("cargo-hakari", &["--version"]) {
        let trimmed = ver.strip_prefix("cargo-hakari ").unwrap_or(&ver).trim();
        return SetupStep {
            id: "hakari".to_string(),
            category: "tool".to_string(),
            status: SetupStatus::Skipped,
            summary: match lang {
                Lang::Zh => format!("cargo-hakari 已安装（{trimmed}），跳过"),
                Lang::En => format!("cargo-hakari already installed ({trimmed}); skipped"),
            },
            detail: None,
            remedy: None,
        };
    }

    let target = match os {
        SetupOs::Windows => r"%USERPROFILE%\.cargo\bin\cargo-hakari.exe",
        SetupOs::Linux | SetupOs::MacOs => "~/.cargo/bin/cargo-hakari",
    };
    let archive_url = crate::setup_tools::hakari_archive_url(os, env);

    SetupStep {
        id: "hakari".to_string(),
        category: "tool".to_string(),
        status: SetupStatus::Planned,
        summary: match lang {
            Lang::Zh => "将安装 cargo-hakari 预编译二进制（工作区依赖特性统一工具）".to_string(),
            Lang::En => {
                "will install cargo-hakari prebuilt binary (workspace feature unification tool)"
                    .to_string()
            }
        },
        detail: Some(match lang {
            Lang::Zh => {
                format!("默认路径：{target}；预编译归档：{archive_url}；大致体积：约 5–10 MB")
            }
            Lang::En => {
                format!(
                    "default path: {target}; prebuilt archive: {archive_url}; approx size: ~5-10 MB"
                )
            }
        }),
        remedy: Some(match lang {
            Lang::Zh => {
                format!(
                    "手动安装：下载 {archive_url} 并解压到 {target} 所在目录（或 cargo binstall cargo-hakari）"
                )
            }
            Lang::En => {
                format!(
                    "manual install: download {archive_url} and extract into the directory of {target} (or `cargo binstall cargo-hakari`)"
                )
            }
        }),
    }
}

fn plan_lld(env: &dyn SetupEnv, lang: Lang) -> SetupStep {
    if let Some(ver) = env.probe_command_version("ld.lld", &["--version"]) {
        return SetupStep {
            id: "lld".to_string(),
            category: "tool".to_string(),
            status: SetupStatus::Skipped,
            summary: match lang {
                Lang::Zh => format!("ld.lld 已安装（{}），跳过", ver.trim()),
                Lang::En => format!("ld.lld already installed ({}); skipped", ver.trim()),
            },
            detail: None,
            remedy: None,
        };
    }

    let has_sudo = env.has_passwordless_sudo();
    let detail = match (lang, has_sudo) {
        (Lang::Zh, true) => {
            "默认路径：/usr/bin/ld.lld；大致体积：约 20–50 MB（已检测到免密 sudo，将通过系统包管理器安装）"
                .to_string()
        }
        (Lang::Zh, false) => {
            "默认路径：/usr/bin/ld.lld；大致体积：约 20–50 MB（未检测到免密 sudo，执行时将报错并给出手动安装命令）"
                .to_string()
        }
        (Lang::En, true) => {
            "default path: /usr/bin/ld.lld; approx size: ~20-50 MB (passwordless sudo available; will install via system package manager)"
                .to_string()
        }
        (Lang::En, false) => {
            "default path: /usr/bin/ld.lld; approx size: ~20-50 MB (no passwordless sudo; execution will report manual install command)"
                .to_string()
        }
    };

    SetupStep {
        id: "lld".to_string(),
        category: "tool".to_string(),
        status: SetupStatus::Planned,
        summary: match lang {
            Lang::Zh => "将安装 lld 链接器（ld.lld）".to_string(),
            Lang::En => "will install lld linker (ld.lld)".to_string(),
        },
        detail: Some(detail),
        remedy: Some(match lang {
            Lang::Zh => {
                "手动安装：sudo apt install lld（Debian/Ubuntu）、sudo dnf install lld（Fedora/RHEL）或 sudo pacman -S lld（Arch）"
                    .to_string()
            }
            Lang::En => {
                "manual install: sudo apt install lld (Debian/Ubuntu), sudo dnf install lld (Fedora/RHEL), or sudo pacman -S lld (Arch)"
                    .to_string()
            }
        }),
    }
}

fn plan_doctor_fix(lang: Lang) -> SetupStep {
    SetupStep {
        id: "doctor-fix".to_string(),
        category: "doctor".to_string(),
        status: SetupStatus::Planned,
        summary: match lang {
            Lang::Zh => "执行离线体检修复（doctor --fix）：激活提交钩子、工作区链接与共享编译目录"
                .to_string(),
            Lang::En => {
                "run offline doctor --fix: activate commit hooks, workspace links, and shared build directory"
                    .to_string()
            }
        },
        detail: Some(match lang {
            Lang::Zh => "纯离线进程内调用，不发起任何外网请求".to_string(),
            Lang::En => "runs purely offline in-process without network requests".to_string(),
        }),
        remedy: None,
    }
}

fn discover_setup_d_scripts(root: &Path, os: SetupOs, env: &dyn SetupEnv) -> Vec<String> {
    let dir = root.join(".pengj-templates/scripts/setup.d");
    let mut scripts: Vec<String> = env
        .list_dir_files(&dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|name| os.matches_setup_script(name))
        .collect();
    scripts.sort();
    scripts
}

fn plan_setup_d(root: &Path, os: SetupOs, env: &dyn SetupEnv, lang: Lang) -> SetupStep {
    let glob = os.script_glob();
    let scripts = discover_setup_d_scripts(root, os, env);

    if scripts.is_empty() {
        return SetupStep {
            id: "setup-d".to_string(),
            category: "custom".to_string(),
            status: SetupStatus::Skipped,
            summary: match lang {
                Lang::Zh => format!(
                    "未发现自定义装机扩展脚本（可在 .pengj-templates/scripts/setup.d/ 添加 {glob}）"
                ),
                Lang::En => format!(
                    "no custom setup extension scripts found (add {glob} under .pengj-templates/scripts/setup.d/)"
                ),
            },
            detail: None,
            remedy: None,
        };
    }

    let list = scripts.join(", ");
    SetupStep {
        id: "setup-d".to_string(),
        category: "custom".to_string(),
        status: SetupStatus::Planned,
        summary: match lang {
            Lang::Zh => format!("将按字典序执行 {} 个自定义装机脚本", scripts.len()),
            Lang::En => format!(
                "will run {} custom setup extension script(s) in lexicographical order",
                scripts.len()
            ),
        },
        detail: Some(match lang {
            Lang::Zh => {
                format!("脚本列表：{list}（注入 SETUP_ROOT、SETUP_DRY_RUN、SETUP_EPHEMERAL）")
            }
            Lang::En => {
                format!("scripts: {list} (injects SETUP_ROOT, SETUP_DRY_RUN, SETUP_EPHEMERAL)")
            }
        }),
        remedy: None,
    }
}

// ---------------------------------------------------------------------------
// 装机步骤执行调度
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn execute_planned_step(
    root: &Path,
    manifest: &ProjectManifest,
    ephemeral: bool,
    ephemeral_reason: &str,
    env: &dyn SetupEnv,
    opts: &SetupOptions,
    lang: Lang,
    step: SetupStep,
) -> SetupStep {
    if step.status != SetupStatus::Planned {
        return step;
    }

    match step.id.as_str() {
        "submodules" => crate::setup_tools::execute_submodules(root, env, lang),
        "just" => crate::setup_tools::execute_just(env, lang),
        "pwsh" => crate::setup_tools::execute_pwsh(env, lang),
        "bque" => crate::setup_tools::execute_bque(env, lang),
        "gh" => crate::setup_tools::execute_gh(env, lang),
        "rust" => crate::setup_tools::execute_rust(root, env, lang),
        "nextest" => crate::setup_tools::execute_nextest(env.target_os(), env, lang),
        "hakari" => crate::setup_tools::execute_hakari(env.target_os(), env, lang),
        "lld" => crate::setup_tools::execute_lld(env, lang),
        "ephemeral" => execute_ephemeral_step(manifest, ephemeral_reason, env, lang, step),
        "doctor-fix" => execute_doctor_fix(root, env, lang),
        "setup-d" => execute_setup_d(root, env, opts, ephemeral, lang),
        _ => step,
    }
}

fn execute_doctor_fix(root: &Path, env: &dyn SetupEnv, lang: Lang) -> SetupStep {
    let report = match env.run_doctor_fix(root, lang) {
        Ok(report) => report,
        Err(err) => {
            let err_text = err.to_string();
            let detail = match lang {
                Lang::Zh => err_text,
                Lang::En => sanitize_en_message(&err_text, "doctor --fix returned an error"),
            };
            return SetupStep {
                id: "doctor-fix".to_string(),
                category: "doctor".to_string(),
                status: SetupStatus::Failed,
                summary: match lang {
                    Lang::Zh => "离线体检修复（doctor --fix）执行失败".to_string(),
                    Lang::En => "offline doctor --fix failed to run".to_string(),
                },
                detail: Some(detail),
                remedy: Some(match lang {
                    Lang::Zh => {
                        "运行 pengj-templates-cli doctor --fix --dir . 查看完整诊断".to_string()
                    }
                    Lang::En => {
                        "run `pengj-templates-cli doctor --fix --dir .` for full diagnostics"
                            .to_string()
                    }
                }),
            };
        }
    };

    let mut issue_lines = Vec::new();
    let mut remedies = Vec::new();
    let mut seen_remedies = BTreeSet::new();

    for item in &report.items {
        if item.level == DoctorLevel::Ok {
            continue;
        }
        let tag = match item.level {
            DoctorLevel::Error => "[error]",
            DoctorLevel::Warn => "[warn]",
            DoctorLevel::Ok => continue,
        };
        issue_lines.push(format!("{tag} [{}] {}", item.id, item.summary));
        for d in &item.details {
            if d.level != DoctorLevel::Ok {
                issue_lines.push(format!("  - {}: {}", d.name, d.message));
                if let Some(remedy) = &d.remedy {
                    let trimmed = remedy.trim();
                    if !trimmed.is_empty() && seen_remedies.insert(trimmed.to_string()) {
                        remedies.push(trimmed.to_string());
                    }
                }
            }
        }
        if let Some(output) = &item.output
            && let Some(snippet) = summarize_text_snippet(output)
        {
            issue_lines.push(format!("  - output: {snippet}"));
        }
    }

    if report.errors > 0 {
        let fallback_remedy = match lang {
            Lang::Zh => {
                "运行 pengj-templates-cli doctor --fix --dir . 查看完整诊断并按提示修复".to_string()
            }
            Lang::En => {
                "run `pengj-templates-cli doctor --fix --dir .` for full diagnostics and fixes"
                    .to_string()
            }
        };
        let remedy = if remedies.is_empty() {
            Some(fallback_remedy)
        } else {
            Some(remedies.join(
                "
",
            ))
        };
        return SetupStep {
            id: "doctor-fix".to_string(),
            category: "doctor".to_string(),
            status: SetupStatus::Failed,
            summary: match lang {
                Lang::Zh => format!(
                    "离线体检修复发现 {} 项错误、{} 项警告（共 {} 项检查）",
                    report.errors, report.warnings, report.checks
                ),
                Lang::En => format!(
                    "offline doctor --fix found {} error(s) and {} warning(s) ({} checks)",
                    report.errors, report.warnings, report.checks
                ),
            },
            detail: (!issue_lines.is_empty()).then(|| {
                issue_lines.join(
                    "
",
                )
            }),
            remedy,
        };
    }

    if report.warnings > 0 {
        return SetupStep {
            id: "doctor-fix".to_string(),
            category: "doctor".to_string(),
            status: SetupStatus::Warn,
            summary: match lang {
                Lang::Zh => format!(
                    "离线体检修复已完成，存在 {} 项非阻断警告（共 {} 项检查）",
                    report.warnings, report.checks
                ),
                Lang::En => format!(
                    "offline doctor --fix completed with {} non-blocking warning(s) ({} checks)",
                    report.warnings, report.checks
                ),
            },
            detail: (!issue_lines.is_empty()).then(|| {
                issue_lines.join(
                    "
",
                )
            }),
            remedy: (!remedies.is_empty()).then(|| {
                remedies.join(
                    "
",
                )
            }),
        };
    }

    let activation_lines: Vec<String> = report
        .items
        .iter()
        .filter(|i| matches!(i.id.as_str(), "gate" | "repo" | "worktree"))
        .map(|i| format!("[{}] {}", i.id, i.summary))
        .collect();
    let detail = if !activation_lines.is_empty() {
        Some(activation_lines.join(
            "
",
        ))
    } else if !report.items.is_empty() {
        let ids: Vec<&str> = report.items.iter().map(|i| i.id.as_str()).collect();
        Some(match lang {
            Lang::Zh => format!("已通过检查：{}", ids.join(", ")),
            Lang::En => format!("passed checks: {}", ids.join(", ")),
        })
    } else {
        None
    };

    SetupStep {
        id: "doctor-fix".to_string(),
        category: "doctor".to_string(),
        status: SetupStatus::Installed,
        summary: match lang {
            Lang::Zh => format!("离线体检修复通过（{} 项检查全部就绪）", report.checks),
            Lang::En => format!(
                "offline doctor --fix passed ({} checks ready)",
                report.checks
            ),
        },
        detail,
        remedy: None,
    }
}

fn execute_setup_d(
    root: &Path,
    env: &dyn SetupEnv,
    opts: &SetupOptions,
    ephemeral: bool,
    lang: Lang,
) -> SetupStep {
    let os = env.target_os();
    let scripts = discover_setup_d_scripts(root, os, env);
    if scripts.is_empty() {
        return plan_setup_d(root, os, env, lang);
    }

    let dir = root.join(".pengj-templates/scripts/setup.d");
    let mut failed_names = Vec::new();
    let mut failure_details = Vec::new();

    for name in &scripts {
        let script_path = dir.join(name);
        let spec = build_setup_d_command(root, &script_path, os, opts.dry_run, ephemeral);
        match env.run_command(&spec) {
            Ok(out) if out.success => {}
            Ok(out) => {
                failed_names.push(name.clone());
                let snippet = summarize_command_output(&out.stdout, &out.stderr);
                let line = match (lang, snippet) {
                    (Lang::Zh, Some(msg)) => {
                        format!("{name}（退出码 {}）：{msg}", out.status_code)
                    }
                    (Lang::Zh, None) => format!("{name}（退出码 {}）", out.status_code),
                    (Lang::En, Some(msg)) => format!("{name} (exit {}): {msg}", out.status_code),
                    (Lang::En, None) => format!("{name} (exit {})", out.status_code),
                };
                failure_details.push(line);
            }
            Err(err) => {
                failed_names.push(name.clone());
                let err_text = err.to_string();
                let line = match lang {
                    Lang::Zh => format!("{name}（启动失败：{err_text}）"),
                    Lang::En => format!(
                        "{name} (launch failed: {})",
                        sanitize_en_message(&err_text, "failed to start script")
                    ),
                };
                failure_details.push(line);
            }
        }
    }

    if failed_names.is_empty() {
        return SetupStep {
            id: "setup-d".to_string(),
            category: "custom".to_string(),
            status: SetupStatus::Installed,
            summary: match lang {
                Lang::Zh => format!(
                    "已按字典序执行 {} 个自定义装机脚本（全部成功）",
                    scripts.len()
                ),
                Lang::En => format!(
                    "executed {} custom setup script(s) in lexicographical order (all succeeded)",
                    scripts.len()
                ),
            },
            detail: Some(match lang {
                Lang::Zh => format!("已执行脚本：{}", scripts.join(", ")),
                Lang::En => format!("executed scripts: {}", scripts.join(", ")),
            }),
            remedy: None,
        };
    }

    SetupStep {
        id: "setup-d".to_string(),
        category: "custom".to_string(),
        status: SetupStatus::Failed,
        summary: match lang {
            Lang::Zh => format!(
                "自定义装机脚本执行失败（{}/{} 失败：{}）",
                failed_names.len(),
                scripts.len(),
                failed_names.join(", ")
            ),
            Lang::En => format!(
                "custom setup script(s) failed ({}/{} failed: {})",
                failed_names.len(),
                scripts.len(),
                failed_names.join(", ")
            ),
        },
        detail: Some(failure_details.join("
")),
        remedy: Some(match lang {
            Lang::Zh => {
                "检查失败脚本输出并修复 .pengj-templates/scripts/setup.d/ 后重跑 setup".to_string()
            }
            Lang::En => {
                "inspect the failing script output under .pengj-templates/scripts/setup.d/ and re-run setup"
                    .to_string()
            }
        }),
    }
}

fn build_setup_d_command(
    root: &Path,
    script_path: &Path,
    os: SetupOs,
    dry_run: bool,
    ephemeral: bool,
) -> CommandSpec {
    let script_str = display_path(script_path);
    let ext = script_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    let mut spec = match os {
        SetupOs::Windows if ext.eq_ignore_ascii_case("ps1") => {
            CommandSpec::new("pwsh", &["-NoProfile", "-File", &script_str])
        }
        SetupOs::Windows => CommandSpec::new("cmd", &["/C", &script_str]),
        SetupOs::Linux | SetupOs::MacOs => CommandSpec::new("sh", &[&script_str]),
    }
    .cwd(root);

    spec.env
        .push(("SETUP_ROOT".to_string(), display_path(root)));
    spec.env.push((
        "SETUP_DRY_RUN".to_string(),
        if dry_run { "1" } else { "0" }.to_string(),
    ));
    spec.env.push((
        "SETUP_EPHEMERAL".to_string(),
        if ephemeral { "1" } else { "0" }.to_string(),
    ));
    spec
}

fn summarize_command_output(stdout: &str, stderr: &str) -> Option<String> {
    let stderr_snippet = summarize_text_snippet(stderr);
    let stdout_snippet = summarize_text_snippet(stdout);
    match (stderr_snippet, stdout_snippet) {
        (Some(err), Some(out)) => Some(format!("{err} | {out}")),
        (Some(err), None) => Some(err),
        (None, Some(out)) => Some(out),
        (None, None) => None,
    }
}

fn summarize_text_snippet(raw: &str) -> Option<String> {
    let collapsed = raw
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");
    if collapsed.is_empty() {
        return None;
    }
    const MAX_CHARS: usize = 240;
    if collapsed.chars().count() <= MAX_CHARS {
        Some(collapsed)
    } else {
        let truncated: String = collapsed.chars().take(MAX_CHARS).collect();
        Some(format!("{truncated}..."))
    }
}

fn sanitize_en_message(msg: &str, fallback: &str) -> String {
    if contains_han(msg) {
        fallback.to_string()
    } else {
        msg.to_string()
    }
}

// ---------------------------------------------------------------------------
// 人类可读双语渲染
// ---------------------------------------------------------------------------

/// 将装机报告格式化为面向人的终端文本（遵循 `zh` / `en` 语言轴，英文模式零汉字）
pub fn format_setup_report(report: &SetupReport, lang: Lang) -> String {
    let mut out = String::new();

    match lang {
        Lang::Zh => {
            let mode = if report.dry_run {
                "装机计划（--dry-run 预演，不执行下载或写入）"
            } else {
                "装机执行"
            };
            let _ = writeln!(out, "[setup] {mode}：{}", report.root);
            let eph_state = if report.ephemeral { "开启" } else { "关闭" };
            let _ = writeln!(
                out,
                "[setup] 临时受限环境：{eph_state}（{}）",
                report.ephemeral_reason
            );
            let nb_state = if report.no_build { "开启" } else { "关闭" };
            let _ = writeln!(
                out,
                "[setup] 免编译环境：{nb_state}（{}）",
                report.no_build_reason
            );
        }
        Lang::En => {
            let mode = if report.dry_run {
                "setup plan (--dry-run preview, no downloads or writes)"
            } else {
                "setup execution"
            };
            let _ = writeln!(out, "[setup] {mode}: {}", report.root);
            let eph_state = if report.ephemeral {
                "enabled"
            } else {
                "disabled"
            };
            let _ = writeln!(
                out,
                "[setup] ephemeral environment: {eph_state} ({})",
                report.ephemeral_reason
            );
            let nb_state = if report.no_build {
                "enabled"
            } else {
                "disabled"
            };
            let _ = writeln!(
                out,
                "[setup] no-build environment: {nb_state} ({})",
                report.no_build_reason
            );
        }
    }

    for step in &report.steps {
        let tag = match step.status {
            SetupStatus::Planned => "plan ",
            SetupStatus::Installed => "ok   ",
            SetupStatus::Skipped => "skip ",
            SetupStatus::Warn => "warn ",
            SetupStatus::Failed => "fail ",
        };
        let _ = writeln!(out, "[setup] {tag} [{}] {}", step.id, step.summary);
        if let Some(detail) = &step.detail {
            for line in detail.lines() {
                let _ = writeln!(out, "        {line}");
            }
        }
        if let Some(remedy) = &step.remedy {
            for (idx, line) in remedy.lines().enumerate() {
                if idx == 0 {
                    let _ = writeln!(out, "        -> {line}");
                } else {
                    let _ = writeln!(out, "           {line}");
                }
            }
        }
    }

    match lang {
        Lang::Zh => {
            let _ = writeln!(
                out,
                "[setup] 共 {} 步：计划 {}，已安装 {}，跳过 {}，告警 {}，失败 {}",
                report.total,
                report.planned,
                report.installed,
                report.skipped,
                report.warnings,
                report.failed
            );
        }
        Lang::En => {
            let _ = writeln!(
                out,
                "[setup] {} steps: {} planned, {} installed, {} skipped, {} warnings, {} failed",
                report.total,
                report.planned,
                report.installed,
                report.skipped,
                report.warnings,
                report.failed
            );
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::CoreError;
    use crate::i18n_audit::contains_han;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pengj-setup-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("创建临时目录失败");
        dir
    }

    fn write_manifest(dir: &Path, layers: &[&str], options: BTreeMap<String, serde_json::Value>) {
        let manifest = ProjectManifest {
            tool: "pengj-templates".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            project_name: "demo".to_string(),
            layers: layers.iter().map(|s| (*s).to_string()).collect(),
            options,
            generated_at: "2026-01-01T00:00:00Z".to_string(),
            files: BTreeMap::new(),
        };
        manifest.save(dir).expect("写入 manifest 失败");
    }

    fn assert_json_keys_ascii(value: &serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                for (k, v) in map {
                    assert!(!contains_han(k), "JSON 键名不应含汉字: {k}");
                    assert!(k.is_ascii(), "JSON 键名应为全英文 ASCII: {k}");
                    assert_json_keys_ascii(v);
                }
            }
            serde_json::Value::Array(arr) => {
                for item in arr {
                    assert_json_keys_ascii(item);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn 缺失manifest时返回missing_manifest错误() {
        let dir = temp_dir("missing-manifest");
        let env = FakeSetupEnv::new(SetupOs::Linux);
        let err = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &env,
        )
        .expect_err("缺失 manifest 必须报错");
        assert!(
            matches!(err, CoreError::MissingManifest(_)),
            "预期 MissingManifest，实际为: {err:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 按层裁剪dry_run装机计划() {
        let dir = temp_dir("layer-pruning");
        // 仅 common 层：不应出现 just / pwsh / bque / rust / lld / submodules
        write_manifest(&dir, &["common"], BTreeMap::new());
        let env = FakeSetupEnv::new(SetupOs::Linux);
        let report_common = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &env,
        )
        .expect("common 层预演应成功");
        let ids: Vec<&str> = report_common.steps.iter().map(|s| s.id.as_str()).collect();
        assert!(!ids.contains(&"submodules"));
        assert!(!ids.contains(&"just"));
        assert!(!ids.contains(&"pwsh"));
        assert!(!ids.contains(&"bque"));
        assert!(!ids.contains(&"rust"));
        assert!(!ids.contains(&"nextest"));
        assert!(!ids.contains(&"lld"));
        assert!(ids.contains(&"ephemeral"));
        assert!(ids.contains(&"doctor-fix"));
        assert!(ids.contains(&"setup-d"));

        // Linux 启用 just + bque + rust + subrepo：应包含 just / bque / rust / lld / submodules，不含 pwsh
        write_manifest(
            &dir,
            &["common", "just", "bque", "rust", "subrepo"],
            BTreeMap::new(),
        );
        let report_linux = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &env,
        )
        .expect("Linux 全层预演应成功");
        let ids_linux: Vec<&str> = report_linux.steps.iter().map(|s| s.id.as_str()).collect();
        assert!(ids_linux.contains(&"submodules"));
        assert!(ids_linux.contains(&"just"));
        assert!(!ids_linux.contains(&"pwsh"));
        assert!(ids_linux.contains(&"bque"));
        assert!(ids_linux.contains(&"rust"));
        assert!(ids_linux.contains(&"nextest"));
        assert!(ids_linux.contains(&"lld"));
        let rust_pos = ids_linux.iter().position(|id| *id == "rust").expect("rust");
        let nextest_pos = ids_linux
            .iter()
            .position(|id| *id == "nextest")
            .expect("nextest");
        assert_eq!(nextest_pos, rust_pos + 1, "nextest 步骤应紧跟在 rust 之后");

        // Windows 启用 just + rust：应包含 pwsh，不含 lld
        let env_win = FakeSetupEnv::new(SetupOs::Windows);
        let report_win = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &env_win,
        )
        .expect("Windows 预演应成功");
        let ids_win: Vec<&str> = report_win.steps.iter().map(|s| s.id.as_str()).collect();
        assert!(ids_win.contains(&"pwsh"));
        assert!(ids_win.contains(&"nextest"));
        assert!(!ids_win.contains(&"lld"));

        // Linux 上关闭 use_lld=false：应裁剪 lld
        let mut opts = BTreeMap::new();
        opts.insert("use_lld".to_string(), serde_json::json!(false));
        write_manifest(&dir, &["common", "rust"], opts);
        let report_no_lld = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &env,
        )
        .expect("关闭 use_lld 预演应成功");
        assert!(!report_no_lld.steps.iter().any(|s| s.id == "lld"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 已安装工具在dry_run中标记为跳过且展示未装工具路径与体积() {
        let dir = temp_dir("installed-skip");
        write_manifest(&dir, &["common", "just", "bque", "rust"], BTreeMap::new());

        let env = FakeSetupEnv::new(SetupOs::Linux)
            .with_command("just", "just 1.56.0")
            .with_command("bque", "bque 0.5.0")
            .with_command("rustup", "rustup 1.28.1")
            .with_command("cargo", "cargo 1.85.0")
            .with_command("rustc", "rustc 1.85.0")
            .with_command("cargo-nextest", "cargo-nextest 0.9.95")
            .with_command("ld.lld", "Debian LLD 18.1.3");

        let report = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &env,
        )
        .expect("全已装预演应成功");

        for id in ["just", "bque", "rust", "nextest", "lld"] {
            let step = report
                .steps
                .iter()
                .find(|s| s.id == id)
                .unwrap_or_else(|| panic!("应包含步骤 {id}"));
            assert_eq!(
                step.status,
                SetupStatus::Skipped,
                "已装工具 {id} 应标记为 Skipped"
            );
        }

        // 未安装工具时应标记 Planned 并带默认路径与大致体积参考
        let empty_env = FakeSetupEnv::new(SetupOs::Linux);
        let report_missing = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &empty_env,
        )
        .expect("未装工具预演应成功");

        let just_step = report_missing
            .steps
            .iter()
            .find(|s| s.id == "just")
            .expect("应包含 just");
        assert_eq!(just_step.status, SetupStatus::Planned);
        let just_detail = just_step.detail.as_deref().unwrap_or("");
        assert!(just_detail.contains("~/.local/bin/just"));
        assert!(just_detail.contains("MB"));

        let lld_step = report_missing
            .steps
            .iter()
            .find(|s| s.id == "lld")
            .expect("应包含 lld");
        assert_eq!(lld_step.status, SetupStatus::Planned);
        let lld_detail = lld_step.detail.as_deref().unwrap_or("");
        assert!(lld_detail.contains("/usr/bin/ld.lld"));
        assert!(lld_detail.contains("MB"));

        // 已安装旧版 just（低于 1.56.0）时应标记 Planned 而非 Skipped
        let old_just_env = FakeSetupEnv::new(SetupOs::Linux).with_command("just", "just 1.45.0-1");
        let report_old = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &old_just_env,
        )
        .expect("旧版 just 预演应成功");
        let old_just_step = report_old
            .steps
            .iter()
            .find(|s| s.id == "just")
            .expect("应包含 just");
        assert_eq!(old_just_step.status, SetupStatus::Planned);
        assert!(old_just_step.summary.contains("1.56.0"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 临时受限环境判定矩阵与显式覆盖() {
        let dir = temp_dir("ephemeral-matrix");
        write_manifest(&dir, &["common", "rust"], BTreeMap::new());

        // 1. 磁盘充裕且无 CI -> false
        let ample = FakeSetupEnv::new(SetupOs::Linux).with_disk_space(Some(DiskSpace {
            available_bytes: 120 * 1024 * 1024 * 1024,
            total_bytes: 512 * 1024 * 1024 * 1024,
        }));
        let r1 = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &ample,
        )
        .expect("充裕磁盘预演应成功");
        assert!(!r1.ephemeral);

        // 2. 磁盘可用 < 20 GiB -> true
        let small_disk = FakeSetupEnv::new(SetupOs::Linux).with_disk_space(Some(DiskSpace {
            available_bytes: 12 * 1024 * 1024 * 1024,
            total_bytes: 64 * 1024 * 1024 * 1024,
        }));
        let r2 = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &small_disk,
        )
        .expect("小盘预演应成功");
        assert!(r2.ephemeral);
        let eph_step = r2
            .steps
            .iter()
            .find(|s| s.id == "ephemeral")
            .expect("应有 ephemeral 步骤");
        assert_eq!(eph_step.status, SetupStatus::Planned);

        // 3. CI=true -> true，但 --no-ephemeral 覆盖为 false
        let ci_env = FakeSetupEnv::new(SetupOs::Linux).with_env("CI", "true");
        let r3_ci = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &ci_env,
        )
        .expect("CI 预演应成功");
        assert!(r3_ci.ephemeral);

        let r3_override_off = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: Some(false),
                lang: None,
            },
            &ci_env,
        )
        .expect("--no-ephemeral 预演应成功");
        assert!(!r3_override_off.ephemeral);

        // 4. 磁盘充裕但显式 --ephemeral -> true
        let r4_override_on = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: Some(true),
                lang: None,
            },
            &ample,
        )
        .expect("--ephemeral 预演应成功");
        assert!(r4_override_on.ephemeral);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn 中英双语零汉字混杂与json键名全英文() {
        let dir = temp_dir("bilingual-json");
        let mut opts = BTreeMap::new();
        opts.insert("skill_lang".to_string(), serde_json::json!("en"));
        write_manifest(&dir, &["common", "just", "bque", "rust", "subrepo"], opts);

        let abs = absolute(&dir).expect("路径归一化失败");
        let env = FakeSetupEnv::new(SetupOs::Linux)
            .with_env("CI", "true")
            .with_env("GITHUB_ENV", "/tmp/github_env")
            .with_passwordless_sudo(false)
            .with_file(abs.join(".gitmodules"), "[submodule \"a\"]\npath = a\n")
            .with_file(
                abs.join(".pengj-templates/scripts/setup.d/01-extra.sh"),
                "#!/bin/sh\n",
            );

        // 英文模式（来自 manifest skill_lang=en）：文本与全部字段零汉字，JSON 键名全英文
        let report_en = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &env,
        )
        .expect("英文预演应成功");
        assert_eq!(report_en.lang, "en");
        assert!(!contains_han(&report_en.ephemeral_reason));

        let rendered_en = format_setup_report(&report_en, Lang::En);
        assert!(
            !contains_han(&rendered_en),
            "英文模式渲染输出不应含汉字:\n{rendered_en}"
        );
        for step in &report_en.steps {
            assert!(
                !contains_han(&step.summary),
                "en summary 含汉字: {}",
                step.summary
            );
            if let Some(d) = &step.detail {
                assert!(!contains_han(d), "en detail 含汉字: {d}");
            }
            if let Some(r) = &step.remedy {
                assert!(!contains_han(r), "en remedy 含汉字: {r}");
            }
        }

        let json_en = serde_json::to_value(&report_en).expect("JSON 序列化应成功");
        assert_json_keys_ascii(&json_en);

        // 中文模式（--lang zh 覆盖）：包含「装机」「临时受限环境」术语，且 JSON 键名仍全英文
        let report_zh = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: Some(Lang::Zh),
            },
            &env,
        )
        .expect("中文预演应成功");
        assert_eq!(report_zh.lang, "zh");
        let rendered_zh = format_setup_report(&report_zh, Lang::Zh);
        assert!(contains_han(&rendered_zh));
        assert!(rendered_zh.contains("装机"));
        assert!(rendered_zh.contains("临时受限环境"));

        let json_zh = serde_json::to_value(&report_zh).expect("中文报告 JSON 序列化应成功");
        assert_json_keys_ascii(&json_zh);

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn sample_doctor_report(
        lang: Lang,
        items: Vec<crate::doctor::DoctorItem>,
    ) -> crate::doctor::DoctorReport {
        let checks = items.len();
        let errors = items
            .iter()
            .filter(|i| i.level == DoctorLevel::Error)
            .count();
        let warnings = items
            .iter()
            .filter(|i| i.level == DoctorLevel::Warn)
            .count();
        crate::doctor::DoctorReport {
            root: "/tmp/demo".to_string(),
            lang: lang.as_str().to_string(),
            layers: vec!["common".to_string()],
            ok: errors == 0,
            checks,
            errors,
            warnings,
            custom_count: 0,
            items,
        }
    }

    #[test]
    fn doctor_fix串联真实临时仓库激活钩子与agent工作区链接() {
        let dir = temp_dir("doctor-fix-real");
        // 初始化真实 git 仓库，准备 gate 钩子与 .agents 工作区
        let init_status = Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .expect("执行 git init 失败");
        assert!(init_status.success(), "git init 应成功");

        std::fs::write(
            dir.join(".gitignore"),
            ".trae\n.claude/skills\n.workbuddy/skills\n",
        )
        .expect("写入 .gitignore 失败");
        std::fs::create_dir_all(dir.join(".agents/skills")).expect("创建 .agents/skills 失败");
        std::fs::create_dir_all(dir.join(".githooks")).expect("创建 .githooks 失败");
        for hook in ["commit-msg", "pre-commit", "pre-push"] {
            std::fs::write(
                dir.join(".githooks").join(hook),
                "#!/bin/sh
# gate hook
exit 0
",
            )
            .expect("写入钩子文件失败");
        }
        write_manifest(&dir, &["common", "gate", "agent"], BTreeMap::new());

        let env = FakeSetupEnv::new(SetupOs::Linux);
        let report = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: false,
                ephemeral: Some(false),
                lang: Some(Lang::Zh),
            },
            &env,
        )
        .expect("执行 setup 应成功");

        let doctor_step = report
            .steps
            .iter()
            .find(|s| s.id == "doctor-fix")
            .expect("应包含 doctor-fix 步骤");
        assert_eq!(
            doctor_step.status,
            SetupStatus::Installed,
            "真实仓库 doctor-fix 应全部就绪，实际报告: {doctor_step:?}"
        );
        assert_eq!(report.exit_code(), 0);

        // 验证 git config core.hooksPath 已被激活为 .githooks
        let hooks_path_out = Command::new("git")
            .args(["config", "--local", "--get", "core.hooksPath"])
            .current_dir(&dir)
            .output()
            .expect("读取 core.hooksPath 失败");
        assert!(hooks_path_out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&hooks_path_out.stdout).trim(),
            ".githooks"
        );

        // 验证 agent 工作区链接已就绪
        assert!(dir.join(".trae").exists(), ".trae 链接应已创建");
        assert!(
            dir.join(".claude/skills").exists(),
            ".claude/skills 链接应已创建"
        );
        assert!(
            dir.join(".workbuddy/skills").exists(),
            ".workbuddy/skills 链接应已创建"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn doctor_fix结果映射为installed_warn与failed并遵循退出码() {
        let dir = temp_dir("doctor-fix-mapping");
        write_manifest(&dir, &["common"], BTreeMap::new());

        // 1. 全通过 -> Installed，退出码 0
        let ok_report = sample_doctor_report(
            Lang::En,
            vec![crate::doctor::DoctorItem {
                id: "gate".to_string(),
                category: "gate".to_string(),
                level: DoctorLevel::Ok,
                summary: "commit hooks activated (core.hooksPath=.githooks)".to_string(),
                details: Vec::new(),
                output: None,
            }],
        );
        let env_ok = FakeSetupEnv::new(SetupOs::Linux).with_doctor_report(ok_report);
        let r_ok = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: false,
                ephemeral: Some(false),
                lang: Some(Lang::En),
            },
            &env_ok,
        )
        .expect("doctor ok 执行应成功");
        let step_ok = r_ok
            .steps
            .iter()
            .find(|s| s.id == "doctor-fix")
            .expect("应有 doctor-fix");
        assert_eq!(step_ok.status, SetupStatus::Installed);
        assert_eq!(r_ok.exit_code(), 0);
        assert!(!contains_han(&format_setup_report(&r_ok, Lang::En)));

        // 2. 存在非阻断警告 -> Warn，退出码仍为 0，展开明细与建议
        let warn_report = sample_doctor_report(
            Lang::En,
            vec![crate::doctor::DoctorItem {
                id: "gate".to_string(),
                category: "gate".to_string(),
                level: DoctorLevel::Warn,
                summary: "rival hook leftovers detected".to_string(),
                details: vec![crate::doctor::DoctorDetail {
                    level: DoctorLevel::Warn,
                    name: "husky".to_string(),
                    message: "detected leftover hooks".to_string(),
                    remedy: Some("remove leftover hook files".to_string()),
                }],
                output: None,
            }],
        );
        let env_warn = FakeSetupEnv::new(SetupOs::Linux).with_doctor_report(warn_report);
        let r_warn = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: false,
                ephemeral: Some(false),
                lang: Some(Lang::En),
            },
            &env_warn,
        )
        .expect("doctor warn 执行应成功");
        let step_warn = r_warn
            .steps
            .iter()
            .find(|s| s.id == "doctor-fix")
            .expect("应有 doctor-fix");
        assert_eq!(step_warn.status, SetupStatus::Warn);
        assert_eq!(r_warn.exit_code(), 0);
        assert!(
            step_warn
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("detected leftover hooks")
        );
        assert!(
            step_warn
                .remedy
                .as_deref()
                .unwrap_or("")
                .contains("remove leftover hook files")
        );
        assert!(!contains_han(&format_setup_report(&r_warn, Lang::En)));

        // 3. 存在错误 -> Failed，退出码为 1，展开明细与建议
        let err_report = sample_doctor_report(
            Lang::En,
            vec![crate::doctor::DoctorItem {
                id: "repo".to_string(),
                category: "agent".to_string(),
                level: DoctorLevel::Error,
                summary: "could not fix workspace links".to_string(),
                details: vec![crate::doctor::DoctorDetail {
                    level: DoctorLevel::Error,
                    name: ".trae".to_string(),
                    message: "conflict: path already exists".to_string(),
                    remedy: Some("resolve the conflicting path manually".to_string()),
                }],
                output: None,
            }],
        );
        let env_err = FakeSetupEnv::new(SetupOs::Linux).with_doctor_report(err_report);
        let r_err = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: false,
                ephemeral: Some(false),
                lang: Some(Lang::En),
            },
            &env_err,
        )
        .expect("doctor err 执行应成功");
        let step_err = r_err
            .steps
            .iter()
            .find(|s| s.id == "doctor-fix")
            .expect("应有 doctor-fix");
        assert_eq!(step_err.status, SetupStatus::Failed);
        assert!(!r_err.ok);
        assert_eq!(r_err.exit_code(), 1);
        assert!(
            step_err
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("conflict: path already exists")
        );
        assert!(
            step_err
                .remedy
                .as_deref()
                .unwrap_or("")
                .contains("resolve the conflicting path manually")
        );
        assert!(!contains_han(&format_setup_report(&r_err, Lang::En)));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn setup_d按字典序执行并注入环境变量与跨平台后缀过滤() {
        let dir = temp_dir("setup-d-order-env");
        write_manifest(&dir, &["common"], BTreeMap::new());
        let abs = absolute(&dir).expect("路径归一化失败");
        let setup_d_dir = abs.join(".pengj-templates/scripts/setup.d");

        // Unix 平台：只执行 *.sh 且按字典序排序，忽略 *.ps1 / *.cmd / README.md
        let env_unix = FakeSetupEnv::new(SetupOs::Linux)
            .with_doctor_report(sample_doctor_report(Lang::Zh, Vec::new()))
            .with_file(
                setup_d_dir.join("20-second.sh"),
                "#!/bin/sh
",
            )
            .with_file(
                setup_d_dir.join("10-first.sh"),
                "#!/bin/sh
",
            )
            .with_file(
                setup_d_dir.join("05-win.ps1"),
                "Write-Host hi
",
            )
            .with_file(
                setup_d_dir.join("06-win.cmd"),
                "@echo hi
",
            )
            .with_file(
                setup_d_dir.join("README.md"),
                "# docs
",
            );

        let report_unix = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: false,
                ephemeral: Some(true),
                lang: Some(Lang::Zh),
            },
            &env_unix,
        )
        .expect("Unix setup.d 执行应成功");

        assert_eq!(report_unix.exit_code(), 0);
        let setup_d_step = report_unix
            .steps
            .iter()
            .find(|s| s.id == "setup-d")
            .expect("应有 setup-d");
        assert_eq!(setup_d_step.status, SetupStatus::Installed);

        let cmds = env_unix.executed_commands();
        assert_eq!(cmds.len(), 2, "Unix 应仅执行 2 个 .sh 脚本");
        assert_eq!(cmds[0].program, "sh");
        assert!(cmds[0].args[0].ends_with("10-first.sh"));
        assert_eq!(cmds[1].program, "sh");
        assert!(cmds[1].args[0].ends_with("20-second.sh"));

        let expected_root = display_path(&abs);
        for cmd in &cmds {
            assert_eq!(cmd.cwd.as_deref(), Some(abs.as_path()));
            assert!(
                cmd.env
                    .contains(&("SETUP_ROOT".to_string(), expected_root.clone()))
            );
            assert!(
                cmd.env
                    .contains(&("SETUP_DRY_RUN".to_string(), "0".to_string()))
            );
            assert!(
                cmd.env
                    .contains(&("SETUP_EPHEMERAL".to_string(), "1".to_string()))
            );
        }

        // Windows 平台：执行 *.ps1 / *.cmd / *.bat 且按字典序排序，忽略 *.sh
        let env_win = FakeSetupEnv::new(SetupOs::Windows)
            .with_doctor_report(sample_doctor_report(Lang::En, Vec::new()))
            .with_file(
                setup_d_dir.join("30-third.bat"),
                "@echo 3
",
            )
            .with_file(
                setup_d_dir.join("10-first.ps1"),
                "Write-Host 1
",
            )
            .with_file(
                setup_d_dir.join("20-second.cmd"),
                "@echo 2
",
            )
            .with_file(
                setup_d_dir.join("01-unix.sh"),
                "#!/bin/sh
",
            );

        let report_win = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: false,
                ephemeral: Some(false),
                lang: Some(Lang::En),
            },
            &env_win,
        )
        .expect("Windows setup.d 执行应成功");

        assert_eq!(report_win.exit_code(), 0);
        let cmds_win = env_win.executed_commands();
        assert_eq!(cmds_win.len(), 3, "Windows 应执行 ps1/cmd/bat 共 3 个脚本");
        assert_eq!(cmds_win[0].program, "pwsh");
        assert_eq!(cmds_win[0].args[0], "-NoProfile");
        assert_eq!(cmds_win[0].args[1], "-File");
        assert!(cmds_win[0].args[2].ends_with("10-first.ps1"));
        assert_eq!(cmds_win[1].program, "cmd");
        assert_eq!(cmds_win[1].args[0], "/C");
        assert!(cmds_win[1].args[1].ends_with("20-second.cmd"));
        assert_eq!(cmds_win[2].program, "cmd");
        assert_eq!(cmds_win[2].args[0], "/C");
        assert!(cmds_win[2].args[1].ends_with("30-third.bat"));
        for cmd in &cmds_win {
            assert!(
                cmd.env
                    .contains(&("SETUP_EPHEMERAL".to_string(), "0".to_string()))
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn setup_d无脚本跳过且失败脚本返回退出码1并附带输出摘要() {
        let dir = temp_dir("setup-d-fail");
        write_manifest(&dir, &["common"], BTreeMap::new());
        let abs = absolute(&dir).expect("路径归一化失败");

        // 1. 无脚本时标记 Skipped，退出码 0
        let env_empty = FakeSetupEnv::new(SetupOs::Linux)
            .with_doctor_report(sample_doctor_report(Lang::En, Vec::new()));
        let r_empty = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: false,
                ephemeral: Some(false),
                lang: Some(Lang::En),
            },
            &env_empty,
        )
        .expect("无脚本执行应成功");
        let empty_step = r_empty
            .steps
            .iter()
            .find(|s| s.id == "setup-d")
            .expect("应有 setup-d");
        assert_eq!(empty_step.status, SetupStatus::Skipped);
        assert_eq!(r_empty.exit_code(), 0);
        assert!(env_empty.executed_commands().is_empty());

        // 2. 第二个脚本返回非零退出码 -> Failed，附带输出摘要，退出码 1，且英文零汉字
        let setup_d_dir = abs.join(".pengj-templates/scripts/setup.d");
        let env_fail = FakeSetupEnv::new(SetupOs::Linux)
            .with_doctor_report(sample_doctor_report(Lang::En, Vec::new()))
            .with_file(
                setup_d_dir.join("01-ok.sh"),
                "#!/bin/sh
exit 0
",
            )
            .with_file(
                setup_d_dir.join("02-bad.sh"),
                "#!/bin/sh
exit 42
",
            );
        env_fail.push_command_output(CommandOutput::ok("step 1 ok"));
        env_fail.push_command_output(CommandOutput::fail(42, "missing libssl-dev"));

        let r_fail = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: false,
                ephemeral: Some(false),
                lang: Some(Lang::En),
            },
            &env_fail,
        )
        .expect("失败脚本执行应返回结构化报告");

        assert!(!r_fail.ok);
        assert_eq!(r_fail.exit_code(), 1);
        let fail_step = r_fail
            .steps
            .iter()
            .find(|s| s.id == "setup-d")
            .expect("应有 setup-d");
        assert_eq!(fail_step.status, SetupStatus::Failed);
        let detail = fail_step.detail.as_deref().unwrap_or("");
        assert!(
            detail.contains("02-bad.sh"),
            "detail 应含失败脚本名: {detail}"
        );
        assert!(detail.contains("42"), "detail 应含退出码: {detail}");
        assert!(
            detail.contains("missing libssl-dev"),
            "detail 应含 stderr 摘要: {detail}"
        );

        let rendered_en = format_setup_report(&r_fail, Lang::En);
        assert!(
            !contains_han(&rendered_en),
            "英文失败渲染不应含汉字:\n{rendered_en}"
        );
        let json_en = serde_json::to_value(&r_fail).expect("JSON 序列化应成功");
        assert_json_keys_ascii(&json_en);

        // 中文模式也应包含清晰的中文摘要与输出
        let env_fail_zh = FakeSetupEnv::new(SetupOs::Linux)
            .with_doctor_report(sample_doctor_report(Lang::Zh, Vec::new()))
            .with_file(
                setup_d_dir.join("02-bad.sh"),
                "#!/bin/sh
exit 7
",
            );
        env_fail_zh.push_command_output(CommandOutput::fail(7, "boom"));
        let r_fail_zh = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: false,
                ephemeral: Some(false),
                lang: Some(Lang::Zh),
            },
            &env_fail_zh,
        )
        .expect("中文失败报告应成功");
        assert_eq!(r_fail_zh.exit_code(), 1);
        let rendered_zh = format_setup_report(&r_fail_zh, Lang::Zh);
        assert!(contains_han(&rendered_zh));
        assert!(rendered_zh.contains("02-bad.sh"));
        assert!(rendered_zh.contains("boom"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn posix_df输出解析准确() {
        let sample = "\
Filesystem     1024-blocks      Used Available Capacity Mounted on
/dev/sda1         20971520  10485760  10485760      50% /
";
        let disk = parse_posix_df_pk(sample).expect("应成功解析 df -Pk");
        assert_eq!(disk.total_bytes, 20_971_520 * 1024);
        assert_eq!(disk.available_bytes, 10_485_760 * 1024);
    }

    #[test]
    fn plan_nextest覆盖跨平台路径与已安装跳过及英文零汉字() {
        let installed_env =
            FakeSetupEnv::new(SetupOs::Linux).with_command("cargo-nextest", "cargo-nextest 0.9.95");
        let skip_zh = plan_nextest(SetupOs::Linux, &installed_env, Lang::Zh);
        assert_eq!(skip_zh.id, "nextest");
        assert_eq!(skip_zh.status, SetupStatus::Skipped);
        assert!(skip_zh.summary.contains("0.9.95"));

        let skip_en = plan_nextest(SetupOs::Linux, &installed_env, Lang::En);
        assert_eq!(skip_en.status, SetupStatus::Skipped);
        assert!(!contains_han(&skip_en.summary));

        let linux_x64 = FakeSetupEnv::new(SetupOs::Linux).with_command("uname", "x86_64");
        let plan_x64 = plan_nextest(SetupOs::Linux, &linux_x64, Lang::En);
        assert_eq!(plan_x64.status, SetupStatus::Planned);
        assert!(
            plan_x64
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("~/.cargo/bin/cargo-nextest")
        );
        assert!(
            plan_x64
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("https://get.nexte.st/0.9/linux")
        );
        assert!(!contains_han(&plan_x64.summary));
        assert!(!contains_han(plan_x64.detail.as_deref().unwrap_or("")));
        assert!(!contains_han(plan_x64.remedy.as_deref().unwrap_or("")));

        let linux_arm = FakeSetupEnv::new(SetupOs::Linux).with_command("uname", "aarch64");
        let plan_arm = plan_nextest(SetupOs::Linux, &linux_arm, Lang::Zh);
        assert!(
            plan_arm
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("https://get.nexte.st/0.9/linux-arm")
        );

        let mac_env = FakeSetupEnv::new(SetupOs::MacOs);
        let plan_mac = plan_nextest(SetupOs::MacOs, &mac_env, Lang::En);
        assert!(
            plan_mac
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("https://get.nexte.st/0.9/mac")
        );
        assert!(!contains_han(&plan_mac.summary));

        let win_env = FakeSetupEnv::new(SetupOs::Windows);
        let plan_win = plan_nextest(SetupOs::Windows, &win_env, Lang::Zh);
        assert!(
            plan_win
                .detail
                .as_deref()
                .unwrap_or("")
                .contains(r"%USERPROFILE%\.cargo\bin\cargo-nextest.exe")
        );
        assert!(
            plan_win
                .detail
                .as_deref()
                .unwrap_or("")
                .contains("https://get.nexte.st/0.9/windows")
        );
    }

    #[test]
    fn 免编译沙箱跳过重型rust工具链但保留gh与轻量工具() {
        let dir = temp_dir("no-build-lightweight");
        write_manifest(
            &dir,
            &["common", "agent", "just", "bque", "rust"],
            BTreeMap::new(),
        );
        let env = FakeSetupEnv::new(SetupOs::Linux).with_memory_info(Some(MemoryInfo {
            available_bytes: 2 * 1024 * 1024 * 1024,
            total_bytes: 4 * 1024 * 1024 * 1024,
        }));

        let report = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: None,
            },
            &env,
        )
        .expect("免编译环境预演应成功");

        assert!(report.no_build);
        let step_status = |id: &str| report.steps.iter().find(|s| s.id == id).map(|s| s.status);
        assert_eq!(step_status("just"), Some(SetupStatus::Planned));
        assert_eq!(step_status("bque"), Some(SetupStatus::Planned));
        assert_eq!(step_status("gh"), Some(SetupStatus::Planned));
        assert_eq!(step_status("rust"), Some(SetupStatus::Skipped));
        assert_eq!(step_status("nextest"), Some(SetupStatus::Skipped));
        assert_eq!(step_status("lld"), Some(SetupStatus::Skipped));
        assert_eq!(step_status("doctor-fix"), Some(SetupStatus::Planned));

        // 英文模式零汉字
        let report_en = run_setup_with_env(
            &dir,
            &SetupOptions {
                dry_run: true,
                ephemeral: None,
                lang: Some(Lang::En),
            },
            &env,
        )
        .expect("英文预演应成功");
        let rendered_en = format_setup_report(&report_en, Lang::En);
        assert!(
            !contains_han(&rendered_en),
            "英文输出不得含汉字: {rendered_en}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gh步骤支持跨平台安装与已安装跳过() {
        let installed_env =
            FakeSetupEnv::new(SetupOs::Linux).with_command("gh", "gh version 2.60.0 (2024-10-01)");
        let skip_step = crate::setup_tools::execute_gh(&installed_env, Lang::Zh);
        assert_eq!(skip_step.status, SetupStatus::Skipped);
        assert!(skip_step.summary.contains("2.60.0"));

        let linux_env = FakeSetupEnv::new(SetupOs::Linux);
        let linux_step = crate::setup_tools::execute_gh(&linux_env, Lang::En);
        assert_eq!(linux_step.status, SetupStatus::Installed);
        assert!(!contains_han(&linux_step.summary));
        let cmds = linux_env.executed_commands();
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].program, "sh");
        assert!(cmds[0].args[1].contains("cli/cli/releases"));
        assert!(cmds[0].args[1].contains(".local/bin"));

        let win_env = FakeSetupEnv::new(SetupOs::Windows).with_command("winget", "v1.9");
        let win_step = crate::setup_tools::execute_gh(&win_env, Lang::Zh);
        assert_eq!(win_step.status, SetupStatus::Installed);
        let win_cmds = win_env.executed_commands();
        assert_eq!(win_cmds.len(), 1);
        assert_eq!(win_cmds[0].program, "winget");
        assert!(win_cmds[0].args.iter().any(|a| a == "GitHub.cli"));
    }
}
