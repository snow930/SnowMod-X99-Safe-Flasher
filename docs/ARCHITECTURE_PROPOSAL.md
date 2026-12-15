# SnowMod X99 Safe Flasher — 架构建议

> 审阅对象：`snow930/SnowMod-X99-Safe-Flasher` @ 4d3def3（2026-12-15 克隆）
> 审阅范围：`src/`（8 个文件）与 `src-tauri/src/guardrails.rs`（583 行）
> 结论一句话：**一份 manifest 管「有什么固件」，一个 Rust Session 状态机管「现在能不能刷」，在线与本地都只是 artifact 的两种来源。**

## 1. 现在「乱」在哪

### 1.1 真实链路是断的：前端根本没有调用 `execute_guarded_flash`

- 全仓库 `src/` 的 `invoke` 只有 4 个：`check_runtime_env`、`probe_hardware`、`backup_original_bios`、`toggle_win11_mcupdate`（见 `src/services/tauriBridge.ts:56-84`）。
- `execute_guarded_flash` 在 `src-tauri/src/lib.rs` 里注册了，但 **没有任何 TS 调用点**。
- `FlashConfirmModal.tsx:21-27` 的 5 段「刷写进度」是 `FLASH_STAGES` 常量 + `setTimeout` 假动画（`FlashConfirmModal.tsx:52-65`）；走到 DONE 就 `onFlashComplete()`，**所谓的刷写什么都没做**。
- `probe_hardware()` 的返回值里 `fid: None` / `fid_offset_hex: None` 是写死的（`guardrails.rs:342-343`）；`App.tsx:216` 调完 `invokeProbeHardware()` 只是 `appendLog`，并没有把结果写回 UI 的 `profile`（UI 展示的始终是 `X99_HARDWARE_PROFILES` 里的静态场景）。

### 1.2 「不可绕过的 Rust 护栏」实际信的是前端口供

`FlashRequest`（`guardrails.rs:73-82`）里这 4 个字段都是前端传的，Rust 拿来做判据：

| 字段 | 问题 |
|---|---|
| `detected_fid` | 不是后端自己从硬件/镜像读到的，前端传什么就比什么 → Gate 2 形同虚设 |
| `me_locked` | 同样由前端申报 → Gate 4 可被传 `false` 绕过 |
| `expected_backup_sha256` | 可以为空串，`trim().is_empty()` 时直接跳过哈希比对（`guardrails.rs:527-531`）→ Gate 3 可绕 |
| `backup_path` / `firmware_path` | 任意路径，没有 workspace 约束 |

正确姿势：**所有判据必须是 Rust 自己持有的证据**（probe 的产物、自己算的 SHA-256、自己做的备份记录）。command 只收 `session` 与用户确认输入，不收任何「事实」。

### 1.3 三份互不相干的「事实源」

- `src/data/x99Profiles.ts` 的 `X99_HARDWARE_PROFILES`（4 条）明确写着「模拟 $FID 不匹配熔断」等演示场景（第 33 行）；`FIRMWARE_CATALOG` 4 条固件的文件名在 SnowMod-X99BIOS 仓库里并不存在。
- `FPTW64_EXPECTED_SHA256`（`x99Profiles.ts:3`） 是 `9c4f81a2…`；而 SnowMod-X99BIOS 仓库里 61 份 `fptw64.exe` 的 SHA-256 **全部**是 `B7E942E903F5F6BBA84C3E9294EDC8CC097C1173CA249A41A4CCA1AB9E15A697`，对不上 → 是占位值。
- `probe_hardware()` 读到的 SMBIOS 只进日志，不参与匹配。

### 1.4 「$FID 唯一匹配」这个前提不成立

`repo/common/boards.json` 的 `shared_fid_groups`（boards.json:4）有 **6 组、13 块板**共享同一个 FID，例如
`G3X99916` → `Huananzhi-X99-F8-V5.0` / `Huananzhi-X99-T8-V2.0` / `Huananzhi-X99-TF-V3.0-ReBAR-Native`。
boards.json 的 `flash_precheck` 已经给了区分信息：`expected_sockets`、`expected_memory`、`expected_product_regex`、`danger_*`、`pcb_check_note`。
→ 应该返回 `Exact | Ambiguous(candidates) | None`，而不是「唯一匹配」；歧义就必须停住让用户确认，绝不能按 FID 自动选中。

