//! Tauri command layer and OS-facing helpers.
//!
//! Security boundary: every fact a gate depends on is produced here and stored in
//! `AppState.session`. Commands never accept `detected_fid`, `me_locked` or hashes from
//! the frontend anymore.

use crate::manifest::{self, Manifest};
use crate::microcode::{self, MicrocodeStatus, TurboSampleResult};
use crate::session::{
    build_gates, AppState, ArtifactView, BackupProofView, FlashOutcomeView, GateError,
    HardwareProbeResult, Session, Snapshot,
};
use chrono::Local;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use tauri::{Emitter, State};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const FPT_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeEnvStatus {
    pub cwd: String,
    pub fptw64_found: bool,
    pub fptw64_path: String,
    pub fptw64_sha256: Option<String>,
    pub bak_dir_exists: bool,
    pub data_dir: String,
    pub download_dir: String,
    pub mcupdate_dll_active: bool,
    pub mcupdate_backup_exists: bool,
    pub is_admin: bool,
    pub app_version: String,
}

pub(crate) fn data_root() -> PathBuf {
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(base).join("SnowMod");
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("SnowMod")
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

pub(crate) fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// 在线固件默认下载到 exe 同目录（便于用户直接找到文件）。
pub(crate) fn download_dir() -> PathBuf {
    exe_dir()
}

fn resolve_fptw64_path() -> PathBuf {
    resolve_app_root().join("bin").join("FPTW64.exe")
}

pub(crate) fn new_command(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    #[cfg(target_os = "windows")]
    {
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Intel FPTW64.exe resolves `fparts.txt` and companion DLLs from its current working directory.
fn new_fpt_command(fpt_path: &Path) -> Command {
    let mut c = new_command(fpt_path);
    if let Some(parent) = fpt_path.parent() {
        c.current_dir(parent);
    }
    c
}

/// Runs a child process with a hard timeout. `Command::output()` alone would wait forever.
pub(crate) fn run_with_timeout(mut cmd: Command, timeout: Duration) -> Result<Output, String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("启动子进程失败: {}", e))?;
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let out_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = out_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let err_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = err_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("子进程执行超时，已强制终止".to_string());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("等待子进程失败: {}", e)),
        }
    };

    let stdout = out_reader.join().unwrap_or_default();
    let stderr = err_reader.join().unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Same as `run_with_timeout`, but calls `on_tick` about every 250ms while the child runs.
fn run_with_timeout_observing(
    mut cmd: Command,
    timeout: Duration,
    mut on_tick: impl FnMut(Duration),
) -> Result<Output, String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("启动子进程失败: {}", e))?;
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let out_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = out_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let err_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = err_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });

    let start = Instant::now();
    let mut last_tick = Duration::ZERO;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("子进程执行超时，已强制终止".to_string());
                }
                let elapsed = start.elapsed();
                if elapsed.saturating_sub(last_tick) >= Duration::from_millis(250) {
                    last_tick = elapsed;
                    on_tick(elapsed);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("等待子进程失败: {}", e)),
        }
    };

    let stdout = out_reader.join().unwrap_or_default();
    let stderr = err_reader.join().unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn run_with_timeout_progress(
    mut cmd: Command,
    timeout: Duration,
    progress_path: &Path,
    mut on_progress: impl FnMut(u64),
) -> Result<Output, String> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("启动子进程失败: {}", e))?;
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let out_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = out_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });
    let err_reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(p) = err_pipe.as_mut() {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    });

    let start = Instant::now();
    let mut last_bytes: Option<u64> = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("子进程执行超时，已强制终止".to_string());
                }
                let bytes = fs::metadata(progress_path).map(|m| m.len()).unwrap_or(0);
                if last_bytes != Some(bytes) {
                    last_bytes = Some(bytes);
                    on_progress(bytes);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(format!("等待子进程失败: {}", e)),
        }
    };

    let stdout = out_reader.join().unwrap_or_default();
    let stderr = err_reader.join().unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn curl_error_hint(code: Option<i32>) -> &'static str {
    match code {
        Some(6) => "域名解析失败，请检查网络连接或 DNS 设置后重试。",
        Some(7) => "无法连接到下载服务器，请检查网络连接或代理设置后重试。",
        Some(22) => "服务器返回 HTTP 错误（链接可能已失效，或 GitHub 访问受限）。",
        Some(28) => "下载超时，请检查网络速度后重试。",
        Some(35) => "TLS/SSL 握手失败，请检查系统时间或网络环境。",
        Some(56) => "接收数据失败（连接中断），请重试。",
        _ => "请检查网络连接后重试。",
    }
}

