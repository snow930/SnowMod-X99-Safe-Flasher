//! CPU microcode diagnostics, Microsoft-signed Win11 bypass toggle, and 2-second all-core turbo test.

use crate::guardrails::{compute_file_sha256, data_root, new_command, run_with_timeout};
use chrono::Local;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrocodeStatus {
    pub cpu_identifier: String,
    pub cpuid_signature: Option<String>,
    pub cpu_arch_kind: String,
    pub bios_microcode_rev: Option<String>,
    pub live_microcode_rev: Option<String>,
    pub bios_microcode_zero: Option<bool>,
    pub live_microcode_zero: Option<bool>,
    pub dll_state: String,
    pub backup_exists: bool,
    pub needs_reboot: bool,
    pub verdict_level: String,
    pub verdict_title: String,
    pub verdict_detail: String,
    pub recommended_action: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurboSampleResult {
    pub thread_count: usize,
    pub base_mhz: u32,
    pub peak_all_core_mhz: u32,
    pub peak_perf_pct: f64,
    pub boost_ratio: f64,
    pub likely_unlocked: bool,
    pub summary: String,
    pub sampled_at: String,
}

/// Parses `"Intel64 Family 6 Model 63 Stepping 2"` -> `0x306F2`.
pub fn parse_cpuid_signature(identifier: &str) -> Option<u32> {
    let mut parts = identifier.split_whitespace();
    let mut family: Option<u32> = None;
    let mut model: Option<u32> = None;
    let mut stepping: Option<u32> = None;
    while let Some(tok) = parts.next() {
        if tok.eq_ignore_ascii_case("Family") {
            family = parts.next().and_then(|v| v.parse::<u32>().ok());
        } else if tok.eq_ignore_ascii_case("Model") {
            model = parts.next().and_then(|v| v.parse::<u32>().ok());
        } else if tok.eq_ignore_ascii_case("Stepping") {
            stepping = parts.next().and_then(|v| v.parse::<u32>().ok());
        }
    }
    let f = family?;
    let m = model?;
    let s = stepping?;
    let ext_family = if f > 0xF { f.saturating_sub(0xF) } else { 0 };
    let base_family = f.min(0xF);
    let ext_model = (m >> 4) & 0xF;
    let base_model = m & 0xF;
    Some(
        (ext_family << 20) | (ext_model << 16) | (base_family << 8) | (base_model << 4) | (s & 0xF),
    )
}

/// Parses Windows registry `Update Revision` / `Previous Update Revision` (4-byte or 8-byte LE).
pub fn parse_microcode_rev_bytes(bytes: &[u8]) -> Option<u32> {
    if bytes.len() >= 8 {
        let lo = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let hi = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        Some(if hi != 0 { hi } else { lo })
    } else if bytes.len() >= 4 {
        Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    } else {
        None
    }
}

pub fn format_rev_hex(rev: u32) -> String {
    format!("0x{:02X}", rev)
}

fn system32_dir() -> PathBuf {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
    PathBuf::from(root).join("System32")
}

fn intel_dll_path() -> PathBuf {
    system32_dir().join("mcupdate_GenuineIntel.dll")
}

fn amd_dll_path() -> PathBuf {
    system32_dir().join("mcupdate_AuthenticAMD.dll")
}

fn sys_orig_backup_path() -> PathBuf {
    system32_dir().join("mcupdate_GenuineIntel.dll.intel_orig")
}

fn legacy_bak_path() -> PathBuf {
    system32_dir().join("mcupdate_GenuineIntel.dll.snowmod_bak")
}

fn local_orig_backup_path() -> PathBuf {
    data_root()
        .join("bak")
        .join("mcupdate_GenuineIntel.dll.intel_orig")
}

#[derive(Default)]
struct CpuRegistryInfo {
    identifier: String,
    bios_rev: Option<u32>,
    live_rev: Option<u32>,
    nominal_mhz: Option<u32>,
}

#[cfg(target_os = "windows")]
fn read_cpu_registry_info() -> CpuRegistryInfo {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(
            h_key: *mut core::ffi::c_void,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut *mut core::ffi::c_void,
        ) -> i32;
        fn RegQueryValueExW(
            h_key: *mut core::ffi::c_void,
            lp_value_name: *const u16,
            lp_reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> i32;
        fn RegCloseKey(h_key: *mut core::ffi::c_void) -> i32;
    }

    const HKEY_LOCAL_MACHINE: *mut core::ffi::c_void =
        (0x8000_0002_u32 as i32 as isize) as *mut core::ffi::c_void;
    const KEY_READ: u32 = 0x0002_0019;

    fn query_bytes(hkey: *mut core::ffi::c_void, name: &str) -> Option<(u32, Vec<u8>)> {
        let wname: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut reg_type: u32 = 0;
        let mut size: u32 = 0;
        let st = unsafe {
            RegQueryValueExW(
                hkey,
                wname.as_ptr(),
                std::ptr::null_mut(),
                &mut reg_type,
                std::ptr::null_mut(),
                &mut size,
            )
        };
        if st != 0 || size == 0 || size > 4096 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let st2 = unsafe {
            RegQueryValueExW(
                hkey,
                wname.as_ptr(),
                std::ptr::null_mut(),
                &mut reg_type,
                buf.as_mut_ptr(),
                &mut size,
            )
        };
        if st2 != 0 {
            return None;
        }
        buf.truncate(size as usize);
        Some((reg_type, buf))
    }

    let subkey: Vec<u16> = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0\0"
        .encode_utf16()
        .collect();
    let mut hkey: *mut core::ffi::c_void = std::ptr::null_mut();
    let st = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if st != 0 || hkey.is_null() {
        return CpuRegistryInfo::default();
    }

    let mut info = CpuRegistryInfo::default();
    if let Some((_, raw)) = query_bytes(hkey, "Identifier") {
        let u16s: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&w| w != 0)
            .collect();
        info.identifier = String::from_utf16_lossy(&u16s).trim().to_string();
    }
    if let Some((_, raw)) = query_bytes(hkey, "Previous Update Revision") {
        info.bios_rev = parse_microcode_rev_bytes(&raw);
    }
    if let Some((_, raw)) = query_bytes(hkey, "Update Revision") {
        info.live_rev = parse_microcode_rev_bytes(&raw);
    }
    if let Some((_, raw)) = query_bytes(hkey, "~MHz") {
        if raw.len() >= 4 {
            let mhz = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
            if mhz > 100 && mhz < 10_000 {
                info.nominal_mhz = Some(mhz);
            }
        }
    }

    unsafe {
        RegCloseKey(hkey);
    }
    info
}

