# 工作目录定位、多仓库布局与 `git worktree` 规范

本参考文档定义云端沙箱与本机 Dagu 节点在「用户指定目录」与「未指定目录」两种情况下的目录落点规则，以及隔离 `git worktree` 的创建、命名、就地复用与清理规范。

---

## 一、云端沙箱目录落点规则

1. **禁止在 `~` 根目录或随机工作路径直接 `git clone`**，避免不同仓库或构建产物混杂。
2. **场景 A：用户明确指定了目标目录（例如 `/workspace/my-repo` 或 `./custom-dir`）**
   - **路径已存在且内含 `.git`**：核对 `git remote get-url origin` 是否匹配目标仓库；匹配则直接进入该目录执行 `git fetch` 并切出新工作分支（不要直接在已有脏工作区强行覆盖未提交修改）；若 `origin` 不匹配其他仓库，则在其下建子目录 `<指定目录>/<repo>` 或向用户确认。
   - **路径不存在或为空目录**：直接 `git clone <repo_url> <指定目录>`。
   - **路径为父级工作区目录（已包含多个其他项目子目录）**：定位至 `<指定目录>/<repo>`（已存在则 `fetch` 复用，不存在则克隆到此路径）。
3. **场景 B：用户未指定工作目录（默认）**
   - **单仓库任务**：统一克隆至 **`~/workspace/<repo>`**。
   - **多仓库 / 主仓库 + 独立子仓库联调**：统一以平行同级目录存放在 **`~/workspace/<main-repo>`** 与 **`~/workspace/<sub-repo>`** 下，禁止把独立仓库套娃克隆进另一个仓库内部（Git 官方 submodule 除外，submodule 按仓库 `.gitmodules` 原生路径初始化）。
4. **沙箱收尾清理**：每个仓库推送并验证完成后，及时清理沙盒内占用空间的构建产物（如 `cargo clean` 或 `rm -rf target`），保留干净源码状态直至沙箱自动销毁。

---

## 二、本机 Dagu 远程节点目录定位规则

Dagu 运行在用户本地高配物理机上，可能同时存在用户日常正在开发的本地仓库目录（主工作区）。**最高红线：严禁在用户主工作区直接 `git checkout`、修改文件或 `git clean`。**

### 1. 仓库定位优先级（区分指定目录 vs 未指定目录）

- **情况 A：用户在对话中指定了本机目录（如 `D:\projects\<repo>` 或 `D:\work`）**
  1. **指定路径本身已是目标仓库**（存在 `.git` 且 `origin` 匹配）：直接以该仓库作为共享对象库与构建缓存基底，**严禁在原地切分支或打补丁**，必须从该目录派生隔离 `git worktree`。
  2. **指定路径是父级根目录**（如 `D:\work`）：先遍历该目录下第一层子文件夹，比对 `git remote get-url origin`；若找到匹配仓库，以该已有克隆为基底派生隔离 `worktree`；若未找到，则在 **`<指定父目录>\.dagu-verify\repos\<repo>`** 克隆一份长期复用基底，再从该克隆派生 `worktree`。
- **情况 B：用户未指定本机目录**
  1. **已配置 `<YOUR_DAGU_REPO_ROOT>`**（例如 `D:\workspace`）：先扫描 `<YOUR_DAGU_REPO_ROOT>` 的第一层子目录比对 `git remote get-url origin`；命中则直接复用该本地仓库及其共享构建缓存（如 `CARGO_TARGET_DIR`）派生 `worktree`；未命中则克隆到 **`<YOUR_DAGU_REPO_ROOT>\.dagu-verify\repos\<repo>`** 再派生 `worktree`。
  2. **未配置 `<YOUR_DAGU_REPO_ROOT>`**：统一落盘至默认隔离缓存 **`~/.dagu-verify/repos/<repo>`**（Windows 下为 `%USERPROFILE%\.dagu-verify\repos\<repo>`），克隆后派生 `worktree`。

### 2. 隔离 `git worktree` 创建、就地复用与清理规范

1. **优先遵循项目自身配方**：
   - 在创建或清理 worktree 前，必须先检查目标仓库的 `CONTRIBUTING.md`、`AGENTS.md` 或 `justfile`（如 `worktree.just`、`just wt-new` / `just wt-rm` 等）。若项目提供了专门的 worktree 创建/销毁脚本，**必须使用项目配方**（以正确继承共享缓存目录、环境变量、子模块与本地钩子）。
   - 仅当仓库无专门 worktree 脚本时，才使用标准 Git 命令：
     ```bash
     git worktree add --detach "<worktree_path>" "<base_commit_or_fetch_head>"
     ```
2. **统一命名规范（一目了然）**：
   - 无论在 Dagu 本机还是云端沙箱新建 worktree，目录名均须采用：
     - 有对应 Issue 时：**`<项目名>-issue-<编号>-<需求简述或分支名>`**（例如 `my-app-issue-42-fix-throttle`）
     - 无对应 Issue 时：**`<项目名>-<需求简述或分支名>`**（例如 `my-app-fix-throttle`）
   - 推荐统一存放在 `<ROOT>\.dagu-verify\worktrees\<worktree_name>`；共享构建缓存**优先复用主工作树 `target/`**（通过 `pengj-templates-cli worktree target-dir --dir <baseRepo>` 获取并配合 `bque` 串行排队），仅当项目无共享目录配方时兜底使用 `<ROOT>\.dagu-verify\target\<repo>`（严禁放进 worktree 内或新建散落目录）。
3. **迭代期就地复用，通过后再清理（严禁失败即删重建）**：
   - **禁止**在多轮验证重试期间销毁 worktree 或重新 `clone` 子模块：若目标 worktree 已存在，直接执行 `git -C <worktree_path> reset --hard <base_sha>` 与 `git -C <worktree_path> clean -fd -e target`，并就地 `checkout` 子模块到目标提交，以保留源文件 mtime 与 Cargo 增量指纹。
   - **验证失败时保留 worktree** 供下一轮快速增量重试；**仅当全部验证通过**（或关联 PR/Issue 已合并关闭）时，才执行项目清理配方或 `git worktree remove --force "<worktree_path>"` 与 `git worktree prune`，但**保留共享 `CARGO_TARGET_DIR` 缓存目录**供后续其他任务复用。
