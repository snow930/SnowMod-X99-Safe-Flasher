> **v0.2 重构说明（2026-12-15）**：主入口已切到 Rust `Session`/`Snapshot` 驱动的最小安全流程（详见 [docs/IMPLEMENTATION_NOTES_v0.2.md](docs/IMPLEMENTATION_NOTES_v0.2.md)）。旧演示视图暂未接入。

# SnowMod X99 安全助手

面向 X99 平台 BIOS 众测的轻量级 Windows 客户端，把 **“先备份、再校验、最后刷写”** 的工程习惯做成不可绕过的程序护栏，尽可能降低手动命令行刷写带来的错刷、漏备与变砖风险。

## 核心功能

- **自动硬件体检与 `$FID` 硬性锁定**：启动时自动执行只读硬件检测（读取主板 `$FID` 指纹、BIOS 版本、Intel ME 写保护状态、单/双路板型拓扑），自动匹配并高亮唯一对应的固件包；指纹或板型不符时由 Rust 底层硬性禁止刷入。
- **强制 `bak/` 原厂备份与双向校验**：检测到有效原厂备份且连续两次回读 SHA-256 完全一致、非空白镜像前，刷写按钮始终锁定灰显，并自动生成对应板型的紧急回滚脚本 `bak/restore_<FID>_orig.bat`。
- **图形化常用运维开关**：
  - `BIOS_ONLY` / `FULL` 刷写范围切换（检测到 ME / Flash Descriptor 锁定时自动禁用 `FULL`，默认使用安全的 `BIOS_ONLY`）。
  - `WIN11_MCUPDATE_TOGGLE`（Windows 11 鸡血补丁微码开关）：一键禁用或恢复系统 `mcupdate_GenuineIntel.dll`，防止 Win11 覆盖 Haswell-EP (`0x306F2`) 全核睿频微码。
- **刷后核验清单与众测反馈导出**：刷写完成后自动提示彻底断电重启与进系统核验项（微码版本、ReBAR 状态、AIDA64 FPU 烤机温度与 VRM 温控），支持一键导出脱敏后的 **GitHub Issue Markdown** 或 **B 站评论精简版** 反馈日志。

---

## 快速开始

### 1. 下载完整包（推荐，开箱即用）

前往本仓库右侧 **[Releases](../../releases)** 页面，推荐下载 **`SnowMod-X99-Helper-v0.3.0-win64.zip`** 完整包：

```text
SnowMod-X99-Helper-v0.3.0-win64/
├── snowmod-x99-helper-portable.exe   # 主程序（双击即用）
├── bin/
│   ├── FPTW64.exe
│   ├── fparts.txt
│   ├── idrvdll32e.DLL
│   └── pmxdll32e.DLL
└── README-使用说明.txt
```

解压到任意目录后双击 `snowmod-x99-helper-portable.exe` 即可，**不需要手工再找 FPTW64 等文件**。
也可单独下载 `snowmod-x99-helper-portable.exe` 或 `*-setup.exe`（NSIS 安装包已内置 `bin/`）。
建议核对文件哈希（在 PowerShell 中执行），确认与 Release 发布的 `SHA256SUMS.txt` 一致：

```powershell
Get-FileHash -Algorithm SHA256 .\snowmod-x99-helper-portable.exe
```

### 2. 放置刷写组件与固件

完整包和 NSIS 安装包已自带 `bin/`，无需手工放置。只有单独使用 portable exe 或从源码构建时，才需要把仓库的 `bin/` 目录放在 `snowmod-x99-helper.exe` 同目录下：

```text
SnowMod-X99-Helper/
├── snowmod-x99-helper-portable.exe   # 主程序
├── bin/
│   └── FPTW64.exe                    # Intel ME System Tools 对应版本的 FPTW64.exe
├── firmware/
│   └── *.bin                         # 待刷写的 SnowMod X99 众测固件包
└── bak/                              # 程序自动生成的原厂 BIOS 备份与回滚脚本
```

### 3. 三步安全刷写与反馈
1. **硬件体检与匹配**：启动程序，核对自动读出的主板型号、`$FID`、单/双路状态与 ME 状态，确认目标固件包显示“唯一匹配”。
2. **原厂备份与校验**：点击 **“执行原厂备份并双向校验”**，等待程序完成两次只读读取并确认 `bak/` 备份 SHA-256 一致。
3. **刷写与重启核验**：
   - 刷写前请关闭 HWiNFO、CPU-Z、微星小飞机等底层硬件监控软件，确保市电供电稳定。
   - 刷写完成后请**关机并彻底断电（拔电源线或关电源开关）等待 10 秒**，再重新开机进入 BIOS 加载优化默认值（Load Optimized Defaults）。
   - 进入系统后，在助手的 **“刷后核验清单”** 中填写实测微码、ReBAR 与 FPU 烤机温度，点击右上角 **“导出硬件信息 / 众测日志”**，直接粘贴反馈到 [Issues](../../issues) 或 B 站评论区。

---

## 关于杀毒软件误报的透明说明

- **为什么会触发报毒**：刷写 X99 BIOS 必须调用 Intel 官方工具 `FPTW64.exe` 加载底层驱动读写主板 SPI Flash，Windows Defender 及国产安全软件通常会将此类行为标记为高危工具（`HackTool` / 易受攻击驱动）。
- **轻量原生与透明构建**：本工具采用轻量原生 **Tauri v2 + Rust** 编译（约 4–5 MB，不使用易被判为恶意加载器的 PyInstaller 单文件打包），主界面默认以普通权限运行，仅在执行读写或切换系统 DLL 时按需申请管理员权限。
- **公开可复现**：所有正式版均由本仓库 **GitHub Actions** 从公开源码自动编译产出，并附带 `SHA256SUMS.txt` 供随时核验，不存在任何闭源私下打包环节。若被杀软误拦截，请在核对 SHA-256 一致后再将程序目录加入信任区。

---

## 注意事项与免责声明

- 刷写主板 BIOS 属于高风险底层操作，切勿在刷写过程中断电、强制重启或强行关闭窗口。
- 本工具提供的 `$FID` 锁定与强制备份机制旨在最大程度降低人为失误，但仍请务必将 `bak/` 目录下的原厂备份文件额外拷贝至 U 盘或云盘妥善保存，以备极端情况下使用编程器救砖。
- 请在充分了解风险的前提下参与众测。