#[cfg(not(target_os = "windows"))]
fn read_cpu_registry_info() -> CpuRegistryInfo {
    CpuRegistryInfo::default()
}

/// Verdict for the `bios_zero == Some(false)` branch.
///
/// The registry values only describe the microcode revision Windows recorded; they
/// are NOT a measurement of the MSR 0x8B gate that A134C001 reads once during DXE.
/// On a cold boot the gate can pass (ucode == 0) and write the turbo ratios before
/// Windows later loads its 0x306F2 microcode — the measured all-core turbo stays
/// unlocked. So never return an `error` here; ask for the 2-second turbo test.
pub fn microcode_loaded_verdict(bios_str: &str, live_str: &str) -> (&'static str, String, String) {
    (
        "warn",
        format!(
            "微码读数非零（BIOS {} / 系统 {}）· 请以全核实测为准",
            bios_str, live_str
        ),
        format!(
            "注册表里的微码读数（{}）只是 Windows 的记录，不是硬件实测，不代表鸡血失效。请点右侧「测全核睿频 (2s)」确认：有拉升即已生效；没拉升，再确认固件已删 0x306F2，点「启用微码安全旁路」并重启后复测。",
            live_str
        ),
    )
}

pub fn inspect_microcode_status(just_changed: bool) -> MicrocodeStatus {
    let reg = read_cpu_registry_info();
    let sig_num = parse_cpuid_signature(&reg.identifier);
    let cpuid_signature = sig_num.map(|s| format!("0x{:X}", s));
    let cpu_arch_kind = match sig_num {
        Some(0x306F2) => "HASWELL_EP_V3".to_string(),
        Some(0x406F1) | Some(0x406F0) => "BROADWELL_EP_V4".to_string(),
        _ => "OTHER".to_string(),
    };

    let bios_microcode_rev = reg.bios_rev.map(format_rev_hex);
    let live_microcode_rev = reg.live_rev.map(format_rev_hex);
    let bios_zero = reg.bios_rev.map(|r| r == 0);
    let live_zero = reg.live_rev.map(|r| r == 0);

    let intel_path = intel_dll_path();
    let amd_path = amd_dll_path();
    let backup_exists = sys_orig_backup_path().exists()
        || legacy_bak_path().exists()
        || local_orig_backup_path().exists();

    let dll_state = if !intel_path.exists() {
        "MISSING_DANGER".to_string()
    } else if amd_path.exists() {
        match (
            compute_file_sha256(&intel_path),
            compute_file_sha256(&amd_path),
        ) {
            (Ok(ih), Ok(ah)) if ih == ah => "BYPASSED_SIGNED".to_string(),
            (Ok(_), Ok(_)) => "STOCK_INTEL".to_string(),
            _ => "UNKNOWN".to_string(),
        }
    } else {
        "STOCK_INTEL".to_string()
    };

    let bios_str = bios_microcode_rev.as_deref().unwrap_or("未知");
    let live_str = live_microcode_rev.as_deref().unwrap_or("未知");

    let mut needs_reboot = false;
    let (verdict_level, verdict_title, verdict_detail, recommended_action) = if dll_state
        == "MISSING_DANGER"
    {
        (
            "error",
            "高危：系统微码 DLL 缺失".to_string(),
            "重启前请立即点击「修复缺失微码 DLL」恢复微软签名文件，避免 Win11 开机修复循环。"
                .to_string(),
            "REPAIR_MISSING",
        )
    } else if cpu_arch_kind == "BROADWELL_EP_V4" {
        let rec = if dll_state == "BYPASSED_SIGNED" {
            "RESTORE_INTEL"
        } else {
            "NONE"
        };
        (
            "info",
            "当前为 E5 v4（0x406F1），无需鸡血微码旁路".to_string(),
            "Broadwell-EP v4 不适用 0x306F2 鸡血解锁，保持原厂微码即可。".to_string(),
            rec,
        )
    } else if just_changed {
        needs_reboot = true;
        if dll_state == "BYPASSED_SIGNED" {
            (
                    "warn",
                    "微码安全旁路已写入，重启 Windows 后生效".to_string(),
                    "已使用微软签名 mcupdate_AuthenticAMD.dll 原位替换并备份原厂 DLL，请重启电脑使全核鸡血生效。"
                        .to_string(),
                    "NONE",
                )
        } else {
            (
                "warn",
                "原厂 Intel 微码已还原，重启 Windows 后生效".to_string(),
                "已还原官方原版 mcupdate_GenuineIntel.dll，重启后将按原厂微码策略运行。"
                    .to_string(),
                "NONE",
            )
        }
    } else if bios_zero == Some(true) && live_zero == Some(true) {
        let detail = if dll_state == "BYPASSED_SIGNED" {
            "BIOS 与系统阶段均未加载 0x306F2 微码，且微软签名安全旁路已就绪。".to_string()
        } else {
            "BIOS 与当前系统均未加载 0x306F2 微码（当前可直接使用全核鸡血；可按需开启安全旁路以防 Windows Update 后续覆写）。".to_string()
        };
        (
            "ok",
            "微码未加载（0x00）· 鸡血微码条件已生效".to_string(),
            detail,
            "NONE",
        )
    } else if bios_zero == Some(true) && live_zero == Some(false) {
        if dll_state == "BYPASSED_SIGNED" {
            needs_reboot = true;
            (
                "warn",
                "安全旁路已写入，请重启 Windows 生效".to_string(),
                format!(
                    "当前系统实时微码仍为 {}，但微软签名安全旁路已经就绪，重启后即可恢复 0x00。",
                    live_str
                ),
                "NONE",
            )
        } else {
            (
                "warn",
                format!("BIOS 已删微码，但被 Windows 覆盖为 {}", live_str),
                format!("注册表显示 Windows 已加载微码（{}）。门控只在 DXE 阶段读一次 MSR 0x8B：冷启若已通过，倍频早已写入，实测仍可能看到全核拉升 → 先点「测全核睿频 (2s)」确认；若已掉速，点击「启用微码安全旁路」并重启即可恢复 0x00 微码状态。", live_str),
                "ENABLE_BYPASS",
            )
        }
    } else if bios_zero == Some(false) {
        let (level, title, detail) = microcode_loaded_verdict(bios_str, live_str);
        (level, title, detail, "NONE")
    } else {
        (
            "info",
            "未读到完整微码版本信息".to_string(),
            format!("BIOS {} / 系统实时 {}", bios_str, live_str),
            "NONE",
        )
    };

    MicrocodeStatus {
        cpu_identifier: if reg.identifier.is_empty() {
            "未知 CPU".to_string()
        } else {
            reg.identifier
        },
        cpuid_signature,
        cpu_arch_kind,
        bios_microcode_rev,
        live_microcode_rev,
        bios_microcode_zero: bios_zero,
        live_microcode_zero: live_zero,
        dll_state,
        backup_exists,
        needs_reboot,
        verdict_level: verdict_level.to_string(),
        verdict_title,
        verdict_detail,
        recommended_action: recommended_action.to_string(),
    }
}

