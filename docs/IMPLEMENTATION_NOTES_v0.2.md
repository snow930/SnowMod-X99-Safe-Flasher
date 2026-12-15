# v0.2 实现记录（本轮「直接帮我改」）

本轮落地的是 P0：把「演示 UI + 前端事实」换成「Rust Session 持有事实 + Snapshot 渲染」。

## 后端（src-tauri）

- 新增 `src-tauri/src/session.rs`
  - `AppState { session: Mutex<Session> }` + `Session`（probe / artifact / backup / flashMode / armed / flash / events）。
  - `Snapshot`（stage, probe, artifact, backup, gates, armed, canFlash, nextAction, flash, events）。
  - 纯函数 `build_gates(&Session)`：probe、fid、artifact、backup、mode 五道 gate，前端不再自己算 `canFlash`。
  - `GateError { code, message, detail }` 替代 `String` 错误；`GateView` 给 UI 逐条展示。
  - 4 个 Rust 单测（`cargo test` 通过）。
- 重写 `src-tauri/src/guardrails.rs`
  - 删除 `FlashRequest`（`detected_fid` / `me_locked` / `expected_backup_sha256` / 路径全由前端传的旧接口）。
  - 新命令：`get_snapshot`、`reset_session`、`probe_hardware`（async）、`bind_artifact`、`set_flash_mode`、`backup_original_bios`（async）、`arm_flash`、`execute_guarded_flash`（async，**不接受任何事实参数**）。
  - `probe_hardware` 通过 `fptw64 -D ... -BIOS` 只读 dump 里搜 `$FID`（不是 SMBIOS）；`me_status` 默认 `UNKNOWN`，不再乐观 `UNLOCKED`；解析改进为 `error 280` / `protected range`。
  - `execute_guarded_flash`：执行前重新算固件 / 备份 SHA-256（TOCTOU），执行后 `-D` 回读比 SHA 得 `verified`，结果存 `FlashOutcomeView`。
  - 子进程统一走 `run_with_timeout`（180s 超时 kill）；PowerShell 用绝对路径；`backup_original_bios` 落 `%LOCALAPPDATA%\SnowMod\bak\*_orig_proof.json` 凭证，不再只留内存；`data_root` 改 `%LOCALAPPDATA%\SnowMod`。
  - `extract_ami_fid`：收集全部 `$FID` 命中并要求一致，否则 None（不再 `AMI_FID_FOUND` 占位）。
- `lib.rs`：`.manage(AppState::default())` + 新命令注册。

## 前端（src）

- `src/App.tsx` 重写：单一 `FlasherSnapshot` 状态；五步步骤条；体检 → 固件 → 原厂备份 → Gates → 解锁（输入 $FID + 确认）→ `execute_guarded_flash`；展示 `events`。删除所有 `setTimeout` 假流程 / 初始假日志 / 20+ 个 useState。
- 新增 `src/types/session.ts`（与 Rust serde camelCase 对齐）与重写 `src/services/tauriBridge.ts`（新命令 + `asGateError`）。
- 旧演示组件（FlashWorkbench 等）暂时保留未删除，已不在主入口；下一步再拆 features/ 并删。
- `package.json` 改名 `snowmod-x99-safe-flasher`、删未用依赖（@google/genai/express/dotenv/motion/tsx...）；删 `.env.example`、`metadata.json`；简化 `vite.config.ts`；提交 `package-lock.json` 与 `src-tauri/Cargo.lock`。

## 已验证

- `npm run lint`（tsc --noEmit）通过。
- `npm run build`（vite build）通过。
- `cargo check` 通过；`cargo test` 4 passed。

## 尚未做（下一轮）

- manifest.json 在线拉取（cloud/CI 生成 + content-addressed cache）。
- 更细的 UI：旧组件迁移、a11y、进度事件 `flash://progress`、日志落盘。
- CI 质量门 / attestation 的 `continue-on-error` 还没改。
## v0.2.1（继续下一步：manifest 在线拉取 + CI 质量门）

- `scripts/build-manifest.mjs`：从 X99 主仓库 `common/boards.json` + GitHub Releases API JSON 生成 `manifest.json`（66 板型，53 有固件 variant，13 暂无对应 release）。每条 variant 带 size + GitHub 的 sha256 digest + release download URL。
- 仓库根 `manifest.json`（~94 KB）：构建时用 `include_str!("../../manifest.json")` 嵌入 Rust，作为离线基线。
- 新增 `src-tauri/src/manifest.rs`：Manifest/ManifestBoard/ManifestVariant serde 类型；`embedded()` / `load()`（缓存优先） / `save()`（schema 校验 + 原子替换）；2 个单测。
- 新命令：
  - `get_manifest()` → 当前 manifest；
  - `refresh_manifest(url)` → 只允许 github.com/snow930/SnowMod-X99BIOS 的 https 地址，curl 下载 → 校验 → manifest::save；
  - `download_manifest_variant(board_id, variant_name)` → URL 白名单校验 → 下载到 `%LOCALAPPDATA%\SnowMod\cache\sha256\<sha>\<name>.part` → 边下边算 SHA-256 与 size 比对 → 原子改名 → inspect → 写入 Session.artifact。
- App 增加「在线固件库」：manifest 板型筛选（按 probe.fid 自动过滤）、选板型 → 点 variant 下载并绑定；「刷新在线清单」按默认 URL 拉取。
- CI 增加 quality gate：`npm run lint`、`npm run build`、`cargo fmt --check`、`cargo clippy -D warnings`、`cargo test`；attestation 去掉 `continue-on-error`。
- 本地验证：`npm run lint` ✅、`npm run build` ✅、`cargo test` 6 passed ✅、`cargo clippy --all-targets -- -D warnings` ✅。
