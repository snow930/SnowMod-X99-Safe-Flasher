//! Session state, snapshots and the pure gate evaluator.
//!
//! All facts that a flash is allowed to depend on live here in Rust. The frontend only
//! renders the `Snapshot`; it never supplies `detected_fid`, `me_locked` or hashes.

use crate::gpu_preset::{GpuInfo, PresetRecommendation};
use serde::Serialize;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Default)]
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
    pub memory_type: Option<String>,
    pub gpus: Vec<GpuInfo>,
    /// UEFI | LEGACY | UNKNOWN
    pub firmware_type: String,
    /// GPT | MBR | UNKNOWN
    pub system_disk_style: String,
    pub preset_recommendation: Option<PresetRecommendation>,
    pub windows_version: String,
    pub spi_chip: String,
    pub spi_size_bytes: Option<u64>,
    pub spi_chip_display: Option<String>,
    pub me_version: String,
    /// UNLOCKED | FD_LOCKED | UNKNOWN (default is UNKNOWN, never optimistic)
    pub me_status: String,
    pub fid: Option<String>,
    pub fid_offset_hex: Option<String>,
    pub probe_dump_path: Option<String>,
    pub current_bios_has_306f2: Option<bool>,
    pub current_bios_turbo_summary: Option<String>,
    pub current_bios_rebar_mode: Option<String>,
    pub mcupdate_dll_active: bool,
    pub raw_fpt_output: String,
    pub fpt_error_code: Option<String>,
    pub fpt_diagnosis: Option<String>,
    pub probed_at: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactView {
    pub path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub detected_fid: Option<String>,
    pub fid_offset_hex: Option<String>,
    pub is_blank_or_corrupt: bool,
    pub image_kind: String,
    pub has_ifd: bool,
    pub manifest_board_id: Option<String>,
    pub manifest_sockets: Option<u32>,
    pub manifest_expected_memory: Option<String>,
    pub shared_fid_siblings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BackupProofView {
    pub path: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub timestamp: String,
    pub restore_bat_path: Option<String>,
    pub scope: String,
    pub reused: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FlashOutcomeView {
    pub success: bool,
    pub verified: bool,
    pub command_line: String,
    pub stdout: String,
    pub stderr: String,
    pub fpt_error_code: Option<String>,
    pub fpt_diagnosis: Option<String>,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GateView {
    pub id: String,
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventView {
    pub time: String,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub stage: String,
    pub probe: Option<HardwareProbeResult>,
    pub artifact: Option<ArtifactView>,
    pub backup: Option<BackupProofView>,
    pub flash_mode: String,
    pub me_locked: bool,
    pub fid_matched: bool,
    pub fid_override_acknowledged: bool,
    pub unlock_token: Option<String>,
    pub gates: Vec<GateView>,
    pub armed: bool,
    pub can_flash: bool,
    pub next_action: String,
    pub flash: Option<FlashOutcomeView>,
    pub events: Vec<EventView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GateError {
    pub code: String,
    pub message: String,
    pub detail: Option<String>,
}

impl GateError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
            detail: None,
        }
    }
    pub fn with_detail(code: &str, message: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
            detail: Some(detail.into()),
        }
    }
}

#[derive(Debug)]
pub struct Session {
    pub probe: Option<HardwareProbeResult>,
    pub artifact: Option<ArtifactView>,
    pub backup: Option<BackupProofView>,
    pub flash_mode: String,
    pub fid_override_acknowledged: bool,
    pub armed: bool,
    pub flash: Option<FlashOutcomeView>,
    pub events: Vec<EventView>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Self {
            probe: None,
            artifact: None,
            backup: None,
            flash_mode: "BIOS_ONLY".to_string(),
            fid_override_acknowledged: false,
            armed: false,
            flash: None,
            events: Vec::new(),
        }
    }

    pub fn me_locked(&self) -> bool {
        self.probe
            .as_ref()
            .map(|p| !p.me_status.eq_ignore_ascii_case("UNLOCKED"))
            .unwrap_or(true)
    }

    pub fn stage(&self) -> &'static str {
        if let Some(f) = &self.flash {
            if f.success && f.verified {
                "complete"
            } else {
                "failed"
            }
        } else if self.armed {
            "armed"
        } else if self.backup.is_some() {
            "backupVerified"
        } else if self.artifact.is_some() {
            "artifactBound"
        } else if self.probe.is_some() {
            "probed"
        } else {
            "new"
        }
    }

    pub fn push_event(&mut self, level: &str, message: impl Into<String>) {
        self.events.push(EventView {
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            level: level.to_string(),
            message: message.into(),
        });
        if self.events.len() > 200 {
            self.events.remove(0);
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let gates = build_gates(self);
        let prerequisites_ok = gates.iter().all(|g| g.ok);
        let can_flash = prerequisites_ok && self.armed && self.flash.is_none();
        let next_action = if self.flash.is_some() {
            "查看刷写结果与刷后核验清单"
        } else if self.armed {
            "点击按钮执行安全刷写"
        } else if self.backup.is_some() {
            "核对安全检查并输入确认码解锁"
        } else if self.artifact.is_some() {
            "备份当前 BIOS 并双向校验"
        } else if self.probe.is_some() {
            "选择或导入目标固件（02 固件校验）"
        } else {
            "执行只读硬件检测"
        };
        Snapshot {
            stage: self.stage().to_string(),
            probe: self.probe.clone(),
            artifact: self.artifact.clone(),
            backup: self.backup.clone(),
            flash_mode: self.flash_mode.clone(),
            me_locked: self.me_locked(),
            fid_matched: fid_exact_match(self),
            fid_override_acknowledged: self.fid_override_acknowledged,
            unlock_token: expected_unlock_token(self),
            gates,
            armed: self.armed,
            can_flash,
            next_action: next_action.to_string(),
            flash: self.flash.clone(),
            events: self.events.clone(),
        }
    }
}

