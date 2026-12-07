# 纯静态托管下的 Rust 桌面应用增量更新技术路线调研与量化对比

- **调研日期**：2026-12-07
- **对应工单**：[pengjiaxusz/pengj-templates#256](https://github.com/pengjiaxusz/pengj-templates/issues/256)
- **适用场景**：Rust 桌面应用（ThinLTO 编译的 PE/ELF 主程序高频变动 + `runtime/{ffmpeg-lgpl,pdfium}` 等大体积第三方共享库低频变动）+ 纯静态托管（GitHub Releases 及任意支持 HTTP Range 的静态 CDN / 对象存储 / 国内镜像）+ 零自建动态服务端。

---

## 1. 核心结论与选型建议

1. **首选推荐（分阶段演进的混合路线 D）**：
   - **第一阶段（立即可落地、收益最大）**：采用 **路线 A（文件/组件级内容寻址清单拆分）**。将 `runtime/{ffmpeg-lgpl,pdfium}` 等低频大组件与高频主程序解耦，由签名清单 `manifest.json` 引用不可变内容哈希 URL。仅此一步即可在常规发版中将用户下载流量削减 **80%–85%**（从 ~55 MiB 降至 ~10 MiB），实现**任意旧版本单跳直达**与**低频运行时零重复存储**，且对国内镜像 100% 兼容（纯普通 HTTP GET，不依赖 Range）。
   - **第二阶段（高频发版进一步压流）**：升级为 **路线 D（组件级清单 + 主程序预生成二进制差分窗口 $K=3\sim 5$）**。对高频变动的主程序，在 CI 中针对最近 $K$ 个版本生成 `zstd --patch-from`（或纯 Rust `bsdiff` + `ruzstd`）差分补丁，旧于窗口 $K$ 的版本自动回退下载压缩后的单文件主程序（仍无需重下 `runtime/`）。常规更新流量可进一步降至 **2–4 MiB**（相对全量包减少 **93%–96%**），发布端每版本仅多出 ~10–20 MiB 补丁存储，且继续保持纯单次 HTTP GET，无任何镜像 Range 兼容性风险。
2. **不推荐纯多文件 CAS（`casync`/`desync`）托管于 GitHub Releases**：GitHub Releases 单 Release 硬上限为 **1,000 个资产**，100+ MiB 应用按 32–64 KiB 切块会产生 1,600–3,200+ 分块文件，直接触发硬上限；且小块海量请求在国内镜像上延迟极高。
3. **谨慎评估单文件 HTTP Range 分块（`zsync`/`bita`/`blockmap`）**：
   - 2026-12-07 实测证实 GitHub Releases 支持**单段** HTTP Range（`206 Partial Content`），但对**多段** `multipart/byteranges` 返回 **`501 Not Implemented`**（Fastly/Varnish + Azure Blob）；S3/R2/MinIO 同样普遍禁用多段 Range。
   - 对 ThinLTO 编译后的 Rust PE/ELF 主程序，代码微调会引发函数偏移与相对跳转地址级联变化，导致内容寻址分块（FastCDC）哈希大面积失效，压缩率远不如 `bsdiff`/`zstd --patch-from`；因此单文件 HTTP Range 仅适合**半静态大体积未压缩/分块压缩资产包**，不宜作为 Rust 主程序的主力差分引擎。
4. **不推荐引入 Chromium `Zucchini` / `Courgette`**：虽然对可执行文件差分率最优（较 `bsdiff` 再减 22%–62%），但深度耦合 Chromium C++ 代码树、构建与差分内存/耗时极高、无 Rust 生态封装，维护成本远超中小团队收益。

---

## 2. 纯静态托管基础设施实况（GitHub Releases 与静态镜像）

### 2.1 GitHub Releases 一手官方配额与限制

根据 GitHub 官方文档 [About releases - GitHub Docs](https://docs.github.com/zh/repositories/releasing-projects-on-github/about-releases)（英文企业云同源规范：[About releases - GitHub Enterprise Cloud Docs](https://docs.github.com/enterprise-cloud@latest/repositories/releasing-projects-on-github/about-releases)）：

| 维度 | 官方限制 | 对增量更新架构的影响 |
| :--- | :--- | :--- |
| **单 Release 资产数量上限** | **最多 1,000 个资产** | 彻底否决「每块一个文件」的多文件 CAS（`casync`/`desync`）直接托管在单个 Release；组件拆分（~5–20 个资产）与 $K=5\sim 10$ 滑动窗口差分（~10–30 个资产）完全在安全区。 |
| **单文件大小上限** | **严格小于 2 GiB** | 桌面应用主程序与单个 `runtime/` 组件包均远小于 2 GiB；若使用 `zstd --patch-from`，需注意 Zstd 字典参考文件上限同样为 2 GB（见第 3.2 节）。 |
| **总存储空间与带宽** | **官方未设总大小与带宽上限** | 在公开仓库合理合规使用下，适度的 $O(K)$ 窗口补丁或不可变组件复用无直接存储计费压力。 |

### 2.2 GitHub Releases HTTP Range 实测与重定向机制（2026-12-07 实测）

2026-12-07 针对公开仓库 Release 资产 `https://github.com/meta/zstd/releases/download/v1.6.0/zstd-1.6.0.tar.gz` 执行实测（使用标准 `curl -sI -L`）：

1. **初始 302 跳转与临时签名 URL**：
   - 请求 `github.com/.../releases/download/...` 返回 `HTTP/2 302`，`Location` 指向 `https://release-assets.githubusercontent.com/github-production-release-asset/...`（历史亦见 `objects.githubusercontent.com`，参见 [GitHub Community Discussion #165767](https://github.com/orgs/community/discussions/165767)）。
   - 底层存储响应头为 `server: Windows-Azure-Blob/1.0 Microsoft-HTTPAPI/2.0`，前置 CDN 为 Fastly/Varnish（`via: 1.1 varnish, 1.1 varnish`），URL 附带短时有效的 Azure SAS + JWT 签名（约 1 小时过期）。
   - **安全红线**：跨域 302 跳转时客户端**必须剥离 `Authorization` / 私有 Token 请求头**，防止凭证泄露给第三方对象存储（参考 `electron-updater` 历史漏洞 [GHSA-p2f4-r6v6-j797 / CVE-2026-54673](https://github.com/advisories/GHSA-p2f4-r6v6-j797)）。
2. **单段 Range 请求（`Range: bytes=0-1023`）——原生支持**：
   - 跟随 302 后返回 **`HTTP/2 206`**、`accept-ranges: bytes`、`content-range: bytes 0-1023/2564432`、`content-length: 1024`。
   - 结论：**断点续传与单段分片拉取原生可用**。
3. **多段 Range 请求（`Range: bytes=0-63,128-191`）——原生拒绝**：
   - 跟随 302 后返回 **`HTTP/2 501`**（`server: Varnish`），拒绝 `multipart/byteranges`。
   - 结论：**任何依赖 HTTP 多段 Range 合并拉取的方案在 GitHub Releases 上都会直接失败**。同样地，Amazon S3 / Cloudflare R2 / MinIO 等对象存储普遍不支持或禁用多段 Range（参见 `electron-builder` 源码 [`providerFactory.ts`](https://github.com/electron-userland/electron-builder/blob/master/packages/electron-updater/src/providerFactory.ts) 对 `s3`/`spaces`/`r2` 强制设置 `isUseMultipleRangeRequest: false`）。
4. **国内镜像与反代兼容性**：
   - 国内常见 GitHub Releases 加速镜像（Cloudflare Workers 反代、公益 ghproxy、对象存储同步镜像等）中，**普通完整文件 GET 几乎 100% 稳定**；但部分反代存在缓存键忽略 `Range` 头、遇到 `Range` 回源退化为 `200 OK` 全量返回、或对高频小 Range 触发限流的问题。因此**越少依赖 HTTP Range，国内镜像兼容性越高**。

---

## 3. 四大技术路线深度剖析与一手依据

### 3.1 路线 A：文件 / 组件级清单拆分（File / Component-level Manifest Delta）

#### 机制设计
- 将发布产物拆分为独立组件：
  - 高频组件：`app-main-<platform>.tar.zst`（或单文件 `app.exe.zst` / `app.zst`）
  - 低频大组件：`runtime-ffmpeg-lgpl-<sha256_prefix>.tar.zst`、`runtime-pdfium-<sha256_prefix>.tar.zst`
  - 签名清单：`manifest.json` + Ed25519/Minisign 签名（记录各组件逻辑路径、内容 SHA-256、压缩后体积与下载 URL）。
- **不可变内容寻址复用**：当某次发版未改动 `ffmpeg-lgpl` 或 `pdfium` 时，`manifest.json` 直接指向该组件首次发布时所在 Release（或独立 `runtime-assets` Tag）的固定 URL，**发布端不重复上传，客户端比对本地文件 SHA-256 命中后 0 字节跳过**。

#### 优劣评估
- **优势**：
  - **80%+ 流量立减**：在「30 MiB 主程序 + 120 MiB 运行时」结构下，常规版本仅需下载 ~10 MiB 压缩主程序。
  - **任意旧版本 1-Hop 直达**：无论用户停留在 3 个月前还是 2 年前的版本，只需比对一份 `manifest.json` 即可单跳补齐差异文件。
  - **零 Range 依赖 & 极低复杂度**：客户端只需常规 HTTP GET + SHA-256 校验 + 原子目录替换；无需在本地保留历史安装包缓存。
- **局限**：
  - 主程序本身哪怕仅修改 10 行 Rust 代码，仍需下载完整的压缩主程序（~6–15 MiB）。

---

### 3.2 路线 B：预生成二进制差分补丁（Pre-computed Binary Delta）

#### 主流算法与官方权威基准

1. **`bsdiff`（Colin Percival 2003/2006）**
   - **原理**：使用后缀数组排序（`qsufsort`）匹配旧文件中的近似块，生成 `diff`（字节逐位差值，可执行文件地址偏移后大部分差值为 0 或小常量）与 `extra` 流，再以 `bzip2` 压缩。
   - **一手复杂度与内存开销**：根据 Colin Percival 原始设计（参见 [CN107016053A 引述之 Colin Percival, *Naive differences of executable code*](https://patents.google.com/patent/CN107016053A/zh) 及 [daemonology.net/bsdiff](https://www.daemonology.net/bsdiff/)）：
     - 生成补丁（diff）需内存 $\max(17n, 9n+m) + O(1)$ 字节（$n$ 为旧文件大小，$m$ 为新文件大小），30 MiB 主程序约需 ~510 MiB RAM，若对 150 MiB 整包直接 diff 则需 ~2.5 GiB RAM 且耗时数分钟。
     - 应用补丁（patch）需内存 $n + m + O(1)$ 字节（30 MiB 主程序约需 ~60 MiB RAM）。
   - **压缩率基准**：在 [`divvun/bidiff` 官方基准](https://github.com/divvun/bidiff) 中，对 Chrome 78.0.3904.97 → 108（145 MiB）生成补丁仅 **5.0 MiB（3.46%）**，对 Firefox 71.0b11 → b12（198 MiB）为 **7.8 MiB（3.95%）**；但单线程 diff 耗时达 **3m 7s ~ 4m 47s**，patch 耗时 1.5s ~ 2.4s。

2. **`bidiff` / `bipatch`（`divvun/bidiff`）**
   - **原理**：`bidiff 1.x`（crates.io 当前发布版 `1.0.0`）沿用后缀数组；GitHub `main` 分支的 `bidiff 2.0` 重构改用**并发无锁哈希表 + 文件映射 `mmap` + 分块并行 Zstd 压缩**（见 [divvun/bidiff README](https://github.com/divvun/bidiff)）。
   - **一手官方基准**（AMD Ryzen Threadripper 2950X，32 核，默认 1 MiB 分块 / `--max` zstd level 22）：
     - Firefox 71.0b11 → b12（198 MiB）：默认 **10.9 MiB（5.49%）**，diff 0.76s / patch 0.14s / 匿名 RSS 18.6 MiB；`--max` 为 **8.3 MiB（4.20%）**，diff 1m 2s / patch 0.11s。
     - Chrome 78.0.3904.97 → 108（145 MiB）：默认 **8.3 MiB（5.71%）**，diff 0.79s / patch 0.11s / 匿名 RSS 16.9 MiB；`--max` 为 **5.6 MiB（3.84%）**，diff 1m 18s / patch 0.09s。
   - **注意**：`bidiff 2.0` 尚未发布至 crates.io（crates.io 最新仍为 2020 年的 `1.0.0`），若使用需通过 git 依赖或等待发版。

3. **`zstd --patch-from`（Meta / Facebook Zstandard）**
   - **原理**：将旧文件作为原始字典（Raw Content Dictionary，上限提升至 **2 GiB**），并自动启用 `--long` 长距离匹配（`windowSize > srcSize`），参见 [Zstandard as a patching engine - meta/zstd Wiki](https://github.com/meta/zstd/wiki/Zstandard-as-a-patching-engine) 与 [zstd(1) 官方手册](https://man.archlinux.org/man/zstd.1.en)。
   - **一手官方基准**（[meta/zstd Wiki](https://github.com/meta/zstd/wiki/Zstandard-as-a-patching-engine)）：
     - **压缩率**：从 zstd 1.4.7 起，`--patch-from` 在 level 19 下补丁体积与 `bsdiff` 相当（大文件/大改动场景甚至优于 `bsdiff`）；与 `SmartVersion`、`Xdelta` 在 `clang` 二进制语料对比中，补丁体积持平且优于 `Xdelta`。
     - **速度与内存**：level 1/3 比 `bsdiff` 快 **>200x / >100x**；level 19 在速度与内存占用上均显著优于 `bsdiff`；**解压（应用补丁）速度在所有对比引擎中排名第一**。
     - **工程背书**：现代跨平台更新框架 **Velopack 已将 `zstd` 确立为唯一支持的差分补丁格式**，并正式移除了旧版 `.bsdiff` 与 `msdelta` 支持（参见 [Velopack Delta Updates 文档](https://docs.velopack.io/packaging/deltas) 与 [velopack/CLAUDE.md](https://github.com/velopack/velopack/blob/develop/CLAUDE.md)）。
     - **注意点**：解压端当 `windowLog > 27`（旧文件 > 128 MiB）时需显式放宽 `windowLogMax`（见 [zstd(1)](https://man.archlinux.org/man/zstd.1.en)）；对 30 MiB 主程序（`windowLog = 25`）则完全在默认 128 MiB 窗口内。

4. **`Courgette` 与 `Zucchini`（Google Chromium）**
   - **原理**：针对 PE/ELF/DEX 可执行文件执行轻量反汇编，提取内部指令/数据交叉引用（Reference）与目标池（Target Pool），将随代码平移而变化的地址重编码为等价标签差值，再执行字节差分与压缩（参见 [Chromium Zucchini 官方源码文档](https://chromium.googlesource.com/chromium/src/components/zucchini/) 与 [Chromium Courgette 设计文档](https://www.chromium.org/developers/design-documents/software-updates-courgette/)）。
   - **一手官方基准**：
     - Chrome 190.1 → 190.4：全量 10.39 MB → `bsdiff` 704 KB → `Courgette` 78.8 KB（[Chromium Courgette 设计文档](https://www.chromium.org/developers/design-documents/software-updates-courgette/)）。
     - Mozilla 官方在 Firefox 更新上对 `mbsdiff` / `Courgette` / `Zucchini` 的实测（[Mozilla Bug 1632374](https://bugzilla.mozilla.org/show_bug.cgi?id=1632374)）：
       - 小版本 69.0 → 69.0.1：`mbsdiff` 5.17 MB → `Courgette` 2.19 MB → **`Zucchini` 1.94 MB**（比 `mbsdiff` 再小 **62.5%**）。
       - 大版本 68.0.2 → 69.0：`mbsdiff` 27.33 MB → `Courgette` 23.83 MB → **`Zucchini` 21.18 MB**（比 `mbsdiff` 再小 **22.5%**）。
   - **落地障碍**：Mozilla 工程师在同议题中明确指出，Zucchini 深度依赖 Chromium 源码树内的基础库（`base/` 等），独立引入维护成本极高；且生成大体积二进制补丁需极高 CPU 与数 GiB 内存（参见 [Hydraulic Conveyor - Deltas diffed](https://hydraulic.dev/blog/20-deltas-diffed.html)），Rust 生态亦无现成可用封装。

#### Rust ThinLTO PE/ELF 二进制的真实差分表现
- **ThinLTO 带来的特殊挑战**：Rust 编译开启 ThinLTO 后，跨 crate 内联、单态化（monomorphization）和死代码消除会导致即使改动少量业务逻辑，`.text` 段内函数布局与 RIP-relative 调用偏移也会整体漂移。
- **实务预期压缩率**：
  - 业务小版本迭代（未升级 `rustc` 工具链、未大改核心依赖）：`zstd --patch-from`（level 15–19）或 `bsdiff`/`bidiff` 对 30 MiB 未压缩主程序通常可压缩至 **2–5 MiB**（未压缩体积的 **7%–17%**，约为完整 zstd 压缩主程序 10 MiB 的 **20%–50%**）。
  - 工具链升级（如 `rustc` nightly 升级）或底层大 crate 升级：代码生成与内联决策大面积变动，差分补丁可能膨胀至未压缩体积的 **25%–50%**（接近甚至达到压缩主程序的 70%–90%），此时客户端应通过阈值判定（如 `patch_size >= 0.75 * full_main_size`）自动跳过补丁、直接下载完整主程序。

#### 发布端历史版本存储与单跳能力权衡
- **滑动窗口直达模式（$O(K)$ 存储）**：每次发版为最近 $K$ 个版本（如 $K=5$）各生成一份直达补丁 `v_{N-i} -> v_N`。优点是近 $K$ 个版本全部 **1-Hop 直达**、无需在用户本地缓存历史安装包的额外副本（直接以当前已安装的运行文件作为 `old_file`，注意 Windows/macOS 需保证磁盘文件未被破坏且验签/哈希一致）；缺点是单版本多存 $K$ 份补丁（仅针对主程序时，$K=5$ 仅多占 ~10–20 MiB/平台）。
- **链式补丁模式（$O(1)$ 存储，如 Velopack）**：每次发版仅生成 `v_{N-1} -> v_N` 1 份补丁。缺点是跨 $m$ 个旧版本需依次下载并串行还原 $m$ 份补丁，且需本地保留旧版本包缓存；当补丁总和接近全量包时仍需回退全量下载（参见 [Velopack Delta Updates](https://docs.velopack.io/packaging/deltas)）。

---

### 3.3 路线 C：内容寻址分块 / 滑动窗口分块 + HTTP Range

#### 技术分支对比

| 代表方案 | 核心算法 | 服务端存储形态 | HTTP Range 依赖 | 能否托管于 GitHub Releases |
| :--- | :--- | :--- | :--- | :--- |
| **`casync` / `desync`** | Buzhash / FastCDC（[folbricht/desync](https://github.com/folbricht/desync)） | 索引 `.caibx` + **数千个独立分块文件** | 无（每块独立 GET） | **不可行**（单 Release 限 1,000 资产，100 MiB 分块即超限） |
| **`zsync`** | rsync 滚动校验（[zsync 官方文档](https://zsync.moria.org.uk/)、[SPEC.md](https://github.com/cph6/zsync/blob/master/SPEC.md)） | 单个未压缩/rsyncable 目标文件 + `.zsync` 控制文件 | 依赖 HTTP Range（官方推荐 `multipart/byteranges`） | **受限**：GitHub 拒绝多段 Range（返回 501），且普通 solid zstd/zip 无法复用（参见 [zsync Server-Side](https://zsync.moria.org.uk/server)） |
| **`bita` / `bitar`** | CDC 滚动哈希 + BLAKE2 + 分块独立压缩（[oll3/bita](https://github.com/oll3/bita)） | **单个自包含 `.cba` 归档文件**（尾部附字典索引） | 仅需标准 HTTP Range，可合并相邻区间发单段 Range | **技术可行**（每版本仅 1 个资产），但需关注国内镜像 Range 兼容性与请求数 |
| **`electron-builder` `.blockmap`** | 安装包内定长/分块索引（[electron-builder 配置](https://www.electron.build/docs/configuration/)） | 安装包 + `.blockmap`（共 2 个资产） | 单段 Range（对 S3/R2 强制禁用多段 Range） | **技术可行**，但仅针对安装包块级复用，对 ThinLTO 主程序块命中率低 |

#### FastCDC 论文与对 ThinLTO 可执行文件的根本局限
- **算法效率**：Wen Xia 等人在 USENIX ATC '16 与 IEEE TPDS '20 提出的 **FastCDC**（[USENIX ATC '16 论文](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia)、[IEEE TPDS 2020 论文](https://ranger.uta.edu/~jiang/publication/Journals/2020/2020-IEEE-TPDS(Wen%20Xia).pdf)）结合 Gear 滚动哈希、最小块跳过与块长归一化，吞吐比经典 Rabin CDC 快 **3–12 倍**，且保持同等甚至更高的去重率。
- **为什么纯 CDC 对 ThinLTO 主程序效果不佳**：
  - CDC 的去重前提是「大部分数据块字节内容完全未变，仅发生插入/删除导致的位移」。
  - 但在 ThinLTO 编译的 PE/ELF 主程序中，局部函数修改引发的全局地址重排会直接改写大量 `.text` 指令操作数（相对偏移）和 `.rdata` 指针，导致哪怕只有 4 字节偏移变化的 16–64 KiB 数据块其强哈希（BLAKE2/SHA-256）彻底改变，产生**块失配雪崩**。
  - 若为了提高命中率而将平均块长缩小至 2–4 KiB，则索引体积激增，且单次更新会分裂为数百个不连续区间；在 GitHub Releases 不支持 `multipart/byteranges`（实测 501）的前提下，要么产生数百次 HTTP 往返延迟，要么被迫合并大量间隙字节从而丧失流量优势。
  - 此外，单文件分块压缩（如 `bita` 的独立压缩块）会损失跨块词典压缩率，使初始全量包比 solid `zstd` 大约 **5%–15%**。

#### 现代桌面更新器生态实践对照
- **Velopack**（[docs.velopack.io](https://docs.velopack.io/getting-started/rust) / [`velopack` crate](https://crates.io/crates/velopack)）：采用「单文件级 `zstd --patch-from` 差分 + 链式多跳 `.nupkg`」，原生支持 GitHub Releases 与纯静态主机，提供官方 Rust SDK；但打包工具 `vpk` **强依赖 .NET 8 SDK**，且强制接管安装目录结构与本地历史包缓存（`%LocalAppData%\{packId}\packages`）。
- **Squirrel.Windows**：Velopack 的前代框架，早期使用 `bsdiff` 差分 `.nupkg`，现生态已全面向 Velopack 迁移。
- **Tauri（`tauri-plugin-updater`）**：官方 v2 插件（[Tauri v2 Updater 文档](https://v2.tauri.app/plugin/updater/)）仅支持静态 JSON + Minisign 验签的**全量包下载**，官方未内置增量差分；社区存在预发布封装如 [`Chahdane/tauri-updater`](https://github.com/Chahdane/tauri-updater) 与 [`tauri-delta-updater`](https://docs.rs/tauri-delta-updater/latest/tauri_delta_updater/)。
- **Electron（`electron-updater`）**：通过 `.blockmap` + HTTP Range 实现任意旧版本单跳差量拉取（参见 [`DifferentialDownloader.ts`](https://github.com/electron-userland/electron-builder/blob/master/packages/electron-updater/src/differentialDownloader/DifferentialDownloader.ts)），遇到不支持 Range 的服务器自动回退全量下载；但该机制主要对 Electron 庞大的未变动 Chromium/ASAR 资产有效，对单个重新编译的原生二进制受益有限。

---

### 3.4 路线 D：混合路线（组件级清单拆分 + 主程序二进制差分）

将路线 A 与路线 B 的优势正交组合：
1. **低频大组件（`runtime/{ffmpeg-lgpl,pdfium}`、模型/字体/静态资源）**：走**路线 A（不可变内容寻址组件清单）**。不生成任何二进制补丁、不占重复存储，未变动时客户端 0 字节跳过。
2. **高频小中体积主程序（ThinLTO PE/ELF）**：走**路线 B（滑动窗口 $K=3\sim 5$ 的 `zstd --patch-from` 或 `bsdiff + ruzstd` 差分补丁）**。
   - 清单中同时列出主程序完整压缩包 URL、SHA-256，以及最近 $K$ 个旧版本哈希对应的差分补丁 `{ from_sha256, patch_url, patch_sha256, patch_size }`。
   - **客户端更新状态机（极简且防弹）**：
     1. 拉取并验签 `manifest.json`（Ed25519 公钥内置于客户端）。
     2. 校验本地各 `runtime/*` 组件 SHA-256，仅下载缺失或哈希变更的组件（常规更新为 0 个）。
     3. 计算本地当前主程序原始二进制 SHA-256：若命中 `manifest.json` 中的 `from_sha256` 且 `patch_size < 0.75 * full_main_size`，下载对应单份补丁并本地还原主程序后校验目标 SHA-256；否则（版本过旧超出窗口 $K$、工具链升级导致补丁过大、或本地文件被篡改/还原失败）**无缝回退下载完整压缩主程序**（仍跳过全部未变动的 `runtime/*`）。
     4. 所有文件暂存至同盘临时目录，全部 SHA-256 校验通过后执行原子替换（Windows 下利用 rename-running-exe 技巧或轻量 helper 进程替换）。

---

## 4. Rust 生态零重依赖可用 Crate 盘点（2026-12-07 实测 crates.io 一手数据）

以下版本、更新时间、下载量、许可证与直接依赖均于 2026-12-07 直接查询 `crates.io` 官方 API 核验：

| Crate | 最新稳定版 / 更新时间 | 许可证 | 累计下载量 | 纯 Rust 程度与依赖画像 | 适用场景与关键注意 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **[`bsdiff`](https://crates.io/crates/bsdiff)** ([repo](https://github.com/space-wizards/bsdiff-rs)) | `0.2.1` (2025-03-31) | BSD-2-Clause | ~69.7 万 | **100% 安全纯 Rust，零运行时依赖** | 输出未压缩原始 bsdiff 流，需自行套一层 zstd/brotli；被 `deno` 依赖。客户端零 C 编译工具链极佳选择。 |
| **[`qbsdiff`](https://crates.io/crates/qbsdiff)** ([repo](https://github.com/hucsmn/qbsdiff)) | `1.4.4` (2025-08-24) | MIT | ~62.3 万 | 含 `bzip2` 依赖（默认拉入 C `bzip2-sys`，可选配纯 Rust 后端）；`rayon` + `suffix_array` | 兼容 bsdiff 4.x 格式，比原始 bsdiff 更快且省内存，但打包格式绑定 bzip2（解压比 zstd 慢）。 |
| **[`bidiff`](https://crates.io/crates/bidiff) / [`bipatch`](https://crates.io/crates/bipatch)** ([repo](https://github.com/divvun/bidiff)) | crates.io `1.0.0` (2020-09-09)；GitHub `main` 为 `2.0` 未发版 | Apache-2.0 OR MIT | ~25.6 万 / ~23.9 万 | `bipatch 1.0.0` 仅依赖 `byteorder`, `integer-encoding`（纯 Rust）；`2.0` 引入 `zstd`、`rayon`、`memmap2` | `2.0` 重构性能极强（亚秒级 diff/patch），但 crates.io 停留在 2020 年旧版，生产使用需评估维护节奏。 |
| **[`zstd`](https://crates.io/crates/zstd)** ([repo](https://github.com/gyscos/zstd-rs)) | `0.14.5` (2026-11-24) | BSD-3-Clause | ~5.29 亿 | 默认封装 C `libzstd`（`zstd-sys`）；提供实验性 `rust-backend`（`libzstd-rs-sys`） | 事实标准，完整支持 `--patch-from` 等价 API（`ZSTD_CCtx_refPrefix` / `ZSTD_DCtx_refPrefix` + `windowLog`），压缩/解压性能最佳，但需 C 编译器交叉编译。 |
| **[`ruzstd`](https://crates.io/crates/ruzstd)** ([repo](https://github.com/KillingSpark/zstd-rs)) | `0.9.1` (2026-10-11) | MIT | ~8,896 万 | **100% 纯 Rust，零必选依赖** | 完整 RFC 8878 解码器（解码速度约为 C `libzstd` 的 1/1.4 ~ 1/3.5），支持原始词典；**必须使用 `>= 0.9.1`** 以修复高危解压炸弹漏洞 [RUSTSEC-2026-0344](https://www.ox.security/ox-radar/cve/RUSTSEC-2026-0344/)。适合客户端纯 Rust 解压（CI 端可用官方 `zstd` CLI 压缩）。 |
| **[`fastcdc`](https://crates.io/crates/fastcdc)** ([repo](https://github.com/nlfiedler/fastcdc-rs)) | `5.0.0` (2026-08-22) | MIT | ~317.7 万 | **100% 纯 Rust，零必选依赖**（Rust 2024 edition） | 完整实现 FastCDC 2016/2020，若需自研 CDC 分块归档为首选基础库。 |
| **[`bitar`](https://crates.io/crates/bitar)** ([repo](https://github.com/oll3/bita)) | `0.15.0` (2026-09-01) | MIT | ~5.1 万 | 纯 Rust 为主（`blake2`, `brotli-decompressor`, `prost`, `reqwest`, `tokio`，可选 `zstd`） | 现成的单文件 CDC + HTTP Range 同步库，适合大体积数据/镜像包同步；依赖树较重（引入 `prost` + `tokio`）。 |
| **[`fast_rsync`](https://crates.io/crates/fast_rsync)** ([repo](https://github.com/dropbox/fast_rsync)) | `0.2.0` (2023-03-31) | Apache-2.0 | ~99.7 万 | 纯 Rust（仅依赖 `arrayref`），带 x86/ARM64 SIMD | **仅支持不安全的 MD4 签名**（必须额外校验 SHA-256），且已 3 年未更新，且属于 rsync 双端协议而非静态 HTTP Range。 |
| **[`velopack`](https://crates.io/crates/velopack)** ([repo](https://github.com/velopack/velopack)) | `1.2.161` (2026-09-29) | MIT | ~33.4 万 | 客户端为 Rust SDK，但发版打包 CLI `vpk` **依赖 .NET 8 SDK** | 完整安装/更新全家桶（内含 zstd 差分）；若不愿引入 .NET 8 CI 链或定制安装目录，则过重。 |
| **[`tauri-plugin-updater`](https://crates.io/crates/tauri-plugin-updater)** ([repo](https://github.com/tauri-apps/plugins-workspace)) | `2.14.1` (2026-10-28) | Apache-2.0 OR MIT | ~1,792.6 万 | 深度绑定 Tauri 框架 | 官方仅支持全量更新，不提供原生增量差分。 |

> **零 C 依赖极简组合建议**：CI 侧使用纯 Rust（或系统预装 `zstd` CLI）生成组件包与 `bsdiff` 补丁并用 `zstd` 压缩；客户端仅引入 **`bsdiff = "0.2.1"` + `ruzstd = "0.9.1"`**（外加常规 HTTP 客户端与 `sha2`/`ed25519-dalek`），即可实现**零 C/C++ 工具链、零 `*-sys` 交叉编译烦恼、总增量依赖 < 10K SLoC** 的完整混合增量更新引擎。若项目已依赖 C `libzstd`（如通过 `zstd = "0.14.5"`），则可直接使用 `zstd --patch-from`（`refPrefix`）替代 `bsdiff`，省去单独差分 crate 并获得更快的生成与还原速度。

---

## 5. 四维度量化对比模型

### 5.1 基准假设（贴合目标 Rust 桌面应用场景）

为保证各路线在同一标尺下横向比较，设定如下典型单平台规模参数（压缩率依据上文 `zstd` / `bidiff` / `FastCDC` 一手基准折算）：
- **ThinLTO 主程序**：30 MiB 未压缩，zstd 压缩后 **10 MiB**；每次发版均变动。
- **第三方共享库（`runtime/{ffmpeg-lgpl,pdfium}`）**：120 MiB 未压缩，zstd 压缩后 **45 MiB**；每 15 个版本变动 1 次。
- **单平台全量整包**：150 MiB 未压缩，zstd 压缩后 **55 MiB**。
- **发版节奏**：年发布 **50 个版本**（其中 3 次涉及 `runtime/` 升级）。

### 5.2 综合对比表

| 技术路线 | 常规小版本用户下载流量（节省率） | 跨 10 个旧版本用户下载流量 | 发布端单平台存储膨胀（单版本 / 50 版本累计） | 任意旧版本单跳直达能力 | 实现与维护复杂度 / 国内镜像兼容性 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **基线：全量整包**（如 Tauri 官方） | **55 MiB**（0%） | **55 MiB** | 55 MiB / **2,750 MiB** | 原生单跳 | **极低** / 镜像 100% 兼容 |
| **路线 A：文件/组件级清单拆分** | **~10 MiB**（**-81.8%**） | **~10 MiB**（若 runtime 未变）或 **~55 MiB**（若 runtime 变动） | 10 MiB（runtime 变动时 +45 MiB）/ **~635 MiB**（**-76.9%**） | **100% 任意旧版本单跳直达** | **低**（~300–500 行 Rust 清单+校验+替换）/ 镜像 **100% 兼容**（纯 GET） |
| **路线 B1：整包预生成差分（窗口 $K=5$，`zstd --patch-from`）** | **~2.5–4.5 MiB**（**-92% ~ -95%**） | **55 MiB**（超出窗口 $K$ 回退全量） | 55 + 5×3.5 ≈ 72.5 MiB / **~3,625 MiB**（**+31.8% 膨胀**） | 仅近 $K$ 个版本单跳；更旧版本回退全量 | **中**（CI 需拉取前 $K$ 版整包做 diff；本地需保留旧完整包或逐文件对齐）/ 镜像 **100% 兼容** |
| **路线 B2：整包链式差分（Velopack 模型，$O(1)$）** | **~2.5–4.5 MiB**（**-92% ~ -95%**） | 串行下载 10 份补丁（~30–40 MiB）或触发阈值回退 **55 MiB** | 55 + 3.5 ≈ 58.5 MiB / **~2,925 MiB**（+6.4%） | **不支持单跳**（需串行多跳还原，且依赖本地旧包缓存） | **中偏高**（需管理本地包缓存与多跳启发式回退；若用 Velopack 需引入 .NET 8 CI）/ 镜像 **100% 兼容** |
| **路线 C1：多文件 CAS（`casync`/`desync`）** | **~7–12 MiB**（runtime 100% 复用，ThinLTO 主程序块复用率仅 ~15–35%） | **~7–12 MiB**（runtime 未变） | 仅增新块，50 版本累计 **~550–700 MiB** | **100% 任意旧版本单跳直达** | **高 / GitHub Releases 不可行**（超 1,000 资产上限；需自建 S3/R2；小块请求数极高） |
| **路线 C2：单文件 CDC + HTTP Range（`bita` / `blockmap`）** | **~8–14 MiB**（含区间合并开销与独立块压缩损失，**-75% ~ -85%**） | **~8–14 MiB**（runtime 未变） | 单全量归档 ~60 MiB / **~3,000 MiB**（+9%） | **100% 任意旧版本单跳直达** | **中高**（必须实现单段 Range 区间合并规避 GitHub 501；302 签名 URL 过期重取；部分国内反代不兼容 Range） |
| **路线 D（推荐）：组件清单 + 主程序差分窗口 $K=5$** | **~2.5–4.5 MiB**（**-92% ~ -95%**） | **~10 MiB**（主程序回退压缩单文件，runtime 仍 0 字节跳过，**-81.8%**） | 10 + 5×3.5 ≈ 27.5 MiB（runtime 变动时 +45 MiB）/ **~1,510 MiB**（较全量 **-45.1%**） | **近 $K$ 版 2.5–4.5 MiB 单跳；任意更旧版本 ~10 MiB 单跳**（绝不重下未变 runtime） | **中低**（CI 仅需缓存前 $K$ 版 10 MiB 主程序；客户端纯 GET + 单文件 patch + 自动回退）/ 镜像 **100% 兼容** |

### 5.3 关键量化洞察

1. **组件拆分是「降本之王」**：仅通过路线 A 将 `runtime/{ffmpeg-lgpl,pdfium}` 剥离为不可变组件，即可消除 **81.8%** 的常规下载流量和 **76.9%** 的发布端累计存储膨胀；且即便用户跨 10–30 个旧版本升级，也绝不会重复下载未变动的运行时库。
2. **主程序差分窗口 $K=5$ 是「体验点睛」**：在路线 A 基础上叠加主程序 `zstd --patch-from`（或 `bsdiff + zstd`）$K=5$ 窗口（路线 D），可将常规更新流量再砍掉 **60%–75%**（10 MiB → 2.5–4.5 MiB），而每版 CI 仅需下载最近 5 个 10 MiB 主程序（合计 50 MiB），差分耗时 < 5 秒（`zstd --patch-from` level 15–19），存储仍比全量整包减少 45%。
3. **单文件 HTTP Range（路线 C2）为何在混合路线面前不划算**：对 `runtime/` 而言，文件级哈希已能做到 **0 字节下载、0 次 Range 请求**；对高频变动的 ThinLTO 主程序而言，FastCDC 分块因地址偏移雪崩反而比整文件压缩（10 MiB）省不了多少（往往仍需拉取 8–14 MiB），却引入了单段 Range 区间合并、302 临时 URL 过期续期、国内反代兼容退化等一整套复杂度。

---

## 6. 落地实施建议（面向 `pengj-templates` / 下游 Rust 桌面项目）

1. **阶段 1（基线模板标配）**：设计通用 `manifest.json` 规范（含 `schema_version`、`app_version`、`platform`、`components[]` 及可选 `deltas[]`），配套 Ed25519 离线签名校验；将 `runtime/{ffmpeg-lgpl,pdfium}` 按内容哈希独立打包并跨 Release 复用 URL。
2. **阶段 2（主程序差分增强）**：在 Release Workflow 中增加可选开关，拉取前 $K$（默认 3 或 5）个 Release 的主程序，使用 `zstd --patch-from`（若客户端可链接 `zstd`）或 `bsdiff` + `zstd`（若客户端坚持 100% 纯 Rust + `ruzstd >= 0.9.1`）生成差分资产；当补丁体积 $\ge 75\%$ 完整压缩主程序时自动跳过上传，避免无效补丁。
3. **安全与镜像容错红线**：
   - 任何跨站 302 跳转（包括 GitHub Releases → `release-assets.githubusercontent.com`）严禁透传 `Authorization` 等敏感请求头。
   - 所有下载产物（补丁还原后的最终文件与独立组件包）均以内置公钥验签后的 `manifest.json` SHA-256 为唯一信任根；任何差分校验失败无条件静默回退到对应组件的完整下载。

---

## 7. 一手参考来源索引

1. GitHub 官方文档（发行版配额）：[About releases - GitHub Docs (zh)](https://docs.github.com/zh/repositories/releasing-projects-on-github/about-releases) / [GitHub Enterprise Cloud Docs (en)](https://docs.github.com/enterprise-cloud@latest/repositories/releasing-projects-on-github/about-releases)
2. GitHub Releases 重定向与响应头实况：[GitHub Community Discussion #165767](https://github.com/orgs/community/discussions/165767) / [Discussion #23512](https://github.com/orgs/community/discussions/23512)（及 2026-12-07 对 `meta/zstd v1.6.0` 资产的 `HTTP/2 206` 单段 Range 与 `HTTP/2 501` 多段 Range 实测）
3. Meta / Facebook Zstandard 官方补丁引擎文档与基准：[Zstandard as a patching engine - meta/zstd Wiki](https://github.com/meta/zstd/wiki/Zstandard-as-a-patching-engine)、[zstd(1) Manual](https://man.archlinux.org/man/zstd.1.en)
4. Colin Percival `bsdiff` 原始主页与内存复杂度：[daemonology.net/bsdiff](https://www.daemonology.net/bsdiff/)
5. `divvun/bidiff` 官方仓库与 `bsdiff`/`xdelta3`/`bidiff 2.0` 基准：[github.com/divvun/bidiff](https://github.com/divvun/bidiff)
6. Chromium `Zucchini` 与 `Courgette` 官方设计文档及 Mozilla 实测：[chromium/src/components/zucchini](https://chromium.googlesource.com/chromium/src/components/zucchini/)、[Software Updates: Courgette](https://www.chromium.org/developers/design-documents/software-updates-courgette/)、[Mozilla Bug 1632374](https://bugzilla.mozilla.org/show_bug.cgi?id=1632374)、[Hydraulic Conveyor - Deltas diffed](https://hydraulic.dev/blog/20-deltas-diffed.html)
7. FastCDC 原始论文：[USENIX ATC '16 (Wen Xia et al.)](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia)、[IEEE TPDS 2020](https://ranger.uta.edu/~jiang/publication/Journals/2020/2020-IEEE-TPDS(Wen%20Xia).pdf)
8. `zsync` 官方文档与规范：[zsync Home](https://zsync.moria.org.uk/)、[zsync Server-Side](https://zsync.moria.org.uk/server)、[zsync SPEC.md](https://github.com/cph6/zsync/blob/master/SPEC.md)
9. `desync` 与 `bita`/`bitar` 官方仓库：[folbricht/desync](https://github.com/folbricht/desync)、[oll3/bita](https://github.com/oll3/bita)
10. 现代桌面更新器官方文档与源码：[Velopack Delta Updates](https://docs.velopack.io/packaging/deltas)、[Velopack Rust Getting Started](https://docs.velopack.io/getting-started/rust)、[velopack/CLAUDE.md](https://github.com/velopack/velopack/blob/develop/CLAUDE.md)、[Tauri v2 Updater](https://v2.tauri.app/plugin/updater/)、[electron-builder Configuration](https://www.electron.build/docs/configuration/)、[electron-updater `providerFactory.ts`](https://github.com/electron-userland/electron-builder/blob/master/packages/electron-updater/src/providerFactory.ts)、[GHSA-p2f4-r6v6-j797](https://github.com/advisories/GHSA-p2f4-r6v6-j797)
11. Rust Crate 一手登记页与安全通告：[`bsdiff`](https://crates.io/crates/bsdiff)、[`qbsdiff`](https://crates.io/crates/qbsdiff)、[`bidiff`](https://crates.io/crates/bidiff)、[`bipatch`](https://crates.io/crates/bipatch)、[`zstd`](https://crates.io/crates/zstd)、[`ruzstd`](https://crates.io/crates/ruzstd)（含 [RUSTSEC-2026-0344](https://www.ox.security/ox-radar/cve/RUSTSEC-2026-0344/)）、[`fastcdc`](https://crates.io/crates/fastcdc)、[`bitar`](https://crates.io/crates/bitar)、[`fast_rsync`](https://crates.io/crates/fast_rsync)、[`velopack`](https://crates.io/crates/velopack)、[`tauri-plugin-updater`](https://crates.io/crates/tauri-plugin-updater)
