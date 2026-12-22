//! GPU & boot-mode detection and preset recommendation (SWEET vs _DEF).
//!
//! Pure functions only — no OS calls here so unit tests run everywhere.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GpuInfo {
    pub name: String,
    pub pnp_device_id: String,
    pub vendor_id: Option<String>,
    pub device_id: Option<String>,
    pub driver_version: Option<String>,
    pub is_virtual: bool,
    /// MODERN_GOP | INTEL_ARC | LEGACY_NO_GOP | MINING_OR_COMPUTE | GRAY_ZONE | UNKNOWN
    pub tier: String,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PresetRecommendation {
    /// SWEET | DEF
    pub recommended_preset: String,
    /// HIGH | MEDIUM | LOW
    pub confidence: String,
    pub headline: String,
    pub reasons: Vec<String>,
    pub warnings: Vec<String>,
}

/// Extract 4-hex PCI vendor & device IDs from a Windows PNPDeviceID (case-insensitive).
pub fn parse_pci_ven_dev(pnp_device_id: &str) -> (Option<String>, Option<String>) {
    let upper = pnp_device_id.to_ascii_uppercase();
    let extract = |marker: &str| -> Option<String> {
        let start = upper.find(marker)? + marker.len();
        let slice = upper.get(start..start + 4)?;
        if slice.chars().all(|c| c.is_ascii_hexdigit()) {
            Some(slice.to_string())
        } else {
            None
        }
    };
    (extract("VEN_"), extract("DEV_"))
}