/// Returns true iff both motherboard $FID and firmware $FID are present and equal (case-insensitive).
pub fn fid_exact_match(s: &Session) -> bool {
    match (&s.probe, &s.artifact) {
        (Some(p), Some(a)) => match (&p.fid, &a.detected_fid) {
            (Some(pf), Some(af)) if !pf.is_empty() && !af.is_empty() => pf.eq_ignore_ascii_case(af),
            _ => false,
        },
        _ => false,
    }
}

/// Computes the confirmation token required by `arm_flash`, or None if $FID gate is not satisfied.
pub fn expected_unlock_token(s: &Session) -> Option<String> {
    let artifact = s.artifact.as_ref()?;
    if fid_exact_match(s) {
        return s.probe.as_ref().and_then(|p| p.fid.clone());
    }
    if s.fid_override_acknowledged {
        return artifact
            .detected_fid
            .clone()
            .filter(|v| !v.is_empty())
            .or_else(|| {
                s.probe
                    .as_ref()
                    .and_then(|p| p.fid.clone())
                    .filter(|v| !v.is_empty())
            })
            .or_else(|| Some("CONFIRM".to_string()));
    }
    None
}

fn is_standard_spi_size(size: u64) -> bool {
    size >= 1_048_576 && size.is_power_of_two() && size <= 67_108_864
}

