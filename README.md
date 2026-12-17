# SnowMod 助手 — X99 BIOS 检测、定制与安全刷写工具

> 当前版本：**v0.5.0-beta（测试版）**

面向 **Intel X99（LGA2011-3）** 主板玩家的轻量级 Windows 桌面工具。  
它把专业刷机流程做成了**不可绕过的安全流水线**——先只读体检，再匹配并校验固件，强制做好当前 BIOS 备份，全部核对通过后才放行写入，并在写完后自动回读校验，最大限度避免错刷、漏备、误关窗口导致的黑屏变砖风险。

---

## 0.5.0-beta 更新内容

- 修复 03 当前 BIOS 备份的 FPTW64 Error 200（FPTW64 文件参数超过 128 字符导致）
- 核心快捷预设新增 SVID 支持、长期功耗时间窗口
- 右上角新增「检测更新」按钮，版本号带 GitHub 图标
- 微码读数说明统一为「以全核睿频 (2s) 实测为准」

---

## 核心功能一览

### 1. 安全刷写与检测（01 → 05 五步流水线）

1. **01 · 只读硬件与鸡血自检**
   - 自动读取主板型号、`$FID` 固件指纹、Intel ME / Flash Descriptor 锁定状态、SPI 闪存芯片型号与容量、CPU 拓扑（单路 / 双路）及内存代际（DDR3 / DDR4）。
   - **当前 BIOS 实查**：直接分析主板正在运行的 BIOS，一眼看清里面是否还留有 `0x306F2` 微码、用了哪种全核鸡血方案、支持哪种 ReBAR 模式。
   - **鸡血与微码自检 + 2 秒全核实测**：一键让全核满载 2 秒实测频率（结果以实测为准）；支持一键启用/还原 **Win11 微软签名微码安全旁路**，防止 Windows 更新重新覆盖微码导致掉鸡血。
2. **02 · 固件校验（在线库 / 本地文件）**
   - 内置 **SnowMod 在线固件库**（已收录 69 款 X99 主板），支持 **GitHub 多线路并发测速并自动选最优线路**。
   - 自动按当前主板的 `$FID` 与板型匹配目标主板；若遇到多个兄弟板共用同一个 `$FID`，会弹出醒目对比卡片提醒你肉眼核对 PCB 丝印与内存类型。
   - 也支持导入本地 `.bin` / `.rom` 文件，自动提取 `$FID`、识别 `8 MB BIOS 区` 或 `16 MB 整片` 结构并校验 SHA-256。
3. **03 · 当前 BIOS 备份（双向校验）**
   - 连续两次只读读取主板 SPI 闪存并比对 SHA-256，确认非空白/坏读取后才算通过，同时自动生成一键紧急回滚脚本（`restore_*.bat`）。
   - **智能复用**：同一次硬件检测下更换待刷固件无需重备；重启软件后只要本地存在与当前主板 `$FID`、备份范围及 SHA-256 一致的有效备份，会自动复用。
4. **04 · 解锁刷写（7 项安全护栏）**
   - 必须同时通过以下检查才会开放写入按钮：只读检测完成、`$FID` 匹配（或人工勾选跨版本确认）、固件非空白且 SHA-256 通过、**镜像结构（8M / 16M）与刷写模式严格匹配**、**单双路与 DDR3 / DDR4 内存规格兼容**、**有效备份（整片刷写要求完成整片备份）**、**ME 锁检查（锁定或未知状态下保守禁止整片刷写）**。
   - 刷写前需手动输入确认码并确认供电稳定；**写入 SPI 期间禁止关闭窗口**，写完后自动执行 `FPTW64 -D` 回读并比对目标固件 SHA-256。
5. **05 · 刷写结果、核验清单与诊断导出**
   - 刷写成功后给出逐项打勾的**刷后必做核验清单**；若写入或回读异常，醒目提示**切勿直接重启**并引导使用当前目录回滚脚本恢复。
   - 支持一键复制硬件摘要，或导出完整的 **`.txt` 诊断报告**，方便发帖求助或提交 Issue 排查。

### 2. BIOS 信息与菜单预设