#[cfg(target_os = "windows")]
fn grant_admin_write_access(target: &Path) -> Result<(), String> {
    let sys32 = system32_dir();
    let takeown = sys32.join("takeown.exe");
    let icacls = sys32.join("icacls.exe");

    let mut c1 = new_command(&takeown);
    c1.arg("/f").arg(target).arg("/a");
    let out1 = run_with_timeout(c1, Duration::from_secs(30))?;
    if !out1.status.success() {
        return Err("修改系统文件权限失败，请右键以管理员身份运行 SnowMod 助手".to_string());
    }

    let mut c2 = new_command(&icacls);
    c2.arg(target).args(["/grant", "*S-1-5-32-544:F"]);
    let out2 = run_with_timeout(c2, Duration::from_secs(30))?;
    if !out2.status.success() {
        return Err("授予管理员写权限失败，请右键以管理员身份运行 SnowMod 助手".to_string());
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn restore_trusted_installer_acl(target: &Path) {
    let sys32 = system32_dir();
    let icacls = sys32.join("icacls.exe");

    let mut c1 = new_command(&icacls);
    c1.arg(target)
        .args(["/setowner", r"NT SERVICE\TrustedInstaller"]);
    let _ = run_with_timeout(c1, Duration::from_secs(30));

    let mut c2 = new_command(&icacls);
    c2.arg(target).args([
        "/grant:r",
        r"NT SERVICE\TrustedInstaller:F",
        "*S-1-5-18:RX",
        "*S-1-5-32-544:RX",
        "*S-1-5-32-545:RX",
    ]);
    let _ = run_with_timeout(c2, Duration::from_secs(30));
}

#[cfg(target_os = "windows")]
pub fn apply_microcode_action(action: &str) -> Result<MicrocodeStatus, String> {
    let intel = intel_dll_path();
    let amd = amd_dll_path();
    let sys_bak = sys_orig_backup_path();
    let legacy_bak = legacy_bak_path();
    let local_bak = local_orig_backup_path();

    match action {
        "enable" => {
            if !intel.exists() {
                return Err(format!(
                    "未找到 {}，请先点击「修复缺失微码 DLL」",
                    intel.display()
                ));
            }
            if !amd.exists() {
                return Err(format!(
                    "未找到 {}，无法执行微软签名原位替换",
                    amd.display()
                ));
            }
            let intel_hash = compute_file_sha256(&intel)?;
            let amd_hash = compute_file_sha256(&amd)?;
            if intel_hash == amd_hash {
                return Ok(inspect_microcode_status(false));
            }

            if let Some(parent) = local_bak.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if !sys_bak.exists() {
                let _ = fs::copy(&intel, &sys_bak);
            }
            if !local_bak.exists() {
                let _ = fs::copy(&intel, &local_bak);
            }

            let valid_backup = [&sys_bak, &local_bak].into_iter().any(|p| {
                p.exists()
                    && compute_file_sha256(p)
                        .map(|h| h != amd_hash)
                        .unwrap_or(false)
            });
            if !valid_backup {
                return Err(
                    "创建原版微码 DLL 备份失败，已中止操作（请以管理员身份运行）".to_string(),
                );
            }

            grant_admin_write_access(&intel)?;
            fs::copy(&amd, &intel).map_err(|e| format!("原位写入微软签名占位模块失败: {}", e))?;
            let new_hash = compute_file_sha256(&intel)?;
            if new_hash != amd_hash {
                return Err("原位替换后 SHA-256 校验不一致，请立即还原原版 DLL".to_string());
            }
            restore_trusted_installer_acl(&intel);
            Ok(inspect_microcode_status(true))
        }
        "restore" | "repair" => {
            let candidates = if action == "repair" {
                vec![&sys_bak, &legacy_bak, &local_bak, &amd]
            } else {
                vec![&sys_bak, &legacy_bak, &local_bak]
            };
            let src = candidates
                .into_iter()
                .find(|p| p.exists())
                .ok_or_else(|| "未找到原版 Intel 微码 DLL 备份文件，无法还原".to_string())?
                .clone();
            let expected_hash = compute_file_sha256(&src)?;

            if intel.exists() {
                grant_admin_write_access(&intel)?;
            }
            fs::copy(&src, &intel).map_err(|e| format!("复制恢复微码 DLL 失败: {}", e))?;
            let actual_hash = compute_file_sha256(&intel)?;
            if actual_hash != expected_hash {
                return Err("恢复后 SHA-256 校验失败，请检查文件完整性".to_string());
            }
            restore_trusted_installer_acl(&intel);
            Ok(inspect_microcode_status(true))
        }
        _ => Err(format!("不支持的微码操作: {}", action)),
    }
}

#[cfg(not(target_os = "windows"))]
pub fn apply_microcode_action(_action: &str) -> Result<MicrocodeStatus, String> {
    Err("仅支持在 Windows 上执行微码安全旁路".to_string())
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct PdhFmtCounterValue {
    c_status: u32,
    double_value: f64,
}

#[cfg(target_os = "windows")]
pub fn sample_all_core_turbo() -> Result<TurboSampleResult, String> {
    #[link(name = "pdh")]
    unsafe extern "system" {
        fn PdhOpenQueryW(
            sz_data_source: *const u16,
            dw_user_data: usize,
            ph_query: *mut *mut core::ffi::c_void,
        ) -> i32;
        fn PdhAddEnglishCounterW(
            h_query: *mut core::ffi::c_void,
            sz_full_counter_path: *const u16,
            dw_user_data: usize,
            ph_counter: *mut *mut core::ffi::c_void,
        ) -> i32;
        fn PdhCollectQueryData(h_query: *mut core::ffi::c_void) -> i32;
        fn PdhGetFormattedCounterValue(
            h_counter: *mut core::ffi::c_void,
            dw_format: u32,
            lpdw_type: *mut u32,
            p_value: *mut PdhFmtCounterValue,
        ) -> i32;
        fn PdhCloseQuery(h_query: *mut core::ffi::c_void) -> i32;
    }

    const PDH_FMT_DOUBLE: u32 = 0x0000_0200;

    let mut query: *mut core::ffi::c_void = std::ptr::null_mut();
    let r_open = unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) };
    if r_open != 0 || query.is_null() {
        return Err(format!("PdhOpenQueryW 失败: 0x{:08X}", r_open as u32));
    }

    let perf_path: Vec<u16> = "\\Processor Information(_Total)\\% Processor Performance\0"
        .encode_utf16()
        .collect();
    let freq_path: Vec<u16> = "\\Processor Information(_Total)\\Processor Frequency\0"
        .encode_utf16()
        .collect();
    let mut c_perf: *mut core::ffi::c_void = std::ptr::null_mut();
    let mut c_freq: *mut core::ffi::c_void = std::ptr::null_mut();

    let r_perf = unsafe { PdhAddEnglishCounterW(query, perf_path.as_ptr(), 0, &mut c_perf) };
    let r_freq = unsafe { PdhAddEnglishCounterW(query, freq_path.as_ptr(), 0, &mut c_freq) };
    if r_perf != 0 || c_perf.is_null() {
        unsafe {
            PdhCloseQuery(query);
        }
        return Err(format!(
            "PdhAddEnglishCounterW(Performance) 失败: 0x{:08X}",
            r_perf as u32
        ));
    }

    let thread_count = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut handles = Vec::with_capacity(thread_count);
    for _ in 0..thread_count {
        let stop_flag = std::sync::Arc::clone(&stop);
        handles.push(std::thread::spawn(move || {
            let mut x = 1.0001_f64;
            while !stop_flag.load(std::sync::atomic::Ordering::Relaxed) {
                for _ in 0..4096 {
                    x = (x * x + 1.0).sqrt();
                    if x > 1e6 {
                        x = 1.0001;
                    }
                }
                std::hint::black_box(x);
            }
        }));
    }

    std::thread::sleep(Duration::from_millis(250));
    unsafe {
        PdhCollectQueryData(query);
    }

    let mut max_perf = 0.0_f64;
    let mut last_freq = 0.0_f64;
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(350));
        unsafe {
            PdhCollectQueryData(query);
            let mut c_type: u32 = 0;
            let mut vp = PdhFmtCounterValue {
                c_status: 0,
                double_value: 0.0,
            };
            if PdhGetFormattedCounterValue(c_perf, PDH_FMT_DOUBLE, &mut c_type, &mut vp) == 0
                && vp.double_value > max_perf
            {
                max_perf = vp.double_value;
            }
            if r_freq == 0 && !c_freq.is_null() {
                let mut vf = PdhFmtCounterValue {
                    c_status: 0,
                    double_value: 0.0,
                };
                if PdhGetFormattedCounterValue(c_freq, PDH_FMT_DOUBLE, &mut c_type, &mut vf) == 0 {
                    last_freq = vf.double_value;
                }
            }
        }
    }

    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    for h in handles {
        let _ = h.join();
    }
    unsafe {
        PdhCloseQuery(query);
    }

    let reg_mhz = read_cpu_registry_info().nominal_mhz.map(|m| m as f64);
    let ref_mhz = if last_freq > 100.0 {
        last_freq
    } else {
        reg_mhz.unwrap_or(2300.0)
    };
    let base_mhz = ref_mhz.round() as u32;
    let peak_all_core_mhz = (ref_mhz * max_perf / 100.0).round() as u32;
    let boost_ratio = if base_mhz > 0 {
        peak_all_core_mhz as f64 / base_mhz as f64
    } else {
        1.0
    };
    let likely_unlocked = (boost_ratio >= 1.15 && peak_all_core_mhz > base_mhz + 200)
        || (boost_ratio >= 1.08 && peak_all_core_mhz >= base_mhz + 300);
    let verdict = if likely_unlocked {
        "全核睿频拉升明显（鸡血全核生效特征）"
    } else {
        "未见显著全核睿频拉升（可能未开鸡血、受功耗墙/散热限制或已运行原厂全核）"
    };
    let group_hint = if thread_count > 64 {
        "（多处理器组）"
    } else {
        ""
    };
    let summary = format!(
        "{} 线程{}满载实测 {:.2} GHz（标称 {:.2} GHz · {:.1}%）· {}",
        thread_count,
        group_hint,
        peak_all_core_mhz as f64 / 1000.0,
        base_mhz as f64 / 1000.0,
        max_perf,
        verdict
    );

    Ok(TurboSampleResult {
        thread_count,
        base_mhz,
        peak_all_core_mhz,
        peak_perf_pct: (max_perf * 10.0).round() / 10.0,
        boost_ratio: (boost_ratio * 100.0).round() / 100.0,
        likely_unlocked,
        summary,
        sampled_at: Local::now().format("%H:%M:%S").to_string(),
    })
}