### 1.5 状态散落 + 类型手抄

- `App.tsx` 有 20+ 个 `useState`：`profileId / packages / selectedPackageId / isProbing / probeCompleted / backup / switches / checklist / flashModalOpen / flashCompleted / lastFlashTime / logs …`。
- 能不能刷是前端现推的：`FlashWorkbench.tsx:89-96` 的 `canFlash`，同一组条件还在 109-112、663-714 又抄了一遍。
- `tauriBridge.ts` 的 `NativeRuntimeEnv / NativeProbeResult / NativeBackupResult` 是 Rust struct 的手工副本，必然漂移。
- Rust 的 error 全是 `String`，前端没法按 `GateCode` 分支。

## 2. 建议的骨架：一条流水线，两种来源，一个事实源

```
  远端 manifest.json（CI 从 boards.json + Release digest 生成）
      │  fetch → schema 校验 → 验摘要/签名
      ▼
  下载流 → .part → 边写边算 SHA-256 → 比对 → 原子改名 → %LOCALAPPDATA%\SnowMod\cache\sha256\<hash>\
      │
  本地文件 ── inspect ──┐
                       ├→ 同一种 FirmwareArtifact { sha256, size, fid, source, provenance }
                       ▼
        纯函数 evaluate(Artifact, HardwareProbe) → Verdict (Exact/Ambiguous/None + GateReport)
                       ▼
     Rust 持有的 Session：New → Probed → ArtifactBound → BackupVerified → Armed → Flashing → VerifyPending → Done
                       ▼
                  FPTW64 执行器（唯一有副作用的出口）
```

### 2.1 把「在线拉取 / 本地刷写」归一成同一个 artifact

不要再给在线拉取单独一套 UI/类型。**在线只是 `Source::Remote`，本地是 `Source::Local`；验完 SHA-256 之后都变成同一种 `FirmwareArtifact`**，后续匹配、门禁、刷写只认 artifact，不认来源。

- 本地入口：现有 `inspectRomBinaryFile`（Web Crypto 版）和 `inspect_rom_file`（Rust 版）两份实现 → 只留 Rust 一份。
- 在线入口：唯一的「在线」逻辑应该是 `resolve(source) -> Artifact`：拉 manifest、找条目、下载、验 hash、入缓存。
- 缓存按内容寻址：`%LOCALAPPDATA%\SnowMod\cache\sha256\<sha256>\<filename>`；命中缓存先复核 SHA-256；写 `.part` → `fsync` → `rename`。离线启动照常可用。

### 2.2 manifest 从 `common/boards.json` 在 CI 生成，别手写

已经核实主仓库 GitHub Releases 现状：**56 个 release、282 个 asset，282 个都带 GitHub 的 `digest: "sha256:..."`**（如 `X99-AD4-V2.3-flash-kit.zip` size 15893718 → `sha256:a1963d57…`）。这份 digest 可以直接当 manifest 的锚。

每条 board 至少这些字段（键名与 boards.json 对齐）：
```json
{
  "schemaVersion": 1,
  "generatedAt": "2026-12-15T00:00:00Z",
  "boards": [{
    "id": "Huananzhi-X99-TF-V3.0-ReBAR-Native",
    "name": "华南金牌 X99-TF V3.0 (ReBAR Native)",
    "fids": ["G3X99916"],
    "sharedFidWith": ["Huananzhi-X99-F8-V5.0", "Huananzhi-X99-T8-V2.0"],
    "sockets": 1,
    "flashPrecheck": { "expectedMemory": "DDR4", "expectedSockets": 1, "expectedProductRegex": "X99" },
    "releaseTag": "X99-TF-V3R-ReBAR-Native",
    "images": [
      { "role": "primary_8m", "name": "TFZH_V3R_8M.bin", "size": 8388608, "sha256": "…" },
      { "role": "def_8m", "name": "TFZH_V3R_DEF_8M.bin", "size": 8388608, "sha256": "…" }
    ],
    "kit": { "name": "X99-TF-V3R-flash-kit.zip", "size": 0, "sha256": "…" }
  }]
}
```

