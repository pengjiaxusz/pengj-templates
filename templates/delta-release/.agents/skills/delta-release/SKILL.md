---
name: delta-release
description: >-
{% if options["repo_lang"] | default("zh") == "en" %}
  Incremental update packaging and delivery using `unbound-updater` and static `update-manifest.json` (Schema v1). Covers configuring `.pengj-templates/delta-release.toml` together with `[release.delta]` in `.pengj-templates/release.toml` (open-source) or `.pengj-templates/ci-worker.toml` (private), immutable component URL reuse, sliding-window pure-Rust bsdiff patches, local `just delta-pack` / `just delta-verify` workflows, client integration, and the flat app-root directory layout contract for custom packagers. Use when enabling incremental updates, configuring delta releases, reducing release download bandwidth, or integrating custom installers with `unbound-updater`.
  Triggers: delta-release, delta update, incremental update, update-manifest, unbound-updater, bsdiff, immutable components, sliding window, delta-pack, delta-verify, delta_root.
{% else %}
  基于 `unbound-updater` 与静态 `update-manifest.json`（Schema v1）的增量更新打包与发布。涵盖配置 `.pengj-templates/delta-release.toml` 并配合开源 `.pengj-templates/release.toml` 或私有 `.pengj-templates/ci-worker.toml` 的 `[release.delta]`、不可变组件跨版本 URL 复用、滑动窗口纯 Rust bsdiff 差分补丁、本地 `just delta-pack` / `just delta-verify` 工作流、客户端接入，以及自研打包工具的扁平目录布局契约。当需要启用增量更新、降低发版下载流量、排查差分补丁或让自研安装器接入 `unbound-updater` 时使用。
  Triggers: delta-release, 增量更新, 差分更新, 增量发布, update-manifest, unbound-updater, bsdiff, 不可变组件, 滑动窗口, delta-pack, delta-verify, delta_root.
{% endif %}
---

<!-- PENGJ_TEMPLATE_START -->
{% if options["repo_lang"] | default("zh") == "en" %}
# delta-release — incremental update packaging & delivery

This project uses the `delta-release` layer together with `unbound-updater` to deliver incremental updates over pure static hosting (GitHub Releases, static CDNs, or object storage mirrors) with zero dynamic update server.

## Architecture at a glance

- **Immutable component reuse**: Heavy, rarely changing components (such as external runtimes or static asset bundles) are addressed by content SHA-256. When unchanged across releases, the new `update-manifest.json` points directly to the immutable URL from the release where the file first shipped — zero duplicate uploads on the publisher side and zero re-downloads on the client side.
- **Sliding-window binary deltas**: Frequently changing binaries listed in `delta_targets` receive single-hop pure-Rust `bsdiff` patches against the most recent `window` historical releases (default `3`).
- **Automatic size-threshold omission**: If a patch exceeds `patch_threshold` (default `0.70`) of the compressed target archive size, the publisher omits that patch automatically and clients fall back seamlessly to the per-file full archive.
- **Plain HTTP GET & redirect safety**: Every download is a standard single HTTP GET (no `multipart/byteranges`). Cross-origin 302 redirects must never forward `Authorization` or other sensitive headers.

## Configuration

### 1. Local & project defaults (`.pengj-templates/delta-release.toml`)

Keep project-level defaults (`channel`, `window`, `patch_threshold`, `compression`, `manifest_prefix`, `immutable_components`, `delta_targets`) in `.pengj-templates/delta-release.toml`. The header block is managed by template updates; values below it belong to your project.

### 2. Open-source release (`.pengj-templates/release.toml`)

Enable `[release.delta]` in `.pengj-templates/release.toml` (paired with `.github/workflows/release.yml` -> `release-manual-reusable.yml@main`):

```toml
[release.delta]
enabled = true
window = 3
patch_threshold = 0.70
compression = "lz"
manifest_prefix = "update-manifest"
immutable_components = ["runtime"]
delta_targets = ["myapp.exe"]
delta_root = ""
```

### 3. Private Cloud Release Runner (`.pengj-templates/ci-worker.toml`)

Enable `[release.delta]` and set `delta_root` on each `[[release.target]]` that produces a flat application directory:

