# 全家族更新清单 Ed25519 签名与验签：新手 3 步开启手册

本手册适用于所有基于 `unbound-updater` / `pengj-updater` 且使用 `pengj-templates`（`release-manual-reusable.yml`）或各组织 `ci-worker`（`release-run.yml`）发版的项目。

> **安全红线**：签名私钥种子 **只能在开发者本机离线生成**，通过 `gh secret set` 直接写入 GitHub Actions Secret。**严禁**将任何私钥提交进代码仓库、粘贴进聊天记录或由云端代理生成。

## 统一契约一览

| 角色 | 名称 | 说明 |
| --- | --- | --- |
| GitHub Actions Secret（仓库级或组织级） | `RELEASE_ED25519_PRIVATE_KEY_HEX` | 64 位十六进制字符串（32 字节 RFC 8032 Ed25519 私钥种子；拒收全零测试种子） |
| 编译期自动注入的公钥环境变量 | `UNBOUND_RELEASE_ED25519_PUBLIC_KEY_HEX` | CI 在编译前从私钥自动推导出的 64 位十六进制公钥（无需手工填写，杜绝公私钥不匹配） |
| 清单签名字段 | `signature_ed25519_hex` | CI 打包完 `update-manifest-<target>.json` 后自动写入的 128 位十六进制签名 |

未配置 `RELEASE_ED25519_PRIVATE_KEY_HEX` 时，流水线与客户端均保持**无签名平滑降级**，不阻断现有发版。

---

## 第 1 步：在本机一键生成私钥种子并直接写入 GitHub Secret

先确保本机已安装并登录 GitHub CLI（`gh auth status` 正常），然后按你的发版架构选择下面对应的一条命令：

### 情况 A：私有仓（通过同组织 `ci-worker` 的 `release-run.yml` 发版，如 `DuntingProject/ci-worker`、`ChahuProject/ci-worker`）

将 Secret 写入该组织的 **`ci-worker` 仓库**（或直接设为组织级 Secret 共享给 `ci-worker`）：

**Windows PowerShell：**

```powershell
$seed = python -c "import secrets; print(secrets.token_hex(32))"
$seed | gh secret set RELEASE_ED25519_PRIVATE_KEY_HEX --repo <ORG>/ci-worker
$seed = $null
```

**Linux / macOS Bash：**

```bash
python3 -c 'import secrets; print(secrets.token_hex(32))' \
  | gh secret set RELEASE_ED25519_PRIVATE_KEY_HEX --repo <ORG>/ci-worker
```

### 情况 B：公开仓（直接使用 `pengj-templates/.github/workflows/release-manual-reusable.yml` 发版，如 `pengj-env`、`bque`、`pengj-templates`）

将 Secret 写入**目标仓库自身**，并确认 `.github/workflows/release.yml` 的调用块中包含 `secrets: inherit`：

**Windows PowerShell：**

```powershell
$seed = python -c "import secrets; print(secrets.token_hex(32))"
$seed | gh secret set RELEASE_ED25519_PRIVATE_KEY_HEX --repo <OWNER>/<REPO>
$seed = $null
```

**Linux / macOS Bash：**

```bash
python3 -c 'import secrets; print(secrets.token_hex(32))' \
  | gh secret set RELEASE_ED25519_PRIVATE_KEY_HEX --repo <OWNER>/<REPO>
```

> **提示（可选备份）**：如果你希望更换电脑或轮换密钥前能找回同一把签名密钥，可在写入 Secret 后立即把私钥种子离线存入你个人的密码管理器（如 1Password / Bitwarden / KeePass），切勿保存为项目目录内的明文文件。

---

## 第 2 步：触发一次正式发版（或 `dry_run` 试运行）

无需修改任何业务代码——基于 `unbound-updater::AppUpdaterConfig::new(...)` 的桌面应用已默认读取编译期环境变量 `UNBOUND_RELEASE_ED25519_PUBLIC_KEY_HEX` 并启用 `Ed25519ManifestVerifier`。

触发发版后，在 GitHub Actions 日志中确认以下两行输出即可：

1. 编译前步骤 `Derive Ed25519 release public key (optional)` / `推导 Ed25519 发布公钥（可选）` 输出：
   ```text
   Injected UNBOUND_RELEASE_ED25519_PUBLIC_KEY_HEX=<64位十六进制公钥>
   ```
   （仅打印公开的公钥指纹，绝不打印私钥。）
2. 增量打包步骤输出：
   ```text
   ==> Signed update-manifest-<target>.json with Ed25519 (public_key=<64位十六进制公钥>)
   ```

---

## 第 3 步：验收产物中的签名字段

打开刚发布的 GitHub Release（或 `dry_run` 归档）中的 `update-manifest-<target>.json`，确认末尾已自动包含 128 位十六进制字段：

```json
"signature_ed25519_hex": "<128位小写十六进制签名>"
```

此后，所有该版本及后续版本编译出的客户端在检查、下载或导入更新清单时都会强制校验该 Ed25519 签名；任何被篡改、伪造或缺失签名的清单都会被直接拦截拒绝。

---

## 密钥轮换说明

如需轮换签名密钥，只需重新执行 **第 1 步** 覆盖 `RELEASE_ED25519_PRIVATE_KEY_HEX`。注意：已安装的旧版本客户端内置的是旧公钥，因此如需无缝平滑升级，建议先发布一个过渡版本，或告知用户下载新版安装包完成切换。
