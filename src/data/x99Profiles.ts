import { FirmwarePackage, HardwareProfile } from '../types/snowmod';

export const FPTW64_EXPECTED_SHA256 =
  '9c4f81a2d7b3e6045218a9f0c41e3b77d28a65490f1c3e2b7a8d40e5c1f29a3b';

export const X99_HARDWARE_PROFILES: HardwareProfile[] = [
  {
    id: 'huananzhi-x99-tf',
    label: '华南金牌 X99-TF (单路 · 指纹匹配)',
    scenarioHint: '标准单路众测板型，ME 可写，自动高亮唯一匹配固件包',
    vendor: 'HUANANZHI',
    boardModel: 'X99-TF (DDR3/DDR4 双模)',
    pcbRevision: 'Rev 2.0',
    fid: 'X99TF001',
    fidOffsetHex: '0x00F48210',
    biosVersion: '5.11 (Stock 2020-05-25)',
    biosDate: '2020-05-25',
    spiChip: 'Winbond W25Q128FV',
    spiSizeBytes: 16_777_216,
    meVersion: '9.1.37.1002',
    meStatus: 'UNLOCKED',
    topology: 'SINGLE_SOCKET',
    chipset: 'Intel C612 / X99 PCH',
    cpuModel: 'Intel Xeon E5-2666 v3 (Haswell-EP)',
    currentMicrocode: '0x49 (Win11 覆盖)',
    memoryConfig: '64 GB DDR4-2133 四通道 (4×16GB)',
    windowsVersion: 'Windows 11 24H2 (Build 26100.2605)',
    mcupdateDllActive: true,
    defaultPackageId: 'pkg-x99-tf-v24',
  },
  {
    id: 'machinist-mr9a-mismatch',
    label: '机械师 X99-MR9A PRO (模拟 $FID 不匹配熔断)',
    scenarioHint: '演示当所选固件指纹与主板 $FID 不一致时的硬性刷写拦截机制',
    vendor: 'MACHINIST',
    boardModel: 'X99-MR9A PRO MAX',
    pcbRevision: 'Rev 1.2',
    fid: 'MR9AP003',
    fidOffsetHex: '0x00F1C408',
    biosVersion: '5.11 (2022-08-19)',
    biosDate: '2022-08-19',
    spiChip: 'GigaDevice GD25Q128C',
    spiSizeBytes: 16_777_216,
    meVersion: '9.1.45.3000',
    meStatus: 'UNLOCKED',
    topology: 'SINGLE_SOCKET',
    chipset: 'Intel Q87 / B85 魔改桥片',
    cpuModel: 'Intel Xeon E5-2680 v4 (Broadwell-EP)',
    currentMicrocode: '0x0B000040',
    memoryConfig: '32 GB DDR4-2400 四通道 (4×8GB)',
    windowsVersion: 'Windows 11 23H2 (Build 22631.4317)',
    mcupdateDllActive: false,
    // Intentionally defaults to mismatched X99-TF package to showcase hard $FID lock immediately
    defaultPackageId: 'pkg-x99-tf-v24',
  },
  {
    id: 'huananzhi-x99-f8d-dual',
    label: '华南金牌 X99-F8D PLUS (双路板型 · 拓扑保护)',
    scenarioHint: '双路 LGA2011-3 服务器主板，硬性屏蔽所有单路固件，启用双路微码检查',
    vendor: 'HUANANZHI',
    boardModel: 'X99-F8D PLUS',
    pcbRevision: 'Rev 1.1 (Dual Socket)',
    fid: 'X99F8D02',
    fidOffsetHex: '0x00F61020',
    biosVersion: '5.11 (Dual-CPU 2021-11-04)',
    biosDate: '2021-11-04',
    spiChip: 'Macronix MX25L12835F',
    spiSizeBytes: 16_777_216,
    meVersion: '9.1.41.3024',
    meStatus: 'UNLOCKED',
    topology: 'DUAL_SOCKET',
    chipset: 'Intel C612 Server PCH',
    cpuModel: '2× Intel Xeon E5-2696 v3 (36C/72T)',
    currentMicrocode: '0x39 (双路原厂)',
    memoryConfig: '128 GB DDR4-2133 REG ECC 八通道',
    windowsVersion: 'Windows 11 Pro for Workstations 24H2',
    mcupdateDllActive: true,
    defaultPackageId: 'pkg-x99-f8d-v21',
  },
  {
    id: 'jginyue-x99-titanium-locked-me',
    label: '精粤 X99-TITANIUM D4 (ME 锁定 · 仅限 BIOS_ONLY)',
    scenarioHint: 'Flash Descriptor 写保护已锁定，自动封禁 FULL 刷写模式防止砖机',
    vendor: 'JGINYUE',
    boardModel: 'X99-TITANIUM D4',
    pcbRevision: 'Rev 1.3',
    fid: 'JGYX99T4',
    fidOffsetHex: '0x00F30880',
    biosVersion: '5.11 (2023-03-11)',
    biosDate: '2023-03-11',
    spiChip: 'Winbond W25Q128JV',
    spiSizeBytes: 16_777_216,
    meVersion: '9.1.32.1002',
    meStatus: 'FD_LOCKED',
    topology: 'SINGLE_SOCKET',
    chipset: 'Intel B85 PCH',
    cpuModel: 'Intel Xeon E5-2667 v4 (Broadwell-EP)',
    currentMicrocode: '0x0B00003E',
    memoryConfig: '32 GB DDR4-2400 四通道 (4×8GB)',
    windowsVersion: 'Windows 10 LTSC 21H2 (Build 19044.5011)',
    mcupdateDllActive: false,
    defaultPackageId: 'pkg-jgy-t4-v24',
  },
];

