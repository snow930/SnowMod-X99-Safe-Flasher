# SnowMod X99 Safe Flasher — 优化与改进清单（前端 / 后端 / 整体布局）

> 承接 `ARCHITECTURE_PROPOSAL.md`。这份只列「还能怎么改」，按 整体布局 → 前端 → 后端 → 工程化 分组；标注了证据行号。

## A. 整体布局

### A1. 目录按「领域」拆，不要一个大文件包全部

现状：`src-tauri/src/guardrails.rs` 583 行 = 模型 + sha256 + 硬件探测 + 备份 + 刷写 + mcupdate 开关全塞在一起；`src/App.tsx` 699 行、`FlashWorkbench.tsx` 765 行、18 个 props。

建议：
```
src/
  app/                 App.tsx · AppShell.tsx（侧栏/顶栏/主题）
  features/probe/      ProbeCard.tsx
  features/firmware/   FirmwarePicker.tsx · match.ts
  features/backup/     BackupCard.tsx
  features/flash/      GateList.tsx · FlashButton.tsx · ConfirmDialog.tsx
  features/verify/     PostFlashChecklistView
  features/report/     BetaReportExportView
  shared/ui/           Button.tsx · Card.tsx · Badge.tsx · Stat.tsx
  shared/api/          bindings.ts（specta 生成）
  shared/i18n/zh-CN.ts
src-tauri/src/
  commands/            ≤10 行/命令：锁 State → 调 service → 返 Snapshot
  core/                session.rs · gate.rs · manifest.rs · model.rs（纯逻辑，无 I/O）
  infra/               fpt.rs · probe.rs · store.rs · net.rs（唯一做 I/O 的地方）
  tests/               gate 的 table-driven 单测
```
四条边界规则：
1. UI 只渲染 `Snapshot`，不拼命令行、不碰路径、不算门禁。
2. `core/` 不 `use std::process`；门禁是纯函数，可单测。
3. `commands/` 只是薄适配层，不做业务判断。
4. 一份 schema：Rust model → specta 生成 TS → manifest 校验（同一个 serde 结构）。

### A2. 页面信息架构：由「5 个平级 Tab + 20 个按钮」改为「步骤条 + 一个主按钮」

现状导航：安全刷写台 / 运维开关 / 刷后核验清单 / Rust 构建与防误报 / 导出众测日志。
职责不平级：「运维开关」是高级设置，「Rust 构建与防误报」是宣传/关于页，不该占一级导航；「导出」已经有顶部按钮。

建议：
- 顶部放 **步骤条**：① 体检 → ② 选固件 → ③ 原厂备份 → ④ 刷写 → ⑤ 刷后核验。每步只显示 `Snapshot.gates` 的结论；**当前步只留一个主按钮**（「下一步：执行原厂备份」）。
- 一级导航只留 3 个：**刷写台 / 刷后核验 / 活动记录**。「运维开关」移到高级抽屉，「关于与构建验证」放页面底部链接。
- 常驻「活动记录」侧栏：`Snapshot.events` 驱动，可折叠；不要当前这样把 `logs` 塞在 App 的 useState 里只在导出页出现。
- 进入 `stage=Flashing` 后：全屏不可关闭的提示条「请勿断电 / 关闭窗口」，`CloseRequested` 拦截。
- 所有演示场景（`X99_HARDWARE_PROFILES` 的「模拟 $FID 不匹配熔断」）用 `import.meta.env.DEV` 包起来，生产构建里删掉。

### A3. 在线 / 本地不要做成两个入口，一张列表两个来源

同一张「固件选择」表：按 `match_board(probe)` 自动筛出当前板型候选（推荐项置顶）；每行带 `来源: 在线缓存 / 本地文件` 徽标 + 验证状态。
在线列表失败 → 原地给「改用本地 .bin」按钮；断网 → 显示缓存里的清单（带生成时间）。
「在线固件库」和「本地导入」共用一个 `FirmwareArtifact` 和同一个组件。

### A4. 术语与文案统一

统一一套词：体检(probe) / 固件包(artifact) / 护栏(gate) / 备份凭证(backup proof) / 活动记录(events)。现在混用「固件/固件包/镜像/ROM」「体检/探测」「护栏/门禁」。
文案只写已经做到的事：现在界面写「硬性锁定」「唯一匹配」「Rust 底层禁止」，但见上份清单，都不是真的。
把所有中文收进 `shared/i18n/zh-CN.ts`（后续英文只加一份）。

## B. 前端

