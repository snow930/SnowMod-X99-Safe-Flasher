//! Windows kernel isolation (HVCI / Vulnerable Driver Blocklist), Secure Boot,
//! BitLocker, and legacy `pmxdrv` service pre-flight inspection and snapshot-based
//! temporary disable/restore workflow.

use crate::guardrails::data_root;
use crate::session::GateError;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[cfg(target_os = "windows")]
use crate::guardrails::{append_session_log, new_command, run_with_timeout};
#[cfg(target_os = "windows")]
use crate::startup::is_running_as_admin;
#[cfg(target_os = "windows")]
use std::path::Path;
#[cfg(target_os = "windows")]
use std::time::Duration;

#[cfg(target_os = "windows")]
const PS_TIMEOUT: Duration = Duration::from_secs(15);
#[cfg(target_os = "windows")]
const REG_HVCI_KEY: &str =
    r"HKLM\SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity";
#[cfg(target_os = "windows")]
const REG_BLOCKLIST_KEY: &str = r"HKLM\SYSTEM\CurrentControlSet\Control\CI\Config";
#[cfg(target_os = "windows")]
const REG_HVCI_VALUE: &str = "Enabled";
#[cfg(target_os = "windows")]
const REG_BLOCKLIST_VALUE: &str = "VulnerableDriverBlocklistEnable";

