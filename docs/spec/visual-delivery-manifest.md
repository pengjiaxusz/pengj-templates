# 声明式视觉交付契约规范

> 关联主地图：`pengjiaxusz/pengj-templates#323`（已锁定决策 `#326`–`#330`）
> 关联父 Spec：`pengjiaxusz/pengj-templates#331`、`pengjiaxusz/pengj-templates#358`

本文档定义跨仓无 PC 网页端异步视觉交付与常驻视觉画廊的统一契约，供所有业务仓通过 `visual-delivery` 模板层与 `gate.yml` / `qa-accept` / `visual-boards` / `autopilot` / `pr` 技能协同消费。

---

## 1. 领域术语边界

严格淘汰含糊的“真机”表述，统一区分两类实机环境，并确立常驻视觉画廊与采图即 QA 术语（完整定义见仓库根 `GLOSSARY.md`）：

| 术语 | 环境 / 概念定义 | 适用范围 |
| :--- | :--- | :--- |
| **云端桌面热机（软光栅实机 / Live DevBox）** | 云端 CI Runner（Windows 2025 VDD 1080p 副屏 / Ubuntu Xvfb `:99`）+ Mesa Lavapipe 软光栅 + 真实 OS 桌面与完整应用进程 | 主力实机验证环境，覆盖绝大部分不依赖物理 GPU 的 UI、布局、窗口协议、热区与交互验收 |
| **物理显卡实机（L4 硬件实机）** | 配备真实物理 GPU 与真实显示器的本地主机 | **仅**用于物理显卡厂商驱动特异 Bug、硬件视频解码（DXVA2/D3D11VA/NVDEC）、120Hz/VRR/HDR 手感、真实 DWM/Mica 合成、真实普通用户 UAC/Defender 拦截；无显卡依赖项时 L4 清单直接标明“无” |
| **视觉画廊（Visual Board）** | 全展开、零折叠、零工程噪声的常驻界面展示 Issue（支持单板或 `1+N` 目录+多画廊模式） | 面向手机与网页审查者呈现跨平台界面终态与动态交互，仅原地更新正文不刷评论 |
| **采图即 QA（Capture-as-QA）** | 将截图/录屏采集视为带 6 项一票否决视觉门禁的质量关卡，强制肉眼验收并自动分流缺陷 | 贯穿 `qa-accept` 与 `visual-boards`，阻断残次渲染图上墙 |

---

## 2. `.github/visual-manifest.toml` Schema（v1 向后兼容扩展）

各业务仓在根目录维护 `.github/visual-manifest.toml`（通过 `visual-delivery` 模板层生成，顶部双语受管说明块随模板刷新，下方配置值列入 `update_ignore` 由业务仓自主维护）。

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `schema_version` | integer | 是 | 固定为 `1`（向后兼容扩展） |
| `ui_paths` | `string[]` | 是 | POSIX glob 列表（支持 `**`）；仅当 PR 改动命中其中任一路径时，服务端 `gate.yml` 才强制校验视觉证据 |
| `[defaults].os` | `"windows" \| "linux"` | 否 | 默认云端桌面热机系统，默认 `"windows"`（Windows 2025 VDD 1080p 副屏） |
| `[defaults].viewport` | string | 否 | 默认视口尺寸，如 `"1920x1080"` |
| `[defaults].launch_cmd` | string | 否 | 热机内启动目标 GUI 应用的默认命令 |
| `[defaults].settle_timeout_ms` | integer | 否 | Lavapipe 软光栅首帧/重绘收敛等待上限（默认 `8000`） |
| `[overlay].bridge_input_trace` | boolean | 否 | 是否由热机侧控制桥（Pillow）通用叠加鼠标点击点、拖拽轨迹与视口标尺（默认 `true`） |
| `[overlay].app_debug_env` | string | 否 | 可选应用侧环境变量名（如 `APP_DEBUG_HITBOX=1`），开启时由应用自行绘制控件内部几何热区/安全区框 |
| `[visual_status].issue_title` | string | 否 | 置顶总览 / 画廊 Issue 标题前缀，默认 `"[Visual Status]"` |
| `[visual_status].issue_number` | integer | 否 | 可选 Issue 编号：`single-board` 模式下为单画廊 Issue 编号，`hub-and-boards` 模式下为极简总览目录 Issue 编号 |
| `[visual_status].mode` | `"single-board" \| "hub-and-boards"` | 否 | 画廊模式；缺省按是否配置 `[[visual_boards]]` 自动推断（声明了 `[[visual_boards]]` 为 `"hub-and-boards"`，否则为 `"single-board"`） |
| `[visual_status].label` | string | 否 | 常驻视觉画廊 Issue 标签名，默认 `"visual-board"` |
| `[[visual_boards]]` | table[] | 否 | 多板画廊声明（`hub-and-boards` 模式），每条含 `id`（唯一标识）、`name`（显示名）、`issue_number`（目标画廊 Issue 编号） |
| `[[scenes]]` | table[] | 否 | 声明式核心视觉场景矩阵，每条含 `id`、`module`、可选 `board`（`hub-and-boards` 模式下映射到 `[[visual_boards]].id`）、`description`、`media`（推荐 `"webp" \| "mp4"`；旧值 `"png"` 兼容解析为静态图但已废弃）、`viewport`、`overlay`（bool）、`script`（交互脚本或命令入口） |