- 生成源：`common/boards.json`（60 条，含 `fid` / `images` / `flash_precheck` / `shared_fid_groups`）+ GitHub Release 的 `assets[].digest`。全自动，零手抄。
- `boards.json` 是主仓库的真源；flasher 里 `x99Profiles.ts` 的 `FIRMWARE_CATALOG` 应删除。
- GitHub API 未登录限 60 次/小时，不要当唯一入口（且这个 flasher repo 的 REST 是 404：私有）。优先 `raw.githubusercontent.com` 的 manifest + release asset 直链；API 只做可选的 refresh。
- URL 白名单写死在代码里：只认 `https://github.com/snow930/SnowMod-X99BIOS/releases/download/<tag>/<asset>`，**不要信任 manifest 里的 URL/本地路径**。
- 拉 zip kit 时只按 manifest 指定的 entry 取文件（防 zip-slip）；**永远不要执行下载下来的 .bat**。
- 落地前 `manifest.sha256`（或 ed25519 签名）固定进程序；先验清单再信清单里的 sha。

### 2.3 Rust 持有 Session，前端只渲染 Snapshot

```rust
struct Session { probe: Option<ProbeFacts>, artifact: Option<VerifiedArtifact>, backup: Option<BackupProof>, mode: FlashMode }
struct Snapshot { stage: Stage, gates: Vec<Gate>, ... }   // 前端只读这一个对象
enum GateCode { NoProbe, FidMismatch, AmbiguousBoard, ArtifactNotVerified, BackupRequired, MeLockedFull, ... }

fn gates(s: &Session) -> Vec<Gate> { /* 纯函数，无 I/O，可单测 */ }

#[tauri::command]
fn flash(session: State<Mutex<Session>>) -> Result<Snapshot, GateError> {
    let g = gates(&session);
    if let Some(bad) = g.iter().find(|x| !x.ok) { return Err(GateError::from(bad)); }
    ...
}
```

- `tauri::State<Mutex<Session>>`：**事实字段只能由 Rust 写**；`FlashRequest` 里的 `detected_fid / me_locked / expected_backup_sha256` 全部删掉。
- 命令全部返回同一个 `Snapshot`：`probe()` → `prepare(source)` → `backup()` → `arm(typedFid)` → `flash(snapshot)`。前端不再算 `canFlash`（`FlashWorkbench.tsx:89`）——只显示 `gates`。
- `probe` 的 FID 要从 SPI 内容读（`fptw64 -D` 出来的镜像里搜 `$FID`），不是从 SMBIOS 字符串猜。
- `GateCode` 用枚举序列化（`#[serde(rename_all="snake_case")]`），不要 `String` 错误。
- TS 类型用 `specta` / `ts-rs` 从 Rust 生成，删 `tauriBridge.ts` 里的手抄 interface。

### 2.4 匹配判定用复合条件

```
match_board(probe) -> Exact(boardId) | Ambiguous([boardId]) | None
  1) fid 相等
  2) sockets == flash_precheck.expected_sockets
  3) memoryType == expected_memory
  4) boardModel =~ expected_product_regex，且不命中 danger_*
  5) shared_fid_groups 命中 → Ambiguous，要求用户输入型号/看 pcb_check_note 确认
```

### 2.5 顺手能去掉的重复