const SNAPSHOT_FILE_NAME: &str = "vbs_backup.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GuardBlockerItem {
    pub id: String,
    /// "error" | "warn" | "info"
    pub level: String,
    pub title: String,
    pub detail: String,
    pub auto_fixable: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SystemGuardStatus {
    pub hvci_running: bool,
    pub hvci_reg_enabled: Option<bool>,
    pub hvci_locked: bool,
    pub driver_blocklist_enabled: Option<bool>,
    pub secure_boot_enabled: Option<bool>,
    pub bitlocker_active: bool,
    pub bitlocker_volumes: Vec<String>,
    pub pmxdrv_service_present: bool,
    pub pmxdrv_service_state: Option<String>,
    pub snapshot_active: bool,
    pub snapshot_saved_at: Option<String>,
    pub can_auto_toggle: bool,
    pub has_blockers: bool,
    pub blockers: Vec<GuardBlockerItem>,
    pub needs_reboot: bool,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VbsBackupSnapshot {
    pub schema: u32,
    pub saved_at: String,
    pub hvci_enabled_existed: bool,
    pub hvci_enabled_value: Option<u32>,
    pub blocklist_existed: bool,
    pub blocklist_value: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuardActionResult {
    pub status: SystemGuardStatus,
    pub message: String,
    pub needs_reboot: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawGuardProbe {
    #[serde(default)]
    hvci_running: bool,
    #[serde(default)]
    hvci_reg_exists: bool,
    #[serde(default)]
    hvci_reg_value: Option<u32>,
    #[serde(default)]
    hvci_locked: Option<u32>,
    #[serde(default)]
    blocklist_exists: bool,
    #[serde(default)]
    blocklist_value: Option<u32>,
    #[serde(default)]
    secure_boot_value: Option<u32>,
    #[serde(default)]
    bitlocker_volumes: Vec<String>,
}

pub fn snapshot_path() -> PathBuf {
    data_root().join(SNAPSHOT_FILE_NAME)
}

fn read_snapshot_file() -> Option<VbsBackupSnapshot> {
    let raw = fs::read_to_string(snapshot_path()).ok()?;
    serde_json::from_str(&raw).ok()
}

#[cfg(target_os = "windows")]
fn write_snapshot_file(snap: &VbsBackupSnapshot) -> Result<(), GateError> {
    let path = snapshot_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let json = serde_json::to_string_pretty(snap).map_err(|e| {
        GateError::with_detail(
            "vbs_snapshot_failed",
            "序列化内核隔离快照失败",
            e.to_string(),
        )
    })?;
    fs::write(&path, json).map_err(|e| {
        GateError::with_detail(
            "vbs_snapshot_failed",
            "无法保存内核隔离原始设置快照",
            format!("{}: {}", path.display(), e),
        )
    })
}

fn parse_raw_guard_json(raw: &str) -> Result<RawGuardProbe, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(RawGuardProbe::default());
    }
    // Strip UTF-8 BOM if PowerShell emits one.
    let clean = trimmed.strip_prefix('\u{feff}').unwrap_or(trimmed);
    // Tolerate leading noise lines by locating the JSON object start.
    let json_slice = match clean.find('{') {
        Some(idx) => &clean[idx..],
        None => clean,
    };
    serde_json::from_str::<RawGuardProbe>(json_slice).map_err(|e| e.to_string())
}

fn build_blockers(
    raw: &RawGuardProbe,
    pmxdrv_present: bool,
    pmxdrv_state: Option<&str>,
) -> (Vec<GuardBlockerItem>, bool, bool) {
    let hvci_reg_enabled = raw.hvci_reg_value.map(|v| v != 0);
    let hvci_locked = raw.hvci_locked.map(|v| v != 0).unwrap_or(false);
    let blocklist_enabled = raw.blocklist_value.map(|v| v != 0);
    let secure_boot_enabled = raw.secure_boot_value.map(|v| v != 0);
    let bitlocker_active = !raw.bitlocker_volumes.is_empty();

    let mut blockers = Vec::new();
    let mut has_blockers = false;

    if raw.hvci_running || hvci_reg_enabled == Some(true) {
        has_blockers = true;
        let detail = if hvci_locked {
            "内存完整性（HVCI）已开启且被 UEFI Lock / 组策略锁定（Locked=1），无法通过注册表自动关闭；请在 BIOS 或组策略中关闭，或直接改用 FreeDOS U 盘（X_<TAG>.bat）刷写。".to_string()
        } else if raw.hvci_running {
            "内存完整性（HVCI）当前正在运行，可能会拦截 FPTW64 驱动（pmxdrv.sys）加载。可点击「临时关闭内核隔离」并重启后再刷写。".to_string()
        } else {
            "注册表中内存完整性（HVCI）已设为开启，若重启后生效会拦截 FPTW64 驱动。可点击「临时关闭内核隔离」并重启后再刷写。".to_string()
        };
        blockers.push(GuardBlockerItem {
            id: "hvci".to_string(),
            level: "error".to_string(),
            title: if hvci_locked {
                "内存完整性（HVCI）已开启且被锁定"
            } else {
                "内存完整性（HVCI）已开启"
            }
            .to_string(),
            detail,
            auto_fixable: !hvci_locked,
        });
    }

    if blocklist_enabled == Some(true) {
        has_blockers = true;
        blockers.push(GuardBlockerItem {
            id: "driver_blocklist".to_string(),
            level: "error".to_string(),
            title: "Microsoft 易受攻击的驱动程序阻止列表已开启".to_string(),
            detail: "Win11 默认会拉黑旧版 pmxdrv.sys 驱动导致 FPTW64 无法读写闪存。可点击「临时关闭内核隔离」一并关闭（需重启生效），刷完后可按快照一键恢复。".to_string(),
            auto_fixable: !hvci_locked,
        });
    }

    if secure_boot_enabled == Some(true) {
        has_blockers = true;
        blockers.push(GuardBlockerItem {
            id: "secure_boot".to_string(),
            level: "warn".to_string(),
            title: "UEFI 安全启动（Secure Boot）已开启".to_string(),
            detail: "即使关闭内核隔离并重启，开启 Secure Boot 的 Win11 仍可能拦截 2010 年的旧签名驱动 pmxdrv.sys。若仍报错，请进入 BIOS 暂时关闭 Secure Boot，或改用 FreeDOS U 盘（X_<TAG>.bat）刷写。".to_string(),
            auto_fixable: false,
        });
    }

    if bitlocker_active {
        let vols = raw.bitlocker_volumes.join(", ");
        blockers.push(GuardBlockerItem {
            id: "bitlocker".to_string(),
            level: "warn".to_string(),
            title: format!("检测到 BitLocker 驱动器加密已开启（{}）", vols),
            detail: "重启修改内核隔离或刷写 BIOS 前，请先暂停 BitLocker 保护或提前备份好 48 位恢复密钥，避免重启后卡在恢复密钥界面。".to_string(),
            auto_fixable: false,
        });
    }

    if pmxdrv_present {
        let state_label = pmxdrv_state.unwrap_or("UNKNOWN");
        blockers.push(GuardBlockerItem {
            id: "pmxdrv".to_string(),
            level: "warn".to_string(),
            title: format!("检测到残留旧服务 pmxdrv（{}）", state_label),
            detail: "上次 FPTW64 异常退出可能留下了旧驱动服务，导致驱动无法重新加载。可点击「清理残留 pmxdrv」一键停止并删除该服务。".to_string(),
            auto_fixable: true,
        });
    }

    let can_auto_toggle = !hvci_locked
        && (raw.hvci_running || hvci_reg_enabled == Some(true) || blocklist_enabled == Some(true));

    (blockers, has_blockers, can_auto_toggle)
}

#[cfg(target_os = "windows")]
fn query_raw_guard_windows() -> RawGuardProbe {
    let script = r#"
$ErrorActionPreference = 'SilentlyContinue'
$hvciRunning = $false
$dg = Get-CimInstance -Namespace root\Microsoft\Windows\DeviceGuard -ClassName Win32_DeviceGuard
if ($dg -and $dg.SecurityServicesRunning) {
  $hvciRunning = ($dg.SecurityServicesRunning -contains 2)
}
$hvciKey = Get-ItemProperty -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity'
$hvciRegExists = ($null -ne $hvciKey -and $null -ne $hvciKey.PSObject.Properties['Enabled'])
$hvciRegValue = if ($hvciRegExists) { [int]$hvciKey.Enabled } else { $null }
$hvciLocked = if ($null -ne $hvciKey -and $null -ne $hvciKey.PSObject.Properties['Locked']) { [int]$hvciKey.Locked } else { $null }

$ciKey = Get-ItemProperty -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\CI\Config'
$blocklistExists = ($null -ne $ciKey -and $null -ne $ciKey.PSObject.Properties['VulnerableDriverBlocklistEnable'])
$blocklistValue = if ($blocklistExists) { [int]$ciKey.VulnerableDriverBlocklistEnable } else { $null }

$sbKey = Get-ItemProperty -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\SecureBoot\State'
$sbValue = if ($null -ne $sbKey -and $null -ne $sbKey.PSObject.Properties['UEFISecureBootEnabled']) { [int]$sbKey.UEFISecureBootEnabled } else { $null }

$blVols = @()
if (Get-Command Get-BitLockerVolume -ErrorAction SilentlyContinue) {
  $bl = Get-BitLockerVolume | Where-Object { $_.ProtectionStatus -eq 'On' -or $_.ProtectionStatus -eq 1 }
  foreach ($v in $bl) { $blVols += [string]$v.MountPoint }
}

[PSCustomObject]@{
  hvciRunning = [bool]$hvciRunning
  hvciRegExists = [bool]$hvciRegExists
  hvciRegValue = $hvciRegValue
  hvciLocked = $hvciLocked
  blocklistExists = [bool]$blocklistExists
  blocklistValue = $blocklistValue
  secureBootValue = $sbValue
  bitlockerVolumes = $blVols
} | ConvertTo-Json -Compress
"#;

    let mut cmd = new_command(Path::new("powershell.exe"));
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        script,
    ]);
    match run_with_timeout(cmd, PS_TIMEOUT) {
        Ok(out) => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            match parse_raw_guard_json(&stdout) {
                Ok(parsed) => parsed,
                Err(e) => {
                    append_session_log("WARN", &format!("解析内核隔离检测 JSON 失败: {}", e));
                    RawGuardProbe::default()
                }
            }
        }
        Err(e) => {
            append_session_log("WARN", &format!("执行内核隔离检测失败: {}", e));
            RawGuardProbe::default()
        }
    }
}