#[cfg(not(target_os = "windows"))]
pub fn sample_all_core_turbo() -> Result<TurboSampleResult, String> {
    Err("仅支持在 Windows 上执行全核睿频实测".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_cpuid_haswell_and_broadwell() {
        assert_eq!(
            parse_cpuid_signature("Intel64 Family 6 Model 63 Stepping 2"),
            Some(0x306F2)
        );
        assert_eq!(
            parse_cpuid_signature("Intel64 Family 6 Model 79 Stepping 1"),
            Some(0x406F1)
        );
        assert_eq!(parse_cpuid_signature("Unknown CPU"), None);
    }

    #[test]
    fn parse_microcode_rev_4_and_8_bytes() {
        assert_eq!(parse_microcode_rev_bytes(&[0, 0, 0, 0]), Some(0));
        assert_eq!(
            parse_microcode_rev_bytes(&[0, 0, 0, 0, 0x49, 0, 0, 0]),
            Some(0x49)
        );
        assert_eq!(
            parse_microcode_rev_bytes(&[0x4F, 0, 0, 0, 0, 0, 0, 0]),
            Some(0x4F)
        );
        assert_eq!(parse_microcode_rev_bytes(&[1, 2]), None);
    }

    #[test]
    fn loaded_microcode_reading_is_warning_not_error() {
        let (level, title, detail) = microcode_loaded_verdict("0x44", "0x44");
        assert_eq!(level, "warn");
        assert!(title.contains("实测"));
        assert!(detail.contains("测全核睿频"));
        assert!(!detail.contains("3.3 GHz"));
        assert!(!detail.contains("未清除 0x306F2 微码"));
    }

    #[cfg(all(target_os = "windows", target_pointer_width = "64"))]
    #[test]
    fn pdh_fmt_counter_value_win64_size() {
        assert_eq!(std::mem::size_of::<PdhFmtCounterValue>(), 16);
    }
}
