# 声明式视觉交付契约与按需热机交互验收规范

> 关联主地图：`pengjiaxusz/pengj-templates#323`（已锁定决策 `#326`–`#330`）
> 关联父 Spec：`pengjiaxusz/pengj-templates#331`

本文档定义跨仓无 PC 网页端视觉交付与按需热机（Web VNC）交互验收的统一契约，供所有业务仓通过 `visual-delivery` 模板层与 `gate.yml` / `qa-accept` / `autopilot` / `pr` 技能协同消费。

---

## 1. 领域术语边界

严格淘汰含糊的“真机”表述，统一区分两类实机环境（见仓库根 `GLOSSARY.md`）：

| 术语 | 环境定义 | 适用范围 |
| :--- | :--- | :--- |
| **云端桌面热机（软光栅实机 / Live DevBox）** | 云端 CI Runner（Windows 2025 VDD 1080p 副屏 / Ubuntu Xvfb `:99`）+ Mesa Lavapipe 软光栅 + 真实 OS 桌面与完整应用进程 | 主力实机验证环境，覆盖绝大部分不依赖物理 GPU 的 UI、布局、窗口协议、热区与交互验收 |
| **物理显卡实机（L4 硬件实机）** | 配备真实物理 GPU 与真实显示器的本地主机 | **仅**用于物理显卡厂商驱动特异 Bug、硬件视频解码（DXVA2/D3D11VA/NVDEC）、120Hz/VRR/HDR 手感、真实 DWM/Mica 合成、真实普通用户 UAC/Defender 拦截；无显卡依赖项时 L4 清单直接标明“无” |

---

## 2. `.github/visual-manifest.toml` Schema

各业务仓在根目录维护 `.github/visual-manifest.toml`（通过 `visual-delivery` 模板层生成，顶部受管说明块随模板刷新，下方配置值列入 `update_ignore` 由业务仓自主维护）。

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `schema_version` | integer | 是 | 固定为 `1` |
| `ui_paths` | `string[]` | 是 | POSIX glob 列表（支持 `**`）；仅当 PR 改动命中其中任一路径时，服务端 `gate.yml` 才强制校验视觉证据 |
| `[defaults].os` | `"windows" \| "linux"` | 否 | 默认云端桌面热机系统，默认 `"windows"`（Windows 2025 VDD 1080p 副屏） |
| `[defaults].viewport` | string | 否 | 默认视口尺寸，如 `"1920x1080"` |
| `[defaults].launch_cmd` | string | 否 | 热机内启动目标 GUI 应用的默认命令 |
| `[defaults].settle_timeout_ms` | integer | 否 | Lavapipe 软光栅首帧/重绘收敛等待上限（默认 `8000`） |
| `[overlay].bridge_input_trace` | boolean | 否 | 是否由热机侧控制桥（Pillow）通用叠加鼠标点击点、拖拽轨迹与视口标尺（默认 `true`） |
| `[overlay].app_debug_env` | string | 否 | 可选应用侧环境变量名（如 `APP_DEBUG_HITBOX=1`），开启时由应用自行绘制控件内部几何热区/安全区框 |
| `[visual_status].issue_title` | string | 否 | 置顶活文档 Issue 标题前缀，默认 `"[Visual Status]"` |
| `[[scenes]]` | table[] | 否 | 声明式核心视觉场景矩阵，每条含 `id`、`module`、`description`、`media`（`"png" \| "mp4"`）、`viewport`、`overlay`（bool）、`script`（交互脚本或命令入口） |

---

## 3. 媒体格式、原生托管与安全红线

1. **原生托管**：私有仓与公开仓统一通过官方 **`gh >= v2.107.0 --attach`** 直传目标仓 GitHub 原生 `user-attachments`（兼容 GitHub Web 与 Mobile App 原生内联渲染）。**彻底废弃**草稿 Release `untagged-*` 链接与孤儿分支图床方案。
2. **媒介分工与上限**：
   - 静态对比图（Before/After 拼图）、1080p 终态截图与调试诊断叠加图：统一使用 **PNG**（`< 10 MiB`）。
   - 动态交互、拖拽、缩放、动画与 3D 旋转：统一使用 **H.264 MP4**（`yuv420p`、`<= 20s`、`15–30fps`、`<= 10 MiB`），裸链接独占一行，严禁带 `#alt` 或包裹在 `![]()` 中。
