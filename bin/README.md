# bin/ — SnowMod 助手运行时必备的 Intel FPT 组件

这些文件来自 Intel ME System Tools，与发布包 `releases/v0.3.0/bin` 一致：

- `FPTW64.exe` — Intel Flash Programming Tool（读写 SPI 闪存）
- `fparts.txt` — FPTW64 的闪存部件定义表
- `idrvdll32e.DLL` — FPTW64 依赖的 DLL
- `pmxdll32e.DLL` — FPTW64 依赖的 DLL

**必须保持目录结构**：把整个 `bin/` 文件夹放在 `snowmod-x99-helper.exe` 同目录下，
程序会用 `<exe 所在目录>/bin/FPTW64.exe`。
`src-tauri/tauri.conf.json` 的 `bundle.resources` 会把它们打进 NSIS 安装包；
release 的完整 zip 也会原样带上本目录。