| ID | 问题（证据） | 改法 |
|---|---|---|
| B1 | `App.tsx` 20+ `useState`；`probeCompleted` 初值竟是 `true`（App.tsx:108），初始日志是伪造的「启动自动只读体检完成」（App.tsx:133-139）；三处 `setTimeout` 假流程（253/288/381） | 一个 `useReducer`/zustand store；只存后端 `Snapshot`；初始 `stage=New`，显示「点击开始体检」；删掉假日志与全部定时器 |
| B2 | `FlashWorkbenchProps` 18 个 prop（FlashWorkbench.tsx:32-51），逐层透传 | `features/*` + context/store selector；页面组件只拿所属 feature slice |
| B3 | 进度是 `FLASH_STAGES` 常量 + 固定百分比（FlashConfirmModal.tsx:21-27） | Rust 端 `Command::stdout(Stdio::piped())` 逐行读 → `app.emit("flash://progress", {line, pct?})`；前端只显示收到的事件，不知道百分比就显示 indeterminate |
| B4 | `catch` 里只有 `appendLog(..., String(err))`，用户看到的是原始英文错误串 | 后端返回 `GateError{ code, message, detail }`；前端 `describeGate(code)` 给一句人话 + 下一步 |
| B5 | `<tr onClick>` 无 `role`/`tabIndex`（FlashWorkbench.tsx:434）；同行的 `<input type=radio onChange>` 又调一次 `onSelectPackage`（450）→ 点一次触发两次日志；无 aria-live | 行内用 `<label>` 包 radio；加 `aria-live="polite"` 播报进度/日志；状态不能只靠颜色；弹窗做 focus trap、Esc 不关 |
| B6 | `window.setTimeout` 在卸载时不清理（253/288/381） | 改 `useEffect` 返回 cleanup / 用 promise 队列；卸载时取消 |
| B7 | 只有 checklist 进 localStorage（App.tsx:121-122）；`logs` 重启即丢，崩溃无痕 | 写 `%APPDATA%\SnowMod\sessions\<ts>.jsonl`（只 append，含 gate 结果、hash、原始 stdout）；启动恢复上次 stage |
| B8 | 模板残留：`name: react-example`、`@google/genai`/`express`/`dotenv`/`@types/express`/`autoprefixer` 全未引用、`.env.example` 是 `GEMINI_API_KEY`、`metadata.json` 有 `MAJOR_CAPABILITY_SERVER_SIDE_GEMINI_API`、`vite.config.ts` 的 copy-unbundled-src-assets 找不存在的 `src/assets` | 全删；`package.json` 改 `snowmod-x99-helper`；`.env.example`/`metadata.json` 删；删掉无用的 vite 插件 |
| B9 | 10 个组件里 Tailwind 类串重复（`bg-white dark:bg-[#111827] border … rounded-lg p-5` 到处抄） | `shared/ui` 的 `Card/Button/Badge` + `cn()`；或 CSS 变量当语义 token，不再写 `dark:` 每处 |
| B10 | 没有 ErrorBoundary；`localStorage` 的 `JSON.parse` 直接 spread（App.tsx:122）无 schema | ErrorBoundary + 首屏 `ProbeError`；`zod`/手写 validate 后合并默认值 |

## C. 后端

| ID | 问题（证据） | 改法 |
|---|---|---|
| C1 | 6 个 Tauri command 全是同步函数，内部 `Command::output()` 阻塞（guardrails.rs:411/426/550）→ Tauri 同步命令在主线程跑，UI 卡死 | 改 `async` + `tauri::async_runtime::spawn_blocking`；用 `tokio::time::timeout` / `wait-timeout`；超时 `kill` |
| C2 | `Result<_, String>` 一切错误；前端没法分支 | `thiserror` 枚举 `GateError` 可 serde：`{code,message,detail,retryable}`，附 `stdout_tail` |
| C3 | `me_status` 默认值乐观地是 `"UNLOCKED"`（guardrails.rs:294），`lower.contains("locked")` 匹配任意行（311-322）会误报 | 默认 `UNKNOWN` 且门禁关着；用正则按 FPT 真实输出格式解析；保留 raw 给人看 |
| C4 | 备份只在内存里的 BackupResult；重启即丢。且没验证备份的 `$FID` 等于主板，没比体积 | 落 `bak/<fid>_<ts>.json` 备份凭证 `{sha256,size,fid,createdAt,probeId}`；校验 `$FID` + `size == spi_size`；重启复用 |
| C5 | 先读文件算 hash、之后再 `Command::new(path)` → TOCTOU（第二次读可能变） | 把已校验内容拷到私有 temp（同 volume）、对拷贝再 hash 一次并用该路径执行；或校验后立刻 re-hash |
| C6 | 刷完就结束，没有回读校验（UI 上的「回读校验」是假的） | `-F` 成功后 `fptw64 -D verify -BIOS` 回读 → 与目标 sha 比 → `VerifyPending→Done/Failed`；`output.status.success()` 不等于 `FPT Operation Successful`，还要判 stdout |
| C7 | 闪写中可关窗口/退出；无单实例锁 | `on_window_event` 的 CloseRequested 在 `flashing` 时 `prevent_default`；加 `tauri-plugin-single-instance` |
| C8 | 数据写在 exe 旁边（`resolve_app_root()` 的 `../bin`、`bak/` 在程序目录）→ Program Files 下无写权限 | 配置/缓存/备份放 `%LOCALAPPDATA%\SnowMod\…`；程序目录只读 |
| C9 | `csp: null` + `withGlobalTauri: true`（tauri.conf.json:13,26），capability 只有 core:default 但全局对象裸露 | 设严格 CSP；`withGlobalTauri:false` 用 `@tauri-apps/api`；网络请求只在 Rust；capability 最小白名单 |
| C10 | `Command::new("powershell")` 走 PATH（guardrails.rs:186）；`toggle_win11_mcupdate` 用字符串拼 `Start-Process ... -Verb RunAs`（569-572） | 用绝对路径 `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`；提权用 `ShellExecuteW(runas)` 原生 API 或 `tauri-plugin-shell`；别拼字符串 |
| C11 | 没有日志：全靠 UI `logs` | `tracing` + rolling file `%LOCALAPPDATA%\SnowMod\logs\…jsonl`；记录 gate 结果 + 哈希 + stdout tail；`export diag bundle` 从文件来 |
| C12 | `extract_ami_fid` 只取第一个 `$FID`，取不到会返回 `AMI_FID_FOUND` 占位（guardrails.rs:145-183） | 收集全部命中 + offset；要求全部一致；找不到返回 None → gate 拒绝；`memchr` 加速；判定记录进 evidence |