- **一键体检任意本地 BIOS 或本机当前 BIOS**：完整列出微码表（标红提示 `0x306F2`）、`A134C001` / `A134S3Pei` / 双路 `MpAll` / `PpmInitialize` 状态、ReBAR 模式、隐藏菜单解锁状态、FV / `$SPF` 完整性与 SMBIOS 信息。
- **常用快捷预设 & 完整菜单树**：支持一键套用**甜点推荐预设**或**老卡兼容预设**，也可搜全量 BIOS 菜单树精调参数（如负压偏移、功耗墙、C-State、CSM、Above 4G、Resizable BAR）。
- **实时冲突检测 & 配置迁移**：自动拦截 `CSM + Above 4G + Legacy Video OpROM` 黑屏/花屏冲突与正值降压符号错误；支持 **JSON 方案导出/导入**，升级新版本 BIOS 时直接迁移自己的调优参数。
- **防覆写 & 流水线串联**：禁止直接覆盖原固件文件；保存后可点击「基于此版继续修改 Logo」或「直接绑定此修改版去刷写」。

### 3. 开机 Logo 修改

- 自动识别 `SnowModGopLogoDxe`（`5A90D302` 自适应高清）与 AMI 静态 Logo（`7BB28B99`）。
- 支持导入 PNG / JPG / BMP / WebP 图片，提供居中/裁剪/拉伸模式、纯黑背景阈值调节、黑底 POST 屏幕实时预览、原图导出、替换另存，并可直接串联去修改菜单预设或绑定刷写。

---

## 快速上手

### 第一步：下载程序

前往本仓库右侧 **[Releases](../../releases)** 页面，推荐下载最新版本的完整开箱压缩包：

- **`SnowMod-X99-Helper-v*-win64.zip`**（推荐，解压即用）
  ```text
  SnowMod-X99-Helper-v0.5.0-beta-win64/
  ├── snowmod-x99-helper-portable.exe   # 主程序（建议右键以管理员身份运行）
  ├── bin/                              # 已内置 FPTW64.exe、fparts.txt 及配套驱动 DLL
  └── README-使用说明.txt
  ```
- 也可选择 **`*-setup.exe`** 安装包（同样已内置 `bin/` 组件）。

> ⚠️ 解压完整包时请**保留同目录下的 `bin/` 文件夹**，不要把主程序 `.exe` 单独挪走；读写 SPI 闪存与开关 Win11 微码旁路均需要 **Windows 管理员权限**。

下载后建议在 PowerShell 中核对压缩包或主程序的 SHA-256，确认与 Release 页面附带的 `SHA256SUMS.txt` 完全一致：

```powershell
Get-FileHash -Algorithm SHA256 .\SnowMod-X99-Helper-v0.5.0-beta-win64.zip
```

### 第二步：怎么选固件变体？

| 常见命名 / 类别 | 适用场景 | 说明 |
|---|---|---|
| **`8M` BIOS 区镜像（日常推荐）** | Windows 下软件安全刷写 | 配合「仅刷 BIOS 区（`BIOS_ONLY`）」模式刷入，保留原机 ME 与板载网卡 MAC 地址 |
| **`16M` 整片镜像（`*.ROM`）** | 编程器救砖 / 确认无 ME 锁时整片更新 | 包含 IFD / ME / BIOS 完整 16 MB，仅在 ME 已解锁且完成 16 MB 整片备份时允许用 `FULL` 模式软件刷写 |
| **甜点预设** | RX 5000+ / RTX 20~50 系 / Intel Arc 等支持 UEFI GOP 的现代显卡 | 默认关 CSM、开 Above 4G 与 ReBAR（原生 ReBAR 版清 CMOS 后免工具生效） |
| **原厂兼容预设（`*_DEF`）** | 老显卡 / 亮机卡 / 无 UEFI GOP 显卡 | 默认开 CSM、关 Above 4G 与 ReBAR，避免关 CSM 后开机黑屏 |

### 第三步：常用文件保存位置

**所有生成的文件和目录都在主程序 exe 同目录**（文件资源管理器里直接能看到，方便操作）：