fn run_hidden_powershell(script: &str) -> Result<String, String> {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    let ps = PathBuf::from(root)
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    let mut cmd = new_command(&ps);
    cmd.args([
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        script,
    ]);
    let out = run_with_timeout(cmd, Duration::from_secs(120))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn compute_bytes_sha256(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn compute_file_sha256(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|e| format!("无法读取文件 {} ({})", path.display(), e))?;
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

fn scan_token(slice: &[u8]) -> Option<String> {
    let mut token = String::new();
    let mut best = String::new();
    for &b in slice {
        if b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'-' {
            token.push(b as char);
            if token.len() >= 5 && token.len() <= 12 && token.len() > best.len() {
                best = token.clone();
            }
        } else {
            token.clear();
        }
    }
    if best.len() >= 5 {
        Some(best)
    } else {
        None
    }
}

/// Scans every `$FID` occurrence. Returns None when missing or contradictory.
pub fn extract_ami_fid(bytes: &[u8]) -> Option<(String, String)> {
    if bytes.len() < 24 {
        return None;
    }
    let mut hits: Vec<(String, usize)> = Vec::new();
    let mut i = 0usize;
    while i + 4 <= bytes.len() {
        if &bytes[i..i + 4] == b"$FID" {
            let end = (i + 36).min(bytes.len());
            if let Some(tok) = scan_token(&bytes[i + 4..end]) {
                hits.push((tok, i));
            }
        }
        i += 1;
    }
    if hits.is_empty() {
        return None;
    }
    let first = hits[0].0.clone();
    if hits.iter().any(|(s, _)| !s.eq_ignore_ascii_case(&first)) {
        return None;
    }
    Some((first, format!("0x{:08X}", hits[0].1)))
}

fn inspect_artifact(path: &str) -> Result<ArtifactView, GateError> {
    let p = Path::new(path);
    let bytes = fs::read(p).map_err(|e| {
        GateError::with_detail("artifact_unreadable", "无法读取固件文件", e.to_string())
    })?;
    let sha256 = compute_bytes_sha256(&bytes);
    let (detected_fid, fid_offset_hex) = match extract_ami_fid(&bytes) {
        Some((fid, off)) => (Some(fid), Some(off)),
        None => (None, None),
    };
    let file_name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    Ok(ArtifactView {
        path: p.display().to_string(),
        file_name,
        size_bytes: bytes.len() as u64,
        sha256,
        detected_fid,
        fid_offset_hex,
        is_blank_or_corrupt: is_blank_rom(&bytes),
    })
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
    let dll_bak = Path::new(r"C:\Windows\System32\mcupdate_GenuineIntel.dll.snowmod_bak");
    Ok(RuntimeEnvStatus {
        cwd: root.display().to_string(),
        fptw64_found: fpt_found,
        fptw64_path: fpt_path.display().to_string(),
        fptw64_sha256: fpt_sha,
        bak_dir_exists: data_root().join("bak").exists(),
        data_dir: data_root().display().to_string(),
        download_dir: download_dir().display().to_string(),
        mcupdate_dll_active: dll_path.exists(),
        mcupdate_backup_exists: dll_bak.exists(),
        is_admin: crate::startup::is_running_as_admin(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

#[tauri::command]
pub fn relaunch_as_admin(app: tauri::AppHandle) -> Result<(), GateError> {
    crate::startup::relaunch_elevated().map_err(|e| GateError::new("relaunch_failed", e))?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub fn get_snapshot(state: State<'_, AppState>) -> Snapshot {
    let s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    s.snapshot()
}

#[tauri::command]
pub fn reset_session(state: State<'_, AppState>) -> Snapshot {
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    *s = Session::new();
    s.push_event("INFO", "已重置本次会话");
    s.snapshot()
}

#[tauri::command]
pub async fn probe_hardware(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Snapshot, GateError> {
    emit_operation_progress(
        &app,
        "probe",
        "只读硬件检测",
        1,
        4,
        None,
        "1/4 读取主板、CPU 与内存信息…",
    );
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

    emit_operation_progress(
        &app,
        "probe",
        "只读硬件检测",
        2,
        4,
        None,
        "2/4 FPTW64 -I 读取 SPI 芯片信息…",
    );
    let fpt_path = resolve_fptw64_path();
    let mut raw_fpt_output = String::new();
    let mut spi_chip = "待放置 bin/FPTW64.exe 后只读检测".to_string();
    let mut me_version = "未知".to_string();
    // Never assume UNLOCKED. Unknown locks close the gate.
    let mut me_status = "UNKNOWN".to_string();
    let mut fid: Option<String> = None;
    let mut fid_offset_hex: Option<String> = None;

    if fpt_path.exists() {
        spi_chip = "FPTW64 已运行，但未解析到芯片型号（展开下方原始输出查看）".to_string();
        let mut cmd = new_fpt_command(&fpt_path);
        cmd.arg("-I");
        match run_with_timeout(cmd, FPT_TIMEOUT) {
            Ok(out) => {
                raw_fpt_output = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                )
                .trim()
                .to_string();
                for line in raw_fpt_output.lines() {
                    let trimmed = line.trim();
                    let lower = trimmed.to_lowercase();
                    if lower.contains("---") || lower.contains("flash devices found") {
                        continue;
                    }
                    if (lower.contains("id:0x") && lower.contains("size:"))
                        || lower.contains("flash device")
                        || lower.contains("w25q")
                        || lower.contains("mx25")
                        || lower.contains("gd25")
                        || lower.contains("en25")
                        || lower.contains("xm25")
                        || lower.contains("fm25")
                        || lower.contains("by25")
                        || lower.contains("s25fl")
                        || lower.contains("at25")
                        || lower.contains("p25q")
                    {
                        spi_chip = trimmed.to_string();
                    }
                    if (lower.contains("fw version") || lower.contains("me version"))
                        && !lower.contains("code versions")
                    {
                        me_version = trimmed.to_string();
                    }
                }
                let lower_all = raw_fpt_output.to_lowercase();
                if lower_all.contains("error 284") {
                    me_status = "UNKNOWN".to_string();
                    spi_chip = "需要以管理员身份运行（Error 284）".to_string();
                } else if lower_all.contains("error 280")
                    || lower_all.contains("protected range")
                    || lower_all.contains("error 26")
                {
                    me_status = "FD_LOCKED".to_string();
                } else if out.status.success()
                    && (lower_all.contains("fpt operation passed")
                        || lower_all.contains("fw version")
                        || lower_all.contains("me version")
                        || lower_all.contains("me code versions"))
                {
                    me_status = "UNLOCKED".to_string();
                }

                if !out.status.success() && !lower_all.contains("error 284") {
                    let err_line = raw_fpt_output
                        .lines()
                        .map(str::trim)
                        .find(|l| l.to_lowercase().contains("error"));
                    spi_chip = match err_line {
                        Some(msg) => format!("FPTW64 读取失败：{}", msg),
                        None => "FPTW64 读取失败（展开下方原始输出查看）".to_string(),
                    };
                }
            }
            Err(e) => {
                raw_fpt_output = format!("FPT -I 读取失败: {}", e);
                spi_chip = format!("FPTW64 启动失败：{}", e);
            }
        }

        // Read the flash (read-only) to get the real $FID. SMBIOS does not carry it.
        let probe_dir = data_root().join("probe");
        let _ = fs::create_dir_all(&probe_dir);
        let dump = probe_dir.join("fid_probe.bin");
        let _ = fs::remove_file(&dump);
        let mut c2 = new_fpt_command(&fpt_path);
        c2.arg("-D").arg(&dump).arg("-BIOS");
        emit_operation_progress(
            &app,
            "probe",
            "只读硬件检测",
            3,
            4,
            None,
            "3/4 FPTW64 -D 只读探测 $FID…",
        );
        match run_with_timeout_progress(c2, FPT_TIMEOUT, &dump, |bytes| {
            emit_operation_progress(
                &app,
                "probe",
                "只读硬件检测",
                3,
                4,
                None,
                format!(
                    "3/4 FPTW64 -D 只读探测 $FID… 已读取 {:.1} MB",
                    bytes as f64 / 1_048_576.0
                ),
            );
        }) {
            Ok(out) => {
                if out.status.success() && dump.exists() {
                    if let Ok(bytes) = fs::read(&dump) {
                        if let Some((f, off)) = extract_ami_fid(&bytes) {
                            fid = Some(f);
                            fid_offset_hex = Some(off);
                        } else {
                            raw_fpt_output.push_str("\n[FID 探测] -D 成功但未检出唯一 $FID");
                        }
                    }
                } else {
                    let s_out = String::from_utf8_lossy(&out.stdout);
                    let s_err = String::from_utf8_lossy(&out.stderr);
                    raw_fpt_output.push_str(&format!(
                        "\n[FID 探测 -D -BIOS 失败]\n{}\n{}",
                        s_out.trim(),
                        s_err.trim()
                    ));
                }
            }
            Err(e) => {
                raw_fpt_output.push_str(&format!("\n[FID 探测 -D -BIOS 执行异常] {}", e));
            }
        }
        let _ = fs::remove_file(&dump);
    }

    emit_operation_progress(
        &app,
        "probe",
        "只读硬件检测",
        4,
        4,
        Some(100),
        "4/4 汇总硬件与微码检测结果…",
    );
    let mcupdate_dll_active = Path::new(r"C:\Windows\System32\mcupdate_GenuineIntel.dll").exists();
    let probe = HardwareProbeResult {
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
        fid,
        fid_offset_hex,
        mcupdate_dll_active,
        raw_fpt_output,
        probed_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
    };

    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    s.probe = Some(probe);
    s.artifact = None;
    s.backup = None;
    s.fid_override_acknowledged = false;
    s.armed = false;
    s.flash = None;
    s.push_event(
        "SUCCESS",
        "只读硬件检测完成（新的事实已重置旧固件/备份凭证）",
    );
    Ok(s.snapshot())
}

#[tauri::command]
pub fn inspect_rom_file(path: String) -> Result<ArtifactView, GateError> {
    inspect_artifact(&path)
}

#[tauri::command]
pub fn bind_artifact(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<Snapshot, GateError> {
    emit_operation_progress(
        &app,
        "bind",
        "固件校验",
        1,
        2,
        None,
        "1/2 读取固件并计算 SHA-256…",
    );
    let view = inspect_artifact(&path)?;
    emit_operation_progress(
        &app,
        "bind",
        "固件校验",
        2,
        2,
        Some(100),
        "2/2 固件校验完成，已绑定",
    );
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    s.artifact = Some(view.clone());
    s.backup = None;
    s.fid_override_acknowledged = false;
    s.armed = false;
    s.flash = None;
    s.push_event(
        "INFO",
        format!(
            "已绑定固件 {}（SHA-256 {}）",
            view.file_name,
            &view.sha256[..view.sha256.len().min(16)]
        ),
    );
    Ok(s.snapshot())
}

#[tauri::command]
pub fn set_flash_mode(state: State<'_, AppState>, mode: String) -> Result<Snapshot, GateError> {
    let normalized = mode.to_ascii_uppercase();
    if normalized != "BIOS_ONLY" && normalized != "FULL" {
        return Err(GateError::new(
            "invalid_flash_mode",
            "刷写模式只能是 BIOS_ONLY 或 FULL",
        ));
    }
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    s.flash_mode = normalized;
    s.armed = false;
    Ok(s.snapshot())
}

#[tauri::command]
pub async fn backup_original_bios(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    generate_restore_bat: bool,
) -> Result<Snapshot, GateError> {
    let (fid, fid_prefix) = {
        let s = state.session.lock().unwrap_or_else(|e| e.into_inner());
        let probe = s
            .probe
            .as_ref()
            .ok_or_else(|| GateError::new("no_probe", "请先完成只读硬件检测"))?;
        let raw_fid = probe.fid.clone().unwrap_or_default();
        let prefix_src = if !raw_fid.is_empty() {
            raw_fid.clone()
        } else {
            probe.board_model.clone()
        };
        let safe: String = prefix_src
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        (
            if raw_fid.is_empty() {
                "UNKNOWN".to_string()
            } else {
                raw_fid
            },
            if safe.is_empty() {
                "X99".to_string()
            } else {
                safe
            },
        )
    };

    let fpt_path = resolve_fptw64_path();
    if !fpt_path.exists() {
        return Err(GateError::with_detail(
            "fpt_missing",
            "未找到刷写器 FPTW64.exe",
            fpt_path.display().to_string(),
        ));
    }
    let bak_dir = data_root().join("bak");
    fs::create_dir_all(&bak_dir)
        .map_err(|e| GateError::with_detail("backup_io", "无法创建 bak/ 目录", e.to_string()))?;
    let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
    let dump_a = bak_dir.join(format!("{}_orig_{}.bin", fid_prefix, stamp));
    let dump_b = bak_dir.join(format!("{}_orig_{}_verify.bin", fid_prefix, stamp));

    let mut ca = new_fpt_command(&fpt_path);
    ca.arg("-D").arg(&dump_a).arg("-BIOS");
    emit_operation_progress(
        &app,
        "backup",
        "原厂备份",
        1,
        4,
        None,
        "1/4 第 1 次 FPTW64 只读原厂备份…",
    );
    let out_a = run_with_timeout_progress(ca, FPT_TIMEOUT, &dump_a, |bytes| {
        emit_operation_progress(
            &app,
            "backup",
            "原厂备份",
            1,
            4,
            None,
            format!(
                "1/4 第 1 次只读原厂备份… 已读取 {:.1} MB",
                bytes as f64 / 1_048_576.0
            ),
        );
    })
    .map_err(|e| GateError::with_detail("backup_failed", "第 1 次读取原厂备份失败", e))?;
    if !out_a.status.success() || !dump_a.exists() {
        let detail = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out_a.stdout).trim(),
            String::from_utf8_lossy(&out_a.stderr).trim()
        )
        .trim()
        .to_string();
        return Err(GateError::with_detail(
            "backup_failed",
            "FPTW64 读取原厂备份失败（请确认以管理员权限运行）",
            detail,
        ));
    }
    let mut cb = new_fpt_command(&fpt_path);
    cb.arg("-D").arg(&dump_b).arg("-BIOS");
    let first_dump_bytes = fs::metadata(&dump_a).map(|m| m.len()).unwrap_or(0);
    emit_operation_progress(
        &app,
        "backup",
        "原厂备份",
        2,
        4,
        Some(0),
        "2/4 第 2 次 FPTW64 回读校验…",
    );
    let out_b = run_with_timeout_progress(cb, FPT_TIMEOUT, &dump_b, |bytes| {
        let pct = bytes
            .min(first_dump_bytes)
            .checked_mul(100)
            .and_then(|v| v.checked_div(first_dump_bytes))
            .map(|v| v as u32);
        emit_operation_progress(
            &app,
            "backup",
            "原厂备份",
            2,
            4,
            pct,
            format!(
                "2/4 第 2 次回读校验… 已读取 {:.1} MB",
                bytes as f64 / 1_048_576.0
            ),
        );
    })
    .map_err(|e| GateError::with_detail("backup_failed", "第 2 次回读校验失败", e))?;
    if !out_b.status.success() || !dump_b.exists() {
        let detail = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out_b.stdout).trim(),
            String::from_utf8_lossy(&out_b.stderr).trim()
        )
        .trim()
        .to_string();
        return Err(GateError::with_detail(
            "backup_failed",
            "第 2 次回读校验未能生成镜像文件，请重试",
            detail,
        ));
    }

    let bytes_a = fs::read(&dump_a)
        .map_err(|e| GateError::with_detail("backup_io", "读取 Dump A 失败", e.to_string()))?;
    let bytes_b = fs::read(&dump_b)
        .map_err(|e| GateError::with_detail("backup_io", "读取 Dump B 失败", e.to_string()))?;
    emit_operation_progress(
        &app,
        "backup",
        "原厂备份",
        3,
        4,
        None,
        "3/4 双向校验：比对两次回读 SHA-256…",
    );
    let hash_a = compute_bytes_sha256(&bytes_a);
    let hash_b = compute_bytes_sha256(&bytes_b);
    let hashes_match = hash_a == hash_b;
    let blank_check_passed = !is_blank_rom(&bytes_a) && bytes_a.len() >= 1_048_576;
    let _ = fs::remove_file(&dump_b);
    if !hashes_match || !blank_check_passed {
        return Err(GateError::new(
            "backup_verify_failed",
            "双向校验未通过：两次回读不一致或为全 00/FF 坏读取",
        ));
    }

    emit_operation_progress(
        &app,
        "backup",
        "原厂备份",
        4,
        4,
        None,
        "4/4 生成回滚脚本与备份凭证…",
    );
    let mut restore_bat_path: Option<String> = None;
    if generate_restore_bat {
        let fpt_dir_str = fpt_path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| ".".to_string());
        let bat_file = bak_dir.join(format!("restore_{}_orig.bat", fid_prefix));
        let bat_content = format!(
            "@echo off\r\nchcp 65001 >nul\r\necho SnowMod X99 原厂 BIOS 紧急回滚脚本\r\necho 备份文件: {}\r\necho SHA-256:  {}\r\npause\r\npushd \"{}\"\r\nFPTW64.exe -F \"{}\" -BIOS\r\npopd\r\npause\r\n",
            dump_a.display(), hash_a, fpt_dir_str, dump_a.display()
        );
        if fs::write(&bat_file, bat_content).is_ok() {
            restore_bat_path = Some(bat_file.display().to_string());
        }
    }

    let proof = serde_json::json!({ "schema": 1, "fid": fid, "sha256": hash_a, "sizeBytes": bytes_a.len(), "path": dump_a.display().to_string(), "timestamp": stamp });
    let _ = fs::write(
        bak_dir.join(format!("{}_orig_proof.json", fid_prefix)),
        proof.to_string(),
    );

    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    s.backup = Some(BackupProofView {
        path: dump_a.display().to_string(),
        sha256: hash_a,
        size_bytes: bytes_a.len() as u64,
        timestamp: Local::now().format("%H:%M:%S").to_string(),
        restore_bat_path,
    });
    s.armed = false;
    s.flash = None;
    s.push_event("SUCCESS", "原厂备份双向校验通过，已写入备份凭证 proof.json");
    emit_operation_progress(
        &app,
        "backup",
        "原厂备份",
        4,
        4,
        Some(100),
        "原厂备份与双向校验完成",
    );
    Ok(s.snapshot())
}

#[tauri::command]
pub fn set_fid_override(
    state: State<'_, AppState>,
    acknowledged: bool,
) -> Result<Snapshot, GateError> {
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    s.fid_override_acknowledged = acknowledged;
    s.armed = false;
    s.push_event(
        "INFO",
        if acknowledged {
            "用户已确认跨 $FID 版本刷写（已核对 PCB 丝印）"
        } else {
            "已取消跨 $FID 版本刷写确认"
        },
    );
    Ok(s.snapshot())
}

#[tauri::command]
pub fn arm_flash(
    state: State<'_, AppState>,
    typed_fid: String,
    power_confirmed: bool,
) -> Result<Snapshot, GateError> {
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let gates = build_gates(&s);
    if let Some(bad) = gates.iter().find(|g| !g.ok) {
        return Err(GateError::with_detail(
            "gate_blocked",
            format!("护栏未通过：{}", bad.label),
            bad.detail.clone(),
        ));
    }
    let expected = crate::session::expected_unlock_token(&s)
        .ok_or_else(|| GateError::new("gate_blocked", "尚未通过 $FID 核验护栏"))?;
    if !typed_fid.trim().eq_ignore_ascii_case(&expected) {
        return Err(GateError::with_detail(
            "fid_typed_mismatch",
            "输入的确认码不一致",
            format!("请输入 {}", expected),
        ));
    }
    if !power_confirmed {
        return Err(GateError::new(
            "power_not_confirmed",
            "请确认供电稳定并已退出监控软件",
        ));
    }
    s.armed = true;
    s.push_event(
        "INFO",
        format!("用户已输入确认码 {}，刷写已解锁（armed）", expected),
    );
    Ok(s.snapshot())
}

#[tauri::command]
pub async fn execute_guarded_flash(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Snapshot, GateError> {
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    if !s.armed {
        return Err(GateError::new(
            "not_armed",
            "刷写尚未解锁：请先通过全部护栏并输入 $FID 确认",
        ));
    }
    let gates = build_gates(&s);
    if let Some(bad) = gates.iter().find(|g| !g.ok) {
        s.armed = false;
        return Err(GateError::with_detail(
            "gate_blocked",
            format!("护栏未通过：{}", bad.label),
            bad.detail.clone(),
        ));
    }
    let artifact = s
        .artifact
        .clone()
        .ok_or_else(|| GateError::new("no_artifact", "未选择固件"))?;
    let backup = s
        .backup
        .clone()
        .ok_or_else(|| GateError::new("no_backup", "未完成原厂备份"))?;
    let fpt_path = resolve_fptw64_path();
    if !fpt_path.exists() {
        return Err(GateError::with_detail(
            "fpt_missing",
            "未找到刷写器 FPTW64.exe",
            fpt_path.display().to_string(),
        ));
    }

    // Re-hash immediately before execution: detects TOCTOU / file changed after binding.
    emit_operation_progress(
        &app,
        "flash",
        "安全刷写",
        1,
        5,
        None,
        "1/5 写入前复验固件与备份 SHA-256…",
    );
    let fw_bytes = fs::read(&artifact.path).map_err(|e| {
        GateError::with_detail("artifact_unreadable", "无法读取待刷固件", e.to_string())
    })?;
    if compute_bytes_sha256(&fw_bytes) != artifact.sha256 {
        s.armed = false;
        return Err(GateError::new(
            "artifact_changed",
            "固件文件在绑定后已变更，SHA-256 不一致，已拒绝刷写",
        ));
    }
    let bak_bytes = fs::read(&backup.path).map_err(|e| {
        GateError::with_detail("backup_unreadable", "无法读取原厂备份", e.to_string())
    })?;
    if compute_bytes_sha256(&bak_bytes) != backup.sha256 {
        s.armed = false;
        return Err(GateError::new(
            "backup_changed",
            "原厂备份文件已被改动，SHA-256 不一致，已拒绝刷写",
        ));
    }

    let mut cmd = new_fpt_command(&fpt_path);
    cmd.arg("-F").arg(&artifact.path);
    let mut command_line = format!("{} -F \"{}\"", fpt_path.display(), artifact.path);
    if s.flash_mode != "FULL" {
        cmd.arg("-BIOS");
        command_line.push_str(" -BIOS");
    }
    emit_operation_progress(
        &app,
        "flash",
        "安全刷写",
        2,
        5,
        None,
        "2/5 FPTW64 正在写入 SPI Flash（切勿断电）…",
    );
    let mut last_sec = u64::MAX;
    let out = match run_with_timeout_observing(cmd, FPT_TIMEOUT, |elapsed| {
        let sec = elapsed.as_secs();
        if sec != last_sec {
            last_sec = sec;
            emit_operation_progress(
                &app,
                "flash",
                "安全刷写",
                2,
                5,
                None,
                format!("2/5 FPTW64 正在写入 SPI Flash… 已用时 {} 秒", sec),
            );
        }
    }) {
        Ok(o) => o,
        Err(e) => {
            return Err(GateError::with_detail(
                "flash_exec_failed",
                "启动或等待 FPTW64 失败",
                e,
            ))
        }
    };
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    let success = out.status.success();
    let mut verified = false;
    if success {
        emit_operation_progress(
            &app,
            "flash",
            "安全刷写",
            3,
            5,
            None,
            "3/5 写入结束，FPTW64 回读校验…",
        );
    }
    if success {
        let verify_dir = data_root().join("verify");
        let _ = fs::create_dir_all(&verify_dir);
        let vpath = verify_dir.join(format!(
            "verify_{}.bin",
            Local::now().format("%Y%m%d_%H%M%S")
        ));
        let mut vc = new_fpt_command(&fpt_path);
        vc.arg("-D").arg(&vpath);
        if s.flash_mode != "FULL" {
            vc.arg("-BIOS");
        }
        let total = artifact.size_bytes.max(1);
        if let Ok(vout) = run_with_timeout_progress(vc, FPT_TIMEOUT, &vpath, |bytes| {
            let pct = ((bytes.min(total) * 100) / total) as u32;
            emit_operation_progress(
                &app,
                "flash",
                "安全刷写",
                3,
                5,
                Some(pct),
                format!("3/5 回读校验… 已读取 {:.1} MB", bytes as f64 / 1_048_576.0),
            );
        }) {
            if vout.status.success() {
                if let Ok(vbytes) = fs::read(&vpath) {
                    verified = compute_bytes_sha256(&vbytes) == artifact.sha256;
                }
            }
        }
        let _ = fs::remove_file(&vpath);
        emit_operation_progress(
            &app,
            "flash",
            "安全刷写",
            4,
            5,
            None,
            "4/5 比对回读 SHA-256…",
        );
    }
    s.flash = Some(FlashOutcomeView {
        success,
        verified,
        command_line,
        stdout,
        stderr,
        timestamp: Local::now().format("%H:%M:%S").to_string(),
    });
    s.armed = false;
    s.push_event(
        if success && verified {
            "SUCCESS"
        } else {
            "BLOCK"
        },
        "刷写流程结束：检查回读校验结果",
    );
    emit_operation_progress(
        &app,
        "flash",
        "安全刷写",
        5,
        5,
        Some(100),
        "5/5 刷写流程结束，结果已记录",
    );
    Ok(s.snapshot())
}

#[tauri::command]
pub fn get_microcode_status() -> MicrocodeStatus {
    microcode::inspect_microcode_status(false)
}

#[tauri::command]
pub async fn set_microcode_bypass(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    action: String,
) -> Result<MicrocodeStatus, GateError> {
    let act = action.trim().to_ascii_lowercase();
    emit_operation_progress(
        &app,
        "microcode",
        "微码旁路",
        1,
        2,
        None,
        "1/2 正在执行微码旁路操作…",
    );
    let status =
        tauri::async_runtime::spawn_blocking(move || microcode::apply_microcode_action(&act))
            .await
            .map_err(|e| {
                GateError::with_detail("mcupdate_failed", "执行微码旁路操作失败", e.to_string())
            })?
            .map_err(|e| GateError::new("mcupdate_failed", e))?;
    emit_operation_progress(
        &app,
        "microcode",
        "微码旁路",
        2,
        2,
        Some(100),
        "2/2 微码旁路操作完成",
    );
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    s.push_event(
        if status.verdict_level == "error" {
            "BLOCK"
        } else {
            "SUCCESS"
        },
        format!("微码旁路操作完成：{}", status.verdict_title),
    );
    Ok(status)
}

#[tauri::command]
pub async fn sample_all_core_turbo(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<TurboSampleResult, GateError> {
    emit_operation_progress(
        &app,
        "turbo",
        "全核睿频实测",
        1,
        2,
        None,
        "1/2 正在执行 2 秒全核满载测频…",
    );
    let res = tauri::async_runtime::spawn_blocking(microcode::sample_all_core_turbo)
        .await
        .map_err(|e| {
            GateError::with_detail("turbo_sample_failed", "全核睿频实测失败", e.to_string())
        })?
        .map_err(|e| GateError::new("turbo_sample_failed", e))?;
    emit_operation_progress(
        &app,
        "turbo",
        "全核睿频实测",
        2,
        2,
        Some(100),
        "2/2 全核睿频实测完成",
    );
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    s.push_event("INFO", format!("全核睿频实测：{}", res.summary));
    Ok(res)
}

#[tauri::command]
pub fn toggle_win11_mcupdate(disable: bool) -> Result<String, String> {
    let st = microcode::apply_microcode_action(if disable { "enable" } else { "restore" })?;
    Ok(st.verdict_title)
}
pub(crate) fn curl_path() -> PathBuf {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    PathBuf::from(root).join("System32").join("curl.exe")
}

#[tauri::command]
pub fn get_manifest() -> Manifest {
    manifest::load()
}

/// Fetch and validate a manifest from an allow-listed github.com URL, then atomically replace the cache.
#[tauri::command]
pub async fn refresh_manifest(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    url: String,
    mirror_id: Option<String>,
) -> Result<Manifest, GateError> {
    let allowed = url.starts_with("https://raw.githubusercontent.com/snow930/SnowMod-X99BIOS/")
        || url.starts_with("https://github.com/snow930/SnowMod-X99BIOS/");
    if !allowed {
        return Err(GateError::new(
            "manifest_url_rejected",
            "只允许从 snow930/SnowMod-X99BIOS 的 GitHub 地址拉取清单",
        ));
    }
    let mirror = crate::github_mirror::resolve(mirror_id.as_deref(), &url)?;
    let target_url = crate::github_mirror::build_url(mirror, &url);
    emit_operation_progress(
        &app,
        "manifest",
        "刷新在线清单",
        1,
        3,
        None,
        format!("1/3 正在通过 {} 下载在线清单…", mirror.name),
    );
    let tmp = data_root().join("manifest.download.json");
    if let Some(p) = tmp.parent() {
        fs::create_dir_all(p).map_err(|e| {
            GateError::with_detail("manifest_io", "创建缓存目录失败", e.to_string())
        })?;
    }
    let mut cmd = new_command(&curl_path());
    cmd.args(["-fsSL", "--max-time", "120", "-o"])
        .arg(&tmp)
        .arg(&target_url);
    let out = run_with_timeout(cmd, Duration::from_secs(150))
        .map_err(|e| GateError::with_detail("manifest_download_failed", "下载 manifest 失败", e))?;
    if !out.status.success() {
        return Err(GateError::with_detail(
            "manifest_download_failed",
            format!("下载 manifest 失败：{}", curl_error_hint(out.status.code())),
            String::from_utf8_lossy(&out.stderr).to_string(),
        ));
    }
    let text = fs::read_to_string(&tmp)
        .map_err(|e| GateError::with_detail("manifest_io", "读取 manifest 失败", e.to_string()))?;
    emit_operation_progress(
        &app,
        "manifest",
        "刷新在线清单",
        2,
        3,
        None,
        "2/3 正在校验在线清单…",
    );
    let m = manifest::save(&text)
        .map_err(|e| GateError::with_detail("manifest_invalid", "manifest 校验失败", e))?;
    let _ = fs::remove_file(&tmp);
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    s.push_event(
        "SUCCESS",
        format!(
            "在线清单已刷新：{} 个板型（线路：{}）",
            m.board_count, mirror.name
        ),
    );
    emit_operation_progress(
        &app,
        "manifest",
        "刷新在线清单",
        3,
        3,
        Some(100),
        format!("3/3 在线清单已刷新：{} 个板型", m.board_count),
    );
    Ok(m)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantDownloadProgress {
    pub board_id: String,
    pub variant_name: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub phase: String,
    pub message: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationProgress {
    pub task: String,
    pub label: String,
    pub step: u32,
    pub total_steps: u32,
    pub percent: Option<u32>,
    pub message: String,
}

/// 所有耗时操作共用的实时进度事件：前端统一渲染成「阶段 + 文案 + 可选百分比」进度条。
pub(crate) fn emit_operation_progress(
    app: &tauri::AppHandle,
    task: &str,
    label: &str,
    step: u32,
    total_steps: u32,
    percent: Option<u32>,
    message: impl Into<String>,
) {
    let _ = app.emit(
        "operation-progress",
        OperationProgress {
            task: task.to_string(),
            label: label.to_string(),
            step,
            total_steps,
            percent,
            message: message.into(),
        },
    );
}

fn emit_variant_progress(
    app: &tauri::AppHandle,
    board_id: &str,
    variant_name: &str,
    downloaded_bytes: u64,
    total_bytes: u64,
    phase: &str,
    message: impl Into<String>,
) {
    let _ = app.emit(
        "variant-download-progress",
        VariantDownloadProgress {
            board_id: board_id.to_string(),
            variant_name: variant_name.to_string(),
            downloaded_bytes,
            total_bytes,
            phase: phase.to_string(),
            message: message.into(),
        },
    );
}

/// Download a manifest variant into the content-addressed cache, verify sha256, bind as artifact.
#[tauri::command]
pub async fn download_manifest_variant(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    board_id: String,
    variant_name: String,
    mirror_id: Option<String>,
) -> Result<Snapshot, GateError> {
    let m = manifest::load();
    let board = m
        .boards
        .iter()
        .find(|b| b.id == board_id)
        .cloned()
        .ok_or_else(|| GateError::new("manifest_board_missing", "清单中找不到该板型"))?;
    let variant = board
        .variants
        .iter()
        .find(|v| v.name == variant_name)
        .cloned()
        .ok_or_else(|| GateError::new("manifest_variant_missing", "清单中找不到该固件"))?;
    if !variant
        .url
        .starts_with("https://github.com/snow930/SnowMod-X99BIOS/releases/download/")
    {
        return Err(GateError::new(
            "manifest_url_rejected",
            "固件下载地址不在 GitHub Release 白名单内",
        ));
    }
    if variant.sha256.len() != 64 || !variant.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(GateError::new(
            "manifest_sha_invalid",
            "manifest 的 sha256 格式不合法",
        ));
    }

    let total = variant.size;
    let download_dir = download_dir();
    fs::create_dir_all(&download_dir)
        .map_err(|e| GateError::with_detail("cache_io", "创建下载目录失败", e.to_string()))?;
    let dest = download_dir.join(&variant.name);
    let mut usable = false;
    if dest.exists() {
        if let Ok(bytes) = fs::read(&dest) {
            usable = compute_bytes_sha256(&bytes).eq_ignore_ascii_case(&variant.sha256)
                && bytes.len() as u64 == variant.size;
        }
    }
    if usable {
        emit_variant_progress(
            &app,
            &board_id,
            &variant_name,
            total,
            total,
            "verifying",
            "命中本地缓存，正在校验已有文件…",
        );
    } else {
        let mirror = crate::github_mirror::resolve(mirror_id.as_deref(), &variant.url)?;
        let mirror_url = crate::github_mirror::build_url(mirror, &variant.url);
        let part = download_dir.join(format!("{}.part", variant.name));
        emit_variant_progress(
            &app,
            &board_id,
            &variant_name,
            0,
            total,
            "starting",
            format!("开始下载…（线路：{}）", mirror.name),
        );
        let mut cmd = new_command(&curl_path());
        cmd.args(["-fsSL", "--max-time", "600", "-o"])
            .arg(&part)
            .arg(&mirror_url);
        let out = match run_with_timeout_progress(cmd, Duration::from_secs(660), &part, |bytes| {
            let downloaded = bytes.min(total);
            let pct = downloaded
                .saturating_mul(100)
                .checked_div(total)
                .unwrap_or(0);
            emit_variant_progress(
                &app,
                &board_id,
                &variant_name,
                downloaded,
                total,
                "downloading",
                format!("正在下载 {} / {}（{}%）", downloaded, total, pct),
            );
        }) {
            Ok(o) => o,
            Err(e) => {
                let _ = fs::remove_file(&part);
                emit_variant_progress(
                    &app,
                    &board_id,
                    &variant_name,
                    0,
                    total,
                    "error",
                    format!("下载失败：{}", e),
                );
                return Err(GateError::with_detail(
                    "variant_download_failed",
                    "下载固件失败",
                    e,
                ));
            }
        };
        if !out.status.success() {
            let _ = fs::remove_file(&part);
            let hint = curl_error_hint(out.status.code());
            let stderr = String::from_utf8_lossy(&out.stderr).to_string();
            let detail = if stderr.trim().is_empty() {
                format!("curl 退出码 {:?}", out.status.code())
            } else {
                format!("curl 退出码 {:?} · {}", out.status.code(), stderr.trim())
            };
            let msg = format!("下载固件失败：{}", hint);
            emit_variant_progress(
                &app,
                &board_id,
                &variant_name,
                0,
                total,
                "error",
                msg.clone(),
            );
            return Err(GateError::with_detail(
                "variant_download_failed",
                msg,
                detail,
            ));
        }
        emit_variant_progress(
            &app,
            &board_id,
            &variant_name,
            total,
            total,
            "verifying",
            "下载完成，正在校验 SHA-256…",
        );
        let bytes = fs::read(&part).map_err(|e| {
            emit_variant_progress(
                &app,
                &board_id,
                &variant_name,
                0,
                total,
                "error",
                format!("下载失败：读取下载文件失败（{}）", e),
            );
            GateError::with_detail("cache_io", "读取下载文件失败", e.to_string())
        })?;
        if compute_bytes_sha256(&bytes) != variant.sha256 {
            let _ = fs::remove_file(&part);
            emit_variant_progress(
                &app,
                &board_id,
                &variant_name,
                0,
                total,
                "error",
                "下载失败：固件 SHA-256 与 manifest 不一致，已丢弃",
            );
            return Err(GateError::new(
                "variant_sha_mismatch",
                "下载的固件 SHA-256 与 manifest 不一致，已丢弃",
            ));
        }
        if bytes.len() as u64 != variant.size {
            let _ = fs::remove_file(&part);
            emit_variant_progress(
                &app,
                &board_id,
                &variant_name,
                0,
                total,
                "error",
                "下载失败：固件大小与 manifest 不一致，已丢弃",
            );
            return Err(GateError::new(
                "variant_size_mismatch",
                "下载的固件大小与 manifest 不一致，已丢弃",
            ));
        }
        if dest.exists() {
            let _ = fs::remove_file(&dest);
        }
        fs::rename(&part, &dest)
            .map_err(|e| GateError::with_detail("cache_io", "保存下载文件失败", e.to_string()))?;
    }

    let view = inspect_artifact(&dest.to_string_lossy())?;
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    s.artifact = Some(view.clone());
    s.backup = None;
    s.fid_override_acknowledged = false;
    s.armed = false;
    s.flash = None;
    s.push_event(
        "INFO",
        format!(
            "已从在线清单下载并校验 {}（sha256 {}）",
            view.file_name,
            &view.sha256[..16]
        ),
    );
    let snap = s.snapshot();
    drop(s);
    emit_variant_progress(
        &app,
        &board_id,
        &variant_name,
        total,
        total,
        "done",
        format!("下载完成，已通过 SHA-256 校验并绑定：{}", view.file_name),
    );
    Ok(snap)
}

#[tauri::command]
pub fn open_download_directory() -> Result<String, GateError> {
    let dir = download_dir();
    if !dir.exists() {
        return Err(GateError::new("download_dir_missing", "下载目录不存在"));
    }
    let mut cmd = Command::new("explorer.exe");
    cmd.arg(&dir);
    cmd.spawn().map_err(|e| {
        GateError::with_detail("open_directory_failed", "无法打开下载目录", e.to_string())
    })?;
    Ok(dir.display().to_string())
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), GateError> {
    let allowed = url == "https://github.com/snow930/SnowMod-X99-Safe-Flasher/releases/latest"
        || url.starts_with("https://github.com/snow930/SnowMod-X99-Safe-Flasher/releases/");
    if !allowed {
        return Err(GateError::new(
            "url_rejected",
            "仅允许打开本项目的 GitHub Release 页面",
        ));
    }
    Command::new("cmd")
        .arg("/C")
        .arg("start")
        .arg("")
        .arg(&url)
        .spawn()
        .map_err(|e| GateError::with_detail("open_url_failed", "无法打开浏览器", e.to_string()))?;
    Ok(())
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct OpenFileNameW {
    l_struct_size: u32,
    hwnd_owner: *mut core::ffi::c_void,
    h_instance: *mut core::ffi::c_void,
    lpstr_filter: *const u16,
    lpstr_custom_filter: *mut u16,
    n_max_cust_filter: u32,
    n_filter_index: u32,
    lpstr_file: *mut u16,
    n_max_file: u32,
    lpstr_file_title: *mut u16,
    n_max_file_title: u32,
    lpstr_initial_dir: *const u16,
    lpstr_title: *const u16,
    flags: u32,
    n_file_offset: u16,
    n_file_extension: u16,
    lpstr_def_ext: *const u16,
    l_cust_data: isize,
    lpfn_hook: *const core::ffi::c_void,
    lp_template_name: *const u16,
    pv_reserved: *mut core::ffi::c_void,
    dw_reserved: u32,
    flags_ex: u32,
}

#[cfg(target_os = "windows")]
fn open_firmware_file_dialog(hwnd_owner: isize) -> Result<Option<String>, String> {
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(pv_reserved: *mut core::ffi::c_void, dw_co_init: u32) -> i32;
        fn CoUninitialize();
    }
    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
        fn CommDlgExtendedError() -> u32;
    }

    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_EXPLORER: u32 = 0x0008_0000;

    let filter: Vec<u16> =
        "BIOS 固件 (*.bin;*.rom;*.cap;*.fd)\0*.bin;*.rom;*.cap;*.fd\0所有文件 (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
    let title: Vec<u16> = "请选择本地 BIOS 固件文件\0".encode_utf16().collect();
    let mut file_buf: Vec<u16> = vec![0u16; 32768];

    unsafe {
        let hr = CoInitializeEx(
            std::ptr::null_mut(),
            COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
        );
        let should_uninit = hr == 0 || hr == 1;

        let mut ofn = OpenFileNameW {
            l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: hwnd_owner as *mut core::ffi::c_void,
            h_instance: std::ptr::null_mut(),
            lpstr_filter: filter.as_ptr(),
            lpstr_custom_filter: std::ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buf.as_mut_ptr(),
            n_max_file: file_buf.len() as u32,
            lpstr_file_title: std::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: std::ptr::null(),
            lpstr_title: title.as_ptr(),
            flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: std::ptr::null(),
            l_cust_data: 0,
            lpfn_hook: std::ptr::null(),
            lp_template_name: std::ptr::null(),
            pv_reserved: std::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };

        let ok = GetOpenFileNameW(&mut ofn);
        let result = if ok != 0 {
            let end = file_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(file_buf.len());
            let selected = String::from_utf16_lossy(&file_buf[..end]);
            if selected.is_empty() {
                Ok(None)
            } else {
                Ok(Some(selected))
            }
        } else {
            let err = CommDlgExtendedError();
            if err == 0 {
                Ok(None)
            } else {
                Err(format!("CommDlgExtendedError=0x{:04X}", err))
            }
        };

        if should_uninit {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(target_os = "windows"))]
fn open_firmware_file_dialog(_hwnd_owner: isize) -> Result<Option<String>, String> {
    Err("仅支持在 Windows 上弹出原生文件选择框".to_string())
}

#[tauri::command]
pub async fn pick_firmware_file(window: tauri::WebviewWindow) -> Result<Option<String>, GateError> {
    #[cfg(target_os = "windows")]
    let hwnd_owner = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    #[cfg(not(target_os = "windows"))]
    let hwnd_owner = {
        let _ = window;
        0isize
    };

    tauri::async_runtime::spawn_blocking(move || open_firmware_file_dialog(hwnd_owner))
        .await
        .map_err(|e| {
            GateError::with_detail(
                "file_dialog_failed",
                "打开本地文件选择框失败",
                e.to_string(),
            )
        })?
        .map_err(|e| GateError::with_detail("file_dialog_failed", "打开本地文件选择框失败", e))
}

#[cfg(all(test, target_os = "windows", target_pointer_width = "64"))]
mod tests {
    use super::OpenFileNameW;

    #[test]
    fn open_file_name_w_win64_size_matches_sdk() {
        assert_eq!(std::mem::size_of::<OpenFileNameW>(), 152);
    }
}