| 现在 | 建议 |
|---|---|
| `inspectRomBinaryFile`（TS）+ `inspect_rom_file`（Rust）两份扫描 | 只留 Rust 一份 |
| `X99_HARDWARE_PROFILES` 4 个演示场景（含"模拟 $FID 不匹配熔断"） | 删除；测试场景搬去 dev-only fixture |
| `App.tsx` 20+ useState | 一个 `snapshot` + `useReducer`；或直接用后端 snapshot |
| `RUST_GUARDRAIL_SNIPPET` 字符串（`x99Profiles.ts:169`） | 删：它会和真 `guardrails.rs` 漂移（已经是旧版） |
| `RELEASE_CHECKSUMS` 假哈希（SecurityAndBuildView.tsx:20） | 从 manifest 读 |

## 3. 落地顺序（按投入产出）

1. **P0 · 接真**：删掉 `FlashConfirmModal` 的假定时器，改为 `invoke('execute_guarded_flash', …)` 的真调用 + 返回 `stdout/stderr`；`FlashRequest` 删掉 4 个可信入参，改成 Rust `State<Session>`。`probe_hardware` 真正读 FID/ME 锁；`App.tsx` 用 probe 结果，删静态 profile。
2. **P0 · 修匹配**：`shared_fid_groups` → `Ambiguous`，用 `flash_precheck` 的 4 个字段做复合判定。
3. **P1 · manifest + 在线**：CI 生成 `manifest.json`（源 `boards.json` + release `digest`），Rust 里一个 `resolve(source)`，内容寻址缓存，白名单 URL，流式 SHA-256。
4. **P2 · 收尾**：Session state machine 正式化（`Snapshot` 单一返回）、`GateCode` 枚举、`specta` 生成 TS 类型、删 4 个假目录/假哈希字符串。

## 4. 验收标准（可测）

- 全仓库 `grep` 不到 `setTimeout(… FLASH` 之类假进度；`invoke('execute_guarded_flash')` 至少有一个调用点。
- Rust 测：`gates(Session { probe: None, .. })` 必须 `NoProbe`；`Session { probe: {fid: "G3X99916", sockets:1, memory:"DDR3"} }` 对 `shared_fid_groups` 返回 `Ambiguous`，不返回 `Exact`。
- 篡改 manifest 中任一 sha / asset 名 → 下载直接被拒。
- 断网后：缓存命中仍可 `prepare → backup → flash` 全程。
- 用 `boards.json` 的 60 条自动生成 `manifest.json`，条数和 `board_count` 对得上；60 条中 6 组 13 板为 `Ambiguous`。

## 附录 · 关键行号

| 位置 | 说明 |
|---|---|
| `src-tauri/src/guardrails.rs:73-82` | `FlashRequest` 的 4 个可信入参 |
| `src-tauri/src/guardrails.rs:479` | `execute_guarded_flash`（已注册、无 TS 调用） |
| `src-tauri/src/guardrails.rs:342-343` | `probe_hardware` 里 `fid: None` |
| `src-tauri/src/guardrails.rs:527-531` | 空 `expected_backup_sha256` 可跳过的分支 |
| `src/components/FlashConfirmModal.tsx:21-27,52-65` | `FLASH_STAGES` + setTimeout 假刷写 |
| `src/components/FlashWorkbench.tsx:89-96` | 前端 `canFlash` |
| `src/App.tsx:206,216` | `invokeCheckRuntimeEnv/invokeProbeHardware` 仅 appendLog |
| `src/data/x99Profiles.ts:3` | `FPTW64_EXPECTED_SHA256`（对不上仓库 61 份 fptw64 的 `B7E942…`） |
| `repo/common/boards.json:4` | `shared_fid_groups`（6 组 13 板） |

### 数据核实备忘

- 56 releases / 282 assets / 282 带 `digest`（GitHub API，2026-12-15 实查）；56 个 `*-flash-kit.zip`，每个 release 5 个 asset。
- `G3X99916` → Huananzhi-X99-F8-V5.0 / Huananzhi-X99-T8-V2.0 / Huananzhi-X99-TF-V3.0-ReBAR-Native（boards.json:5）。
- `repo` 下 61 份 fptw64.exe → 全部 `B7E942E903F5F6BBA84C3E9294EDC8CC097C1173CA249A41A4CCA1AB9E15A697`。
- 主仓库 `common/boards.json` `board_count: 60`。