fn evaluate_image_mode(s: &Session) -> (bool, String) {
    let Some(a) = s.artifact.as_ref() else {
        return (false, "尚未绑定目标固件".to_string());
    };
    if !is_standard_spi_size(a.size_bytes) {
        return (
            false,
            format!(
                "固件体积 {} 字节非标准 SPI 镜像（标准为 8 MB / 16 MB），已拦截",
                a.size_bytes
            ),
        );
    }
    let is_8m_bios_only = a.size_bytes == 8_388_608 && !a.has_ifd;
    let expected_full_size = s
        .probe
        .as_ref()
        .and_then(|p| p.spi_size_bytes)
        .unwrap_or(16_777_216);
    let is_full_rom =
        a.size_bytes == expected_full_size && (a.has_ifd || a.size_bytes >= 16_777_216);

    if is_8m_bios_only && s.flash_mode == "FULL" {
        return (
            false,
            "8 MB 纯 BIOS 区镜像禁止使用「整片刷写」模式，请切回「仅刷 BIOS 区」".to_string(),
        );
    }
    if is_full_rom && s.flash_mode != "FULL" {
        return (
            false,
            "整片镜像含 IFD/ME，禁止在「仅刷 BIOS 区」模式下刷入；请改选 8 MB BIOS 区镜像，或确认无 ME 锁后切至「整片刷写」".to_string(),
        );
    }
    if !is_8m_bios_only && !is_full_rom {
        return (
            false,
            format!(
                "固件结构或容量异常（{} 字节，IFD={}，预期整片={} 字节），已拒绝刷写",
                a.size_bytes, a.has_ifd, expected_full_size
            ),
        );
    }
    (
        true,
        format!(
            "{} 与当前刷写模式 {} 匹配",
            if is_full_rom {
                "整片镜像"
            } else {
                "8 MB BIOS 区镜像"
            },
            s.flash_mode
        ),
    )
}

fn evaluate_hardware_compat(s: &Session) -> (bool, String) {
    let Some(p) = s.probe.as_ref() else {
        return (false, "等待硬件检测结果".to_string());
    };
    let Some(a) = s.artifact.as_ref() else {
        return (false, "尚未绑定目标固件".to_string());
    };
    if let Some(exp_sockets) = a.manifest_sockets {
        if p.socket_count > 0 && exp_sockets != p.socket_count as u32 {
            return (
                false,
                format!(
                    "CPU 路数不兼容：实机 {} 路，所选固件适用于 {} 路主板",
                    p.socket_count, exp_sockets
                ),
            );
        }
    }
    if let (Some(exp_mem), Some(real_mem)) = (
        a.manifest_expected_memory.as_deref(),
        p.memory_type.as_deref(),
    ) {
        let exp_upper = exp_mem.to_ascii_uppercase();
        let real_upper = real_mem.to_ascii_uppercase();
        if (exp_upper == "DDR3" || exp_upper == "DDR4")
            && (real_upper == "DDR3" || real_upper == "DDR4")
            && exp_upper != real_upper
        {
            return (
                false,
                format!(
                    "内存代际冲突：实机为 {}，但所选固件仅支持 {}，已禁止刷写",
                    real_upper, exp_upper
                ),
            );
        }
    }
    if !a.shared_fid_siblings.is_empty() {
        return (
            true,
            format!(
                "路数与内存兼容；注意：此 $FID 与多款兄弟板共用（{}），务必核对 PCB 丝印",
                a.shared_fid_siblings.join(" / ")
            ),
        );
    }
    (true, "单/双路拓扑与内存规格未见冲突".to_string())
}

