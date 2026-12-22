//! Tauri command layer and OS-facing helpers.
//!
//! Security boundary: every fact a gate depends on is produced here and stored in
//! `AppState.session`. Commands never accept `detected_fid`, `me_locked` or hashes from
//! the frontend anymore.

use crate::bios_inspect::inspect_rom_detail_impl;
use crate::gpu_preset::{self, GpuInfo};
use crate::manifest::{self, Manifest};
use crate::microcode::{self, MicrocodeStatus, TurboSampleResult};
use crate::session::{
    build_gates, AppState, ArtifactView, BackupProofView, FlashOutcomeView, GateError,
    HardwareProbeResult, Session, Snapshot,
};
use crate::system_guard::{self, GuardActionResult, SystemGuardStatus};
use crate::win_dialog::{hwnd_of_window, pick_file_dialog};
use chrono::Local;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{Emitter, State};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const FPT_TIMEOUT: Duration = Duration::from_secs(180);
const OFFICIAL_FPTW64_SHA256: &str =
    "b7e942e903f5f6bba84c3e9294edc8cc097c1173ca249a41a4cca1ab9e15a697";

struct FlashFlagGuard<'a>(&'a AtomicBool);

impl Drop for FlashFlagGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeEnvStatus {
    pub cwd: String,
    pub fptw64_found: bool,
    pub fptw64_path: String,
    pub fptw64_sha256: Option<String>,
    pub fptw64_trusted: bool,
    pub bak_dir_exists: bool,
    pub data_dir: String,
    pub download_dir: String,
    pub mcupdate_dll_active: bool,
    pub mcupdate_backup_exists: bool,
    pub is_admin: bool,
    pub app_version: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LatestReleaseInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub download_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackupProofFile {
    schema: u32,
    fid: String,
    sha256: String,
    size_bytes: u64,
    path: String,
    timestamp: String,
    #[serde(default = "default_scope_bios_only")]
    scope: String,
    #[serde(default)]
    restore_bat_path: Option<String>,
}

fn default_scope_bios_only() -> String {
    "BIOS_ONLY".to_string()
}

/// 所有生成目录（bak / logs / probe / verify / manifest 缓存等）优先放在 exe 同目录，
/// 方便用户直接查看和操作；只有 exe 所在目录不可写（如 Program Files）时才回退到
/// `%LOCALAPPDATA%\SnowMod`。
pub(crate) fn data_root() -> PathBuf {
    let exe = exe_dir();
    if is_dir_writable(&exe) {
        return exe;
    }
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(base).join("SnowMod");
    }
    exe
}