```toml
[release.delta]
enabled = true
window = 3
patch_threshold = 0.70
compression = "lz"
manifest_prefix = "update-manifest"
immutable_components = ["runtime"]
delta_targets = ["myapp.exe"]

[[release.target]]
id = "windows-x64"
runs_on = "windows-latest"
delta_root = "dist/myapp-windows-x64"
commands = ["cargo build --release"]
assets = ["dist/myapp-windows-x64.zip"]
```

## Local packing & verification (`just` + `unbound-updater`)

Install `unbound-updater` on `PATH`, then use the layer's `just` recipes:

```sh
# Pack a baseline or incremental release (pass --prev-manifest / --prev-dir for deltas)
just delta-pack dist/myapp-linux-x64 0.2.0 linux-x64 \
  https://github.com/org/myapp/releases/download/v0.2.0 \
  target/delta-out \
  --channel stable \
  --immutable-components runtime \
  --delta-targets myapp \
  --prev-manifest target/prev/update-manifest-linux-x64.json \
  --prev-dir target/prev-app

# Offline verification of the manifest against packed assets or an installed app root
just delta-verify target/delta-out/update-manifest.json --assets-dir target/delta-out
just delta-verify target/delta-out/update-manifest.json --app-dir dist/myapp-linux-x64
```

For low-level single-file patch testing, `unbound-updater` also exposes `generate-delta` and `apply-delta`.

## Client integration (`unbound-updater`)

1. Fetch `update-manifest.json` (stripping auth headers on cross-origin redirects) and validate `schema_version == 1`, platform/channel, safe relative paths, and optional Ed25519 signature.
2. Compute `UpdatePlan` (`Skip` / `ApplyDelta` / `DownloadFull` / `Remove`) by hashing files in the local application root.
3. Download only required patches or per-file archives and verify `patch_sha256` / `archive_sha256` (falling back per file to `DownloadFull` on any delta failure).
4. Reconstruct updated files in a same-volume staging directory, apply `executable` bits, and verify the full target SHA-256 (`files[].sha256`) for every reconstructed file.
5. Commit changes atomically with same-volume `.bak` backup & reverse-order rollback on failure, covering additions, overwrites, and `removed_files`.

## Directory layout contract for custom packagers

- `unbound-updater` is decoupled from MSI, NSIS, Inno Setup, or DEB metadata: it operates solely on a **flat, relative-path application root** (`delta_root`).
- Every path in `files` and `removed_files` must be a normalized safe relative path — absolute paths, `..` traversal, and symlinks escaping the app root are rejected.
- Any portable archive or custom installer that unpacks into a standard application root can consume the protocol directly.
- System-managed packages (such as Linux `.deb` managed by `dpkg`) should continue upgrading through the system package manager rather than mutating system directories in-place.
{% else %}
# delta-release —— 增量更新打包与发布

本项目通过 `delta-release` 模板层与 `unbound-updater` 引擎，在纯静态托管（GitHub Releases、静态 CDN 或对象存储镜像，零自建动态服务端）下实现增量更新发布。

## 核心机制速览

- **不可变组件复用**：体积大、变动少的外部运行时或静态资源按内容 SHA-256 寻址。跨版本未变化时，新版 `update-manifest.json` 直接复用其首次发布所在 Release 的不可变 URL——发布端零重复上传，客户端本地哈希命中零重复下载。
- **滑动窗口二进制差分**：列入 `delta_targets` 的高频变动大二进制文件，基于纯 Rust（零 C 工具链依赖）`bsdiff` 为最近 `window` 个历史版本（默认 `3`）生成单跳直达补丁。
- **体积阈值自动省略**：当补丁体积超过目标压缩包体积的 `patch_threshold`（默认 `0.70`）时，发布端自动省略该补丁；客户端无缝回退下载该文件的完整压缩包，同时仍跳过全部未变动组件。
- **纯普通 HTTP GET 与重定向安全**：所有下载均为标准单次 HTTP GET（不依赖 `multipart/byteranges`）；跨域 302 跳转时严禁透传 `Authorization` 等敏感请求头。

## 配置说明

### 1. 项目默认配置（`.pengj-templates/delta-release.toml`）

在 `.pengj-templates/delta-release.toml` 中维护项目级增量发布参数（`channel`、`window`、`patch_threshold`、`compression`、`manifest_prefix`、`immutable_components`、`delta_targets`）。顶部受管说明块随模板刷新，块下配置值归项目所有。

### 2. 开源声明式发版配置（`.pengj-templates/release.toml`）

在 `.pengj-templates/release.toml` 中开启 `[release.delta]`（配合 `.github/workflows/release.yml` 委托 `release-manual-reusable.yml@main`）：