/// Detect virtual / remote display adapters that should not influence GOP decisions.
/// NOTE: Never filter "Microsoft Basic Display Adapter" — a real GPU without driver
/// shows up under that name while still carrying PCI\VEN_... in PNPDeviceID.
pub fn is_virtual_display(name: &str, pnp_device_id: &str) -> bool {
    let id_upper = pnp_device_id.trim().to_ascii_uppercase();
    if id_upper.starts_with("ROOT\\DISPLAY")
        || id_upper.starts_with("SWD\\")
        || id_upper.starts_with("DISPLAY\\")
    {
        return true;
    }

    let lower = name.to_ascii_lowercase();
    const VIRTUAL_KEYWORDS: &[&str] = &[
        "parsec",
        "iddsample",
        "virtual display",
        "oray",
        "todesk",
        "teamviewer",
        "citrix",
        "spacedesk",
        "luminoncore",
        "remote display",
        "mirage",
        "hyper-v video",
        "meta virtual",
        "sunshine",
        "virtual desktop",
    ];
    VIRTUAL_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

pub fn classify_gpu(name: &str, pnp_device_id: &str, driver_version: Option<String>) -> GpuInfo {
    let clean_name = name.trim().to_string();
    let clean_id = pnp_device_id.trim().to_string();
    let (vendor_id, device_id) = parse_pci_ven_dev(&clean_id);
    let clean_driver = driver_version
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if is_virtual_display(&clean_name, &clean_id) {
        return GpuInfo {
            name: clean_name,
            pnp_device_id: clean_id,
            vendor_id,
            device_id,
            driver_version: clean_driver,
            is_virtual: true,
            tier: "UNKNOWN".to_string(),
            note: None,
        };
    }

    let lower = clean_name.to_ascii_lowercase();
    let ven = vendor_id.as_deref().unwrap_or("");
    let mut tier = "UNKNOWN".to_string();
    let mut note: Option<String> = None;

    // 1. Server onboard / legacy display controllers (no UEFI GOP or problematic with CSM off)
    if ven == "1A03" || ven == "102B" || contains_any(&lower, &["aspeed", "matrox"]) {
        tier = "LEGACY_NO_GOP".to_string();
        note = Some("服务器板载 / 亮机显卡，关闭 CSM 极易无显示。".to_string());
    }
    // 2. Mining / headless compute cards
    else if contains_any(
        &lower,
        &[
            "p106", "p104", "p102", "cmp ", "tesla ", "bc-160", "bc-250", "mining",
        ],
    ) {
        tier = "MINING_OR_COMPUTE".to_string();
        note = Some("矿卡 / 计算卡，通常无标准 UEFI GOP。".to_string());
    }
    // 3. Intel Arc discrete GPUs (heavily rely on Above 4G + ReBAR)
    else if ven == "8086" && contains_any(&lower, &["arc", "dg1", "dg2"]) {
        tier = "INTEL_ARC".to_string();
        note = Some("Intel Arc 独显强依赖 Above 4G / ReBAR，建议优先甜点版。".to_string());
    }
    // 4. NVIDIA
    else if ven == "10DE"
        || contains_any(
            &lower,
            &["nvidia", "geforce", "quadro", "rtx", "gtx", "gt "],
        )
    {
        if contains_any(
            &lower,
            &[
                "rtx ",
                "gtx 16",
                "gtx 10",
                "gtx 9",
                "gt 1030",
                "titan x",
                "titan xp",
                "titan v",
                "quadro m",
                "quadro p",
                "quadro t",
                "quadro rtx",
            ],
        ) {
            tier = "MODERN_GOP".to_string();
        } else if contains_any(&lower, &["gtx 7", "gt 7", "quadro k", "gtx titan"]) {
            tier = "GRAY_ZONE".to_string();
            note =
                Some("NVIDIA 700 / Kepler 系列不同厂商 VBIOS 对 UEFI GOP 支持不一。".to_string());
        } else if contains_any(
            &lower,
            &[
                "gtx 6", "gtx 5", "gtx 4", "gtx 2", "gt 6", "gt 5", "gt 4", "gt 2", "gt 1", "gts ",
                "nvs ", "8400", "8500", "8600", "8800", "9400", "9500", "9600", "9800",
            ],
        ) {
            tier = "LEGACY_NO_GOP".to_string();
            note = Some("较老一代 NVIDIA 显卡，多数缺少 UEFI GOP。".to_string());
        }
    }
    // 5. AMD
    else if ven == "1002" || contains_any(&lower, &["amd", "radeon", "ati"]) {
        if contains_any(
            &lower,
            &[
                "rx 4",
                "rx 5",
                "rx 6",
                "rx 7",
                "rx 9",
                "radeon vii",
                "vega",
                "radeon pro wx",
                "radeon pro w",
                "radeon pro vii",
            ],
        ) {
            tier = "MODERN_GOP".to_string();
            if contains_any(&lower, &["2048sp", "rx 470", "rx 480", "rx 570", "rx 580"]) {
                note = Some(
                    "Polaris 矿卡高发型号：若刷过无 GOP 的非公 VBIOS 导致黑屏，改刷 _DEF 版即可。"
                        .to_string(),
                );
            }
        } else if contains_any(
            &lower,
            &[
                "r5 220",
                "r5 230",
                "hd 8",
                "hd 7",
                "hd 6",
                "hd 5",
                "hd 4",
                "hd 3",
                "hd 2",
                "firepro v",
            ],
        ) {
            tier = "LEGACY_NO_GOP".to_string();
            note = Some("较老一代 AMD 显卡，多数缺少 UEFI GOP。".to_string());
        } else if contains_any(&lower, &["r9 ", "r7 ", "r5 "]) {
            tier = "GRAY_ZONE".to_string();
            note = Some("AMD R5/R7/R9 系列部分旧批次缺少 UEFI GOP。".to_string());
        }
    }
    // 6. Moore Threads discrete GPUs
    else if contains_any(&lower, &["mtt s", "moore threads"]) {
        tier = "MODERN_GOP".to_string();
        note = Some("摩尔线程独显：若关 CSM 后无画面或引导异常，可改刷 _DEF 版。".to_string());
    }

    GpuInfo {
        name: clean_name,
        pnp_device_id: clean_id,
        vendor_id,
        device_id,
        driver_version: clean_driver,
        is_virtual: false,
        tier,
        note,
    }
}

pub fn recommend_preset(
    gpus: &[GpuInfo],
    firmware_type: &str,
    system_disk_style: &str,
) -> PresetRecommendation {
    let fw = firmware_type.trim().to_ascii_uppercase();
    let disk = system_disk_style.trim().to_ascii_uppercase();
    let physical: Vec<&GpuInfo> = gpus.iter().filter(|g| !g.is_virtual).collect();

    let mut warnings: Vec<String> = Vec::new();
    for gpu in &physical {
        if let Some(n) = &gpu.note {
            if !warnings.contains(n) {
                warnings.push(n.clone());
            }
        }
    }

    // Rule 1: Legacy BIOS boot or MBR system disk -> strongly recommend _DEF
    if fw == "LEGACY" || disk == "MBR" {
        let mut reasons = Vec::new();
        if fw == "LEGACY" && disk == "MBR" {
            reasons.push("当前系统为 Legacy BIOS 引导且系统盘为 MBR 分区。".to_string());
        } else if fw == "LEGACY" {
            reasons.push("当前系统为 Legacy BIOS（传统 CSM）引导模式。".to_string());
        } else {
            reasons.push("当前系统盘为 MBR 分区格式，不支持纯 UEFI 启动。".to_string());
        }
        reasons
            .push("甜点版默认关闭 CSM，刷入后会导致找不到启动盘、无法进入 Windows。".to_string());
        return PresetRecommendation {
            recommended_preset: "DEF".to_string(),
            confidence: "HIGH".to_string(),
            headline: "强烈建议刷 _DEF 原厂兼容版（避免进不了系统）".to_string(),
            reasons,
            warnings,
        };
    }

    // Rule 2: Any legacy no-GOP or mining/compute physical GPU -> strongly recommend _DEF
    let legacy_or_mining: Vec<&GpuInfo> = physical
        .iter()
        .copied()
        .filter(|g| g.tier == "LEGACY_NO_GOP" || g.tier == "MINING_OR_COMPUTE")
        .collect();
    if !legacy_or_mining.is_empty() {
        let names = legacy_or_mining
            .iter()
            .map(|g| g.name.as_str())
            .collect::<Vec<_>>()
            .join(" / ");
        return PresetRecommendation {
            recommended_preset: "DEF".to_string(),
            confidence: "HIGH".to_string(),
            headline: "强烈建议刷 _DEF 原厂兼容版（老卡 / 矿卡防黑屏）".to_string(),
            reasons: vec![
                format!("检测到可能无 UEFI GOP 的显卡：{}。", names),
                "甜点版默认关闭 CSM 并开启 Above 4G / ReBAR，此类显卡开机极易黑屏无画面。"
                    .to_string(),
            ],
            warnings,
        };
    }

    // Rule 3: No physical GPU detected, or any GRAY_ZONE / UNKNOWN GPU -> recommend _DEF cautiously
    let gray_or_unknown: Vec<&GpuInfo> = physical
        .iter()
        .copied()
        .filter(|g| g.tier == "GRAY_ZONE" || g.tier == "UNKNOWN")
        .collect();
    if physical.is_empty() || !gray_or_unknown.is_empty() {
        let has_gray = gray_or_unknown.iter().any(|g| g.tier == "GRAY_ZONE");
        let confidence = if has_gray { "MEDIUM" } else { "LOW" };
        let reason_line = if physical.is_empty() {
            "未检测到有效物理显卡（可能处于远程会话或驱动未正常加载）。".to_string()
        } else {
            let names = gray_or_unknown
                .iter()
                .map(|g| g.name.as_str())
                .collect::<Vec<_>>()
                .join(" / ");
            format!("检测到 GOP 灰区或暂未识别的显卡：{}。", names)
        };
        return PresetRecommendation {
            recommended_preset: "DEF".to_string(),
            confidence: confidence.to_string(),
            headline: "稳妥起见建议优先刷 _DEF 原厂兼容版".to_string(),
            reasons: vec![
                reason_line,
                "无法确认该显卡 VBIOS 是否完整支持 UEFI GOP；若确认支持且系统为 UEFI/GPT，可手动改选甜点版。"
                    .to_string(),
            ],
            warnings,
        };
    }

    // All physical GPUs are MODERN_GOP or INTEL_ARC
    let has_arc = physical.iter().any(|g| g.tier == "INTEL_ARC");
    let gpu_names = physical
        .iter()
        .map(|g| g.name.as_str())
        .collect::<Vec<_>>()
        .join(" / ");

    // Rule 4: Confirmed UEFI + GPT
    if fw == "UEFI" && disk == "GPT" {
        let (headline, mut reasons) = if has_arc {
            (
                "强烈推荐刷甜点版（Intel Arc 强依赖 Above 4G / ReBAR）".to_string(),
                vec![
                    format!("检测到现代显卡：{}。", gpu_names),
                    "当前系统为 UEFI 引导 + GPT 分区，Intel Arc 独显开启 Above 4G / ReBAR 性能提升明显。"
                        .to_string(),
                ],
            )
        } else {
            (
                "推荐刷甜点版（支持开箱 UEFI / Above 4G / ReBAR）".to_string(),
                vec![
                    format!("检测到支持 UEFI GOP 的现代显卡：{}。", gpu_names),
                    "当前系统为 UEFI 引导 + GPT 分区，可直接启用关 CSM 与 Above 4G / ReBAR 甜点预设。"
                        .to_string(),
                ],
            )
        };
        if has_arc {
            reasons.push("如无特殊需求，请勿使用默认关闭 ReBAR 的 _DEF 版。".to_string());
        }
        return PresetRecommendation {
            recommended_preset: "SWEET".to_string(),
            confidence: "HIGH".to_string(),
            headline,
            reasons,
            warnings,
        };
    }

    // Rule 5: Modern GPUs, but firmware or disk style could not be determined
    warnings.push(
        "未能完整读取引导模式或系统盘分区表：请自行确认系统为 UEFI/GPT；若是 Legacy/MBR 请改刷 _DEF 版。"
            .to_string(),
    );
    PresetRecommendation {
        recommended_preset: "SWEET".to_string(),
        confidence: "MEDIUM".to_string(),
        headline: "推荐刷甜点版（请确认系统盘为 UEFI / GPT）".to_string(),
        reasons: vec![
            format!("检测到支持 UEFI GOP 的现代显卡：{}。", gpu_names),
            format!(
                "当前读取到的引导信息为 {} / {}，建议确认后再刷入甜点版。",
                if fw.is_empty() { "UNKNOWN" } else { &fw },
                if disk.is_empty() { "UNKNOWN" } else { &disk }
            ),
        ],
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pci_ven_dev_case_insensitively() {
        let (v, d) = parse_pci_ven_dev(r"PCI\ven_10de&dev_2504&SUBSYS_12345678&REV_A1");
        assert_eq!(v.as_deref(), Some("10DE"));
        assert_eq!(d.as_deref(), Some("2504"));
        assert_eq!(parse_pci_ven_dev(r"ROOT\DISPLAY\0000"), (None, None));
    }

    #[test]
    fn filters_virtual_but_keeps_basic_display_adapter() {
        assert!(is_virtual_display(
            "Parsec Virtual Display Adapter",
            r"ROOT\DISPLAY\0001"
        ));
        assert!(is_virtual_display(
            "ToDesk Virtual Display",
            r"PCI\VEN_10DE&DEV_2504"
        ));
        assert!(!is_virtual_display(
            "Microsoft Basic Display Adapter",
            r"PCI\VEN_10DE&DEV_2504&SUBSYS_00000000"
        ));
    }

    #[test]
    fn rule1_legacy_or_mbr_forces_def_even_with_modern_gpu() {
        let gpu = classify_gpu("NVIDIA GeForce RTX 4090", r"PCI\VEN_10DE&DEV_2684", None);
        let rec = recommend_preset(std::slice::from_ref(&gpu), "LEGACY", "MBR");
        assert_eq!(rec.recommended_preset, "DEF");
        assert_eq!(rec.confidence, "HIGH");

        let rec_mbr = recommend_preset(&[gpu], "UEFI", "MBR");
        assert_eq!(rec_mbr.recommended_preset, "DEF");
        assert_eq!(rec_mbr.confidence, "HIGH");
    }

    #[test]
    fn rule2_legacy_or_mining_or_mixed_gpu_recommends_def_high() {
        let rtx = classify_gpu("NVIDIA GeForce RTX 3060", r"PCI\VEN_10DE&DEV_2504", None);
        let p106 = classify_gpu("NVIDIA P106-100", r"PCI\VEN_10DE&DEV_1C07", None);
        let rec = recommend_preset(&[rtx.clone(), p106], "UEFI", "GPT");
        assert_eq!(rec.recommended_preset, "DEF");
        assert_eq!(rec.confidence, "HIGH");

        let aspeed = classify_gpu("ASPEED Graphics Family", r"PCI\VEN_1A03&DEV_2000", None);
        let rec2 = recommend_preset(&[aspeed], "UEFI", "GPT");
        assert_eq!(rec2.recommended_preset, "DEF");
        assert_eq!(rec2.confidence, "HIGH");
    }

    #[test]
    fn rule3_gray_zone_and_basic_adapter_fallback_to_def() {
        let gt730 = classify_gpu("NVIDIA GeForce GT 730", r"PCI\VEN_10DE&DEV_1287", None);
        let rec_gray = recommend_preset(&[gt730], "UEFI", "GPT");
        assert_eq!(rec_gray.recommended_preset, "DEF");
        assert_eq!(rec_gray.confidence, "MEDIUM");

        let basic = classify_gpu(
            "Microsoft Basic Display Adapter",
            r"PCI\VEN_10DE&DEV_2504",
            None,
        );
        assert!(!basic.is_virtual);
        assert_eq!(basic.tier, "UNKNOWN");
        let rec_basic = recommend_preset(&[basic], "UEFI", "GPT");
        assert_eq!(rec_basic.recommended_preset, "DEF");
        assert_eq!(rec_basic.confidence, "LOW");
    }

    #[test]
    fn rule4_modern_gpu_and_arc_with_uefi_gpt_recommend_sweet_high() {
        let rx580 = classify_gpu("Radeon RX 580 2048SP", r"PCI\VEN_1002&DEV_6FDF", None);
        let virt = classify_gpu("Parsec Virtual Display Adapter", r"ROOT\DISPLAY\0000", None);
        let rec_rx = recommend_preset(&[rx580, virt], "UEFI", "GPT");
        assert_eq!(rec_rx.recommended_preset, "SWEET");
        assert_eq!(rec_rx.confidence, "HIGH");
        assert!(rec_rx.warnings.iter().any(|w| w.contains("Polaris")));

        let arc = classify_gpu(
            "Intel(R) Arc(TM) A770 Graphics",
            r"PCI\VEN_8086&DEV_56A0",
            None,
        );
        let rec_arc = recommend_preset(&[arc], "UEFI", "GPT");
        assert_eq!(rec_arc.recommended_preset, "SWEET");
        assert_eq!(rec_arc.confidence, "HIGH");
        assert!(rec_arc.headline.contains("Arc"));
    }

    #[test]
    fn rule5_modern_gpu_with_unknown_boot_recommends_sweet_medium() {
        let rtx = classify_gpu("NVIDIA GeForce RTX 3060", r"PCI\VEN_10DE&DEV_2504", None);
        let rec = recommend_preset(&[rtx], "UNKNOWN", "GPT");
        assert_eq!(rec.recommended_preset, "SWEET");
        assert_eq!(rec.confidence, "MEDIUM");
        assert!(!rec.warnings.is_empty());
    }
}