## D. 工程化 / 可信度（也是「整体布局」的一部分）

- **可复现是假的**：没有 `Cargo.lock`、没有 `package-lock.json`（`npm ci` 会落到 `npm install`），`npx --yes @tauri-apps/cli@^2` 浮版本、Cargo 依赖全是 `2`、`0.10` 这类范围；attestation 步骤还写了 `continue-on-error: true`（release-tauri-rust.yml:78）。→ 提交两份 lockfile；`npm ci`；`cargo --locked`；pin action 到 SHA；attestation 不许 `continue-on-error`。
- **CI 没有质量门**：workflow 只 `tauri build`；没有 `tsc --noEmit`、`cargo clippy -D warnings`、`cargo fmt --check`、`cargo test`。补上，失败不出包。
- **没有测试**：`src/` 下无 `*.test.*`。至少：`gate()` 的 table-driven 单测（NoProbe/FidMismatch/Ambiguous/BackupMissing/FullWhileMeLocked 各 1 条）；manifest 合同测试（60 条 vs `board_count`、6 组 13 板全为 Ambiguous、每项 sha256 长度 64）；`inspect_rom_file` 用 16MB fixture。
- **没有依赖审计 / 版本测**：`cargo audit`、`npm audit`；`cargo deny`；dependabot。
- **体积**：清掉未用依赖后 lockfile 也能对齐；`@google/genai` 这种只在 `metadata.json` 的 `MAJOR_CAPABILITY_SERVER_SIDE_GEMINI_API` 残留。
- **发布说明**：README 的「SHA256SUMS.txt」「公开可复现」等说法目前无支撑（见上）→ 要么补上，要么改文案。

## E. 建议的下手顺序（可直接当 issue 列表）

| # | 动作 | 效果 |
|---|---|---|
| 1 | 删假流程：`probeCompleted=true` 初值、假初始日志、3 个 setTimeout、FlashConfirmModal 的 `FLASH_STAGES` | 立刻不误导 |
| 2 | 接 `execute_guarded_flash`；删 `FlashRequest` 的 4 个可信入参，改 `State<Mutex<Session>>`；命令改 async | 「不可绕过」第一次成立 |
| 3 | `probe_hardware` 真读 `$FID`（从 SPI dump）、`me_status` 默认 `UNKNOWN`；决定 `Exact\|Ambiguous\|None` | 匹配第一次成立 |
| 4 | manifest 生成（boards.json + release digest）+ `resolve(source)` + 内容寻址缓存 | 在线拉取落地 |
| 5 | `Snapshot`/`GateCode`/specta；`useReducer`；拆组件 | 结构收口 |
| 6 | 超时/回读校验/CloseRequested；lockfile + CI 质量门；测试 | 可信度 |

---

### 可直接引用的少量数据（已核实）

- boards.json：`board_count: 60`，`shared_fid_groups` 6 组 13 板；`flash_precheck.expected_sockets` 等字段存在（boards.json:245-249）。
- GitHub Releases：56 release / 282 asset / 282 带 `digest`（sha256）；56 个 `*-flash-kit.zip`。
- repo 内 61 份 `fptw64.exe` 的 SHA-256 全都是 `B7E942E903F5F6BBA84C3E9294EDC8CC097C1173CA249A41A4CCA1AB9E15A697`，与 `FPTW64_EXPECTED_SHA256` 不一致。
- 各文件行数：App.tsx 699 / FlashWorkbench 765 / OperationalSwitchesView 430 / SecurityAndBuildView 412 / PostFlashChecklistView 335 / x99Profiles 291 / guardrails.rs 583。
