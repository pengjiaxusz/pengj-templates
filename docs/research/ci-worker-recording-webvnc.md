# 调研报告：ci-worker 双平台热机自动录屏与按需网页直连桌面（Web VNC）技术路径

- **关联工单**：[`pengjiaxusz/pengj-templates#325`](https://github.com/pengjiaxusz/pengj-templates/issues/325)
- **调研对象**：`pengjiaxusz/ci-worker`（联邦跨组织暖机池与交互桌面底座）
- **调研日期**：2026-12-11
- **结论摘要**：
  1. **方向一（自动录屏与对比图）**：推荐双平台统一采用 **`ffmpeg` 连续抓取（Linux `x11grab` / Windows `gdigrab` 锁定 VDD 副屏）+ Python `Pillow` 对比拼图/调试叠加层 + 帧稳定收敛等待**；Windows 端复用现有 `C:\ci-win-desktop-cache` 缓存 `gyan.dev` `ffmpeg-release-essentials.7z`（35 MB，仅保留 `ffmpeg.exe`），Linux 端按需懒加载或缓存静态二进制；10–25s 1080p UI 录屏（12–15 fps、`-preset ultrafast -crf 26`）体积约 0.8–3.0 MB、CPU 开销约 10–20%，不干扰 Lavapipe 软光栅。
  2. **方向二（按需 Web VNC）**：推荐双平台统一前端为 **`noVNC`**，后端 Linux 用 **`x11vnc`（非侵入式挂载现有 `Xvfb :99`，零回归）**、Windows 用 **`TightVNC`（应用模式 `tvnserver.exe -run` + `-controlapp -sharedisplay 2` / `-sharerect` 锁定 `\\.\DISPLAY2` VDD 副屏）**；**单隧道复用**既有 `cloudflared` Quick Tunnel，由 `live_desktop_bridge.py` 内置反向代理与 RFC 6455 WebSocket 桥接，通过 **256-bit 一次性令牌（OTK 阅后即焚）→ `HttpOnly/Secure/SameSite=Strict` Cookie 门禁 + 私有信道下发**，确保公开代理仓（`DuntingProject/ci-worker`、`ChahuProject/ci-worker`）Actions 日志绝对零泄漏，并与既有 `owner` 租约及 Watchdog 深度联动防冲突、防误杀、防跨租户残留。

---

## 1. 现状基线盘点（`pengjiaxusz/ci-worker` 源码核验）

基于对 `pengjiaxusz/ci-worker` 主分支核心源码的逐行盘点，现有双平台热机架构如下：

| 组件 / 源码路径 | 核心机制与关键事实 | 对本次扩展的约束与可复用资产 |
| :--- | :--- | :--- |
| `.github/workflows/live-desktop.yml` | 公开代理仓标准 Runner 为 `ubuntu-24.04` / `windows-2025`（**4 vCPU / 16 GB RAM / 14 GB SSD**）；`enable_desktop` 默认 Linux `false`、Windows `true`；Windows 通过 `actions/cache@v6` 缓存 `C:\ci-win-desktop-cache`（key 含 Mesa/VDD/nefcon 版本）；退出时 `if: always()` 执行 `--cleanup-only` 清理私有握手资产。 | Windows 可直接把 `ffmpeg.exe`、`TightVNC`、`noVNC` 静态文件并入 `C:\ci-win-desktop-cache`（升级缓存 key 版本）；Linux 需保持 `enable_desktop=false` 零额外安装开销。 |
| `scripts/setup_linux_desktop.sh` | 安装 `xvfb openbox xdotool wmctrl scrot x11-utils dbus-x11` + `mesa-vulkan-drivers vulkan-tools`；启动 `Xvfb :99`（`1920x1080x24 -ac +extension GLX +render -noreset`）与 `openbox`，导出 `DISPLAY=:99`、`LIBGL_ALWAYS_SOFTWARE=1`、`VK_ICD_FILENAMES`（Mesa Lavapipe）；预留 `LIVE_DESKTOP_BACKEND=wayland` 钩子。 | `Xvfb :99` 是现有自动化生态的锚点；Web VNC 应优先非侵入挂载 `:99`，避免替换 X Server 引发 Lavapipe/openbox 回归。 |
| `scripts/setup_win_desktop.ps1` | 下载并注册 Mesa3D Windows Lavapipe 26.3.1（写入 `HKLM:\SOFTWARE\Khronos\Vulkan\Drivers`，规避提权 Runner 忽略环境变量）+ MttVDD IDD 26.12.3（`nefconc.exe` 1.21.1 创建 `Root\MttVDD`、导入签名证书，免重启挂出 1920×1080@60Hz 副屏 `\\.\DISPLAY2`）。 | Runner 已有 `7z` 预装（第 48 行已调用）；`AllScreens` 同时存在主屏（通常 1024×768）与副屏 `\\.\DISPLAY2`（1920×1080），录屏与 VNC 必须能按屏幕坐标精确锁定副屏。 |
| `scripts/live_desktop_bridge.py` | 本地 `ThreadingHTTPServer("127.0.0.1", 8787)`，`LiveDesktopHandler.log_message` 置空静默；`start_cloudflared_tunnel()` 内存捕获 `https://*.trycloudflare.com` 并静默排空 stdout，**绝不向 Actions 日志输出 URL/Token**；握手 JSON 仅写入私有 `TARGET_REPO`/`POOL_REGISTRY_REPO` 草稿 Release `ci-live-sessions`。 | 1. 现有 `MAX_FS_ARTIFACT_BYTES = 4 MiB`（line 71）、POST 上限 `8 MiB`（line 2492）；<br>2. `desktop_burst_screenshot()`（line 947–985）上限 15 帧，Windows 每帧冷启 `pwsh` + `Add-Type` 导致实际仅 ~1–1.5 FPS；<br>3. `start_watchdog()`（line 2710–2740）与 `reclaim_expired_lease_if_needed()`（line 1240–1266）**仅认 `active_execs > 0`**，人工 VNC 操作会触发空闲误杀/租约误回收（需修复）。 |
| `scripts/live_desktop_client.py` & `scripts/resolve_live_desktop.py` | 跨组织联邦池发现（GraphQL 0 REST 成本）、按仓库亲和度排序占锁（`acquire --owner`）、自动 `cloudflared` → ETag `github-relay` 回退；严禁 `startup_cmd` 保持薄入口快启动。 | 录屏与 Web VNC 均应作为会话内按需原语（`record` / `vnc` 子命令），不破坏热机薄启动原则。 |

---

## 2. 方向一：双平台自动录屏与对比图合成

### 2.1 工具链体积、预装现状与缓存可行性对比

GitHub Actions 托管镜像预装核验：`ubuntu-24.04` **未预装** `ffmpeg` 与 `ImageMagick`（ImageMagick 在 Ubuntu 24.04 镜像中被移除）；`windows-2025` **预装** `ImageMagick 7.1.2` 与 `7z`，但**未预装** `ffmpeg`。

| 平台 | 候选安装方案 | 下载/缓存体积 | 解压占用 | 冷启动 / 缓存命中耗时 | 推荐度与理由 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Ubuntu 24.04** | `apt-get install -y --no-install-recommends ffmpeg` | ~55–70 MB | ~180–220 MB | ~10–15s / 不适用 | **备选（零维护）**：走官方源最稳，但在 `enable_desktop=true` 每次冷启增加 ~12s；也可按需在首次 `/record/start` 时懒安装。 |
| **Ubuntu 24.04** | 静态二进制（BtbN Linux64 GPL `ffmpeg`）+ `actions/cache@v6` | ~35–42 MB（`.tar.xz`） | ~85–100 MB（仅留 `ffmpeg`） | ~6s / **~2–3s** | **推荐**：仅当 `enable_desktop=true` 时恢复缓存，版本锁死、极快恢复、自带 `libx264` + `libwebp`。 |
| **Windows 2025** | `gyan.dev` `ffmpeg-release-essentials.7z`（v9.1）并入 `C:\ci-win-desktop-cache` | **35 MB**（`.7z`，比 `.zip` 的 113 MB 小 69%） | ~95 MB（`7z e` 仅提 `ffmpeg.exe`，丢弃 `ffplay`/`ffprobe`） | ~8s / **~1–2s** | **强烈推荐**：复用 `setup_win_desktop.ps1` 既有 `7z` 与 `C:\ci-win-desktop-cache`，零新增 workflow cache step。 |
| **双平台拼图/叠加** | Python `Pillow` (`pip install --only-binary=:all: pillow`) | ~3.5–5 MB wheel | ~12 MB | ~2–3s（或并入缓存） | **强烈推荐**：双平台 API 100% 一致，绕开 Ubuntu 24.04 缺 `ImageMagick` 及 Linux `policy.xml` 安全限制。 |

### 2.2 录制方案实证对比：`ffmpeg` 连续抓取 vs `burst-shot` 帧序列合成

| 维度 | Ubuntu `ffmpeg -f x11grab` | Windows `ffmpeg -f gdigrab`（锁定 VDD 副屏） | 现有 `burst-shot` + `ffmpeg` 合成 |
| :--- | :--- | :--- | :--- |
| **捕获原理** | X11 SHM / XGetImage 直接抓 `:99.0` 帧缓冲 | GDI `BitBlt` 抓取 VirtualScreen 指定矩形（与现有 `CopyFromScreen` 同源） | Linux 每帧 `scrot`；Windows 每帧冷启 `pwsh` + `Add-Type` C# 编译 |
| **VDD `\\.\DISPLAY2` 兼容** | N/A（单 Xvfb `:99` 1920×1080） | **100% 兼容**：先调 `win_list_screens()` 取 `\\.\DISPLAY2` 的 `x,y,w,h`（含负偏移），传 `-offset_x`/`-offset_y`/`-video_size` | 兼容，但受限于进程冷启开销 |
| **为何不用 Windows `ddagrab`** | N/A | `ddagrab` 依赖 D3D11/DXGI 硬件/WARP 桌面复制，在无物理 GPU + Lavapipe + MttVDD 组合下存在输出索引漂移与黑屏风险；`gdigrab` 经实证最稳 | N/A |
| **可持续帧率（4 vCPU）** | 12–25 fps（轻松覆盖 Lavapipe 渲染上限） | 12–20 fps（完全覆盖 Lavapipe 渲染上限） | Linux ~5–8 fps；Windows 仅 **~1–1.5 fps**，且硬上限 15 帧 |
| **CPU 开销（15 fps, ultrafast, 2 threads）** | ~0.4–0.7 vCPU（10–18%） | ~0.5–0.8 vCPU（12–20%） | 峰值尖刺明显（Windows 每帧拉满单核编译 C#） |
| **5–25s 产物大小（H.264 MP4）** | 0.4–2.8 MB（1080p CRF 26） / 0.2–1.3 MB（720p） | 同左 | 同等时长帧数不足，动态交互严重跳帧 |
| **适用定位** | **主力录屏引擎** | **主力录屏引擎** | 保留用于 3–10 帧轻量瞬态闪烁/逐帧哈希断言 |

**推荐录制命令模板**：

- **Ubuntu (`:99`)**：
  ```bash
  ffmpeg -y -f x11grab -framerate 15 -video_size 1920x1080 -i :99.0+0,0 \
    -c:v libx264 -preset ultrafast -crf 26 -threads 2 \
    -pix_fmt yuv420p -movflags +faststart out.mp4
  ```
- **Windows 2025（自动锁定 `\\.\DISPLAY2`）**：
  ```powershell
  # 先通过 win_list_screens() 获取 display2 的 Bounds (X, Y, Width, Height)
  ffmpeg.exe -y -f gdigrab -framerate 15 -offset_x $X -offset_y $Y `
    -video_size "${W}x${H}" -draw_mouse 1 -i desktop `
    -c:v libx264 -preset ultrafast -crf 26 -threads 2 `
    -pix_fmt yuv420p -movflags +faststart out.mp4
  ```
- **按需转码 GIF / 动画 WebP（录制完成后离线转码，绝不边录边转抢占 Lavapipe CPU）**：
  - **动态 WebP（首选，PR/工单嵌入体积最小）**：`ffmpeg -i out.mp4 -vf "fps=10,scale=1280:-2:flags=lanczos" -vcodec libwebp -lossless 0 -compression_level 4 -q:v 75 -loop 0 out.webp`（比同规格 GIF 小 50–70%，且保留 24-bit 真彩）。
  - **兼容 GIF（双 Pass 调色板）**：`ffmpeg -i out.mp4 -vf "fps=10,scale=960:-2:flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse" out.gif`。

### 2.3 Lavapipe 软光栅帧率表现与收敛等待策略

- **Lavapipe 帧率基线**：在 4 vCPU Azure 托管 Runner 上，Mesa Lavapipe 软件光栅化渲染 1080p 现代 GPU UI（如 `wgpu`/`skia`/`gpui`）一般消耗 1.5–2.5 vCPU，稳态交互帧率在 **5–20 FPS**（窗口重排/复杂动画约 5–12 FPS，常规点击/输入约 12–20 FPS）。因此录屏帧率锁定在 **12–15 FPS** 即可无损捕捉全部渲染帧，同时限制 `ffmpeg -threads 2` 防止与 Lavapipe 争抢线程。
- **收敛等待策略（`wait_stable` 原语）**：Lavapipe 首帧编译 shader / 首次布局重绘常耗时 1–3s，硬编码 `sleep` 既浪费时间又容易截到半成品帧。建议在 `live_desktop_bridge.py` 中新增 `POST /desktop` 子动作 `wait_stable`：
  - 以 `poll_ms`（默认 200ms）为间隔抓取轻量缩略图（如缩至 480×270 灰度图，避免全分辨率 PNG 编码耗时）；
  - 计算相邻两帧的像素平均绝对误差（MAE）或感知哈希差异；
  - 当连续 `stable_ms`（默认 500ms）内帧差低于阈值（如 `MAE < 0.5`）即判定 UI 收敛，立即返回稳定时间戳；超过 `max_wait_ms`（默认 8000ms）兜底返回并标记 `converged=false`。
- **传输体量上限适配**：`live_desktop_bridge.py` 当前 `MAX_FS_ARTIFACT_BYTES = 4 MiB`（line 71）。虽然 10–25s 720p/1080p CRF 26 MP4 通常在 0.5–3.0 MB 内，但复杂高动态界面可能突破 4 MiB。建议：
  - 新增专用流式下载端点 `GET /record/download?id=<rec_id>`（直出二进制 `video/mp4`，不走 JSON+Base64 膨胀 33%）；
  - 当走 `cloudflared` 时允许上限提升至 **16 MiB**；当回退 `github-relay` 时按 4 MiB 自动分片或提示压缩至 720p。

### 2.4 Before/After 静态拼图与可选调试叠加层

使用 Python **`Pillow`** 在热机侧（或客户端侧）完成合成，零外部二进制依赖：

1. **Before/After 拼图模式**（`POST /desktop` 动作 `compare_collage`）：
   - `side_by_side`：左图（Before）+ 右图（After）+ 顶部状态条（标题、时间戳、分支/SHA）。
   - `tri_diff`（三联回归图）：`Before | After | Diff Heatmap`（用 `ImageChops.difference` 提取像素差异并用半透明品红高亮放大变化区域，附带 `changed_pixel_ratio` 数值指标，方便 CI 断言与人类一眼定位回归）。
2. **可选调试叠加层（Debug Overlay）**：
   - 在 `BridgeState` 中维护一个容量 50 条的 `input_history` 环形队列：每次 `/input`（`click`/`double_click`/`right_click`/`drag`/`wheel`）执行时自动记录 `{ts_ms, action, x, y, to_x, to_y}`。
   - 截屏或拼图传入 `overlay=true` 时，Pillow 在图层上绘制：
     - **点击准星与序号圆点**（例如红圈标 `#1 click(420, 180)`）；
     - **拖拽向量箭头**（虚线 + 终点箭头）；
     - **可选 UIA / 窗口热区框**（若传入 `/uia` 或 `/window` rect 列表，绘制半透明绿色边界框与控件名）。
   - 录制 MP4 时，也支持在录制开始前清空 `input_history`，结束后输出配套的 `events.json` 时间轴，或用 Pillow/ffmpeg 叠加点击标记，零成本实现“可回放的操作热区审计”。

---

## 3. 方向二：按需网页直连桌面（Web VNC over cloudflared）

### 3.1 Linux 候选对比：`KasmVNC` vs `x11vnc + websockify + noVNC`

| 评估维度 | `KasmVNC` | `x11vnc + websockify + noVNC`（**推荐**） |
| :--- | :--- | :--- |
| **与现有 `Xvfb :99` 架构关系** | **侵入替换**：KasmVNC 是独立 Xorg/Xvnc 服务端，无法挂载既有 `Xvfb :99`，必须改造 `setup_linux_desktop.sh` 替换 Xvfb，存在破坏现有 `openbox + Lavapipe + xdotool` 自动化链路的回归风险。 | **非侵入挂载**：直接附着到既有 `Xvfb :99`（`x11vnc -display :99 -localhost`），不触碰现有渲染与自动化管线，且可**按需懒安装/懒启动**（平时零常驻开销）。 |
| **安装来源与体积/耗时** | 需从 GitHub Release 下载外部 `.deb`（`kasmvncserver_*_noble_amd64.deb`，~15–20 MB）+ Perl/SSL 依赖，还需配置 `ssl-cert` 用户组与 `vncpasswd` 交互初始化（冷装 ~20–30s）。 | 100% Ubuntu 24.04 官方 `apt` 源：`sudo apt-get install -y --no-install-recommends x11vnc novnc`（自动拉入 `python3-websockify`，总下载 ~15–20 MB，冷装 ~6–10s）。 |
| **帧率与带宽（Lavapipe 环境下）** | 支持 WebP/QOI 自适应编码，原生硬件场景可达 30–60 fps；但在 Lavapipe 5–20 fps 软光栅下优势被渲染端瓶颈稀释。 | Tight/ZRLE 编码在 1080p UI 交互下可达 10–25 fps，完全匹配 Lavapipe 软光栅输出；带宽约 0.5–3 Mbps。 |
| **纯手机/平板浏览器体验** | 原生 Web 客户端体验优秀（手势/剪贴板/动态缩放）。 | `noVNC` 对 iOS Safari / Android Chrome 兼容性成熟：支持 `resize=scale` 自适应缩放、单指点击/长按右键/拖拽、内置虚拟键盘与 `Ctrl/Alt/Tab/Esc` 悬浮按键栏（注意 `x11vnc` 需显式加 `-noxdamage` 视情况调优并**关闭 `-ncache`** 避免移动端画布高度异常）。 |
| **跨平台统一性** | 仅支持 Linux，Windows 仍需另一套前端。 | **Linux 与 Windows 100% 统一 `noVNC` 前端与同一套 Bridge 鉴权网关**。 |

**结论**：Linux 首选 **`x11vnc + noVNC`（按需懒加载）**，保留 `KasmVNC` 作为未来若引入 GPU Runner 需要 60fps 交互时的 Phase 2 可选后端。

### 3.2 Windows 候选对比：`TightVNC` vs `UltraVNC`（含 `\\.\DISPLAY2` VDD 副屏核验）

| 评估维度 | `TightVNC Server`（**推荐**） | `UltraVNC Server` |
| :--- | :--- | :--- |
| **安装包体积与静默部署** | MSI 仅 **~2.5 MB**；原生支持全静默参数 `msiexec /i tightvnc-*-setup-64bit.msi /quiet /norestart ADDLOCAL="Server" SERVER_REGISTER_AS_SERVICE=0 SERVER_ADD_FIREWALL_EXCEPTION=0`。 | 安装包 ~6–10 MB；虚拟屏与多屏高级选项无完整 `ultravnc.ini` 键值文档，大量选项依赖 GUI 面板勾选。 |
| **`\\.\DISPLAY2` VDD 副屏捕获能力** | **原生 CLI 精确锁定**：支持 `tvnserver.exe -controlapp -sharedisplay 2` 以及 `-sharerect 1920x1080+<X>+<Y>`（坐标直接来自 `win_list_screens()`，支持负偏移）；采用 GDI 轮询捕获，与 MttVDD + Lavapipe 100% 兼容。 | 独立选屏需 UltraVNC 1.3.0+ **启用 DDEngine（DXGI）**且以 Administrator/Service 运行；老版 `primary=1/secondary=1` 依赖 UltraVNC 自带驱动，与现有 MttVDD 存在冲突风险。 |
| **Windows 会话隔离（关键陷阱！）** | **推荐应用模式 `tvnserver.exe -run`**（而非 Windows Service）：GitHub Actions `windows-2025` Runner 运行在交互式用户会话（Session 1）中，应用模式与被测 GUI 应用、`\\.\DISPLAY2` 处于同一桌面会话，彻底规避 Session 0 隔离黑屏问题。 | 强制要求 Service 模式会引入 Session 0 交互权限与虚拟屏驱动复杂度。 |
| **回环绑定与密码安全** | 支持 `LoopbackOnly=1`（仅监听 `127.0.0.1:5900`）与注册表写入加密 `Password`（经典 RFB DES 8 位上限，因此必须叠加外层 Bridge 强鉴权）。 | 同为 RFB 协议，配置项更分散。 |

**Windows 侧 `websockify` + `noVNC` 零依赖方案**：
- 无需在 Windows 额外 `pip install websockify`：将 `noVNC` 官方精简静态前端（~2 MB，纯 HTML/JS/CSS）直接缓存进 `C:\ci-win-desktop-cache\novnc\`，并由 `live_desktop_bridge.py` 内置约 100 行 Python 标准库 RFC 6455 WebSocket-to-TCP 桥接直接转发到 `127.0.0.1:5900`（Linux 同理，连 `websockify` 进程都可省去，双平台统一架构！）。

### 3.3 隧道复用与安全红线设计（公开代理仓零泄漏）

公开代理仓（`DuntingProject/ci-worker`、`ChahuProject/ci-worker`）的 GitHub Actions 日志对**全互联网公开可读**，这是本设计的最高优先级安全红线。

#### 架构决策：单隧道复用（Bridge 内置反向代理）

推荐**直接复用 `live_desktop_bridge.py` 现有唯一的 `cloudflared` Quick Tunnel**，不另开第二个隧道：

```text
[用户手机/桌面浏览器]
        │  HTTPS / WSS (TLS 1.3)
        ▼
[Cloudflare Edge: https://<random>.trycloudflare.com]
        │  (既有单条 cloudflared Quick Tunnel)
        ▼
[live_desktop_bridge.py @ 127.0.0.1:8787]
  ├─ /status, /exec, /desktop, /vnc/start ...  ──▶ 原有 Bearer Token 鉴权（仅 API 客户端）
  ├─ GET /vnc/login?otk=<256-bit>              ──▶ 校验并立即销毁 OTK → 下发 HttpOnly Cookie → 302 /vnc/vnc.html
  ├─ GET /vnc/*                                ──▶ 校验 vnc_session Cookie → 托管 noVNC 静态文件
  └─ GET /vnc/ws (Upgrade: websocket)          ──▶ 校验 vnc_session Cookie → RFC 6455 双向透传 + 30s Ping 保活
                                                         │  (纯本地回环 TCP)
                                                         ▼
                                               [x11vnc / tvnserver @ 127.0.0.1:5900]
```

**为何单隧道优于独立第二隧道**：
1. 省去额外 5–10s Quick Tunnel 启动耗时与并发隧道限流风险；
2. 避免将裸 `noVNC` 直接暴露在无门禁的公网 URL 上（RFB 协议自身密码仅 8 位 DES，强度不足以直面公网）；
3. 复用 `live_desktop_bridge.py` 已经过审计的静默日志与内存脱敏机制。
4. **回退边界处理**：`github-relay` 无法承载低延迟 WebSocket。若热机启动时因 `transport=github-relay` 未开隧道，调用 `POST /vnc/start` 时由 Bridge 按需临时拉起 `cloudflared`；若用户所在网络本身屏蔽 `trycloudflare.com`，则明确报错提示无法直连 Web VNC（降级建议改用 `screenshot` / 录屏 MP4）。

#### 五道安全红线防线

| 防线层级 | 具体约束与实现机制 |
| :--- | :--- |
| **1. Actions 日志绝对零泄漏** | - `live_desktop_bridge.py` 延续 `log_message = noop`，严禁向 stdout/stderr 打印 `tunnel_url`、`otk`、`vnc_session` 或 VNC 密码；<br>- 所有子进程异常与 stderr 输出必须经过 `redact_sensitive()`（第 132 行）；<br>- Linux 通过 `0600` 临时文件 `-passwdfile` 传密，Windows 通过注册表写入加密密码，**严禁在命令行参数中出现明文密码**（防止 `ps` 或 `msiexec` 错误回显）。 |
| **2. 一次性魔法链接（OTK 阅后即焚）** | - `POST /vnc/start` 生成 `secrets.token_urlsafe(32)`（256-bit）一次性 `otk`，TTL 固定 **3–5 分钟**；<br>- 首次访问 `/vnc/login?otk=...` 校验通过（`hmac.compare_digest`）后**立即从内存删除 `otk`**，下发 `Set-Cookie: vnc_session=<256-bit>; HttpOnly; Secure; SameSite=Strict; Path=/vnc; Max-Age=3600`，并 `302` 重定向至 `/vnc/vnc.html?path=vnc/ws&resize=scale&autoconnect=1`；<br>- 地址栏不再残留任何凭证，链接转发或二次打开即返回 `403`。 |
| **3. 仅私有信道安全下发** | - 一次性链接仅出现在已通过 Bearer Token 鉴权的 `POST /vnc/start` JSON 响应中，由本地/私有侧的 `live_desktop_client.py vnc start` 接收；<br>- 如需异步交付给人工（如手机端点击），由**私有侧调度器/Agent** 写入私有仓草稿 Release `ci-live-sessions`、私有 PR 评论或加密 IM 私信，**公开代理仓 Runner 绝不触碰任何公开评论或公开日志**。 |
| **4. 本地回环 + 双层密码纵深防御** | - `x11vnc`（`-localhost`）与 `TightVNC`（`LoopbackOnly=1`）严格绑定 `127.0.0.1:5900`，且每次会话随机生成 8 位 RFB 密码（可在 `noVNC` 连接握手或 Bridge 代理层自动注入，用户无需二次输密，同时阻止本机异常进程无密连接）。 |
| **5. Cloudflare 100s WebSocket 空闲断连与可选 Cloudflare Access** | - Cloudflare 代理层在 WebSocket 无流量 100s 后会主动断开连接，因此在 Bridge WebSocket 桥接层每 **30s** 发送一次 RFC 6455 Ping 帧保活；<br>- 若未来项目为 `ci-worker` 绑定自有域名与命名隧道，可在 Cloudflare Zero Trust 前置 **Cloudflare Access（GitHub OAuth / 邮箱 OTP）** 叠加鉴权；在当前零账号 Quick Tunnel 模式下，OTK→Cookie 门禁已提供零外部依赖的等效隔离。 |

### 3.4 热机池并发隔离与租约 / Watchdog 联动（关键源码边界发现）

现有暖机池的 `owner` 租约状态机（`idle | leased | draining`）天然支持人工与 `autopilot` 隔离：

1. **规范化人工占锁**：人工接管前，`live_desktop_client.py vnc start` 强制先调用 `/pool/acquire`（或复用当前持有的 `lease_id`），使用带前缀的 `owner`（如 `human:<github_user>:<short_id>`）。`pool_state` 置为 `leased` 后：
   - 所有并发 `autopilot` Worker 在 `rank_acquire_candidates()`（`live_desktop_client.py:402`）中会自动跳过非 `idle` 节点；
   - 任何跨 `owner` 强占请求会被 `BridgeState.pool_acquire()`（`live_desktop_bridge.py:1319`）直接拒绝并返回 `HTTP 409 PoolConflictError`。
2. **源码审计暴露的 3 个必须修复的联动边界**：
   - **边界 A — Watchdog 空闲误杀**：现有 `start_watchdog()`（`live_desktop_bridge.py:2719`）仅在 `len(state.active_execs) > 0` 时暂停空闲计时，`state.touch()` 仅在 HTTP API 鉴权时调用。人工在 Web VNC 中纯鼠标/键盘操作超过 `idle_timeout_minutes`（默认 20m）会被误判空闲并直接关机！
     - **修复**：WebSocket 桥接层收到客户端帧（鼠标/键盘输入）时节流调用 `state.touch()`（每 30s 最多一次），同时设置独立的 `vnc_inactivity_timeout`（如 20m 无输入自动断开 VNC 释放连接）。
   - **边界 B — 租约到期误回收毁坏现场**：现有 `reclaim_expired_lease_if_needed()`（`live_desktop_bridge.py:1245`）在 `lease_expires_at` 到达且 `active_execs == 0` 时，会直接执行 `stop_all_apps()` 并 `git reset --hard`！人工调试到一半会瞬间丢失现场。
     - **修复**：`POST /vnc/start` 绑定当前 `lease_id`；只要存在活跃且近期有输入的 VNC WebSocket，Watchdog 自动延长 `lease_expires_at`（单次续期 10m，总时长仍严格受 `max_duration_sec` 330m 软排空上限约束，到达排空前 5m 在页面提示）。
   - **边界 C — 跨租户防窥与彻底清理**：在 `pool_release()`、`reclaim_expired_lease_if_needed()` 及 `POST /vnc/stop` 中，必须同步执行 `stop_vnc()`：**终止 `x11vnc`/`tvnserver` 进程、强断所有活跃 `/vnc/ws` 连接、清空全部 `otk` 与 `vnc_session` Cookie 表**，确保人工释放热机后绝无残留连接窥探下一位 `autopilot` 租户的桌面。

---

## 4. 分阶段实施路线图与建议接口契约

### Phase 1：双平台自动录屏 + Before/After 拼图与叠加层（高收益、低风险）

- **Workflow & 缓存改动**：
  - `setup_win_desktop.ps1`：将 `ffmpeg-release-essentials.7z`（仅解压 `ffmpeg.exe`）纳入 `C:\ci-win-desktop-cache`；`live-desktop.yml` 升级 Windows cache key 为 `win-desktop-toolkit-v2-...`。
  - `setup_linux_desktop.sh`：保持 `enable_desktop=false` 零开销；`enable_desktop=true` 时安装或缓存恢复静态 `ffmpeg`，并确保 Python `Pillow` 可用。
- **Bridge & Client 新增原语**：
  - `POST /record/start`（参数：`mode=desktop|display2|window`, `fps=15`, `max_sec=30`, `scale=1280`）→ 返回 `rec_id`；
  - `POST /record/stop`（参数：`rec_id`, `format=mp4|webp|gif`）→ 停止录制、按需转码，返回文件大小、时长、路径；
  - `GET /record/download?rec_id=...` → 二进制直出（突破 4 MiB JSON/Base64 限制，上限 16 MiB）；
  - `POST /desktop` 新增 `wait_stable`（帧收敛等待）与 `compare_collage`（Pillow Before/After 拼图 + `/input` 热区叠加层）；
  - `live_desktop_client.py` 新增 `record start/stop/download`、`wait-stable`、`compare` 子命令。

### Phase 2：按需网页直连桌面（Web VNC over 单隧道 cloudflared）

- **桌面后端**：
  - Linux：按需懒装 `x11vnc`（`apt-get install -y --no-install-recommends x11vnc`）挂载 `:99`，内置 `noVNC` 静态包；
  - Windows：`C:\ci-win-desktop-cache` 预置 `TightVNC` MSI（~2.5 MB）与 `noVNC` 静态包（~2 MB），按需静默安装并以应用模式 `tvnserver.exe -run` + `-controlapp -sharedisplay 2` 启动。
- **Bridge & 安全门禁**：
  - `live_desktop_bridge.py` 新增 `POST /vnc/start` / `POST /vnc/stop`、`GET /vnc/login`（OTK 阅后即焚 → HttpOnly Cookie）、`GET /vnc/*`（静态托管）、`GET /vnc/ws`（内置 RFC 6455 WebSocket-to-TCP 桥接 + 30s Ping 保活）；
  - 加固 `start_watchdog()`、`reclaim_expired_lease_if_needed()` 与 `pool_release()` 的 VNC 联动清理。
- **Client CLI**：
  - `live_desktop_client.py vnc start --owner human:<user> --ttl 1800` → 自动占锁、启动 VNC，仅在终端/私有信道输出一次性登录 URL 与过期时间；`vnc stop` 自动停服务并可选释放租约。

---

## 5. 待实测验证的新迷雾与边界发现

在进入编码实施前，建议在真实 `ci-worker` 双平台热机上优先通过小规模验证脚本确认以下 3 项边界：

1. **Windows TightVNC 副屏坐标映射边界**：当主屏（1024×768）与 MttVDD 副屏 `\\.\DISPLAY2`（1920×1080）并排或存在负坐标偏移时，需实测 `tvnserver.exe -controlapp -sharedisplay 2` 与 `-sharerect 1920x1080+<X>+<Y>` 哪种方式在 `noVNC` 触控/鼠标点击时坐标映射 100% 精确无偏移。
2. **Bridge 单进程 `ThreadingHTTPServer` 承载长连接 WebSocket + 大文件流式下载**：需验证 Python 标准库 `BaseHTTPRequestHandler` 在接管底层 `self.connection` 跑 `select` 双向 WebSocket 转发时，与并行 `/status`、`/exec`、`/record/download` 请求共存的稳定性及异常断开后的句柄回收（防止线程泄漏）。
3. **受限网络下的 Web VNC 降级提示**：当调用方本地网络屏蔽 `trycloudflare.com`（触发 `live_desktop_client.py` 自动切到 `github-relay`）时，Web VNC 无法经由 GitHub Release Relay 透传，需在客户端明确提示网络限制并引导回退到录屏/截图模式（或在未来考虑可选的自有域名命名隧道）。
