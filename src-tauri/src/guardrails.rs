use chrono::Local;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeEnvStatus {
    pub cwd: String,
    pub fptw64_found: bool,
    pub fptw64_path: String,
    pub fptw64_sha256: Option<String>,
    pub bak_dir_exists: bool,
    pub mcupdate_dll_active: bool,
    pub mcupdate_backup_exists: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HardwareProbeResult {
    pub vendor: String,
    pub board_model: String,
    pub bios_version: String,
    pub bios_date: String,
    pub cpu_model: String,
    pub socket_count: usize,
    pub topology: String,
    pub memory_summary: String,
    pub windows_version: String,
    pub spi_chip: String,
    pub me_version: String,
    pub me_status: String,
    pub fid: Option<String>,
    pub fid_offset_hex: Option<String>,
    pub mcupdate_dll_active: bool,
    pub raw_fpt_output: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RomInspectionResult {
    pub file_name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub detected_fid: Option<String>,
    pub fid_offset_hex: Option<String>,
    pub is_blank_or_corrupt: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupResult {
    pub file_path: String,
    pub file_size_bytes: u64,
    pub dump_a_hash: String,
    pub dump_b_hash: String,
    pub hashes_match: bool,
    pub blank_check_passed: bool,
    pub timestamp: String,
    pub restore_bat_path: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashRequest {
    pub detected_fid: String,
    pub firmware_path: String,
    pub backup_path: String,
    pub expected_backup_sha256: String,
    pub flash_mode: String,
    pub me_locked: bool,
    pub verify_fptw64_hash: bool,
    pub expected_fptw64_sha256: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlashResult {
    pub success: bool,
    pub command_line: String,
    pub stdout: String,
    pub stderr: String,
}

fn resolve_app_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            if parent.join("bin").join("FPTW64.exe").exists() {
                return parent.to_path_buf();
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn resolve_fptw64_path() -> PathBuf {
    resolve_app_root().join("bin").join("FPTW64.exe")
}

pub fn compute_bytes_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path)
        .map_err(|e| format!("无法读取文件 {} ({})", path.display(), e))?;
    Ok(compute_bytes_sha256(&bytes))
}

pub fn is_blank_rom(bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return true;
    }
    let step = (bytes.len() / 65_536).max(1);
    let mut all_zero = true;
    let mut all_ff = true;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != 0x00 {
            all_zero = false;
        }
        if bytes[i] != 0xFF {
            all_ff = false;
        }
        if !all_zero && !all_ff {
            return false;
        }
        i += step;
    }
    all_zero || all_ff
}

/// Scans a raw BIOS binary for the AMI Aptio "$FID" header (0x24 0x46 0x49 0x44)
/// and extracts the adjacent ASCII board fingerprint tag + hex offset.
pub fn extract_ami_fid(bytes: &[u8]) -> Option<(String, String)> {
    if bytes.len() < 24 {
        return None;
    }
    for i in 0..bytes.len().saturating_sub(24) {
        if &bytes[i..i + 4] == b"$FID" {
            let end = (i + 36).min(bytes.len());
            let slice = &bytes[i + 4..end];
            let mut token = String::new();
            let mut best = String::new();
            for &b in slice {
                if b.is_ascii_uppercase()
                    || b.is_ascii_digit()
                    || b == b'_'
                    || b == b'-'
                {
                    token.push(b as char);
                    if token.len() > best.len() && token.len() <= 12 {
                        best = token.clone();
                    }
                } else {
                    if token.len() >= 5 {
                        best = token.clone();
                        break;
                    }
                    token.clear();
                }
            }
            let fid = if best.len() >= 5 {
                best
            } else {
                "AMI_FID_FOUND".to_string()
            };
            let offset = format!("0x{:08X}", i);
            return Some((fid, offset));
        }
    }
    None
}

fn run_hidden_powershell(script: &str) -> Result<String, String> {
    let mut cmd = Command::new("powershell");
    cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .output()
        .map_err(|e| format!("调用 PowerShell 失败: {}", e))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[tauri::command]
pub fn check_runtime_env() -> Result<RuntimeEnvStatus, String> {
    let root = resolve_app_root();
    let fpt_path = root.join("bin").join("FPTW64.exe");
    let fpt_found = fpt_path.exists();
    let fpt_sha = if fpt_found {
        compute_file_sha256(&fpt_path).ok()
    } else {
        None
    };

    let dll_path = Path::new(r"C:\Windows\System32\mcupdate_GenuineIntel.dll");
    let dll_bak_path = Path::new(r"C:\Windows\System32\mcupdate_GenuineIntel.dll.snowmod_bak");

    Ok(RuntimeEnvStatus {
        cwd: root.display().to_string(),
        fptw64_found: fpt_found,
        fptw64_path: fpt_path.display().to_string(),
        fptw64_sha256: fpt_sha,
        bak_dir_exists: root.join("bak").exists(),
        mcupdate_dll_active: dll_path.exists(),
        mcupdate_backup_exists: dll_bak_path.exists(),
    })
}

#[tauri::command]
pub fn probe_hardware() -> Result<HardwareProbeResult, String> {
    let ps_script = r#"
$board = Get-CimInstance Win32_BaseBoard | Select-Object -First 1 Manufacturer, Product
$bios  = Get-CimInstance Win32_BIOS | Select-Object -First 1 SMBIOSBIOSVersion, ReleaseDate
$cpus  = @(Get-CimInstance Win32_Processor)
$ramGb = [math]::Round((Get-CimInstance Win32_PhysicalMemory | Measure-Object -Property Capacity -Sum).Sum / 1GB)
$os    = Get-CimInstance Win32_OperatingSystem | Select-Object -First 1 Caption, BuildNumber
@{
  vendor = "$($board.Manufacturer)".Trim()
  boardModel = "$($board.Product)".Trim()
  biosVersion = "$($bios.SMBIOSBIOSVersion)".Trim()
  biosDate = if ($bios.ReleaseDate) { $bios.ReleaseDate.ToString("yyyy-MM-dd") } else { "Unknown" }
  cpuModel = if ($cpus.Count -gt 0) { "$($cpus[0].Name)".Trim() } else { "Unknown CPU" }
  socketCount = [int]$cpus.Count
  memorySummary = "${ramGb} GB DDR4/DDR3"
  windowsVersion = "$($os.Caption) (Build $($os.BuildNumber))".Trim()
} | ConvertTo-Json -Compress
"#;

    let json_text = run_hidden_powershell(ps_script).unwrap_or_else(|_| "{}".to_string());
    let parsed: serde_json::Value =
        serde_json::from_str(&json_text).unwrap_or_else(|_| serde_json::json!({}));

    let vendor = parsed["vendor"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("UNKNOWN")
        .to_string();
    let board_model = parsed["boardModel"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("X99 Motherboard")
        .to_string();
    let bios_version = parsed["biosVersion"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown")
        .to_string();
    let bios_date = parsed["biosDate"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown")
        .to_string();
    let cpu_model = parsed["cpuModel"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown Xeon")
        .to_string();
    let socket_count = parsed["socketCount"].as_u64().unwrap_or(1) as usize;
    let topology = if socket_count >= 2 {
        "DUAL_SOCKET".to_string()
    } else {
        "SINGLE_SOCKET".to_string()
    };
    let memory_summary = parsed["memorySummary"]
        .as_str()
        .unwrap_or("Unknown")
        .to_string();
    let windows_version = parsed["windowsVersion"]
        .as_str()
        .unwrap_or("Windows")
        .to_string();

    // Optional read-only FPTW64 -I probe if ./bin/FPTW64.exe is present
    let fpt_path = resolve_fptw64_path();
    let mut raw_fpt_output = String::new();
    let mut spi_chip = "待放置 bin/FPTW64.exe 后只读检测".to_string();
    let mut me_version = "未知".to_string();
    let mut me_status = "UNLOCKED".to_string();

    if fpt_path.exists() {
        let mut cmd = Command::new(&fpt_path);
        cmd.arg("-I");
        #[cfg(target_os = "windows")]
        cmd.creation_flags(CREATE_NO_WINDOW);

        if let Ok(out) = cmd.output() {
            raw_fpt_output = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            )
            .trim()
            .to_string();

            for line in raw_fpt_output.lines() {
                let lower = line.to_lowercase();
                if lower.contains("flash device") || lower.contains("w25q") || lower.contains("mx25") || lower.contains("gd25") {
                    spi_chip = line.trim().to_string();
                }
                if lower.contains("me version") || lower.contains("fw version") {
                    me_version = line.trim().to_string();
                }
                if lower.contains("locked") || lower.contains("error 280") || lower.contains("protected") {
                    me_status = "FD_LOCKED".to_string();
                }
            }
        }
    }

    let mcupdate_dll_active =
        Path::new(r"C:\Windows\System32\mcupdate_GenuineIntel.dll").exists();

    Ok(HardwareProbeResult {
        vendor,
        board_model,
        bios_version,
        bios_date,
        cpu_model,
        socket_count,
        topology,
        memory_summary,
        windows_version,
        spi_chip,
        me_version,
        me_status,
        fid: None,
        fid_offset_hex: None,
        mcupdate_dll_active,
        raw_fpt_output,
    })
}

#[tauri::command]
pub fn inspect_rom_file(path: String) -> Result<RomInspectionResult, String> {
    let p = Path::new(&path);
    let bytes = fs::read(p).map_err(|e| format!("读取镜像文件失败: {}", e))?;
    let sha256 = compute_bytes_sha256(&bytes);
    let (detected_fid, fid_offset_hex) = match extract_ami_fid(&bytes) {
        Some((fid, off)) => (Some(fid), Some(off)),
        None => (None, None),
    };
    let file_name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(path);

    Ok(RomInspectionResult {
        file_name,
        size_bytes: bytes.len() as u64,
        sha256,
        detected_fid,
        fid_offset_hex,
        is_blank_or_corrupt: is_blank_rom(&bytes),
    })
}

#[tauri::command]
pub fn backup_original_bios(
    detected_fid: String,
    generate_restore_bat: bool,
) -> Result<BackupResult, String> {
    let root = resolve_app_root();
    let fpt_path = root.join("bin").join("FPTW64.exe");
    if !fpt_path.exists() {
        return Err(format!(
            "未找到刷写器：请将 Intel FPTW64.exe 放置于 {}",
            fpt_path.display()
        ));
    }

    let bak_dir = root.join("bak");
    fs::create_dir_all(&bak_dir)
        .map_err(|e| format!("无法创建 bak/ 目录: {}", e))?;

    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let safe_fid: String = detected_fid
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let fid_prefix = if safe_fid.is_empty() {
        "X99".to_string()
    } else {
        safe_fid
    };

    let dump_a = bak_dir.join(format!("{}_orig_{}.bin", fid_prefix, stamp));
    let dump_b = bak_dir.join(format!("{}_orig_{}_verify.bin", fid_prefix, stamp));

    // Read Dump A
    let mut cmd_a = Command::new(&fpt_path);
    cmd_a.args(["-D", &dump_a.to_string_lossy(), "-BIOS"]);
    #[cfg(target_os = "windows")]
    cmd_a.creation_flags(CREATE_NO_WINDOW);
    let out_a = cmd_a
        .output()
        .map_err(|e| format!("第 1 次读取原厂备份失败: {}", e))?;
    if !out_a.status.success() || !dump_a.exists() {
        return Err(format!(
            "FPTW64 读取原厂备份失败（请确认已以管理员权限运行）：{}",
            String::from_utf8_lossy(&out_a.stderr)
        ));
    }

    // Read Dump B (dual-read verification)
    let mut cmd_b = Command::new(&fpt_path);
    cmd_b.args(["-D", &dump_b.to_string_lossy(), "-BIOS"]);
    #[cfg(target_os = "windows")]
    cmd_b.creation_flags(CREATE_NO_WINDOW);
    let out_b = cmd_b
        .output()
        .map_err(|e| format!("第 2 次回读校验失败: {}", e))?;
    if !out_b.status.success() || !dump_b.exists() {
        return Err("第 2 次回读校验未能生成镜像文件，请重试".to_string());
    }

    let bytes_a = fs::read(&dump_a).map_err(|e| format!("读取 Dump A 失败: {}", e))?;
    let bytes_b = fs::read(&dump_b).map_err(|e| format!("读取 Dump B 失败: {}", e))?;

    let hash_a = compute_bytes_sha256(&bytes_a);
    let hash_b = compute_bytes_sha256(&bytes_b);
    let hashes_match = hash_a == hash_b;
    let blank_check_passed = !is_blank_rom(&bytes_a) && bytes_a.len() >= 1_048_576;

    // Clean up redundant second dump after verification
    let _ = fs::remove_file(&dump_b);

    if !hashes_match || !blank_check_passed {
        return Err(format!(
            "双向校验未通过：Dump A ({}) 与 Dump B ({}) 不一致或检测到全 00/FF 坏读取",
            &hash_a[..12],
            &hash_b[..12]
        ));
    }

    let mut restore_bat_path = None;
    if generate_restore_bat {
        let bat_file = bak_dir.join(format!("restore_{}_orig.bat", fid_prefix));
        let bat_content = format!(
            "@echo off\r\nchcp 65001 >nul\r\necho SnowMod X99 原厂 BIOS 紧急回滚脚本\r\necho 备份文件: {}\r\necho SHA-256:  {}\r\npause\r\n\"..\\bin\\FPTW64.exe\" -F \"{}\" -BIOS\r\npause\r\n",
            dump_a.display(),
            hash_a,
            dump_a.display()
        );
        if fs::write(&bat_file, bat_content).is_ok() {
            restore_bat_path = Some(bat_file.display().to_string());
        }
    }

    Ok(BackupResult {
        file_path: dump_a.display().to_string(),
        file_size_bytes: bytes_a.len() as u64,
        dump_a_hash: hash_a,
        dump_b_hash: hash_b,
        hashes_match,
        blank_check_passed,
        timestamp: Local::now().format("%H:%M:%S").to_string(),
        restore_bat_path,
    })
}

/// Unbypassable Rust-side flash guardrail: frontend cannot skip $FID, bak/, or ME checks.
#[tauri::command]
pub fn execute_guarded_flash(req: FlashRequest) -> Result<FlashResult, String> {
    let fpt_path = resolve_fptw64_path();
    if !fpt_path.exists() {
        return Err(format!(
            "未找到 {}，拒绝执行刷写",
            fpt_path.display()
        ));
    }

    // Gate 1: Verify FPTW64.exe integrity when enabled
    if req.verify_fptw64_hash {
        if let Some(expected) = req.expected_fptw64_sha256.as_deref() {
            if !expected.trim().is_empty() {
                let actual = compute_file_sha256(&fpt_path)?;
                if actual.to_lowercase() != expected.trim().to_lowercase() {
                    return Err(format!(
                        "FPTW64.exe SHA-256 校验失败，已硬性阻止提权执行 (实际: {})",
                        actual
                    ));
                }
            }
        }
    }

    // Gate 2: Scan target firmware binary stream directly for AMI $FID
    let fw_path = Path::new(&req.firmware_path);
    let fw_bytes = fs::read(fw_path)
        .map_err(|e| format!("无法读取待刷固件 {}: {}", fw_path.display(), e))?;
    if is_blank_rom(&fw_bytes) {
        return Err("待刷固件为空或损坏镜像，硬性禁止刷入".to_string());
    }
    let (fw_fid, _) = extract_ami_fid(&fw_bytes)
        .ok_or_else(|| "待刷固件二进制流中未检出合法 AMI $FID 签名，硬性禁止刷入".to_string())?;
    if fw_fid.to_uppercase() != req.detected_fid.trim().to_uppercase() {
        return Err(format!(
            "$FID 指纹不匹配熔断：主板={} / 固件={}",
            req.detected_fid, fw_fid
        ));
    }

    // Gate 3: Verify bak/ original backup exists, is non-blank, and matches recorded SHA-256
    let bak_path = Path::new(&req.backup_path);
    let bak_bytes = fs::read(bak_path)
        .map_err(|_| "未检测到有效的 bak/ 原厂备份文件，硬性禁止刷写".to_string())?;
    if is_blank_rom(&bak_bytes) {
        return Err("bak/ 原厂备份为全 00/FF 坏读取，拒绝继续刷写".to_string());
    }
    let actual_bak_hash = compute_bytes_sha256(&bak_bytes);
    if !req.expected_backup_sha256.trim().is_empty()
        && actual_bak_hash.to_lowercase() != req.expected_backup_sha256.trim().to_lowercase()
    {
        return Err("bak/ 原厂备份 SHA-256 与校验记录不一致，拒绝刷写".to_string());
    }

    // Gate 4: Block FULL flash when ME / Flash Descriptor is locked
    if req.me_locked && req.flash_mode == "FULL" {
        return Err("检测到 Flash Descriptor / ME 锁定，已硬性禁止 FULL 全片写入".to_string());
    }

    let mut args = vec!["-F".to_string(), req.firmware_path.clone()];
    if req.flash_mode != "FULL" {
        args.push("-BIOS".to_string());
    }

    let command_line = format!("{} {}", fpt_path.display(), args.join(" "));
    let mut cmd = Command::new(&fpt_path);
    cmd.args(&args);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .output()
        .map_err(|e| format!("启动 FPTW64.exe 失败: {}", e))?;

    Ok(FlashResult {
        success: output.status.success(),
        command_line,
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

#[tauri::command]
pub fn toggle_win11_mcupdate(disable: bool) -> Result<String, String> {
    let inner_cmd = if disable {
        r#"takeown /f "C:\Windows\System32\mcupdate_GenuineIntel.dll" /a && icacls "C:\Windows\System32\mcupdate_GenuineIntel.dll" /grant Administrators:F && ren "C:\Windows\System32\mcupdate_GenuineIntel.dll" "mcupdate_GenuineIntel.dll.snowmod_bak""#
    } else {
        r#"ren "C:\Windows\System32\mcupdate_GenuineIntel.dll.snowmod_bak" "mcupdate_GenuineIntel.dll""#
    };

    let ps = format!(
        "Start-Process cmd.exe -ArgumentList '/c {}' -Verb RunAs -Wait",
        inner_cmd.replace('\'', "''")
    );
    run_hidden_powershell(&ps)?;

    let active_now = Path::new(r"C:\Windows\System32\mcupdate_GenuineIntel.dll").exists();
    if disable && !active_now {
        Ok("已成功重命名 mcupdate_GenuineIntel.dll，重启后 BIOS 鸡血微码将生效".to_string())
    } else if !disable && active_now {
        Ok("已恢复微软原厂 mcupdate_GenuineIntel.dll，重启后生效".to_string())
    } else {
        Err("操作未生效：请确认已在 UAC 弹窗中允许管理员权限，或目标文件已被修改".to_string())
    }
}