#[cfg(target_os = "windows")]
fn query_pmxdrv_service_windows() -> (bool, Option<String>) {
    let mut cmd = new_command(Path::new("sc.exe"));
    cmd.args(["query", "pmxdrv"]);
    let Ok(out) = run_with_timeout(cmd, Duration::from_secs(5)) else {
        return (false, None);
    };
    if !out.status.success() {
        return (false, None);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let state = text.lines().find_map(|line| {
        let trimmed = line.trim();
        if trimmed.to_ascii_uppercase().starts_with("STATE") {
            let upper = trimmed.to_ascii_uppercase();
            if upper.contains("RUNNING") {
                Some("RUNNING".to_string())
            } else if upper.contains("STOPPED") {
                Some("STOPPED".to_string())
            } else if upper.contains("START_PENDING") {
                Some("START_PENDING".to_string())
            } else if upper.contains("STOP_PENDING") {
                Some("STOP_PENDING".to_string())
            } else {
                Some(trimmed.to_string())
            }
        } else {
            None
        }
    });
    (true, state)
}

#[cfg(not(target_os = "windows"))]
fn query_raw_guard_windows() -> RawGuardProbe {
    RawGuardProbe::default()
}

#[cfg(not(target_os = "windows"))]
fn query_pmxdrv_service_windows() -> (bool, Option<String>) {
    (false, None)
}

/// Returns a plain-Chinese reason if Windows kernel isolation (HVCI) or the
/// Vulnerable Driver Blocklist is actively enabled and guaranteed to block `pmxdrv.sys`.
pub fn fpt_driver_block_reason(status: &SystemGuardStatus) -> Option<String> {
    let mut reasons = Vec::new();
    if status.hvci_running {
        reasons.push("内存完整性（HVCI）正在运行");
    }
    if status.driver_blocklist_enabled == Some(true) {
        reasons.push("Microsoft 易受攻击驱动程序阻止列表已开启");
    }
    if reasons.is_empty() {
        None
    } else {
        Some(reasons.join("、"))
    }
}

pub fn inspect_system_guard() -> SystemGuardStatus {
    let raw = query_raw_guard_windows();
    let (pmxdrv_present, pmxdrv_state) = query_pmxdrv_service_windows();
    let snap = read_snapshot_file();

    let (blockers, has_blockers, can_auto_toggle) =
        build_blockers(&raw, pmxdrv_present, pmxdrv_state.as_deref());

    let hvci_reg_enabled = raw.hvci_reg_value.map(|v| v != 0);
    let hvci_locked = raw.hvci_locked.map(|v| v != 0).unwrap_or(false);
    let driver_blocklist_enabled = raw.blocklist_value.map(|v| v != 0);
    let secure_boot_enabled = raw.secure_boot_value.map(|v| v != 0);
    let bitlocker_active = !raw.bitlocker_volumes.is_empty();

    SystemGuardStatus {
        hvci_running: raw.hvci_running,
        hvci_reg_enabled,
        hvci_locked,
        driver_blocklist_enabled,
        secure_boot_enabled,
        bitlocker_active,
        bitlocker_volumes: raw.bitlocker_volumes,
        pmxdrv_service_present: pmxdrv_present,
        pmxdrv_service_state: pmxdrv_state,
        snapshot_active: snap.is_some(),
        snapshot_saved_at: snap.map(|s| s.saved_at),
        can_auto_toggle,
        has_blockers,
        blockers,
        needs_reboot: false,
        checked_at: Local::now().format("%H:%M:%S").to_string(),
    }
}

#[cfg(target_os = "windows")]
fn reg_set_dword(key: &str, name: &str, value: u32) -> Result<(), GateError> {
    let mut cmd = new_command(Path::new("reg.exe"));
    cmd.args([
        "add",
        key,
        "/v",
        name,
        "/t",
        "REG_DWORD",
        "/d",
        &value.to_string(),
        "/f",
    ]);
    let out = run_with_timeout(cmd, Duration::from_secs(10))
        .map_err(|e| GateError::with_detail("reg_exec_failed", "执行注册表命令失败", e))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return Err(GateError::with_detail(
            "reg_write_failed",
            format!("写入注册表项 {} 失败", name),
            if !stderr.is_empty() { stderr } else { stdout },
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn reg_delete_value(key: &str, name: &str) -> Result<(), GateError> {
    let mut cmd = new_command(Path::new("reg.exe"));
    cmd.args(["delete", key, "/v", name, "/f"]);
    let out = run_with_timeout(cmd, Duration::from_secs(10))
        .map_err(|e| GateError::with_detail("reg_exec_failed", "执行注册表删除命令失败", e))?;
    if !out.status.success() {
        let combined = format!(
            "{} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .to_lowercase();
        // Deleting a value that is already absent is safe to ignore.
        if !combined.contains("unable to find") && !combined.contains("找不到") {
            return Err(GateError::with_detail(
                "reg_delete_failed",
                format!("删除注册表项 {} 失败", name),
                combined.trim().to_string(),
            ));
        }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn disable_vbs_temporarily_impl() -> Result<GuardActionResult, GateError> {
    if !is_running_as_admin() {
        return Err(GateError::new(
            "admin_required",
            "临时关闭内核隔离需要管理员权限，请先点击顶部「以管理员身份重新启动」。",
        ));
    }

    let raw = query_raw_guard_windows();
    if raw.hvci_locked.map(|v| v != 0).unwrap_or(false) {
        return Err(GateError::new(
            "hvci_locked",
            "当前系统的内存完整性（HVCI）被 UEFI Lock 或组策略锁定（Locked=1），普通注册表命令无法关闭。请进入 BIOS/组策略关闭，或改用 FreeDOS U 盘（X_<TAG>.bat）刷写。",
        ));
    }

    // Protect the original snapshot: only write when no snapshot exists yet.
    if read_snapshot_file().is_none() {
        let snap = VbsBackupSnapshot {
            schema: 1,
            saved_at: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            hvci_enabled_existed: raw.hvci_reg_exists,
            hvci_enabled_value: raw.hvci_reg_value,
            blocklist_existed: raw.blocklist_exists,
            blocklist_value: raw.blocklist_value,
        };
        write_snapshot_file(&snap)?;
        append_session_log(
            "INFO",
            &format!(
                "已保存内核隔离原始快照 -> {} (HVCI={:?}, Blocklist={:?})",
                snapshot_path().display(),
                snap.hvci_enabled_value,
                snap.blocklist_value
            ),
        );
    }

    reg_set_dword(REG_HVCI_KEY, REG_HVCI_VALUE, 0)?;
    reg_set_dword(REG_BLOCKLIST_KEY, REG_BLOCKLIST_VALUE, 0)?;
    append_session_log(
        "INFO",
        "已临时关闭内存完整性（HVCI）与易受攻击驱动程序阻止列表，等待用户重启生效",
    );

    let mut status = inspect_system_guard();
    status.needs_reboot = true;
    Ok(GuardActionResult {
        status,
        message: "已保存原始设置快照并临时关闭内核隔离与驱动阻止列表。请先保存工作（如开启了 BitLocker 请先暂停保护），然后重启电脑后再进行检测/刷写。".to_string(),
        needs_reboot: true,
    })
}

#[cfg(not(target_os = "windows"))]
pub fn disable_vbs_temporarily_impl() -> Result<GuardActionResult, GateError> {
    Err(GateError::new(
        "windows_only",
        "临时关闭内核隔离仅支持在 Windows 上执行。",
    ))
}

#[cfg(target_os = "windows")]
pub fn restore_vbs_from_snapshot_impl() -> Result<GuardActionResult, GateError> {
    if !is_running_as_admin() {
        return Err(GateError::new(
            "admin_required",
            "恢复内核隔离设置需要管理员权限，请先点击顶部「以管理员身份重新启动」。",
        ));
    }

    let snap = read_snapshot_file().ok_or_else(|| {
        GateError::new(
            "vbs_snapshot_missing",
            "未找到内核隔离原始设置快照（vbs_backup.json），无需恢复或请手动在 Windows 安全中心调整。",
        )
    })?;

    if snap.hvci_enabled_existed {
        if let Some(val) = snap.hvci_enabled_value {
            reg_set_dword(REG_HVCI_KEY, REG_HVCI_VALUE, val)?;
        }
    } else {
        reg_delete_value(REG_HVCI_KEY, REG_HVCI_VALUE)?;
    }

    if snap.blocklist_existed {
        if let Some(val) = snap.blocklist_value {
            reg_set_dword(REG_BLOCKLIST_KEY, REG_BLOCKLIST_VALUE, val)?;
        }
    } else {
        reg_delete_value(REG_BLOCKLIST_KEY, REG_BLOCKLIST_VALUE)?;
    }

    let _ = fs::remove_file(snapshot_path());
    append_session_log(
        "INFO",
        &format!(
            "已按快照还原内核隔离原始设置（HVCI={:?}, Blocklist={:?}），等待用户重启生效",
            snap.hvci_enabled_value, snap.blocklist_value
        ),
    );

    let mut status = inspect_system_guard();
    status.needs_reboot = true;
    Ok(GuardActionResult {
        status,
        message: "已按原始快照恢复内核隔离与驱动阻止列表设置，并清理快照文件。请重启 Windows 使恢复生效。".to_string(),
        needs_reboot: true,
    })
}

#[cfg(not(target_os = "windows"))]
pub fn restore_vbs_from_snapshot_impl() -> Result<GuardActionResult, GateError> {
    Err(GateError::new(
        "windows_only",
        "恢复内核隔离设置仅支持在 Windows 上执行。",
    ))
}

#[cfg(target_os = "windows")]
pub fn cleanup_pmxdrv_service_impl() -> Result<GuardActionResult, GateError> {
    if !is_running_as_admin() {
        return Err(GateError::new(
            "admin_required",
            "清理残留 pmxdrv 服务需要管理员权限，请先点击顶部「以管理员身份重新启动」。",
        ));
    }

    let mut stop_cmd = new_command(Path::new("sc.exe"));
    stop_cmd.args(["stop", "pmxdrv"]);
    let _ = run_with_timeout(stop_cmd, Duration::from_secs(10));

    let mut del_cmd = new_command(Path::new("sc.exe"));
    del_cmd.args(["delete", "pmxdrv"]);
    let out = run_with_timeout(del_cmd, Duration::from_secs(10))
        .map_err(|e| GateError::with_detail("sc_exec_failed", "执行 sc delete pmxdrv 失败", e))?;
    if !out.status.success() {
        let combined = format!(
            "{} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let lower = combined.to_lowercase();
        if !lower.contains("does not exist") && !lower.contains("1060") {
            return Err(GateError::with_detail(
                "pmxdrv_delete_failed",
                "删除残留 pmxdrv 服务失败",
                combined.trim().to_string(),
            ));
        }
    }

    append_session_log("INFO", "已尝试停止并删除残留 pmxdrv 服务");
    let status = inspect_system_guard();
    Ok(GuardActionResult {
        status,
        message: "已完成残留 pmxdrv 服务清理。若服务仍显示存在，请重启 Windows 后再试。"
            .to_string(),
        needs_reboot: false,
    })
}

#[cfg(not(target_os = "windows"))]
pub fn cleanup_pmxdrv_service_impl() -> Result<GuardActionResult, GateError> {
    Err(GateError::new(
        "windows_only",
        "清理 pmxdrv 服务仅支持在 Windows 上执行。",
    ))
}

#[cfg(target_os = "windows")]
pub fn reboot_windows_now_impl() -> Result<(), GateError> {
    if !is_running_as_admin() {
        return Err(GateError::new(
            "admin_required",
            "重启电脑需要管理员权限，请先点击顶部「以管理员身份重新启动」。",
        ));
    }
    let mut cmd = new_command(Path::new("shutdown.exe"));
    cmd.args([
        "/r",
        "/t",
        "3",
        "/c",
        "SnowMod 助手：正在重启以应用内核隔离设置变更",
    ]);
    let out = run_with_timeout(cmd, Duration::from_secs(10))
        .map_err(|e| GateError::with_detail("reboot_failed", "调用系统重启失败", e))?;
    if !out.status.success() {
        let detail = format!(
            "{} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        return Err(GateError::with_detail(
            "reboot_failed",
            "调用系统重启失败",
            detail.trim().to_string(),
        ));
    }
    append_session_log("INFO", "已触发 Windows 重启（3 秒后生效）");
    Ok(())
}

#[cfg(not(target_os = "windows"))]
pub fn reboot_windows_now_impl() -> Result<(), GateError> {
    Err(GateError::new(
        "windows_only",
        "重启 Windows 仅支持在 Windows 上执行。",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_guard_json_handles_bom_and_missing_fields() {
        let raw = "\u{feff}{\"hvciRunning\":true,\"hvciRegExists\":true,\"hvciRegValue\":1}";
        let parsed = parse_raw_guard_json(raw).expect("parse should succeed");
        assert!(parsed.hvci_running);
        assert!(parsed.hvci_reg_exists);
        assert_eq!(parsed.hvci_reg_value, Some(1));
        assert_eq!(parsed.blocklist_value, None);
        assert!(parsed.bitlocker_volumes.is_empty());
    }

    #[test]
    fn parse_guard_json_handles_empty_output() {
        let parsed = parse_raw_guard_json("   ").expect("empty should yield default");
        assert!(!parsed.hvci_running);
        assert_eq!(parsed.secure_boot_value, None);
    }

    #[test]
    fn build_blockers_respects_uefi_lock() {
        let raw = RawGuardProbe {
            hvci_running: true,
            hvci_reg_exists: true,
            hvci_reg_value: Some(1),
            hvci_locked: Some(1),
            blocklist_exists: true,
            blocklist_value: Some(1),
            secure_boot_value: Some(1),
            bitlocker_volumes: vec!["C:".to_string()],
        };
        let (blockers, has_blockers, can_auto_toggle) = build_blockers(&raw, true, Some("RUNNING"));
        assert!(has_blockers);
        assert!(!can_auto_toggle);
        assert_eq!(blockers.len(), 5);
        assert!(blockers.iter().any(|b| b.id == "hvci" && !b.auto_fixable));
        assert!(blockers
            .iter()
            .any(|b| b.id == "driver_blocklist" && !b.auto_fixable));
        assert!(blockers.iter().any(|b| b.id == "bitlocker"));
        assert!(blockers.iter().any(|b| b.id == "pmxdrv" && b.auto_fixable));
    }

    #[test]
    fn build_blockers_allows_toggle_when_unlocked() {
        let raw = RawGuardProbe {
            hvci_running: false,
            hvci_reg_exists: false,
            hvci_reg_value: None,
            hvci_locked: Some(0),
            blocklist_exists: true,
            blocklist_value: Some(1),
            secure_boot_value: Some(0),
            bitlocker_volumes: vec![],
        };
        let (blockers, has_blockers, can_auto_toggle) = build_blockers(&raw, false, None);
        assert!(has_blockers);
        assert!(can_auto_toggle);
        assert_eq!(blockers.len(), 1);
        assert_eq!(blockers[0].id, "driver_blocklist");
        assert!(blockers[0].auto_fixable);
    }

    #[test]
    fn vbs_snapshot_round_trip() {
        let snap = VbsBackupSnapshot {
            schema: 1,
            saved_at: "2026-12-21 12:00:00".to_string(),
            hvci_enabled_existed: false,
            hvci_enabled_value: None,
            blocklist_existed: true,
            blocklist_value: Some(1),
        };
        let json = serde_json::to_string(&snap).expect("serialize");
        let back: VbsBackupSnapshot = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(snap, back);
    }

    #[test]
    fn fpt_driver_block_reason_detects_hvci_and_blocklist() {
        let mut status = SystemGuardStatus {
            secure_boot_enabled: Some(true),
            bitlocker_active: true,
            ..Default::default()
        };
        assert!(fpt_driver_block_reason(&status).is_none());

        status.hvci_running = true;
        let r1 = fpt_driver_block_reason(&status).expect("hvci should block");
        assert!(r1.contains("HVCI"));
        assert!(!r1.contains("阻止列表"));

        status.hvci_running = false;
        status.driver_blocklist_enabled = Some(true);
        let r2 = fpt_driver_block_reason(&status).expect("blocklist should block");
        assert!(!r2.contains("HVCI"));
        assert!(r2.contains("阻止列表"));

        status.hvci_running = true;
        let r3 = fpt_driver_block_reason(&status).expect("both should block");
        assert!(r3.contains("HVCI") && r3.contains("阻止列表"));
    }
}