```toml
[release.delta]
enabled = true
window = 3
patch_threshold = 0.70
compression = "lz"
manifest_prefix = "update-manifest"
immutable_components = ["runtime"]
delta_targets = ["myapp.exe"]
delta_root = ""
```

### 3. 私有云端代理发版配置（`.pengj-templates/ci-worker.toml`）

在 `.pengj-templates/ci-worker.toml` 中启用 `[release.delta]`，并为需要产出增量更新清单的 `[[release.target]]` 指定打包后的扁平应用根目录 `delta_root`：

```toml
[release.delta]
enabled = true
window = 3
patch_threshold = 0.70
compression = "lz"
manifest_prefix = "update-manifest"
immutable_components = ["runtime"]
delta_targets = ["myapp.exe"]

[[release.target]]
id = "windows-x64"
runs_on = "windows-latest"
delta_root = "dist/myapp-windows-x64"
commands = ["cargo build --release"]
assets = ["dist/myapp-windows-x64.zip"]
```

## 本地打包与校验（`just` + `unbound-updater`）

确保 `PATH` 中已安装 `unbound-updater`，直接使用本层提供的 `just` 配方：

```sh
# 生成基线或增量更新清单（生成差分时追加 --prev-manifest 与 --prev-dir）
just delta-pack dist/myapp-linux-x64 0.2.0 linux-x64 \
  https://github.com/org/myapp/releases/download/v0.2.0 \
  target/delta-out \
  --channel stable \
  --immutable-components runtime \
  --delta-targets myapp \
  --prev-manifest target/prev/update-manifest-linux-x64.json \
  --prev-dir target/prev-app

# 离线核验清单与打包产物，或针对本地应用目录演练更新计划
just delta-verify target/delta-out/update-manifest.json --assets-dir target/delta-out
just delta-verify target/delta-out/update-manifest.json --app-dir dist/myapp-linux-x64
```

如需单独测试单文件差分生成与还原，可直接调用 `unbound-updater generate-delta` 与 `unbound-updater apply-delta`。

## 客户端接入 `unbound-updater`

1. 拉取 `update-manifest.json`（跨域重定向剥离认证头），校验 `schema_version == 1`、平台/通道、相对路径安全及可选 Ed25519 签名。
2. 扫描本地应用根目录计算各文件 SHA-256，生成逐文件 `UpdatePlan`（`Skip` / `ApplyDelta` / `DownloadFull` / `Remove`）。
3. 仅下载所需补丁或单文件完整归档并核验 `patch_sha256` / `archive_sha256`；任意单文件差分失败时自动降级为 `DownloadFull`。
4. 在同卷临时 staging 目录还原变更文件并恢复 `executable` 权限位，对每个还原文件严格校验完整 SHA-256（匹配 `files[].sha256`）。
5. 通过同卷 `.bak` 备份与原子 `rename` 提交新增、覆盖与 `removed_files` 删除；任一步失败立即逆序回滚全部已提交条目。

## 自研打包与安装工具的目录布局契约

- 协议与 MSI、NSIS、DEB 等特定安装器元数据解耦，仅约束**标准扁平/相对路径应用根目录**（`delta_root`）。
- 清单中所有 `files` 与 `removed_files` 路径必须为规范化安全相对路径，严禁绝对路径、`..` 路径穿越或逃逸出应用目录的符号链接。
- 便携版压缩包及未来自研打包/安装工具只要将应用展开到标准应用根目录，即可直接消费本协议。
- Linux `.deb` 等由系统包管理器接管的安装形态应保持 `dpkg` 升级语义，不在应用内直接覆写系统受管目录。
{% endif %}
<!-- PENGJ_TEMPLATE_END -->

{% if options["repo_lang"] | default("zh") == "en" %}
<!-- Project-specific notes go below (outside the block; preserved on update). -->
## Project-specific delta release notes

> Record here: which components in this project are immutable, which binaries receive delta patches, how `delta_root` is staged by your packaging script, and any signing key conventions.
{% else %}
<!-- 项目专属区域：模板更新只替换上方托管块，本区域归项目所有、完整保留。 -->
## 项目专属增量发布说明

> 在此记录：本项目哪些组件按不可变复用、哪些主程序参与差分补丁、打包脚本如何产出 `delta_root`，以及签名公钥管理约定。
{% endif %}
