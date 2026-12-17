//! Session state, snapshots and the pure gate evaluator.
//!
//! All facts that a flash is allowed to depend on live here in Rust. The frontend only
//! renders the `Snapshot`; it never supplies `detected_fid`, `me_locked` or hashes.

use serde::Serialize;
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
    pub windows_version: String,
    pub spi_chip: String,
    pub me_version: String,
    /// UNLOCKED | FD_LOCKED | UNKNOWN (default is UNKNOWN, never optimistic)
    pub me_status: String,
    pub fid: Option<String>,
    pub fid_offset_hex: Option<String>,
    pub mcupdate_dll_active: bool,
    pub raw_fpt_output: String,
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
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BackupProofView {
    pub path: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub timestamp: String,
    pub restore_bat_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FlashOutcomeView {
    pub success: bool,
    pub verified: bool,
    pub command_line: String,
    pub stdout: String,
    pub stderr: String,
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
            .map(|p| p.me_status.eq_ignore_ascii_case("FD_LOCKED"))
            .unwrap_or(false)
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
            "确认无误后执行安全刷写"
        } else if self.backup.is_some() {
            "输入确认码并确认供电后解锁刷写"
        } else if self.artifact.is_some() {
            "执行原厂备份并双向校验"
        } else if self.probe.is_some() {
            "选择匹配的固件包（在线或本地）"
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
    let backup_ok = s
        .backup
        .as_ref()
        .map(|b| b.size_bytes > 0 && !b.sha256.is_empty())
        .unwrap_or(false);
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
            id: "backup".into(),
            label: "bak/ 原厂备份双向校验".into(),
            ok: backup_ok,
            detail: if backup_ok {
                "两次回读 SHA-256 一致，非空白".into()
            } else {
                "尚未完成原厂备份".into()
            },
        },
        GateView {
            id: "mode".into(),
            label: "刷写模式与 ME 锁".into(),
            ok: mode_ok,
            detail: if mode_ok {
                format!("当前模式 {}", s.flash_mode)
            } else {
                "ME / FD 已锁定，禁止 FULL".into()
            },
        },
    ]
}

#[derive(Default)]
pub struct AppState {
    pub session: Mutex<Session>,
}
#[cfg(test)]
mod tests {
    use super::*;

    fn probe_with_fid(fid: &str) -> HardwareProbeResult {
        HardwareProbeResult {
            fid: Some(fid.to_string()),
            me_status: "UNLOCKED".to_string(),
            ..Default::default()
        }
    }

    fn artifact_with_fid(fid: &str) -> ArtifactView {
        ArtifactView {
            detected_fid: Some(fid.to_string()),
            sha256: "a".repeat(64),
            size_bytes: 16,
            is_blank_or_corrupt: false,
            ..Default::default()
        }
    }

    fn backup() -> BackupProofView {
        BackupProofView {
            sha256: "b".repeat(64),
            size_bytes: 16,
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
            size_bytes: 16,
            is_blank_or_corrupt: false,
            ..Default::default()
        });
        assert!(!build_gates(&s).iter().find(|g| g.id == "fid").unwrap().ok);
        assert_eq!(expected_unlock_token(&s), None);

        s.fid_override_acknowledged = true;
        assert!(build_gates(&s).iter().find(|g| g.id == "fid").unwrap().ok);
        assert_eq!(expected_unlock_token(&s).as_deref(), Some("CONFIRM"));
    }
}