---

## 3. 全链路省流量媒体格式、原生托管与安全红线

1. **原生托管与私有仓隔离**：私有仓与公开仓统一通过官方 **`gh >= v2.107.0 --attach`** 直传目标仓 GitHub 原生 `user-attachments`（兼容 GitHub Web 与 Mobile App 原生内联渲染）。**彻底废弃**草稿 Release `untagged-*` 链接与孤儿分支图床方案；私有仓截图与录屏严禁上传至公开 `ci-worker` 代理仓或公开仓库。
2. **省流量媒介分工与体积红线**：
   - **静态图（对比图、终态截图、双帧诊断图）**：统一使用 **WebP（`q=82–85`）**，单张目标 **`< 300 KB`**、硬上限 **`1 MiB`**。画廊端 `sync-visual-board.mjs --check-file` **硬拦截 PNG**；PR 诊断图仅在明确要求无损像素级比对时可特例附 PNG。
   - **短视频（动态交互、拖拽、缩放、动画与 3D 旋转）**：统一使用**高压缩 H.264 MP4**（`libx264` + `yuv420p` + `CRF 28` + `15–20fps` + `-movflags +faststart`，无声加 `-an`），时长 **`<= 20s`**、目标 **`< 1.5 MiB`**、硬上限 **`4 MiB`**，裸链接独占一行（严禁带 `#alt`、严禁包裹在 `![]()` 中、严禁放进 Markdown 表格）；`--check-file` **硬拦截 WebM 与 GIF**。
3. **服务端门禁向后兼容**：`gate.yml` 与 `.github/workflows/gate-reusable.yml` 的 `check_visual_evidence` 判定逻辑保持仅校验 PR 正文或评论存在原生 `user-attachments` 链接或 `[skip-visual: <理由>]` 豁免标记，确保对存量 PR 零误杀，仅同步更新失败提示文案与 PR 模板引导至 WebP / 高压缩 H.264 MP4 口径。
4. **采集前脱敏红线**：截录前清屏且仅保留目标应用窗口，严禁 PAT、密钥、环境变量或非目标窗口入镜。
5. **原地更新防盖楼**：同 PR 多轮迭代使用 `--edit-last` 原地更新唯一视觉评论；常驻视觉画廊 Issue 仅原地编辑正文，严禁刷评论区。

---

## 4. 调试叠加层双层协作协议

针对热区、焦点、拖拽轨迹与安全区等不可见交互逻辑，采用双层无侵入协作：

1. **热机侧通用叠加（零业务侵入）**：控制桥在捕获期记录 `/input` 操作环形队列，由 Pillow 自动绘制点击序号圆点、拖拽起止向量箭头与视口标尺。
2. **应用侧内部热区叠加（按需开启）**：仅当需要核验控件内部几何命中框或安全区时，通过 `[overlay].app_debug_env` 开启应用内置调试绘制。
3. **双帧对照输出**：涉及热区/焦点/拖拽/避让的改动，输出 **1 张干净成品 WebP + 1 张调试诊断叠加 WebP** 双帧对照（PR 仅在明确要求无损像素级比对时可特例附 PNG）。

---

## 5. 采图即 QA：6 项一票否决视觉门禁与自动缺陷分流

每张待交付或上墙的截图与录屏在上传和写入前，执行 Agent **必须逐张肉眼验收**（严禁仅凭进程退出码或文件非空盲传），并通过 `sync-visual-board.mjs --check-file` 预检与写入 `--qa-checked` 确认：

1. **文字与字形完整**：无方块乱码（`□□□`）、缺字、断字、字形图集花屏重叠或非预期语言混入。
2. **图标与主题材质完整**：无纯白/纯黑占位图标块、SVG 破损、明暗主题撕裂或低对比度不可读。
3. **页面与场景 100% 对号入座**：画面严格匹配声明标题与说明，无错页、空占位或跨条/跨板复贴同一张资产。
4. **零异常环境污染**：非刻意演示异常态的场景，画面不得残留意外报错条、崩溃弹窗、系统任务栏或非诊断帧的调试 HUD。
5. **平台标签真实一致**：标明平台来源（如 `Windows` / `Linux` 或自定义平台对）的资产必须真实采集自对应平台环境。
6. **省流量格式与体积达标**：通过 `--check-file` 魔数与体积校验——WebP（`<= 1 MiB`、目标 `< 300 KB`，画廊硬拦截 PNG）与 H.264 MP4（`<= 4 MiB`、目标 `< 1.5 MiB`，硬拦截 WebM/GIF）。

