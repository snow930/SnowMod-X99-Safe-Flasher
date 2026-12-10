# SnowMod X99 安全助手（Tauri v2 + Rust · MVP）

面向 X99 平台众测的轻量级 Windows BIOS 安全刷写与硬件体检助手，将 **“先备份、再校验、最后刷写”** 做成不可绕过的 Rust 后端硬护栏。

## 如何在 GitHub 一键构建并下载 `.exe`

本仓库已内置完整的 `src-tauri/` 工程与 `.github/workflows/release-tauri-rust.yml` 工作流，推送到 GitHub 后有两种方式立即获取编译好的 Windows 程序：

### 方式一：在 GitHub 网页端手动点击运行（最快，无需命令行）
1. 打开你的 GitHub 仓库 → 点击顶部 **Actions** 标签。
2. 左侧选择 **Build & Release SnowMod X99 Helper (Tauri v2 + Rust)**。
3. 点击右侧 **Run workflow** → 约 4–6 分钟后构建完成，在本次运行底部的 **Artifacts** 区域即可下载 `snowmod-x99-helper-windows-x64.zip`（内含便携版 `snowmod-x99-helper-portable.exe`、NSIS 安装包与 `SHA256SUMS.txt`）。

### 方式二：打版本标签自动发布到 GitHub Releases（推荐用于众测分发）
```bash
git tag v0.1.0
git push origin v0.1.0
```
GitHub Actions 会自动编译并在仓库的 **Releases** 页面发布安装包、便携版 `.exe`、`SHA256SUMS.txt` 与 SLSA 构建溯源证明。

## 运行目录结构说明（驱动解耦防误报）

为避免被 Windows Defender / 国产杀软识别为恶意释放器（Dropper），程序不内置打包 `FPTW64.exe`。下载后按以下目录结构放置即可：

```text
SnowMod-X99-Helper/
├── snowmod-x99-helper-portable.exe   # 原生 Rust 轻量主程序 (~4.5 MB)
├── bin/
│   └── FPTW64.exe                    # Intel ME System Tools 刷写组件（运行时校验 SHA-256）
├── firmware/
│   └── *.bin                         # 待刷写的 SnowMod 众测固件包
└── bak/                              # 程序自动生成的原厂备份与 restore_orig.bat
```