export const FIRMWARE_CATALOG: FirmwarePackage[] = [
  {
    id: 'pkg-x99-tf-v24',
    name: 'SnowMod X99-TF 众测版 v2.4 (ReBAR + 无微码鸡血)',
    filename: 'SnowMod_X99TF001_v2.4_ReBAR_NoUC.bin',
    targetFid: 'X99TF001',
    targetBoards: ['HUANANZHI X99-TF Rev 1.x / 2.0'],
    version: 'v2.4-beta3',
    releaseDate: '2026-12-05',
    sizeBytes: 16_777_216,
    sha256: '4e9a1c8f72b0d43e6a9c5b2f81d0e7a43c92f8b16a4d7e029c5b8a1f3d6e204c',
    topology: 'SINGLE_SOCKET',
    supportsRebar: true,
    unlockTurboPreset: 'Haswell-EP 0x306F2 去微码 + -50mV 降压预设',
    notes: '包含 Above 4G Decoding、Resizable BAR UEFI 驱动模块、风扇 PWM 曲线优化与 S3 睡眠修复。',
  },
  {
    id: 'pkg-mr9a-v23',
    name: 'SnowMod MR9A-PRO 众测版 v2.3 (ReBAR + 宽温控)',
    filename: 'SnowMod_MR9AP003_v2.3_ReBAR.bin',
    targetFid: 'MR9AP003',
    targetBoards: ['MACHINIST X99-MR9A PRO / PRO MAX'],
    version: 'v2.3-beta1',
    releaseDate: '2026-12-02',
    sizeBytes: 16_777_216,
    sha256: '8b2d5f19c4e7a036f1b8d2e94c7a5063d1e8f4b2a9c6073e5d2f8a1c4b9e6301',
    topology: 'SINGLE_SOCKET',
    supportsRebar: true,
    unlockTurboPreset: '标准微码 (v4 推荐) / 可选 0x306F2 鸡血分支',
    notes: '适配 Q87/B85 桥片板型，开放内存时序调节与 ReBAR 支持。',
  },
  {
    id: 'pkg-x99-f8d-v21',
    name: 'SnowMod X99-F8D PLUS 双路专版 v2.1',
    filename: 'SnowMod_X99F8D02_v2.1_Dual_ReBAR.bin',
    targetFid: 'X99F8D02',
    targetBoards: ['HUANANZHI X99-F8D PLUS (Dual LGA2011-3)'],
    version: 'v2.1-beta2',
    releaseDate: '2026-11-28',
    sizeBytes: 16_777_216,
    sha256: 'c71e3a90b5d8f241e6a9c3b70f4d82e15a6c9f0b3d7e4281a5c9f0e2d4b8176a',
    topology: 'DUAL_SOCKET',
    supportsRebar: true,
    unlockTurboPreset: '双路同步 0x306F2 鸡血 + QPI 稳压优化',
    notes: '专用于双路 C612 主板，禁止刷入任何单路板型；已内置双 CPU 一致性微码校验表。',
  },
  {
    id: 'pkg-jgy-t4-v24',
    name: 'SnowMod 精粤 X99-TITANIUM D4 v2.4 (BIOS_ONLY 专用)',
    filename: 'SnowMod_JGYX99T4_v2.4_BIOSOnly.bin',
    targetFid: 'JGYX99T4',
    targetBoards: ['JGINYUE X99-TITANIUM D4 Rev 1.x'],
    version: 'v2.4-beta1',
    releaseDate: '2026-12-06',
    sizeBytes: 16_777_216,
    sha256: '1f6a9c3b8e2d0475a9f1c6e3b8d20475c9a1f6e3d8b20475a9c1f6e3b8d2409f',
    topology: 'SINGLE_SOCKET',
    supportsRebar: true,
    unlockTurboPreset: 'Broadwell-EP 稳态优化 + ReBAR',
    notes: '针对精粤 FD 写保护区域仅重构 BIOS Region，刷写时需保持 BIOS_ONLY 模式。',
  },
];