/// Pure gate evaluator. No I/O, no parameters from the frontend.
pub fn build_gates(s: &Session) -> Vec<GateView> {
    let probe_ok = s.probe.is_some();
    let fid_matched = fid_exact_match(s);
    let fid_ok = s.artifact.is_some() && (fid_matched || s.fid_override_acknowledged);
    let pf_label = s
        .probe
        .as_ref()
        .and_then(|p| p.fid.as_deref())
        .filter(|v| !v.is_empty())
        .unwrap_or("未读到");
    let af_label = s
        .artifact
        .as_ref()
        .and_then(|a| a.detected_fid.as_deref())
        .filter(|v| !v.is_empty())
        .unwrap_or("未检出");
    let fid_detail = if s.artifact.is_none() {
        "尚未选择或绑定待刷固件".to_string()
    } else if fid_matched {
        format!(
            "主板 {} = 固件 {}（仍请核对 PCB 丝印，防同 $FID 兄弟板混刷）",
            pf_label, af_label
        )
    } else if s.fid_override_acknowledged {
        format!(
            "已人工确认跨 $FID 刷写（主板 {} → 固件 {}）",
            pf_label, af_label
        )
    } else {
        format!(
            "主板 {} ≠ 固件 {}（$FID 随固件版本变化，若已肉眼核对 PCB 丝印一致，请在下方勾选跨版本确认）",
            pf_label, af_label
        )
    };
    let artifact_ok = s
        .artifact
        .as_ref()
        .map(|a| !a.is_blank_or_corrupt && a.size_bytes > 0 && !a.sha256.is_empty())
        .unwrap_or(false);

    let (image_mode_ok, image_mode_detail) = evaluate_image_mode(s);
    let (compat_ok, compat_detail) = evaluate_hardware_compat(s);

    let expected_full_backup = s
        .probe
        .as_ref()
        .and_then(|p| p.spi_size_bytes)
        .unwrap_or(16_777_216);
    let (backup_ok, backup_detail) = match s.backup.as_ref() {
        None => (false, "尚未完成当前 BIOS 备份".to_string()),
        Some(b) if b.size_bytes == 0 || b.sha256.is_empty() => {
            (false, "备份凭证无效，请重新执行备份".to_string())
        }
        Some(b)
            if s.flash_mode == "FULL"
                && (!b.scope.eq_ignore_ascii_case("FULL")
                    || b.size_bytes != expected_full_backup) =>
        {
            (
                false,
                format!(
                    "整片刷写前必须完成 {} MB 整片备份（保护原机 ME 与网卡 MAC）",
                    expected_full_backup / 1_048_576
                ),
            )
        }
        Some(b) => (
            true,
            format!(
                "两次回读 SHA-256 一致（{}，{}）",
                if b.scope.eq_ignore_ascii_case("FULL") {
                    "整片备份"
                } else {
                    "BIOS 区备份"
                },
                if b.reused {
                    "已复用本地备份"
                } else {
                    "本次新备份"
                }
            ),
        ),
    };

    let mode_ok = !(s.me_locked() && s.flash_mode == "FULL");

    vec![
        GateView {
            id: "probe".into(),
            label: "只读硬件检测完成".into(),
            ok: probe_ok,
            detail: if probe_ok {
                "已取得 SMBIOS 与 FPT 只读信息".into()
            } else {
                "尚未完成只读检测".into()
            },
        },
        GateView {
            id: "fid".into(),
            label: "$FID 核验（随固件版本变化）".into(),
            ok: fid_ok,
            detail: fid_detail,
        },
        GateView {
            id: "artifact".into(),
            label: "固件完整性校验".into(),
            ok: artifact_ok,
            detail: if artifact_ok {
                "镜像非空白且已计算 SHA-256".into()
            } else {
                "未选择或未校验固件".into()
            },
        },
        GateView {
            id: "image_mode".into(),
            label: "镜像结构与刷写范围匹配".into(),
            ok: image_mode_ok,
            detail: image_mode_detail,
        },
        GateView {
            id: "hardware_compat".into(),
            label: "单/双路与内存代数兼容".into(),
            ok: compat_ok,
            detail: compat_detail,
        },
        GateView {
            id: "backup".into(),
            label: "当前 BIOS 备份双向校验".into(),
            ok: backup_ok,
            detail: backup_detail,
        },
        GateView {
            id: "mode".into(),
            label: "刷写模式与 ME 锁".into(),
            ok: mode_ok,
            detail: if mode_ok {
                format!("当前模式 {}", s.flash_mode)
            } else {
                "ME / FD 已锁定或状态未知，保守禁用整片刷写".into()
            },
        },
    ]
}

#[derive(Default)]
pub struct AppState {
    pub session: Mutex<Session>,
    pub is_flashing: AtomicBool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe_with_fid(fid: &str) -> HardwareProbeResult {
        HardwareProbeResult {
            fid: Some(fid.to_string()),
            me_status: "UNLOCKED".to_string(),
            socket_count: 1,
            memory_type: Some("DDR4".to_string()),
            ..Default::default()
        }
    }