- **本机 BIOS 备份与回滚脚本**：`bak\`（**强烈建议将备份文件额外拷贝一份到 U 盘或手机/网盘**）
- **当前运行中 BIOS 只读探针缓存**：`probe\current_bios.bin`
- **会话操作日志**：`logs\session_YYYYMMDD.jsonl`
- **刷写回读校验文件**：`verify\verify_*.bin`
- **在线固件下载**：直接保存在 exe 同目录
- **在线清单缓存**：`manifest.json`、`manifest.download.json`

只有 exe 所在目录不可写（如程序放在 `Program Files` 等）时，才会自动回退到 `%LOCALAPPDATA%\SnowMod\`；界面底部会显示实际「数据目录」。

---

## 常见问题与故障排查（FAQ）

<details>
<summary><b>1. 为什么 Windows Defender 或国产杀毒软件会提示风险？</b></summary>

- 读写主板 BIOS 必须调用 Intel 官方底层工具 `FPTW64.exe` 加载驱动访问 SPI Flash，安全软件通常会把这类硬件工具标记为 `HackTool` 或“易受攻击驱动”。
- 本工具使用轻量原生 **Tauri v2 + Rust** 编译，所有正式版均通过本仓库 **GitHub Actions** 从公开源码自动构建并附带 `SHA256SUMS.txt` 与 SLSA 构建溯源证明，无任何私下加壳或捆绑。
- 如遇误拦截，请在核对 `SHA256SUMS.txt` 一致后，将程序所在目录加入杀软白名单。

</details>

<details>
<summary><b>2. 为什么微码读数非零，但全核睿频已经拉上去了？</b></summary>

- 界面上显示的「上次记录微码 / 系统实时微码」来自 Windows 注册表记录，不是硬件实测。
- 冷启动时，只要 BIOS 里已没有 `0x306F2` 微码，鸡血在开机阶段就生效了，之后 Windows 再加载微码也改不回去。
- **是否生效请以「测全核睿频 (2s)」的实测结果为准**；如果实测没拉升，再确认固件已删 `0x306F2`，点「启用微码安全旁路」并重启后复测。

</details>

<details>
<summary><b>3. 刷写完成后要注意什么？</b></summary>

1. **彻底断电重启**：关机后拔掉主机电源线（或关闭电源开关）等待约 10 秒再通电开机，必要时短接清一次 CMOS。
2. **载入默认配置**：进 BIOS 后按 `F9` 加载优化默认值（Load Optimized Defaults），按需核对启动项、Above 4G 与 ReBAR 后 `F10` 保存。
3. 进系统后可再次运行「测全核睿频 (2s)」确认全核频率正常。

</details>

<details>
<summary><b>4. 刷完后卡 POST 代码（如 02 / 4F / b7 / FF）或黑屏不开机怎么办？</b></summary>

- **请不要再尝试开机运行 Windows 批处理或软件刷写**，先排查：
  1. 断电拔线并短接清 CMOS（取下主板电池等待 1 分钟后装回），单插一条内存尝试点亮。
  2. 若使用的是关闭 CSM 的甜点版且搭配老显卡无显示，或依然卡代码无法过自检，请使用 **CH341A 等编程器**夹住或拆下 BIOS 芯片：
     - 现代显卡可直接整片写入同板型 **16 MB 完整 `.ROM`**；
     - 无 GOP 老显卡请写入同板型 **16 MB `*_DEF.ROM` 兼容版**，或写回你之前保存的原机备份镜像。
  3. 编程器写入并校验通过后，务必**先断电清 CMOS** 再上电开机。

</details>

<details>
<summary><b>5. 遇到异常怎么反馈最高效？</b></summary>

- 请在「05 · 刷写结果与操作日志」页面点击 **「导出诊断报告 (.txt)」**，连同主板具体型号（最好拍一张主板 PCB 丝印照片）和报错截图一起提交到 [Issues](../../issues)。

</details>

---

## 从源码构建（开发者）

环境要求：Node.js 22+、Rust stable（`x86_64-pc-windows-msvc`）、Microsoft Edge WebView2 Runtime。

```powershell
# 安装前端依赖
npm ci

# 前端类型检查与构建
npm run lint
npm run build

# Rust 格式、静态检查与全套单元测试
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked

# 构建 Windows 安装包与便携版（需先将 FPTW64.exe 等组件放入 bin/）
npx --no-install tauri build --target x86_64-pc-windows-msvc
```

---

## 免责声明

刷新主板 BIOS 属于底层高风险操作，请始终确保市电供电稳定，**写入过程中切勿断电、强行重启或终止进程**，并在刷写前将备份文件拷出至外部存储设备。请在充分了解硬件规格与操作风险的前提下使用本工具。