**自动缺陷分流**：
- **采图脚本或热机环境问题**（缺字体/运行库、切页误点、软光栅首帧未稳定、误留报错条或错传 PNG）：**当场自修并重采**，直到 6 项全绿。
- **产品真实渲染或 UI Bug**（丢字花屏、白块图标、主题撕裂、布局错乱）：**严禁把坏图硬塞画廊充数**；保持该槽位为待修复补采状态（或保留上一版健康图），并将缺陷实证归集至仓库唯一 `Backlog` 草稿 `spec` Issue。

---

## 6. 三层视觉展示面与全展开画廊协议

1. **PR 改动级（PR 正文 `## Evidence` 或唯一原地更新评论）**：
   - 命中 `ui_paths` 时交付 **1–3 个精选省流量成品媒体**（WebP 对比图 `< 300 KB` / `<= 1 MiB`，或 `<= 20s` / `<= 4 MiB` 高压缩 H.264 MP4）；热区/交互类改动额外附 1 张双帧诊断叠加图。
   - 纯重构或无可见 UI 变化的改动允许在 PR 正文或评论中写 `[skip-visual: <理由>]` 显式豁免 `gate.yml` 检查。
2. **父 `spec` 功能级（关单前强制发布的 4 段式《视觉收口简报》）**：
   - **① 核心效果演示**：1 句话结论 + 端到端高压缩 H.264 MP4 或边界矩阵 WebP 对比图；
   - **② 观测盲区 / 待物理显卡实机（L4）验证清单**：仅列物理 GPU/硬件专属项，无显卡依赖项时明确写“无”；
   - **③ 已知残余瑕疵（S2/S3）**：列出待后续润色或审美取舍项；
   - **④ 下一步规划候选**：给出 2–3 条可立项的演进方向。
   - 随后委派 `visual-boards` 原地更新对应常驻视觉画廊。
3. **仓库全局级（常驻视觉画廊，彻底废除 `<details>` 折叠刷新）**：
   - **双模式支持**：轻量项目采用 `single-board`（单置顶 `[Visual Status]` 画廊 Issue）；复杂多模块项目采用 `hub-and-boards`（1 个极简总览目录 Issue + `[[visual_boards]]` 声明的 $N$ 个常驻模块画廊 Issue）。
   - **单/双平台排版**：双平台共有静态图采用 2 列并排对比表（默认 `| Windows | Linux |`，支持 `--platforms "Left,Right"` 自定义）；单平台静态图直接单图展示不留空列；短视频裸链独占一行按平台上下排列，严禁进表格。
   - **5 条纯展示与更新铁律**：
     1. 动什么就换什么图，始终与默认分支一致；
     2. 正文纯展示、零工程元信息噪声（严禁日期 `YYYY-MM-DD`、PR/Spec 编号、Commit SHA、`Lavapipe`/`Xvfb`/`Win2025`、通过数或顶部免责横幅）；
     3. 每图/每视频必带一句人话说明（`**画面名称**：一句话说明界面看点`）；
     4. 全展开、零 `<details>` 折叠、仅原地编辑正文不刷评论区；
     5. `hub-and-boards` 模式下总览目录 Issue 严禁放图片或视频，且目录表必须使用完整 Issue URL。
   - **确定性同步脚本**：`.agents/skills/visual-boards/scripts/sync-visual-board.mjs`（100% 纯 ASCII 英文源码以通过双向 `i18n_audit`，兼容中英文全/半角标点解析与 `--lang zh|en` 写入，自动推断 `--repo`，内置 `--check-file`、`--qa-checked`、重复链接拦截、双平台雷同链接拦截与工程噪声拦截）。

---

## 7. 四技能职责切分与边界说明

| 技能 | 唯一职责 | 不做什么 |
| :--- | :--- | :--- |
| **`qa-accept`** | 云端桌面热机/L4 验收、L1–L4 分片巡检、原始截录与转码、6 项采图即 QA 门禁与自动缺陷分流（归集唯一草稿 `spec`）；验收通过后委派 `visual-boards` | 不手拼常驻画廊排版 |
| **`visual-boards`** | 规定画廊展示维度（单图/多态对照/短视频）、单/双平台排版、上墙前 6 项视觉 QA 门禁、5 条纯展示铁律与 `sync-visual-board.mjs` 确定性原地同步 | 不写工程流水账、不刷画廊评论区、不把残次图充数上墙 |
| **`pr`** | 在 PR 正文或评论附 1–3 个精选省流量 `user-attachments` 视觉证据以通过服务端 `gate.yml` | 不维护主干常驻画廊 |
| **`autopilot`** | 端到端编排；涉及 UI 改动合入或父 `spec` 关单时发布 4 段式《视觉收口简报》并委派 `visual-boards` 更新画廊 | 不再手写 `<details>` 折叠块编辑 `[Visual Status]` |

云端按需网页直连预览由 `pengj-cloud-agent` 统一承载，不纳入业务仓模板。