pub(crate) fn append_session_log(level: &str, message: &str) {
    let dir = data_root().join("logs");
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let path = dir.join(format!("session_{}.jsonl", Local::now().format("%Y%m%d")));
    let line = serde_json::json!({
        "ts": Local::now().to_rfc3339(),
        "level": level,
        "message": message,
    });
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{}", line);
    }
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

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".snowmod_wtest_{}.tmp", std::process::id()));
    match OpenOptions::new().create_new(true).write(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 优先下载到 exe 同目录（便携包最直观）；若无写权限（如 Program Files），自动回退到 `%LOCALAPPDATA%\SnowMod\downloads`。
pub(crate) fn download_dir() -> PathBuf {
    let exe = exe_dir();
    if is_dir_writable(&exe) {
        exe
    } else {
        data_root().join("downloads")
    }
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

/// FPTW64 9.x 对单个参数有 128 字符上限：超过就会打印帮助并报
/// `Error 200: Invalid parameter value specified by user`。
/// 传给 FPTW64 的文件路径因此一律用相对其工作目录（bin\\）的短相对路径。
fn fpt_short_arg_path(fpt_path: &Path, target: &Path) -> String {
    let base = fpt_path.parent().unwrap_or_else(|| Path::new("."));
    if let Some(rel) = relative_path_from(base, target) {
        let s = rel.to_string_lossy().into_owned();
        if s.chars().count() <= 120 {
            return s;
        }
    }
    target.to_string_lossy().into_owned()
}

fn relative_path_from(from_dir: &Path, to: &Path) -> Option<PathBuf> {
    let from: Vec<_> = from_dir.components().collect();
    let to: Vec<_> = to.components().collect();
    if from.is_empty() || to.is_empty() {
        return None;
    }
    let mut same = 0usize;
    while same < from.len()
        && same < to.len()
        && from[same]
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&to[same].as_os_str().to_string_lossy())
    {
        same += 1;
    }
    if same == 0 {
        return None;
    }
    let mut rel = PathBuf::new();
    for _ in same..from.len() {
        rel.push("..");
    }
    for c in &to[same..] {
        rel.push(c.as_os_str());
    }
    Some(rel)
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

fn detect_ifd(bytes: &[u8]) -> bool {
    bytes.len() >= 0x14 && bytes[0x10..0x14] == [0x5A, 0xA5, 0xF0, 0x0F]
}

fn classify_image_kind(bytes: &[u8], has_ifd: bool) -> String {
    if has_ifd || bytes.len() == 16 * 1024 * 1024 || bytes.len() > 8 * 1024 * 1024 {
        "16MB_FULL".to_string()
    } else if bytes.len() == 8 * 1024 * 1024 {
        "8MB_BIOS_ONLY".to_string()
    } else {
        "OTHER".to_string()
    }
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
    let has_ifd = detect_ifd(&bytes);
    let image_kind = classify_image_kind(&bytes, has_ifd);
    Ok(ArtifactView {
        path: p.display().to_string(),
        file_name,
        size_bytes: bytes.len() as u64,
        sha256,
        detected_fid,
        fid_offset_hex,
        is_blank_or_corrupt: is_blank_rom(&bytes),
        image_kind,
        has_ifd,
        manifest_board_id: None,
        manifest_sockets: None,
        manifest_expected_memory: None,
        shared_fid_siblings: Vec::new(),
    })
}

fn parse_spi_line(trimmed: &str) -> Option<(Option<u64>, String)> {
    let lower = trimmed.to_lowercase();
    let is_spi = (lower.contains("id:0x") && lower.contains("size:"))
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
        || lower.contains("p25q");
    if !is_spi {
        return None;
    }

    let model = trimmed
        .split_whitespace()
        .next()
        .unwrap_or(trimmed)
        .to_string();
    let id_part = trimmed
        .split("ID:")
        .nth(1)
        .and_then(|s| s.split_whitespace().next())
        .map(|s| s.trim().to_string());
    let size_kb = lower.split("size:").nth(1).and_then(|s| {
        let digits: String = s
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse::<u64>().ok()
    });
    let size_bytes = size_kb.map(|kb| kb * 1024);
    let display = match (size_kb, id_part) {
        (Some(kb), Some(id)) if kb >= 1024 => {
            format!("{} · {} MB ({})", model, kb / 1024, id)
        }
        (Some(kb), None) if kb >= 1024 => format!("{} · {} MB", model, kb / 1024),
        (_, Some(id)) => format!("{} ({})", model, id),
        _ => trimmed.to_string(),
    };
    Some((size_bytes, display))
}

fn extract_after_colon_or_space(line: &str) -> Option<String> {
    if let Some(idx) = line.find(':') {
        let val = line[idx + 1..].trim();
        if !val.is_empty() {
            return Some(val.to_string());
        }
    }
    None
}

fn parse_fpt_info_output(
    raw: &str,
) -> (Option<String>, Option<u64>, Option<String>, Option<String>) {
    let mut spi_raw: Option<String> = None;
    let mut spi_size: Option<u64> = None;
    let mut spi_display: Option<String> = None;
    let mut me_version: Option<String> = None;
    let mut in_me_block = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let lower = trimmed.to_lowercase();
        if lower.contains("---") || lower.contains("flash devices found") {
            continue;
        }

        if let Some((sz, disp)) = parse_spi_line(trimmed) {
            spi_raw = Some(trimmed.to_string());
            if sz.is_some() {
                spi_size = sz;
            }
            spi_display = Some(disp);
        }

        if lower.contains("me code versions")
            || lower.contains("sps code versions")
            || lower.contains("intel(r) me")
        {
            in_me_block = true;
            continue;
        }
        if lower.starts_with("flash") || lower.starts_with("spi") || lower.contains("fpt operation")
        {
            in_me_block = false;
        }

        let is_bios_ver_line = lower.starts_with("bios version") || lower.contains("bios version:");
        if !is_bios_ver_line
            && (lower.contains("fw version")
                || lower.contains("me version")
                || lower.contains("sps version")
                || lower.contains("me firmware version")
                || (in_me_block && (lower.contains("version") || lower.contains("build"))))
        {
            let cleaned =
                extract_after_colon_or_space(trimmed).unwrap_or_else(|| trimmed.to_string());
            if me_version.is_none() || lower.contains("fw version") || lower.contains("me version")
            {
                me_version = Some(cleaned);
            }
        }
    }

    (spi_raw, spi_size, spi_display, me_version)
}

fn ensure_not_flashing(state: &State<'_, AppState>) -> Result<(), GateError> {
    if state.is_flashing.load(Ordering::SeqCst) {
        return Err(GateError::new(
            "flash_in_progress",
            "正在写入 SPI Flash，请等待刷写与回读校验完成后再操作",
        ));
    }
    Ok(())
}

fn try_reuse_backup(
    fid: &str,
    required_scope: &str,
    expected_full_bytes: Option<u64>,
) -> Option<BackupProofView> {
    let bak_dir = data_root().join("bak");
    let entries = fs::read_dir(&bak_dir).ok()?;
    let mut best: Option<(std::time::SystemTime, BackupProofFile)> = None;
    for entry in entries.flatten() {
        let p = entry.path();
        let Some(fname) = p.file_name() else {
            continue;
        };
        let name = fname.to_string_lossy();
        if !name.ends_with("_orig_proof.json") && !name.ends_with("_full_proof.json") {
            continue;
        }
        let Ok(text) = fs::read_to_string(&p) else {
            continue;
        };
        let Ok(proof) = serde_json::from_str::<BackupProofFile>(&text) else {
            continue;
        };
        if !proof.fid.eq_ignore_ascii_case(fid) {
            continue;
        }
        if required_scope.eq_ignore_ascii_case("FULL") {
            if !proof.scope.eq_ignore_ascii_case("FULL") {
                continue;
            }
            let min_full = expected_full_bytes.unwrap_or(16_777_216);
            if proof.size_bytes != min_full {
                continue;
            }
        }
        let bak_path = Path::new(&proof.path);
        if !bak_path.exists() {
            continue;
        }
        let mtime = fs::metadata(&p)
            .and_then(|m| m.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        if best.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
            best = Some((mtime, proof));
        }
    }
    let (_, proof) = best?;
    let bytes = fs::read(&proof.path).ok()?;
    if bytes.len() as u64 != proof.size_bytes || is_blank_rom(&bytes) {
        return None;
    }
    if !compute_bytes_sha256(&bytes).eq_ignore_ascii_case(&proof.sha256) {
        return None;
    }
    let tag = if proof.scope.eq_ignore_ascii_case("FULL") {
        "full"
    } else {
        "orig"
    };
    let restore_bat_path = proof
        .restore_bat_path
        .filter(|p| Path::new(p).exists())
        .or_else(|| {
            let candidate = data_root()
                .join("bak")
                .join(format!("restore_{}_{}.bat", fid, tag));
            candidate.exists().then(|| candidate.display().to_string())
        });
    Some(BackupProofView {
        path: proof.path,
        sha256: proof.sha256,
        size_bytes: proof.size_bytes,
        timestamp: proof.timestamp,
        restore_bat_path,
        scope: proof.scope,
        reused: true,
    })
}

fn format_current_bios_turbo(info: &crate::bios_inspect::BiosRomInfo) -> String {
    let f = &info.features;
    let mut parts = Vec::new();
    if f.has_a134c001 {
        parts.push("A134C001 全动态鸡血");
    }
    if f.has_ser8989 {
        parts.push("Ser8989 固定降压鸡血");
    }
    if !info.has_306f2 {
        parts.push("已移除 0x306F2 微码");
    } else {
        parts.push("仍含 0x306F2 微码");
    }
    if parts.is_empty() {
        "未检出鸡血组件".to_string()
    } else {
        parts.join(" · ")
    }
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
    let fpt_trusted = fpt_sha
        .as_deref()
        .map(|s| s.eq_ignore_ascii_case(OFFICIAL_FPTW64_SHA256))
        .unwrap_or(false);
    let dll_path = Path::new(r"C:\Windows\System32\mcupdate_GenuineIntel.dll");
    let dll_bak = Path::new(r"C:\Windows\System32\mcupdate_GenuineIntel.dll.snowmod_bak");
    Ok(RuntimeEnvStatus {
        cwd: root.display().to_string(),
        fptw64_found: fpt_found,
        fptw64_path: fpt_path.display().to_string(),
        fptw64_sha256: fpt_sha,
        fptw64_trusted: fpt_trusted,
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
pub fn relaunch_as_admin(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<(), GateError> {
    ensure_not_flashing(&state)?;
    crate::startup::relaunch_elevated().map_err(|e| GateError::new("relaunch_failed", e))?;
    app.exit(0);
    Ok(())
}

/// Classifies common FPTW64 failure signatures into a stable code and plain-language diagnosis.
pub(crate) fn classify_fpt_error(raw: &str, exit_ok: bool) -> Option<(&'static str, String)> {
    let lower = raw.to_lowercase();
    if lower.contains("error 103") || lower.contains("no supported spi flash devices") {
        return Some((
            "ERROR_103",
            "当前主板 SPI 闪存芯片型号尚未收录到 bin/fparts.txt，请点击下方「一键复制 Error 103 反馈模板」提交给作者补库（可先用 AFUWINGUI 或编程器只读查看芯片型号），切勿随意猜测参数手改 fparts.txt。".to_string(),
        ));
    }
    if lower.contains("error 284") {
        return Some((
            "ERROR_284",
            "需要以管理员身份运行 SnowMod 助手。".to_string(),
        ));
    }
    if lower.contains("error 280")
        || lower.contains("protected range")
        || lower.contains("error 26")
    {
        return Some((
            "ERROR_280_LOCKED",
            "SPI Flash 或 ME 区域被主板锁保护，Windows 下无法写入。".to_string(),
        ));
    }
    if !exit_ok
        && (lower.contains("error 201")
            || lower.contains("error 20")
            || lower.contains("pmxdrv")
            || lower.contains("unable to load")
            || lower.contains("failed to load")
            || lower.contains("driver was blocked")
            || lower.contains("1275")
            || lower.contains("driver"))
    {
        return Some((
            "DRIVER_BLOCKED",
            "FPTW64 驱动（pmxdrv.sys）被 Windows 内核隔离或驱动阻止列表拦截，请查看上方「内核隔离前置体检」面板处理，或改用 FreeDOS U 盘刷写。".to_string(),
        ));
    }
    None
}

#[tauri::command]
pub async fn get_system_guard_status() -> Result<SystemGuardStatus, GateError> {
    tauri::async_runtime::spawn_blocking(system_guard::inspect_system_guard)
        .await
        .map_err(|e| {
            GateError::with_detail("guard_probe_failed", "内核隔离体检任务异常", e.to_string())
        })
}

#[tauri::command]
pub async fn disable_vbs_temporarily(
    state: State<'_, AppState>,
) -> Result<GuardActionResult, GateError> {
    ensure_not_flashing(&state)?;
    tauri::async_runtime::spawn_blocking(system_guard::disable_vbs_temporarily_impl)
        .await
        .map_err(|e| {
            GateError::with_detail("vbs_disable_failed", "临时关闭内核隔离异常", e.to_string())
        })?
}

#[tauri::command]
pub async fn restore_vbs_from_snapshot(
    state: State<'_, AppState>,
) -> Result<GuardActionResult, GateError> {
    ensure_not_flashing(&state)?;
    tauri::async_runtime::spawn_blocking(system_guard::restore_vbs_from_snapshot_impl)
        .await
        .map_err(|e| {
            GateError::with_detail("vbs_restore_failed", "恢复内核隔离异常", e.to_string())
        })?
}

#[tauri::command]
pub async fn cleanup_pmxdrv_service(
    state: State<'_, AppState>,
) -> Result<GuardActionResult, GateError> {
    ensure_not_flashing(&state)?;
    tauri::async_runtime::spawn_blocking(system_guard::cleanup_pmxdrv_service_impl)
        .await
        .map_err(|e| {
            GateError::with_detail(
                "pmxdrv_cleanup_failed",
                "清理 pmxdrv 服务异常",
                e.to_string(),
            )
        })?
}

#[tauri::command]
pub async fn reboot_windows_now(state: State<'_, AppState>) -> Result<(), GateError> {
    ensure_not_flashing(&state)?;
    tauri::async_runtime::spawn_blocking(system_guard::reboot_windows_now_impl)
        .await
        .map_err(|e| GateError::with_detail("reboot_failed", "触发系统重启异常", e.to_string()))?
}

#[tauri::command]
pub fn get_snapshot(state: State<'_, AppState>) -> Snapshot {
    let s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    s.snapshot()
}

#[tauri::command]
pub fn reset_session(state: State<'_, AppState>) -> Result<Snapshot, GateError> {
    ensure_not_flashing(&state)?;
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    *s = Session::new();
    s.push_event("INFO", "已重置本次会话");
    append_session_log("INFO", "已重置本次会话");
    Ok(s.snapshot())
}

#[tauri::command]
pub async fn probe_hardware(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Snapshot, GateError> {
    ensure_not_flashing(&state)?;
    emit_operation_progress(
        &app,
        "probe",
        "只读硬件检测",
        1,
        4,
        None,
        "1/4 读取主板、CPU 与内存规格…",
    );

    let app_for_job = app.clone();
    let probe = tauri::async_runtime::spawn_blocking(move || -> HardwareProbeResult {
        let ps_script = r#"
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$OutputEncoding = [Console]::OutputEncoding
$board = Get-CimInstance Win32_BaseBoard | Select-Object -First 1 Manufacturer, Product
$bios  = Get-CimInstance Win32_BIOS | Select-Object -First 1 SMBIOSBIOSVersion, ReleaseDate
$cpus  = @(Get-CimInstance Win32_Processor)
$dimms = @(Get-CimInstance Win32_PhysicalMemory)
$ramGb = [math]::Round(($dimms | Measure-Object -Property Capacity -Sum).Sum / 1GB)
$memType = ""
$speedMhz = 0
foreach ($d in $dimms) {
  $st = [int]$d.SMBIOSMemoryType
  $lt = [int]$d.MemoryType
  if ($st -eq 26) { $memType = "DDR4"; break }
  elseif ($st -eq 24 -or $lt -eq 24) { $memType = "DDR3"; break }
  elseif ($st -eq 34) { $memType = "DDR5"; break }
}
$firstSpd = $dimms | Where-Object { $_.ConfiguredClockSpeed -gt 0 -or $_.Speed -gt 0 } | Select-Object -First 1
if ($firstSpd) {
  $speedMhz = if ($firstSpd.ConfiguredClockSpeed -gt 0) { [int]$firstSpd.ConfiguredClockSpeed } else { [int]$firstSpd.Speed }
}
$dimmCount = $dimms.Count
$perGb = if ($dimmCount -gt 0) { [math]::Round($ramGb / $dimmCount) } else { 0 }
$memDesc = if ($memType -ne "") {
  if ($dimmCount -gt 0 -and $perGb -gt 0 -and $speedMhz -gt 0) {
    "${ramGb} GB ${memType} (${dimmCount}x${perGb} GB / ${speedMhz} MHz)"
  } elseif ($dimmCount -gt 0 -and $perGb -gt 0) {
    "${ramGb} GB ${memType} (${dimmCount}x${perGb} GB)"
  } else {
    "${ramGb} GB ${memType}"
  }
} else {
  "${ramGb} GB（代数未知）"
}
$os = Get-CimInstance Win32_OperatingSystem | Select-Object -First 1 Caption, BuildNumber
$gpus = @(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | ForEach-Object {
  @{
    name = "$($_.Name)".Trim()
    pnpDeviceId = "$($_.PNPDeviceID)".Trim()
    driverVersion = "$($_.DriverVersion)".Trim()
  }
})
$fwType = "UNKNOWN"
try {
  $peFw = (Get-ItemProperty -Path "HKLM:\SYSTEM\CurrentControlSet\Control" -Name "PEFirmwareType" -ErrorAction Stop).PEFirmwareType
  if ($peFw -eq 2) { $fwType = "UEFI" }
  elseif ($peFw -eq 1) { $fwType = "LEGACY" }
} catch {}
$diskStyle = "UNKNOWN"
try {
  $sysLetter = if ($env:SystemDrive) { $env:SystemDrive.TrimEnd(':') } else { "C" }
  $sysDisk = Get-Partition -DriveLetter $sysLetter -ErrorAction Stop | Get-Disk -ErrorAction Stop | Select-Object -First 1 PartitionStyle
  if ($sysDisk -and $sysDisk.PartitionStyle) {
    $psText = "$($sysDisk.PartitionStyle)".Trim().ToUpper()
    if ($psText -eq "GPT" -or $psText -eq "MBR") { $diskStyle = $psText }
  }
} catch {}
@{
  vendor = "$($board.Manufacturer)".Trim()
  boardModel = "$($board.Product)".Trim()
  biosVersion = "$($bios.SMBIOSBIOSVersion)".Trim()
  biosDate = if ($bios.ReleaseDate) { $bios.ReleaseDate.ToString("yyyy-MM-dd") } else { "Unknown" }
  cpuModel = if ($cpus.Count -gt 0) { "$($cpus[0].Name)".Trim() } else { "Unknown CPU" }
  socketCount = [int]$cpus.Count
  memoryType = $memType
  memorySummary = $memDesc
  windowsVersion = "$($os.Caption) (Build $($os.BuildNumber))".Trim()
  gpus = $gpus
  firmwareType = $fwType
  systemDiskStyle = $diskStyle
} | ConvertTo-Json -Depth 4 -Compress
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
        let memory_type = parsed["memoryType"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let memory_summary = parsed["memorySummary"]
            .as_str()
            .unwrap_or("Unknown")
            .to_string();
        let windows_version = parsed["windowsVersion"]
            .as_str()
            .unwrap_or("Windows")
            .to_string();
        let raw_gpu_items: Vec<&serde_json::Value> = match &parsed["gpus"] {
            serde_json::Value::Array(arr) => arr.iter().collect(),
            serde_json::Value::Object(_) => vec![&parsed["gpus"]],
            _ => Vec::new(),
        };
        let gpus: Vec<GpuInfo> = raw_gpu_items
            .into_iter()
            .filter_map(|item| {
                let name = item["name"].as_str().map(str::trim).unwrap_or("");
                let pnp = item["pnpDeviceId"].as_str().map(str::trim).unwrap_or("");
                if name.is_empty() && pnp.is_empty() {
                    return None;
                }
                let drv = item["driverVersion"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                Some(gpu_preset::classify_gpu(name, pnp, drv))
            })
            .collect();
        let firmware_type = parsed["firmwareType"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_uppercase())
            .unwrap_or_else(|| "UNKNOWN".to_string());
        let system_disk_style = parsed["systemDiskStyle"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_uppercase())
            .unwrap_or_else(|| "UNKNOWN".to_string());
        let preset_recommendation = Some(gpu_preset::recommend_preset(
            &gpus,
            &firmware_type,
            &system_disk_style,
        ));

        emit_operation_progress(
            &app_for_job,
            "probe",
            "只读硬件检测",
            2,
            4,
            None,
            "2/4 FPTW64 -I 读取 SPI 芯片与 ME 状态…",
        );
        let fpt_path = resolve_fptw64_path();
        let mut raw_fpt_output = String::new();
        let mut fpt_error_code: Option<String> = None;
        let mut fpt_diagnosis: Option<String> = None;
        let mut spi_chip = "待放置 bin/FPTW64.exe 后只读检测".to_string();
        let mut spi_size_bytes: Option<u64> = None;
        let mut spi_chip_display: Option<String> = None;
        let mut me_version = "未知".to_string();
        let mut me_status = "UNKNOWN".to_string();
        let mut fid: Option<String> = None;
        let mut fid_offset_hex: Option<String> = None;
        let mut probe_dump_path: Option<String> = None;
        let mut current_bios_has_306f2: Option<bool> = None;
        let mut current_bios_turbo_summary: Option<String> = None;
        let mut current_bios_rebar_mode: Option<String> = None;

        if fpt_path.exists() {
            let guard = system_guard::inspect_system_guard();
            if let Some(reason) = system_guard::fpt_driver_block_reason(&guard) {
                fpt_error_code = Some("DRIVER_BLOCKED".to_string());
                fpt_diagnosis = Some(format!(
                    "已自动跳过 FPTW64 调用（避免触发系统驱动拦截弹窗）：{}。请先在下方「内核隔离前置体检」面板点击「临时关闭内核隔离」并重启 Windows，或改用 FreeDOS U 盘刷写。",
                    reason
                ));
                spi_chip = "已跳过 SPI 检测（系统已开启内核隔离/驱动阻止列表）".to_string();
                me_status = "UNKNOWN".to_string();
                raw_fpt_output = format!(
                    "[前置拦截] 检测到 {}，为避免触发 Windows「无法加载 pmxdrv.sys」弹窗，已跳过 FPTW64 -I 与 -D 调用。\n处理方式：在「内核隔离前置体检」面板点击「临时关闭内核隔离」并重启，完成后可按快照一键恢复；或改用 FreeDOS U 盘刷写。",
                    reason
                );
            } else {
                spi_chip = "FPTW64 已运行，但未解析到芯片型号（展开下方原始输出查看）".to_string();
                let mut fpt_info_ok = false;
                let mut cmd = new_fpt_command(&fpt_path);
                cmd.arg("-I");
                match run_with_timeout(cmd, FPT_TIMEOUT) {
                    Ok(out) => {
                        fpt_info_ok = out.status.success();
                        raw_fpt_output = format!(
                            "{}\n{}",
                            String::from_utf8_lossy(&out.stdout),
                            String::from_utf8_lossy(&out.stderr)
                        )
                        .trim()
                        .to_string();
                        let (parsed_spi, parsed_sz, parsed_disp, parsed_me) =
                            parse_fpt_info_output(&raw_fpt_output);
                        if let Some(s) = parsed_spi {
                            spi_chip = s;
                        }
                        spi_size_bytes = parsed_sz;
                        spi_chip_display = parsed_disp;
                        if let Some(m) = parsed_me {
                            me_version = m;
                        }

                        if let Some((code, diag)) =
                            classify_fpt_error(&raw_fpt_output, out.status.success())
                        {
                            fpt_error_code = Some(code.to_string());
                            fpt_diagnosis = Some(diag);
                        }

                        let lower_all = raw_fpt_output.to_lowercase();
                        if fpt_error_code.as_deref() == Some("ERROR_103") {
                            me_status = "UNKNOWN".to_string();
                            spi_chip = "未识别的 SPI 芯片（Error 103，fparts.txt 未收录）".to_string();
                        } else if fpt_error_code.as_deref() == Some("ERROR_284") {
                            me_status = "UNKNOWN".to_string();
                            spi_chip = "需要以管理员身份运行（Error 284）".to_string();
                        } else if fpt_error_code.as_deref() == Some("ERROR_280_LOCKED") {
                            me_status = "FD_LOCKED".to_string();
                        } else if out.status.success()
                            && (lower_all.contains("fpt operation passed")
                                || lower_all.contains("fw version")
                                || lower_all.contains("me version")
                                || lower_all.contains("me code versions"))
                        {
                            me_status = "UNLOCKED".to_string();
                        }

                        if !out.status.success()
                            && !matches!(
                                fpt_error_code.as_deref(),
                                Some("ERROR_103") | Some("ERROR_284")
                            )
                        {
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

                if fpt_error_code.as_deref() == Some("ERROR_103") {
                    raw_fpt_output.push_str(
                        "\n[跳过 -D] 因 Error 103（SPI 芯片未收录到 fparts.txt），已跳过必然失败的 -D 读取。",
                    );
                } else if !fpt_info_ok
                    || matches!(
                        fpt_error_code.as_deref(),
                        Some("ERROR_284" | "DRIVER_BLOCKED")
                    )
                {
                    raw_fpt_output.push_str(
                        "\n[跳过 -D] 因 FPTW64 -I 未成功或驱动被拦截，已跳过必然失败的 -D 读取（避免重复触发系统驱动弹窗）。",
                    );
                } else {
                    let probe_dir = data_root().join("probe");
                    let _ = fs::create_dir_all(&probe_dir);
                    let dump = probe_dir.join("current_bios.bin");
                    let _ = fs::remove_file(&dump);
                    let mut c2 = new_fpt_command(&fpt_path);
                    c2.arg("-D")
                        .arg(fpt_short_arg_path(&fpt_path, &dump))
                        .arg("-BIOS");
                    emit_operation_progress(
                        &app_for_job,
                        "probe",
                        "只读硬件检测",
                        3,
                        4,
                        None,
                        "3/4 FPTW64 -D 只读读取本机 BIOS（用于 $FID 与特性分析）…",
                    );
                    match run_with_timeout_progress(c2, FPT_TIMEOUT, &dump, |bytes| {
                        emit_operation_progress(
                            &app_for_job,
                            "probe",
                            "只读硬件检测",
                            3,
                            4,
                            None,
                            format!(
                                "3/4 FPTW64 -D 只读读取本机 BIOS… 已读取 {:.1} MB",
                                bytes as f64 / 1_048_576.0
                            ),
                        );
                    }) {
                        Ok(out) => {
                            if out.status.success() && dump.exists() {
                                if let Ok(bytes) = fs::read(&dump) {
                                    if !is_blank_rom(&bytes) {
                                        if let Some((f, off)) = extract_ami_fid(&bytes) {
                                            fid = Some(f);
                                            fid_offset_hex = Some(off);
                                        } else {
                                            raw_fpt_output.push_str("\n[FID 探测] -D 成功但未检出唯一 $FID");
                                        }
                                        let dump_str = dump.display().to_string();
                                        probe_dump_path = Some(dump_str.clone());
                                        if let Ok(info) = inspect_rom_detail_impl(&dump_str) {
                                            current_bios_has_306f2 = Some(info.has_306f2);
                                            current_bios_turbo_summary =
                                                Some(format_current_bios_turbo(&info));
                                            current_bios_rebar_mode = Some(info.features.rebar_mode);
                                        }
                                    } else {
                                        let _ = fs::remove_file(&dump);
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
                }
            }
        }

        emit_operation_progress(
            &app_for_job,
            "probe",
            "只读硬件检测",
            4,
            4,
            Some(100),
            "4/4 汇总硬件与微码检测结果…",
        );
        let mcupdate_dll_active =
            Path::new(r"C:\Windows\System32\mcupdate_GenuineIntel.dll").exists();
        HardwareProbeResult {
            vendor,
            board_model,
            bios_version,
            bios_date,
            cpu_model,
            socket_count,
            topology,
            memory_summary,
            memory_type,
            gpus,
            firmware_type,
            system_disk_style,
            preset_recommendation,
            windows_version,
            spi_chip,
            spi_size_bytes,
            spi_chip_display,
            me_version,
            me_status,
            fid,
            fid_offset_hex,
            probe_dump_path,
            current_bios_has_306f2,
            current_bios_turbo_summary,
            current_bios_rebar_mode,
            mcupdate_dll_active,
            raw_fpt_output,
            fpt_error_code,
            fpt_diagnosis,
            probed_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        }
    })
    .await
    .map_err(|e| GateError::with_detail("probe_failed", "硬件检测任务异常", e.to_string()))?;

    let spi_sz = probe.spi_size_bytes;
    let reused_backup = probe
        .fid
        .as_deref()
        .and_then(|f| try_reuse_backup(f, "BIOS_ONLY", spi_sz));

    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let board_desc = format!("{} {}", probe.vendor, probe.board_model);
    let fid_desc = probe.fid.clone().unwrap_or_else(|| "未读到".to_string());
    s.probe = Some(probe);
    s.artifact = None;
    s.backup = reused_backup;
    s.fid_override_acknowledged = false;
    s.armed = false;
    s.flash = None;
    s.push_event(
        "SUCCESS",
        format!("只读硬件检测完成（{} · $FID {}）", board_desc, fid_desc),
    );
    append_session_log(
        "SUCCESS",
        &format!("只读硬件检测完成：{} · $FID {}", board_desc, fid_desc),
    );
    if let Some(bak) = s.backup.as_ref() {
        let msg = format!("已自动复用本机已校验备份：{}", bak.path);
        s.push_event("INFO", &msg);
        append_session_log("INFO", &msg);
    }
    Ok(s.snapshot())
}

#[tauri::command]
pub fn inspect_rom_file(path: String) -> Result<ArtifactView, GateError> {
    inspect_artifact(&path)
}

#[tauri::command]
pub async fn bind_artifact(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<Snapshot, GateError> {
    ensure_not_flashing(&state)?;
    emit_operation_progress(
        &app,
        "bind",
        "固件校验",
        1,
        2,
        None,
        "1/2 读取固件并计算 SHA-256…",
    );
    let path_owned = path.clone();
    let view = tauri::async_runtime::spawn_blocking(move || inspect_artifact(&path_owned))
        .await
        .map_err(|e| GateError::with_detail("artifact_io", "固件校验任务异常", e.to_string()))??;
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
    if view.image_kind == "8MB_BIOS_ONLY" {
        s.flash_mode = "BIOS_ONLY".to_string();
    }
    s.fid_override_acknowledged = false;
    s.armed = false;
    s.flash = None;
    let msg = format!(
        "已绑定固件 {}（{} · SHA-256 {}）",
        view.file_name,
        view.image_kind,
        &view.sha256[..view.sha256.len().min(16)]
    );
    s.push_event("INFO", &msg);
    append_session_log("INFO", &msg);
    Ok(s.snapshot())
}

#[tauri::command]
pub fn set_flash_mode(state: State<'_, AppState>, mode: String) -> Result<Snapshot, GateError> {
    ensure_not_flashing(&state)?;
    let normalized = mode.to_ascii_uppercase();
    if normalized != "BIOS_ONLY" && normalized != "FULL" {
        return Err(GateError::new(
            "invalid_flash_mode",
            "刷写模式只能是 BIOS_ONLY 或 FULL",
        ));
    }
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let fid = s.probe.as_ref().and_then(|p| p.fid.clone());
    let spi_sz = s.probe.as_ref().and_then(|p| p.spi_size_bytes);
    s.flash_mode = normalized.clone();
    if normalized == "FULL" {
        let current_is_full = s
            .backup
            .as_ref()
            .map(|b| b.scope.eq_ignore_ascii_case("FULL"))
            .unwrap_or(false);
        if !current_is_full {
            if let Some(f) = fid.as_deref() {
                if let Some(reused) = try_reuse_backup(f, "FULL", spi_sz) {
                    s.backup = Some(reused);
                }
            }
        }
    }
    s.armed = false;
    s.push_event("INFO", format!("刷写范围已切换为 {}", normalized));
    Ok(s.snapshot())
}

#[tauri::command]
pub async fn backup_original_bios(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    generate_restore_bat: bool,
) -> Result<Snapshot, GateError> {
    ensure_not_flashing(&state)?;
    let (fid, fid_prefix, scope, expected_full_bytes) = {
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
            if s.flash_mode.eq_ignore_ascii_case("FULL") {
                "FULL".to_string()
            } else {
                "BIOS_ONLY".to_string()
            },
            probe.spi_size_bytes.unwrap_or(16_777_216),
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

    let app_for_job = app.clone();
    let fid_for_job = fid.clone();
    let prefix_for_job = fid_prefix.clone();
    let scope_for_job = scope.clone();

    let backup_view = tauri::async_runtime::spawn_blocking(move || -> Result<BackupProofView, GateError> {
        let guard = system_guard::inspect_system_guard();
        if let Some(reason) = system_guard::fpt_driver_block_reason(&guard) {
            return Err(GateError::with_detail(
                "driver_blocked",
                "已阻止调用 FPTW64：当前系统开启了内核隔离或易受攻击驱动阻止列表",
                format!(
                    "检测到 {}，直接调用会触发 Windows 拦截 pmxdrv.sys 弹窗。请先在「01 只读检测」页的「内核隔离前置体检」面板点击「临时关闭内核隔离」并重启，或改用 FreeDOS U 盘刷写。",
                    reason
                ),
            ));
        }
        let bak_dir = data_root().join("bak");
        fs::create_dir_all(&bak_dir)
            .map_err(|e| GateError::with_detail("backup_io", "无法创建 bak/ 目录", e.to_string()))?;
        let stamp = Local::now().format("%Y%m%d_%H%M%S").to_string();
        let is_full = scope_for_job == "FULL";
        let tag = if is_full { "full" } else { "orig" };
        let dump_a = bak_dir.join(format!("{}_{}_{}.bin", prefix_for_job, tag, stamp));
        let dump_b = bak_dir.join(format!("{}_{}_{}_verify.bin", prefix_for_job, tag, stamp));
        let dump_a_arg = fpt_short_arg_path(&fpt_path, &dump_a);
        let dump_b_arg = fpt_short_arg_path(&fpt_path, &dump_b);

        let mut ca = new_fpt_command(&fpt_path);
        ca.arg("-D").arg(&dump_a_arg);
        if !is_full {
            ca.arg("-BIOS");
        }
        emit_operation_progress(
            &app_for_job,
            "backup",
            "当前 BIOS 备份",
            1,
            4,
            None,
            format!(
                "1/4 第 1 次 FPTW64 只读备份（{}）…",
                if is_full { "16 MB 整片" } else { "8 MB BIOS 区" }
            ),
        );
        let out_a = run_with_timeout_progress(ca, FPT_TIMEOUT, &dump_a, |bytes| {
            emit_operation_progress(
                &app_for_job,
                "backup",
                "当前 BIOS 备份",
                1,
                4,
                None,
                format!(
                    "1/4 第 1 次只读备份… 已读取 {:.1} MB",
                    bytes as f64 / 1_048_576.0
                ),
            );
        })
        .map_err(|e| GateError::with_detail("backup_failed", "第 1 次读取备份失败", e))?;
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
                "FPTW64 读取当前 BIOS 备份失败（请确认以管理员权限运行）",
                detail,
            ));
        }

        let mut cb = new_fpt_command(&fpt_path);
        cb.arg("-D").arg(&dump_b_arg);
        if !is_full {
            cb.arg("-BIOS");
        }
        let first_dump_bytes = fs::metadata(&dump_a).map(|m| m.len()).unwrap_or(0);
        emit_operation_progress(
            &app_for_job,
            "backup",
            "当前 BIOS 备份",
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
                &app_for_job,
                "backup",
                "当前 BIOS 备份",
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
            let _ = fs::remove_file(&dump_b);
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
            &app_for_job,
            "backup",
            "当前 BIOS 备份",
            3,
            4,
            None,
            "3/4 双向校验：比对两次回读 SHA-256…",
        );
        let hash_a = compute_bytes_sha256(&bytes_a);
        let hash_b = compute_bytes_sha256(&bytes_b);
        let hashes_match = hash_a == hash_b;
        let min_bytes = if is_full { expected_full_bytes } else { 1_048_576 };
        let blank_check_passed = !is_blank_rom(&bytes_a) && bytes_a.len() as u64 >= min_bytes;
        let _ = fs::remove_file(&dump_b);
        if !hashes_match || !blank_check_passed {
            let _ = fs::remove_file(&dump_a);
            return Err(GateError::new(
                "backup_verify_failed",
                "双向校验未通过：两次回读不一致、容量不完整或为全 00/FF 坏读取",
            ));
        }

        emit_operation_progress(
            &app_for_job,
            "backup",
            "当前 BIOS 备份",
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
            let bat_file = bak_dir.join(format!("restore_{}_{}.bat", prefix_for_job, tag));
            let fpt_flag = if is_full { "" } else { " -BIOS" };
            let bat_content = format!(
                "@echo off\r\nchcp 65001 >nul\r\necho SnowMod X99 紧急回滚脚本（{}）\r\necho 备份文件: {}\r\necho SHA-256:  {}\r\npause\r\npushd \"{}\"\r\nFPTW64.exe -F \"{}\"{}\r\npopd\r\npause\r\n",
                scope_for_job,
                dump_a.display(),
                hash_a,
                fpt_dir_str,
                dump_a_arg,
                fpt_flag
            );
            if fs::write(&bat_file, bat_content).is_ok() {
                restore_bat_path = Some(bat_file.display().to_string());
            }
        }

        let proof = BackupProofFile {
            schema: 2,
            fid: fid_for_job,
            sha256: hash_a.clone(),
            size_bytes: bytes_a.len() as u64,
            path: dump_a.display().to_string(),
            timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            scope: scope_for_job.clone(),
            restore_bat_path: restore_bat_path.clone(),
        };
        if let Ok(proof_json) = serde_json::to_string_pretty(&proof) {
            let _ = fs::write(
                bak_dir.join(format!("{}_{}_proof.json", prefix_for_job, tag)),
                proof_json,
            );
        }

        emit_operation_progress(
            &app_for_job,
            "backup",
            "当前 BIOS 备份",
            4,
            4,
            Some(100),
            "当前 BIOS 备份与双向校验完成",
        );

        Ok(BackupProofView {
            path: dump_a.display().to_string(),
            sha256: hash_a,
            size_bytes: bytes_a.len() as u64,
            timestamp: Local::now().format("%H:%M:%S").to_string(),
            restore_bat_path,
            scope: scope_for_job,
            reused: false,
        })
    })
    .await
    .map_err(|e| GateError::with_detail("backup_failed", "备份任务异常", e.to_string()))??;

    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let msg = format!(
        "当前 BIOS 备份双向校验通过（{} · SHA-256 {}）",
        backup_view.scope,
        &backup_view.sha256[..16]
    );
    s.backup = Some(backup_view);
    s.armed = false;
    s.flash = None;
    s.push_event("SUCCESS", &msg);
    append_session_log("SUCCESS", &msg);
    Ok(s.snapshot())
}

#[tauri::command]
pub fn set_fid_override(
    state: State<'_, AppState>,
    acknowledged: bool,
) -> Result<Snapshot, GateError> {
    ensure_not_flashing(&state)?;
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
    ensure_not_flashing(&state)?;
    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    if s.flash.is_some() {
        return Err(GateError::new(
            "flash_already_completed",
            "本次会话已执行过刷写，请点击「重新开始」或重新绑定固件后再试",
        ));
    }
    let gates = build_gates(&s);
    if let Some(bad) = gates.iter().find(|g| !g.ok) {
        return Err(GateError::with_detail(
            "gate_blocked",
            format!("安全护栏未通过：{}", bad.label),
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
    let msg = format!("用户已输入确认码 {}，刷写已解锁（armed）", expected);
    s.push_event("INFO", &msg);
    append_session_log("INFO", &msg);
    Ok(s.snapshot())
}

#[tauri::command]
pub async fn execute_guarded_flash(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<Snapshot, GateError> {
    let (artifact, backup, flash_mode) = {
        let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
        if s.flash.is_some() {
            return Err(GateError::new(
                "flash_already_completed",
                "本次会话已执行过刷写，请勿重复写入；如需重刷请重新开始",
            ));
        }
        if !s.armed {
            return Err(GateError::new(
                "not_armed",
                "刷写尚未解锁：请先通过全部安全检查并输入确认码",
            ));
        }
        let gates = build_gates(&s);
        if let Some(bad) = gates.iter().find(|g| !g.ok) {
            s.armed = false;
            return Err(GateError::with_detail(
                "gate_blocked",
                format!("安全护栏未通过：{}", bad.label),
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
            .ok_or_else(|| GateError::new("no_backup", "未完成当前 BIOS 备份"))?;
        (artifact, backup, s.flash_mode.clone())
    };

    if state
        .is_flashing
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(GateError::new(
            "flash_in_progress",
            "已有刷写任务正在执行，请勿重复触发",
        ));
    }
    let _flash_guard = FlashFlagGuard(&state.is_flashing);
    {
        let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
        s.armed = false;
    }

    let fpt_path = resolve_fptw64_path();
    if !fpt_path.exists() {
        return Err(GateError::with_detail(
            "fpt_missing",
            "未找到刷写器 FPTW64.exe",
            fpt_path.display().to_string(),
        ));
    }

    let app_for_job = app.clone();
    let job_result = tauri::async_runtime::spawn_blocking(
        move || -> Result<(FlashOutcomeView, Option<String>), GateError> {
            let guard = system_guard::inspect_system_guard();
            if let Some(reason) = system_guard::fpt_driver_block_reason(&guard) {
                return Err(GateError::with_detail(
                    "driver_blocked",
                    "已阻止调用 FPTW64：当前系统开启了内核隔离或易受攻击驱动阻止列表",
                    format!(
                        "检测到 {}，直接调用会触发 Windows 拦截 pmxdrv.sys 弹窗。请先在「01 只读检测」页的「内核隔离前置体检」面板点击「临时关闭内核隔离」并重启，或改用 FreeDOS U 盘刷写。",
                        reason
                    ),
                ));
            }
            let fpt_meta_len = fs::metadata(&fpt_path).map(|m| m.len()).unwrap_or(0);
            if fpt_meta_len < 100_000 {
                return Err(GateError::new(
                    "fpt_corrupt",
                    "FPTW64.exe 体积异常，已拒绝调用",
                ));
            }
            let fpt_sha = compute_file_sha256(&fpt_path).unwrap_or_default();
            let fpt_warn = if !fpt_sha.eq_ignore_ascii_case(OFFICIAL_FPTW64_SHA256) {
                Some(format!(
                    "FPTW64.exe SHA-256 ({}) 与内置参考指纹不一致",
                    &fpt_sha[..fpt_sha.len().min(16)]
                ))
            } else {
                None
            };

            // Re-hash immediately before execution: detects TOCTOU / file changed after binding.
            emit_operation_progress(
                &app_for_job,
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
                return Err(GateError::new(
                    "artifact_changed",
                    "固件文件在绑定后已变更，SHA-256 不一致，已拒绝刷写",
                ));
            }
            let bak_bytes = fs::read(&backup.path).map_err(|e| {
                GateError::with_detail("backup_unreadable", "无法读取备份文件", e.to_string())
            })?;
            if compute_bytes_sha256(&bak_bytes) != backup.sha256 {
                return Err(GateError::new(
                    "backup_changed",
                    "备份文件已被改动，SHA-256 不一致，已拒绝刷写",
                ));
            }

            let flash_arg = fpt_short_arg_path(&fpt_path, Path::new(&artifact.path));
            let mut cmd = new_fpt_command(&fpt_path);
            cmd.arg("-F").arg(&flash_arg);
            let mut command_line = format!("{} -F \"{}\"", fpt_path.display(), flash_arg);
            if flash_mode != "FULL" {
                cmd.arg("-BIOS");
                command_line.push_str(" -BIOS");
            }
            emit_operation_progress(
                &app_for_job,
                "flash",
                "安全刷写",
                2,
                5,
                None,
                "2/5 FPTW64 正在写入 SPI Flash（切勿断电或关闭窗口）…",
            );
            let mut last_sec = u64::MAX;
            let out = run_with_timeout_observing(cmd, FPT_TIMEOUT, |elapsed| {
                let sec = elapsed.as_secs();
                if sec != last_sec {
                    last_sec = sec;
                    emit_operation_progress(
                        &app_for_job,
                        "flash",
                        "安全刷写",
                        2,
                        5,
                        None,
                        format!("2/5 FPTW64 正在写入 SPI Flash… 已用时 {} 秒", sec),
                    );
                }
            })
            .map_err(|e| {
                GateError::with_detail("flash_exec_failed", "启动或等待 FPTW64 失败", e)
            })?;

            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).to_string();
            let lower_out = stdout.to_lowercase();
            let lower_combined = format!("{}\n{}", stdout, stderr).to_lowercase();
            let fpt_reported_ok = lower_out.contains("fpt operation passed")
                || lower_out.contains("fpt operation successful");
            let fpt_reported_err = lower_combined.contains("error ");
            let success = out.status.success() && fpt_reported_ok && !fpt_reported_err;
            let mut verified = false;

            if success {
                emit_operation_progress(
                    &app_for_job,
                    "flash",
                    "安全刷写",
                    3,
                    5,
                    None,
                    "3/5 写入结束，FPTW64 回读校验…",
                );
                let verify_dir = data_root().join("verify");
                let _ = fs::create_dir_all(&verify_dir);
                let vpath = verify_dir.join(format!(
                    "verify_{}.bin",
                    Local::now().format("%Y%m%d_%H%M%S")
                ));
                let mut vc = new_fpt_command(&fpt_path);
                vc.arg("-D").arg(fpt_short_arg_path(&fpt_path, &vpath));
                if flash_mode != "FULL" {
                    vc.arg("-BIOS");
                }
                let total = artifact.size_bytes.max(1);
                if let Ok(vout) = run_with_timeout_progress(vc, FPT_TIMEOUT, &vpath, |bytes| {
                    let pct = ((bytes.min(total) * 100) / total) as u32;
                    emit_operation_progress(
                        &app_for_job,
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
                    &app_for_job,
                    "flash",
                    "安全刷写",
                    4,
                    5,
                    None,
                    "4/5 比对回读 SHA-256…",
                );
            }

            let (fpt_error_code, fpt_diagnosis) = if !success {
                match classify_fpt_error(&format!("{}\n{}", stdout, stderr), out.status.success()) {
                    Some((code, diag)) => (Some(code.to_string()), Some(diag)),
                    None => (None, None),
                }
            } else {
                (None, None)
            };

            Ok((
                FlashOutcomeView {
                    success,
                    verified,
                    command_line,
                    stdout,
                    stderr,
                    fpt_error_code,
                    fpt_diagnosis,
                    timestamp: Local::now().format("%H:%M:%S").to_string(),
                },
                fpt_warn,
            ))
        },
    )
    .await
    .map_err(|e| GateError::with_detail("flash_exec_failed", "刷写任务异常", e.to_string()))?;

    let (outcome, fpt_warn) = match job_result {
        Ok(res) => res,
        Err(err) => {
            if err.code == "artifact_changed" || err.code == "backup_changed" {
                let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
                s.armed = false;
                s.push_event("BLOCK", &err.message);
                append_session_log("BLOCK", &err.message);
            }
            return Err(err);
        }
    };

    let ok_all = outcome.success && outcome.verified;
    let level = if ok_all { "SUCCESS" } else { "BLOCK" };
    let msg = if ok_all {
        "刷写成功且回读 SHA-256 完全一致"
    } else if outcome.success {
        "刷写命令返回成功，但回读 SHA-256 校验不一致！"
    } else {
        "刷写失败，请勿直接重启并立即查看输出"
    };

    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(w) = fpt_warn {
        s.push_event("WARN", &w);
        append_session_log("WARN", &w);
    }
    s.flash = Some(outcome);
    s.armed = false;
    s.push_event(level, msg);
    append_session_log(level, msg);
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
    let msg = format!("微码旁路操作完成：{}", status.verdict_title);
    s.push_event(
        if status.verdict_level == "error" {
            "BLOCK"
        } else {
            "SUCCESS"
        },
        &msg,
    );
    append_session_log("INFO", &msg);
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
    let msg = format!("全核睿频实测：{}", res.summary);
    s.push_event("INFO", &msg);
    append_session_log("INFO", &msg);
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

    let app_for_job = app.clone();
    let (m, mirror_name) =
        tauri::async_runtime::spawn_blocking(move || -> Result<(Manifest, String), GateError> {
            let mirror = crate::github_mirror::resolve(mirror_id.as_deref(), &url)?;
            let target_url = crate::github_mirror::build_url(mirror, &url);
            emit_operation_progress(
                &app_for_job,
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
            let out = run_with_timeout(cmd, Duration::from_secs(150)).map_err(|e| {
                GateError::with_detail("manifest_download_failed", "下载 manifest 失败", e)
            })?;
            if !out.status.success() {
                let _ = fs::remove_file(&tmp);
                return Err(GateError::with_detail(
                    "manifest_download_failed",
                    format!("下载 manifest 失败：{}", curl_error_hint(out.status.code())),
                    String::from_utf8_lossy(&out.stderr).to_string(),
                ));
            }
            let text = fs::read_to_string(&tmp).map_err(|e| {
                GateError::with_detail("manifest_io", "读取 manifest 失败", e.to_string())
            })?;
            emit_operation_progress(
                &app_for_job,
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
            Ok((m, mirror.name.to_string()))
        })
        .await
        .map_err(|e| {
            GateError::with_detail(
                "manifest_download_failed",
                "刷新在线清单异常",
                e.to_string(),
            )
        })??;

    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    let msg = format!(
        "在线清单已刷新：{} 个板型（线路：{}）",
        m.board_count, mirror_name
    );
    s.push_event("SUCCESS", &msg);
    append_session_log("SUCCESS", &msg);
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
    ensure_not_flashing(&state)?;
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

    let app_for_job = app.clone();
    let board_for_job = board.clone();
    let variant_for_job = variant.clone();
    let board_id_for_event = board_id.clone();
    let variant_name_for_event = variant_name.clone();

    let mut view =
        tauri::async_runtime::spawn_blocking(move || -> Result<ArtifactView, GateError> {
            let total = variant_for_job.size;
            let download_dir = download_dir();
            fs::create_dir_all(&download_dir).map_err(|e| {
                GateError::with_detail("cache_io", "创建下载目录失败", e.to_string())
            })?;
            let dest = download_dir.join(&variant_for_job.name);
            let mut usable = false;
            if dest.exists() {
                if let Ok(bytes) = fs::read(&dest) {
                    usable = compute_bytes_sha256(&bytes)
                        .eq_ignore_ascii_case(&variant_for_job.sha256)
                        && bytes.len() as u64 == variant_for_job.size;
                }
            }
            if usable {
                emit_variant_progress(
                    &app_for_job,
                    &board_id_for_event,
                    &variant_name_for_event,
                    total,
                    total,
                    "verifying",
                    "命中本地缓存，正在校验已有文件…",
                );
            } else {
                let mirror =
                    crate::github_mirror::resolve(mirror_id.as_deref(), &variant_for_job.url)?;
                let mirror_url = crate::github_mirror::build_url(mirror, &variant_for_job.url);
                let part = download_dir.join(format!("{}.part", variant_for_job.name));
                emit_variant_progress(
                    &app_for_job,
                    &board_id_for_event,
                    &variant_name_for_event,
                    0,
                    total,
                    "starting",
                    format!("开始下载…（线路：{}）", mirror.name),
                );
                let mut cmd = new_command(&curl_path());
                cmd.args(["-fsSL", "--max-time", "600", "-o"])
                    .arg(&part)
                    .arg(&mirror_url);
                let out =
                    match run_with_timeout_progress(cmd, Duration::from_secs(660), &part, |bytes| {
                        let downloaded = bytes.min(total);
                        let pct = downloaded
                            .saturating_mul(100)
                            .checked_div(total)
                            .unwrap_or(0);
                        emit_variant_progress(
                            &app_for_job,
                            &board_id_for_event,
                            &variant_name_for_event,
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
                                &app_for_job,
                                &board_id_for_event,
                                &variant_name_for_event,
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
                        &app_for_job,
                        &board_id_for_event,
                        &variant_name_for_event,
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
                    &app_for_job,
                    &board_id_for_event,
                    &variant_name_for_event,
                    total,
                    total,
                    "verifying",
                    "下载完成，正在校验 SHA-256…",
                );
                let bytes = fs::read(&part).map_err(|e| {
                    emit_variant_progress(
                        &app_for_job,
                        &board_id_for_event,
                        &variant_name_for_event,
                        0,
                        total,
                        "error",
                        format!("下载失败：读取下载文件失败（{}）", e),
                    );
                    GateError::with_detail("cache_io", "读取下载文件失败", e.to_string())
                })?;
                if compute_bytes_sha256(&bytes) != variant_for_job.sha256 {
                    let _ = fs::remove_file(&part);
                    emit_variant_progress(
                        &app_for_job,
                        &board_id_for_event,
                        &variant_name_for_event,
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
                if bytes.len() as u64 != variant_for_job.size {
                    let _ = fs::remove_file(&part);
                    emit_variant_progress(
                        &app_for_job,
                        &board_id_for_event,
                        &variant_name_for_event,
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
                fs::rename(&part, &dest).map_err(|e| {
                    GateError::with_detail("cache_io", "保存下载文件失败", e.to_string())
                })?;
            }

            let mut view = inspect_artifact(&dest.to_string_lossy())?;
            view.manifest_board_id = Some(board_for_job.id);
            view.manifest_sockets = board_for_job.sockets;
            view.manifest_expected_memory = board_for_job.expected_memory;
            view.shared_fid_siblings = board_for_job.shared_fid_siblings;
            Ok(view)
        })
        .await
        .map_err(|e| {
            GateError::with_detail("variant_download_failed", "下载任务异常", e.to_string())
        })??;

    // Ensure non-empty file name even if manifest matched
    if view.file_name.is_empty() {
        view.file_name = variant.name.clone();
    }

    let mut s = state.session.lock().unwrap_or_else(|e| e.into_inner());
    s.artifact = Some(view.clone());
    if view.image_kind == "8MB_BIOS_ONLY" {
        s.flash_mode = "BIOS_ONLY".to_string();
    }
    s.fid_override_acknowledged = false;
    s.armed = false;
    s.flash = None;
    let msg = format!(
        "已从在线清单下载并校验 {}（sha256 {}）",
        view.file_name,
        &view.sha256[..view.sha256.len().min(16)]
    );
    s.push_event("INFO", &msg);
    append_session_log("INFO", &msg);
    let snap = s.snapshot();
    drop(s);
    emit_variant_progress(
        &app,
        &board_id,
        &variant_name,
        variant.size,
        variant.size,
        "done",
        format!("下载完成，已通过 SHA-256 校验并绑定：{}", view.file_name),
    );
    Ok(snap)
}

fn open_directory_in_explorer(dir: &Path) -> Result<String, GateError> {
    if !dir.exists() {
        fs::create_dir_all(dir).map_err(|e| {
            GateError::with_detail("dir_create_failed", "创建目录失败", e.to_string())
        })?;
    }
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    let explorer = PathBuf::from(root).join("explorer.exe");
    let mut cmd = Command::new(explorer);
    cmd.arg(dir);
    cmd.spawn().map_err(|e| {
        GateError::with_detail("open_directory_failed", "无法打开目录", e.to_string())
    })?;
    Ok(dir.display().to_string())
}

#[tauri::command]
pub fn open_download_directory() -> Result<String, GateError> {
    open_directory_in_explorer(&download_dir())
}

#[tauri::command]
pub fn open_backup_directory() -> Result<String, GateError> {
    open_directory_in_explorer(&data_root().join("bak"))
}

#[tauri::command]
pub async fn export_diagnostic_report(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> Result<Option<String>, GateError> {
    let snap = {
        let s = state.session.lock().unwrap_or_else(|e| e.into_inner());
        s.snapshot()
    };
    let mc = microcode::inspect_microcode_status(false);
    let env = check_runtime_env().ok();
    let default_name = format!("SnowMod_Diag_{}.txt", Local::now().format("%Y%m%d_%H%M%S"));
    let hwnd = hwnd_of_window(&window);
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let filter = "诊断报告 (*.txt)\0*.txt\0所有文件 (*.*)\0*.*\0\0";
        pick_file_dialog(
            hwnd,
            true,
            Some(&default_name),
            filter,
            "导出 SnowMod 诊断报告",
            Some("txt"),
        )
    })
    .await
    .map_err(|e| GateError::with_detail("file_dialog_failed", "打开保存框失败", e.to_string()))?
    .map_err(|e| GateError::with_detail("file_dialog_failed", "打开保存框失败", e))?;

    let Some(out_path) = picked else {
        return Ok(None);
    };

    let mut report = String::new();
    report.push_str("=== SnowMod X99 助手诊断报告 ===\r\n");
    report.push_str(&format!(
        "生成时间: {}\r\n",
        Local::now().format("%Y-%m-%d %H:%M:%S")
    ));
    if let Some(e) = &env {
        report.push_str(&format!(
            "程序版本: v{} | 管理员: {} | FPTW64: {} (可信指纹={})\r\n",
            e.app_version, e.is_admin, e.fptw64_path, e.fptw64_trusted
        ));
        report.push_str(&format!(
            "数据目录: {} | 下载目录: {}\r\n",
            e.data_dir, e.download_dir
        ));
    }
    report.push_str("\r\n--- 硬件检测 ---\r\n");
    if let Some(p) = &snap.probe {
        report.push_str(&format!(
            "主板: {} {} | $FID: {} ({})\r\n",
            p.vendor,
            p.board_model,
            p.fid.as_deref().unwrap_or("未读到"),
            p.fid_offset_hex.as_deref().unwrap_or("-")
        ));
        report.push_str(&format!(
            "CPU: {} | 拓扑: {} ({} 路) | 内存: {}\r\n",
            p.cpu_model, p.topology, p.socket_count, p.memory_summary
        ));
        report.push_str(&format!(
            "BIOS: {} ({}) | SPI: {} | ME: {} ({})\r\n",
            p.bios_version, p.bios_date, p.spi_chip, p.me_version, p.me_status
        ));
        if let Some(has_uc) = p.current_bios_has_306f2 {
            report.push_str(&format!(
                "当前 BIOS 实查: 含0x306F2={} | {} | ReBAR={}\r\n",
                has_uc,
                p.current_bios_turbo_summary.as_deref().unwrap_or("-"),
                p.current_bios_rebar_mode.as_deref().unwrap_or("-")
            ));
        }
        report.push_str("\r\n[FPTW64 原始输出]\r\n");
        report.push_str(&p.raw_fpt_output);
        report.push_str("\r\n");
    } else {
        report.push_str("尚未执行硬件检测\r\n");
    }

    report.push_str("\r\n--- 微码自检 ---\r\n");
    report.push_str(&format!(
        "CPUID: {} | 上次记录: {} | 系统实时: {} | DLL: {} | 结论: {}\r\n",
        mc.cpuid_signature.as_deref().unwrap_or("-"),
        mc.bios_microcode_rev.as_deref().unwrap_or("-"),
        mc.live_microcode_rev.as_deref().unwrap_or("-"),
        mc.dll_state,
        mc.verdict_title
    ));

    let guard = system_guard::inspect_system_guard();
    report.push_str("\r\n--- 内核隔离 / 启动环境体检 ---\r\n");
    report.push_str(&format!(
        "HVCI 运行态: {} | HVCI 注册表: {:?} | Locked: {} | 驱动阻止列表: {:?} | Secure Boot: {:?}\r\n",
        guard.hvci_running,
        guard.hvci_reg_enabled,
        guard.hvci_locked,
        guard.driver_blocklist_enabled,
        guard.secure_boot_enabled
    ));
    report.push_str(&format!(
        "BitLocker: {} ({}) | pmxdrv 服务: {} ({}) | 临时关闭快照: {}\r\n",
        guard.bitlocker_active,
        if guard.bitlocker_volumes.is_empty() {
            "-".to_string()
        } else {
            guard.bitlocker_volumes.join(", ")
        },
        guard.pmxdrv_service_present,
        guard.pmxdrv_service_state.as_deref().unwrap_or("-"),
        guard.snapshot_active
    ));
    for b in &guard.blockers {
        report.push_str(&format!("  [{}] {}: {}\r\n", b.level, b.title, b.detail));
    }

    report.push_str("\r\n--- 目标固件与备份 ---\r\n");
    if let Some(a) = &snap.artifact {
        report.push_str(&format!(
            "固件: {} ({} bytes, {}) | $FID: {} | SHA-256: {}\r\n",
            a.file_name,
            a.size_bytes,
            a.image_kind,
            a.detected_fid.as_deref().unwrap_or("-"),
            a.sha256
        ));
    }
    if let Some(b) = &snap.backup {
        report.push_str(&format!(
            "备份: {} ({}, {} bytes) | SHA-256: {}\r\n",
            b.path, b.scope, b.size_bytes, b.sha256
        ));
    }

    if let Some(f) = &snap.flash {
        report.push_str("\r\n--- 刷写结果 ---\r\n");
        report.push_str(&format!(
            "成功: {} | 回读一致: {} | 命令: {}\r\n{}\r\n{}\r\n",
            f.success, f.verified, f.command_line, f.stdout, f.stderr
        ));
    }

    report.push_str("\r\n--- 操作事件 ---\r\n");
    for ev in &snap.events {
        report.push_str(&format!("{} [{}] {}\r\n", ev.time, ev.level, ev.message));
    }

    let write_path = out_path.clone();
    tauri::async_runtime::spawn_blocking(move || fs::write(&write_path, report))
        .await
        .map_err(|e| GateError::with_detail("report_io", "写入诊断报告异常", e.to_string()))?
        .map_err(|e| GateError::with_detail("report_io", "写入诊断报告失败", e.to_string()))?;

    Ok(Some(out_path))
}

fn parse_semver_tuple(ver: &str) -> Option<(u64, u64, u64)> {
    let trimmed = ver.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

#[tauri::command]
pub async fn check_latest_release() -> Option<LatestReleaseInfo> {
    tauri::async_runtime::spawn_blocking(|| -> Option<LatestReleaseInfo> {
        let mut cmd = new_command(&curl_path());
        cmd.args([
            "-fsSL",
            "--max-time",
            "8",
            "-H",
            "User-Agent: SnowMod-Helper",
            "https://api.github.com/repos/snow930/SnowMod-X99-Safe-Flasher/releases/latest",
        ]);
        let out = run_with_timeout(cmd, Duration::from_secs(10)).ok()?;
        if !out.status.success() {
            return None;
        }
        let val: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
        let tag = val["tag_name"].as_str()?.trim().to_string();
        let html_url = val["html_url"]
            .as_str()
            .filter(|u| u.starts_with("https://github.com/snow930/SnowMod-X99-Safe-Flasher/"))
            .unwrap_or("https://github.com/snow930/SnowMod-X99-Safe-Flasher/releases/latest")
            .to_string();
        let download_url = val["assets"].as_array().and_then(|assets| {
            assets.iter().find_map(|asset| {
                let name = asset["name"].as_str()?;
                if !(name.starts_with("SnowMod-X99-Helper-") && name.ends_with(".zip")) {
                    return None;
                }
                let url = asset["browser_download_url"].as_str()?;
                url.starts_with("https://github.com/snow930/SnowMod-X99-Safe-Flasher/")
                    .then(|| url.to_string())
            })
        });
        let current = env!("CARGO_PKG_VERSION").to_string();
        let cur_tuple = parse_semver_tuple(&current)?;
        let lat_tuple = parse_semver_tuple(&tag)?;
        Some(LatestReleaseInfo {
            current_version: current,
            latest_version: tag.trim_start_matches(['v', 'V']).to_string(),
            has_update: lat_tuple > cur_tuple,
            release_url: html_url,
            download_url,
        })
    })
    .await
    .ok()
    .flatten()
}

#[cfg(target_os = "windows")]
fn open_url_native(url: &str) -> Result<(), String> {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut core::ffi::c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> *mut core::ffi::c_void;
    }
    let op: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if (res as isize) > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW 返回错误码 {}", res as isize))
    }
}

#[cfg(not(target_os = "windows"))]
fn open_url_native(_url: &str) -> Result<(), String> {
    Err("仅支持在 Windows 上打开外部链接".to_string())
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), GateError> {
    let allowed = url == "https://github.com/snow930/SnowMod-X99-Safe-Flasher/releases/latest"
        || url.starts_with("https://github.com/snow930/SnowMod-X99-Safe-Flasher/releases/")
        || url == "https://github.com/snow930/SnowMod-X99BIOS/issues/new";
    if !allowed {
        return Err(GateError::new(
            "url_rejected",
            "仅允许打开本项目的 GitHub Release 或 Issue 反馈页面",
        ));
    }
    open_url_native(&url)
        .map_err(|e| GateError::with_detail("open_url_failed", "无法打开浏览器", e))
}

#[tauri::command]
pub async fn pick_firmware_file(window: tauri::WebviewWindow) -> Result<Option<String>, GateError> {
    let hwnd = hwnd_of_window(&window);
    tauri::async_runtime::spawn_blocking(move || {
        let filter =
            "BIOS 固件 (*.bin;*.rom;*.cap;*.fd)\0*.bin;*.rom;*.cap;*.fd\0所有文件 (*.*)\0*.*\0\0";
        pick_file_dialog(hwnd, false, None, filter, "请选择本地 BIOS 固件文件", None)
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_fpt_spi_and_me_version_sample() {
        let sample = "\
Intel (R) Flash Programming Tool. Version: 9.1.40.1000
Flash Devices Found ---
    W25Q128BV ID:0xEF4018 Size: 16384KB (131072Kb)

--- Intel(R) ME Code Versions ---
BIOS Version:                  C6120.123
FW Version:                    9.1.41.3024
FPT Operation Passed
";
        let (raw, sz, disp, me) = parse_fpt_info_output(sample);
        assert!(raw.as_deref().unwrap_or("").contains("W25Q128BV"));
        assert_eq!(sz, Some(16_777_216));
        assert_eq!(disp.as_deref(), Some("W25Q128BV · 16 MB (0xEF4018)"));
        assert_eq!(me.as_deref(), Some("9.1.41.3024"));
    }

    #[test]
    fn semver_compare_works() {
        assert!(parse_semver_tuple("v0.3.1").unwrap() > parse_semver_tuple("0.3.0").unwrap());
        assert_eq!(parse_semver_tuple("v0.3.0"), parse_semver_tuple("0.3.0"));
    }

    #[test]
    fn fpt_short_arg_path_keeps_file_args_under_128_chars() {
        let fpt = Path::new("C:\\a\\bin\\FPTW64.exe");
        let dump = Path::new("C:\\a\\bak\\G3X99916_orig_20261217_165007.bin");
        assert_eq!(
            fpt_short_arg_path(fpt, dump),
            "..\\bak\\G3X99916_orig_20261217_165007.bin"
        );
        assert!(fpt_short_arg_path(fpt, dump).len() < 128);
    }

    #[test]
    fn classify_fpt_error_detects_known_signatures() {
        let (code, diag) = classify_fpt_error(
            "Error 103: There are no supported SPI flash devices installed.",
            false,
        )
        .expect("should match error 103");
        assert_eq!(code, "ERROR_103");
        assert!(diag.contains("fparts.txt"));

        assert_eq!(
            classify_fpt_error("Error 284: Administrator privileges required", false).map(|x| x.0),
            Some("ERROR_284")
        );
        assert_eq!(
            classify_fpt_error("Error 280: Failed to disable write protection", false).map(|x| x.0),
            Some("ERROR_280_LOCKED")
        );
        assert_eq!(
            classify_fpt_error("Error 201: Unable to load driver pmxdrv.sys", false).map(|x| x.0),
            Some("DRIVER_BLOCKED")
        );
        assert_eq!(
            classify_fpt_error("Windows error 1275: driver was blocked from loading", false)
                .map(|x| x.0),
            Some("DRIVER_BLOCKED")
        );
        assert!(classify_fpt_error("FPT Operation Passed", true).is_none());
    }
}