    fn artifact_with_fid(fid: &str) -> ArtifactView {
        ArtifactView {
            detected_fid: Some(fid.to_string()),
            sha256: "a".repeat(64),
            size_bytes: 8_388_608,
            is_blank_or_corrupt: false,
            image_kind: "8MB_BIOS_ONLY".to_string(),
            has_ifd: false,
            ..Default::default()
        }
    }

    fn backup() -> BackupProofView {
        BackupProofView {
            sha256: "b".repeat(64),
            size_bytes: 8_388_608,
            scope: "BIOS_ONLY".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn fresh_session_blocks_and_stage_new() {
        let s = Session::new();
        assert_eq!(s.stage(), "new");
        assert!(build_gates(&s).iter().any(|g| g.id == "probe" && !g.ok));
        assert!(!s.snapshot().can_flash);
    }

    #[test]
    fn fid_mismatch_is_blocked() {
        let mut s = Session::new();
        s.probe = Some(probe_with_fid("AAA"));
        s.artifact = Some(artifact_with_fid("BBB"));
        let g = build_gates(&s).into_iter().find(|g| g.id == "fid").unwrap();
        assert!(!g.ok);
    }

    #[test]
    fn all_gates_ok_still_requires_armed() {
        let mut s = Session::new();
        s.probe = Some(probe_with_fid("AAA"));
        s.artifact = Some(artifact_with_fid("AAA"));
        s.backup = Some(backup());
        assert!(build_gates(&s).iter().all(|g| g.ok));
        assert!(!s.snapshot().can_flash);
        s.armed = true;
        assert!(s.snapshot().can_flash);
    }

    #[test]
    fn me_locked_blocks_full_mode() {
        let mut s = Session::new();
        let mut p = probe_with_fid("AAA");
        p.me_status = "FD_LOCKED".to_string();
        s.probe = Some(p);
        s.artifact = Some(artifact_with_fid("AAA"));
        s.backup = Some(backup());
        s.flash_mode = "FULL".to_string();
        let g = build_gates(&s)
            .into_iter()
            .find(|g| g.id == "mode")
            .unwrap();
        assert!(!g.ok);
        s.flash_mode = "BIOS_ONLY".to_string();
        let g2 = build_gates(&s)
            .into_iter()
            .find(|g| g.id == "mode")
            .unwrap();
        assert!(g2.ok);
    }

    #[test]
    fn fid_mismatch_passes_when_override_acknowledged() {
        let mut s = Session::new();
        s.probe = Some(probe_with_fid("AAA"));
        s.artifact = Some(artifact_with_fid("BBB"));
        assert!(!build_gates(&s).iter().find(|g| g.id == "fid").unwrap().ok);
        assert_eq!(expected_unlock_token(&s), None);

        s.fid_override_acknowledged = true;
        assert!(build_gates(&s).iter().find(|g| g.id == "fid").unwrap().ok);
        assert_eq!(expected_unlock_token(&s).as_deref(), Some("BBB"));
    }

    #[test]
    fn fid_missing_passes_when_override_acknowledged() {
        let mut s = Session::new();
        s.probe = Some(HardwareProbeResult {
            me_status: "UNLOCKED".to_string(),
            ..Default::default()
        });
        s.artifact = Some(ArtifactView {
            sha256: "a".repeat(64),
            size_bytes: 8_388_608,
            image_kind: "8MB_BIOS_ONLY".to_string(),
            is_blank_or_corrupt: false,
            ..Default::default()
        });
        assert!(!build_gates(&s).iter().find(|g| g.id == "fid").unwrap().ok);
        assert_eq!(expected_unlock_token(&s), None);

        s.fid_override_acknowledged = true;
        assert!(build_gates(&s).iter().find(|g| g.id == "fid").unwrap().ok);
        assert_eq!(expected_unlock_token(&s).as_deref(), Some("CONFIRM"));
    }

    #[test]
    fn eight_mb_blocks_full_mode() {
        let mut s = Session::new();
        s.probe = Some(probe_with_fid("AAA"));
        s.artifact = Some(artifact_with_fid("AAA"));
        s.flash_mode = "FULL".to_string();
        let g = build_gates(&s)
            .into_iter()
            .find(|g| g.id == "image_mode")
            .unwrap();
        assert!(!g.ok);
    }

    #[test]
    fn sixteen_mb_blocks_bios_only_mode() {
        let mut s = Session::new();
        s.probe = Some(probe_with_fid("AAA"));
        s.artifact = Some(ArtifactView {
            detected_fid: Some("AAA".to_string()),
            sha256: "a".repeat(64),
            size_bytes: 16_777_216,
            image_kind: "16MB_FULL".to_string(),
            has_ifd: true,
            ..Default::default()
        });
        s.flash_mode = "BIOS_ONLY".to_string();
        let g = build_gates(&s)
            .into_iter()
            .find(|g| g.id == "image_mode")
            .unwrap();
        assert!(!g.ok);

        s.flash_mode = "FULL".to_string();
        let g2 = build_gates(&s)
            .into_iter()
            .find(|g| g.id == "image_mode")
            .unwrap();
        assert!(g2.ok);
    }

    #[test]
    fn unknown_me_blocks_full_mode() {
        let mut s = Session::new();
        let mut p = probe_with_fid("AAA");
        p.me_status = "UNKNOWN".to_string();
        s.probe = Some(p);
        s.flash_mode = "FULL".to_string();
        let g = build_gates(&s)
            .into_iter()
            .find(|g| g.id == "mode")
            .unwrap();
        assert!(!g.ok);
    }

    #[test]
    fn four_mb_non_standard_bios_only_blocked() {
        let mut s = Session::new();
        s.probe = Some(probe_with_fid("AAA"));
        s.artifact = Some(ArtifactView {
            detected_fid: Some("AAA".to_string()),
            sha256: "a".repeat(64),
            size_bytes: 4_194_304,
            image_kind: "OTHER".to_string(),
            has_ifd: false,
            ..Default::default()
        });
        let g = build_gates(&s)
            .into_iter()
            .find(|g| g.id == "image_mode")
            .unwrap();
        assert!(!g.ok);
    }

    #[test]
    fn full_mode_requires_full_backup_scope() {
        let mut s = Session::new();
        s.probe = Some(probe_with_fid("AAA"));
        s.artifact = Some(ArtifactView {
            detected_fid: Some("AAA".to_string()),
            sha256: "a".repeat(64),
            size_bytes: 16_777_216,
            image_kind: "16MB_FULL".to_string(),
            has_ifd: true,
            ..Default::default()
        });
        s.flash_mode = "FULL".to_string();
        s.backup = Some(backup());
        let g = build_gates(&s)
            .into_iter()
            .find(|g| g.id == "backup")
            .unwrap();
        assert!(!g.ok);

        s.backup = Some(BackupProofView {
            sha256: "b".repeat(64),
            size_bytes: 16_777_216,
            scope: "FULL".to_string(),
            ..Default::default()
        });
        let g2 = build_gates(&s)
            .into_iter()
            .find(|g| g.id == "backup")
            .unwrap();
        assert!(g2.ok);
    }

    #[test]
    fn socket_mismatch_blocks_flash() {
        let mut s = Session::new();
        s.probe = Some(probe_with_fid("AAA"));
        let mut a = artifact_with_fid("AAA");
        a.manifest_sockets = Some(2);
        s.artifact = Some(a);
        let g = build_gates(&s)
            .into_iter()
            .find(|g| g.id == "hardware_compat")
            .unwrap();
        assert!(!g.ok);
    }

    #[test]
    fn memory_type_mismatch_blocks_flash() {
        let mut s = Session::new();
        s.probe = Some(probe_with_fid("AAA"));
        let mut a = artifact_with_fid("AAA");
        a.manifest_expected_memory = Some("DDR3".to_string());
        s.artifact = Some(a);
        let g = build_gates(&s)
            .into_iter()
            .find(|g| g.id == "hardware_compat")
            .unwrap();
        assert!(!g.ok);
    }
}