export const RUST_GUARDRAIL_SNIPPET = `// src-tauri/src/guardrails.rs
// 不可绕过的 Rust 后端硬护栏：前端无法直接跳过检查调用 FPTW64.exe
use sha2::{Digest, Sha256};
use std::{fs, path::Path, process::Command};

pub const FPTW64_ALLOWED_SHA256: &str =
    "${FPTW64_EXPECTED_SHA256}";

pub fn verify_and_flash(
    detected_fid: &str,
    firmware_path: &Path,
    backup_path: &Path,
    flash_mode: &str,
    me_locked: bool,
) -> Result<String, String> {
    // 1. 校验内置/同目录 FPTW64.exe 完整性，防止被恶意替换
    let fpt_hash = compute_file_sha256(Path::new("./bin/FPTW64.exe"))?;
    if fpt_hash != FPTW64_ALLOWED_SHA256 {
        return Err("FPTW64.exe SHA-256 校验失败，拒绝提权执行".into());
    }

    // 2. 从待刷固件二进制流直接扫描 AMI $FID 指纹，禁止仅凭文件名信任
    let fw_bytes = fs::read(firmware_path).map_err(|e| e.to_string())?;
    let fw_fid = extract_ami_fid(&fw_bytes)
        .ok_or_else(|| "固件中未检出合法 $FID 签名，硬性禁止刷入".to_string())?;
    if fw_fid != detected_fid {
        return Err(format!(
            "$FID 指纹不匹配熔断：主板={} / 固件={}",
            detected_fid, fw_fid
        ));
    }

    // 3. 强制核验 bak/ 原厂备份存在、体积合法且非全 00/FF 坏读取
    let bak_bytes = fs::read(backup_path)
        .map_err(|_| "未检测到有效的 bak/ 原厂备份，禁止刷写".to_string())?;
    if bak_bytes.len() != 16 * 1024 * 1024 || is_blank_rom(&bak_bytes) {
        return Err("bak/ 备份体积异常或为空白读取，拒绝继续".into());
    }

    // 4. ME 区域锁定时强制阻断 FULL 全片写入
    if me_locked && flash_mode == "FULL" {
        return Err("检测到 Flash Descriptor/ME 锁定，已硬性禁止 FULL 模式".into());
    }

    // 5. 仅在所有护栏通过后，通过受限子进程调用 FPTW64.exe
    let mut args = vec!["-F", firmware_path.to_str().unwrap()];
    if flash_mode == "BIOS_ONLY" {
        args.push("-BIOS");
    }
    let output = Command::new("./bin/FPTW64.exe").args(&args).output()
        .map_err(|e| format!("启动 FPTW64.exe 失败: {e}"))?;
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}`;

export const GITHUB_ACTIONS_TAURI_WORKFLOW = `# .github/workflows/release-tauri-rust.yml
# 公开透明构建 + 可复现 SHA256SUMS + GitHub Attestation
name: Release SnowMod X99 Helper (Tauri v2 + Rust)

on:
  push:
    tags:
      - 'v*'
  workflow_dispatch:

permissions:
  contents: write
  id-token: write
  attestations: write

jobs:
  build-windows:
    runs-on: windows-2022
    steps:
      - name: Checkout repository
        uses: actions/checkout@v4

      - name: Setup Node.js 22
        uses: actions/setup-node@v4
        with:
          node-version: 22
          cache: npm

      - name: Setup Rust stable toolchain
        uses: dtolnay/rust-toolchain@stable
        with:
          targets: x86_64-pc-windows-msvc

      - name: Rust build cache
        uses: swatinem/rust-cache@v2
        with:
          workspaces: './src-tauri -> target'

      - name: Install frontend dependencies & build
        run: |
          npm ci
          npm run build

      - name: Build lightweight native Tauri v2 executable
        uses: tauri-apps/tauri-action@v0
        env:
          GITHUB_TOKEN: \${{ secrets.GITHUB_TOKEN }}
          CARGO_INCREMENTAL: 0
        with:
          args: --target x86_64-pc-windows-msvc

      - name: Generate reproducible SHA256SUMS.txt
        shell: pwsh
        run: |
          $artifacts = Get-ChildItem -Path "src-tauri/target/x86_64-pc-windows-msvc/release/*.exe",
            "src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/*.exe" -ErrorAction SilentlyContinue
          $lines = foreach ($file in $artifacts) {
            $hash = (Get-FileHash -Algorithm SHA256 -Path $file.FullName).Hash.ToLower()
            "$hash  $($file.Name)"
          }
          $lines | Out-File -FilePath SHA256SUMS.txt -Encoding utf8
          Get-Content SHA256SUMS.txt

      - name: Generate SLSA Build Provenance Attestation
        uses: actions/attest-build-provenance@v2
        with:
          subject-path: |
            src-tauri/target/x86_64-pc-windows-msvc/release/snowmod-x99-helper.exe
            SHA256SUMS.txt`;