3. **采集前脱敏红线**：截录前清屏且仅保留目标应用窗口，严禁 PAT、密钥、环境变量或非目标窗口入镜；私有仓附件严禁上传至公开 `ci-worker` 代理仓。
4. **原地更新防盖楼**：同 PR 多轮迭代使用 `--edit-last` 原地更新唯一视觉评论；置顶 `[Visual Status]` Issue 使用 `gh issue edit` 原地更新正文。

---

## 4. 调试叠加层双层协作协议

针对热区、焦点、拖拽轨迹与安全区等不可见交互逻辑，采用双层无侵入协作：

1. **热机侧通用叠加（零业务侵入）**：控制桥在捕获期记录 `/input` 操作环形队列，由 Pillow 自动绘制点击序号圆点、拖拽起止向量箭头与视口标尺。
2. **应用侧内部热区叠加（按需开启）**：仅当需要核验控件内部几何命中框或安全区时，通过 `[overlay].app_debug_env` 开启应用内置调试绘制。
3. **双帧对照输出**：涉及热区/焦点/拖拽/避让的改动，输出 **1 张干净成品图 + 1 张调试诊断叠加图** 双帧对照。

---

## 5. 三层视觉展示面协议

1. **PR 改动级（PR 正文 `## Evidence` 或唯一原地更新评论）**：
   - 命中 `ui_paths` 时交付 **1–3 个精选成品媒体**（Before/After PNG 拼图或 `<= 20s` H.264 MP4）；热区/交互类改动额外附 1 张双帧诊断叠加图。
   - 纯重构或无可见 UI 变化的改动允许在 PR 正文或评论中写 `[skip-visual: <理由>]` 显式豁免 `gate.yml` 检查。
2. **父 `spec` 功能级（关单前强制发布的 4 段式《视觉收口简报》）**：
   - **① 核心效果演示**：1 句话结论 + 端到端 H.264 MP4 或边界矩阵对比图；
   - **② 观测盲区 / 待物理显卡实机（L4）验证清单**：仅列物理 GPU/硬件专属项，无显卡依赖项时明确写“无”；
   - **③ 已知残余瑕疵（S2/S3）**：列出待后续润色或审美取舍项；
   - **④ 下一步规划候选**：给出 2–3 条可立项的演进方向。
3. **仓库全局级（唯一置顶 `[Visual Status]` 活文档 Issue）**：
   - 顶部维护全局待物理显卡实机（L4）验证队列；
   - 下方按 `[[scenes]].module` 使用 `<details>` 折叠展示最新 `main` 截图/视频；
   - 随涉及 UI 的父 `spec` 关单原地刷新对应模块，并支持按需手动全量刷新。

---

## 6. 按需网页直连热机交互验收（`/preview`）

- **触发入口**：在 PR / Issue 评论回复 `/preview` 默认拉起 **Windows 2025 云端桌面热机（VDD 1080p 副屏）**；仅当需要验证 Linux 行为时显式回复 `/preview linux`；同步提供 `workflow_dispatch` 备用入口（默认 `windows`）。
- **鉴权与零日志泄漏**：复用 `cloudflared` 隧道与控制桥 `/vnc` 反向代理，每次会话签发 **256-bit 一次性令牌（OTK）**，首次访问立即换发 `HttpOnly/Secure/SameSite=Strict` Cookie 并销毁原 OTK；**严禁**在公开代理仓或公开工作流日志中输出访问 URL 或 OTK。
- **租约隔离与生命周期**：复用热机池 `owner` 租约标记 `human:<actor>`（如 `human:pengjiaxusz`），与 `autopilot` 并发 Worker 自动隔离；默认单次租期 **20 分钟**，WebSocket 活跃自动保活，无操作 **10 分钟**或手动结束会话后立即终止 VNC、清空凭据并归还热机。若回退 `github-relay`，明确提示不支持 Web VNC 并回退至录屏/截图模式。
