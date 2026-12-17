//! HII `.rsrc` + IFR parser, setup control inspector, presets and four-way
//! default storage sync writer for X99 AMI Aptio V firmware.
#![allow(dead_code)]

use crate::session::GateError;
use crate::uefi_fs::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const GUID_VARSTORE_SETUP: [u8; 16] = [
    0x43, 0xD6, 0x87, 0xEC, 0xA4, 0xEB, 0xB5, 0x4B, 0xA1, 0xE5, 0x3F, 0x3E, 0x36, 0xB2, 0x0D, 0xA9,
];

fn quick_key_list() -> &'static [&'static str] {
    &[
        "above_4g",
        "resize_bar",
        "csm_support",
        "oprom_video",
        "oprom_storage",
        "oprom_other",
        "acpi_sleep",
        "quiet_boot",
        "oc_feature",
        "oc_lock",
        "core_max_ratio",
        "core_volt_mv",
        "core_volt_prefix",
        "clr_max_ratio",
        "clr_min_ratio",
        "clr_volt_mv",
        "clr_volt_prefix",
        "sa_volt_mv",
        "sa_volt_prefix",
        "pl1_en",
        "pl1_watts",
        "pl1_time_window",
        "pl2_en",
        "pl2_watts",
        "svid_support",
        "cpu_c_state",
        "pkg_c_limit",
        "cpu_c3",
        "cpu_c6",
        "pch_dmi_aspm",
        "memtest",
        "cmd_timing",
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupEditRequest {
    #[serde(default, alias = "varStore", alias = "var_store")]
    pub varstore: String,
    #[serde(alias = "var_offset", alias = "offset")]
    pub var_offset: u16,
    #[serde(default, alias = "dataWidth", alias = "data_width", alias = "width")]
    pub data_width: Option<u8>,
    #[serde(default, alias = "newValue", alias = "new_value")]
    pub value: u32,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupOptionInfo {
    pub label: String,
    pub value: u32,
    pub is_std_default: bool,
    pub is_mfg_default: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickControlInfo {
    pub key: String,
    pub module: String,
    pub form_id: u16,
    pub form_title: String,
    pub varstore: String,
    pub varstore_guid: String,
    pub var_offset: u16,
    pub data_width: u8,
    pub opcode: String,
    pub question_id: u16,
    pub ifr_offset: usize,
    pub title: String,
    pub english_title: String,
    pub help: String,
    pub flags: u8,
    pub current_value: u32,
    pub default_value: u32,
    pub options: Vec<SetupOptionInfo>,
    pub min_value: Option<u32>,
    pub max_value: Option<u32>,
    pub step: Option<u32>,
    pub suppressed: bool,
    pub grayed_out: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BiosSetupInfo {
    pub rom_path: String,
    pub has_setup_ifr: bool,
    pub has_platform_ifr: bool,
    pub setup_var_size: Option<usize>,
    pub intel_setup_var_size: Option<usize>,
    pub quick_controls: Vec<QuickControlInfo>,
    pub all_controls: Vec<QuickControlInfo>,
    pub sweetspot: Vec<SetupEditRequest>,
    pub compat_def: Vec<SetupEditRequest>,
    pub warnings: Vec<String>,
}

pub(crate) struct SetupSummary {
    pub setup_var_size: Option<usize>,
    pub intel_setup_var_size: Option<usize>,
    pub is_localized_zh: bool,
    pub unlocked_menus: Vec<(String, String, String)>,
}

// ---------------------------------------------------------------------------
// PE .rsrc HII package extraction
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct PeSection {
    name: String,
    vs: usize,
    va: usize,
    rs: usize,
    rp: usize,
}

fn pe_sections(pe: &[u8]) -> Result<Vec<PeSection>, String> {
    if pe.len() < 0x100 || &pe[..2] != b"MZ" {
        return Err("PE 镜像缺少 MZ 头".to_string());
    }
    let lfanew = u32_le(pe, 0x3C).ok_or("PE 头截断")? as usize;
    if lfanew + 24 > pe.len() || &pe[lfanew..lfanew + 4] != b"PE\0\0" {
        return Err("PE 签名无效".to_string());
    }
    let nsec = u16_le(pe, lfanew + 6).ok_or("PE COFF 截断")? as usize;
    let opt_sz = u16_le(pe, lfanew + 20).ok_or("PE OptionalHeader 截断")? as usize;
    let sec_off = lfanew + 24 + opt_sz;
    let mut out = Vec::new();
    for i in 0..nsec {
        let so = sec_off + i * 40;
        if so + 40 > pe.len() {
            break;
        }
        let name_bytes = &pe[so..so + 8];
        let end = name_bytes.iter().position(|&b| b == 0).unwrap_or(8);
        let name = String::from_utf8_lossy(&name_bytes[..end]).to_string();
        let vs = u32_le(pe, so + 8).ok_or("节头截断")? as usize;
        let va = u32_le(pe, so + 12).ok_or("节头截断")? as usize;
        let rs = u32_le(pe, so + 16).ok_or("节头截断")? as usize;
        let rp = u32_le(pe, so + 20).ok_or("节头截断")? as usize;
        out.push(PeSection {
            name,
            vs,
            va,
            rs,
            rp,
        });
    }
    Ok(out)
}

fn rsrc_walk(rsrc: &[u8], off: usize) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    if off + 16 > rsrc.len() {
        return out;
    }
    let nc =
        u16_le(rsrc, off + 12).unwrap_or(0) as usize + u16_le(rsrc, off + 14).unwrap_or(0) as usize;
    for i in 0..nc {
        let eo = off + 16 + i * 8;
        if eo + 8 > rsrc.len() {
            break;
        }
        let name_id = u32_le(rsrc, eo).unwrap_or(0);
        let val = u32_le(rsrc, eo + 4).unwrap_or(0);
        out.push((name_id, val));
    }
    out
}

#[derive(Debug, Clone)]
struct HiiPackage {
    form_pkg: Vec<u8>,
    form_pkg_pe_off: usize,
    display_strings: HashMap<u16, String>,
    match_strings: HashMap<u16, String>,
    languages: Vec<String>,
}

fn parse_string_package(pb: &[u8]) -> HashMap<u16, String> {
    let mut smap = HashMap::new();
    let hdr_sz = match u32_le(pb, 4) {
        Some(v) => v as usize,
        None => return smap,
    };
    if hdr_sz < 0x2E || hdr_sz > pb.len() {
        return smap;
    }
    let mut so = hdr_sz;
    let mut sid: u32 = 1;
    while so < pb.len() {
        let bt = pb[so];
        match bt {
            0x00 => break,
            0x14 => {
                let mut z = so + 1;
                while z + 1 < pb.len() && !(pb[z] == 0 && pb[z + 1] == 0) {
                    z += 2;
                }
                if z + 1 >= pb.len() {
                    break;
                }
                let s = decode_utf16le(&pb[so + 1..z]);
                smap.insert(sid.min(u16::MAX as u32) as u16, s);
                sid = sid.saturating_add(1);
                so = z + 2;
            }
            0x15 => {
                if so + 3 > pb.len() {
                    break;
                }
                let cnt = u16_le(pb, so + 1).unwrap_or(0) as usize;
                so += 3;
                for _ in 0..cnt {
                    let mut z = so;
                    while z + 1 < pb.len() && !(pb[z] == 0 && pb[z + 1] == 0) {
                        z += 2;
                    }
                    if z + 1 >= pb.len() {
                        break;
                    }
                    let s = decode_utf16le(&pb[so..z]);
                    smap.insert(sid.min(u16::MAX as u32) as u16, s);
                    sid = sid.saturating_add(1);
                    so = z + 2;
                }
            }
            0x21 => {
                if so + 3 > pb.len() {
                    break;
                }
                sid = sid.saturating_add(u16_le(pb, so + 1).unwrap_or(0) as u32);
                so += 3;
            }
            0x22 => {
                if so + 2 > pb.len() {
                    break;
                }
                sid = sid.saturating_add(pb[so + 1] as u32);
                so += 2;
            }
            0x10..=0x13 => {
                let Some(rel) = pb[so + 1..].iter().position(|&b| b == 0) else {
                    break;
                };
                so = so + 1 + rel + 1;
            }
            0x20 => {
                so += 4;
            }
            _ => break,
        }
    }
    smap
}

fn decode_utf16le(data: &[u8]) -> String {
    let mut units = Vec::with_capacity(data.len() / 2);
    let mut i = 0;
    while i + 1 < data.len() {
        units.push(u16::from_le_bytes([data[i], data[i + 1]]));
        i += 2;
    }
    String::from_utf16_lossy(&units)
}

fn contains_cjk(s: &str) -> bool {
    s.chars().any(|c| {
        let u = c as u32;
        (0x4E00..=0x9FFF).contains(&u)
            || (0x3400..=0x4DBF).contains(&u)
            || (0xF900..=0xFAFF).contains(&u)
    })
}

fn parse_pe_hii(pe: &[u8]) -> Result<HiiPackage, String> {
    let secs = pe_sections(pe)?;
    let rsrc_sec = secs
        .iter()
        .find(|s| s.name == ".rsrc")
        .ok_or("PE 中未找到 .rsrc 节")?;
    if rsrc_sec.rp > pe.len() {
        return Err(".rsrc 原始偏移越界".to_string());
    }
    let rsrc_len = rsrc_sec.vs.min(rsrc_sec.rs).min(pe.len() - rsrc_sec.rp);
    let rsrc = &pe[rsrc_sec.rp..rsrc_sec.rp + rsrc_len];
    if rsrc.len() < 16 {
        return Err(".rsrc 节过短".to_string());
    }

    // 3-level resource tree walk; find first valid HII package list leaf.
    type PkgPos = (u8, usize, usize);
    let mut found: Option<(usize, usize, Vec<PkgPos>)> = None; // blob_pe_off, blob_len, pkgs(pt, pos_in_blob, len)
    'outer: for (_, v1) in rsrc_walk(rsrc, 0) {
        if v1 & 0x8000_0000 == 0 {
            continue;
        }
        let off1 = (v1 & 0x7FFF_FFFF) as usize;
        for (_, v2) in rsrc_walk(rsrc, off1) {
            if v2 & 0x8000_0000 == 0 {
                continue;
            }
            let off2 = (v2 & 0x7FFF_FFFF) as usize;
            for (_, v3) in rsrc_walk(rsrc, off2) {
                if v3 & 0x8000_0000 != 0 {
                    continue;
                }
                let doff = v3 as usize;
                if doff + 8 > rsrc.len() {
                    continue;
                }
                let rva = u32_le(rsrc, doff).unwrap_or(0) as usize;
                let dsz = u32_le(rsrc, doff + 4).unwrap_or(0) as usize;
                let Some(sec) = secs.iter().find(|s| rva >= s.va && rva < s.va + s.vs) else {
                    continue;
                };
                let delta = rva - sec.va;
                if delta >= sec.rs || sec.rp + delta + dsz > pe.len() || dsz < 24 {
                    continue;
                }
                let blob_pe_off = sec.rp + delta;
                let blob = &pe[blob_pe_off..blob_pe_off + dsz];
                let pkg_list_len = u32_le(blob, 16).unwrap_or(0) as usize;
                if pkg_list_len < 24 || pkg_list_len > blob.len() {
                    continue;
                }
                let mut pkgs: Vec<PkgPos> = Vec::new();
                let mut pos = 20usize;
                let mut saw_df = false;
                let mut ok_pkg = false;
                while pos + 4 <= pkg_list_len {
                    let ph = u32_le(blob, pos).unwrap_or(0);
                    let pl = (ph & 0x00FF_FFFF) as usize;
                    let pt = (ph >> 24) as u8;
                    if pl < 4 || pos + pl > pkg_list_len {
                        break;
                    }
                    pkgs.push((pt, pos, pl));
                    pos += pl;
                    if pt == 0xDF {
                        saw_df = true;
                        break;
                    }
                    if pt == 0x02 || pt == 0x04 {
                        ok_pkg = true;
                    }
                }
                if saw_df && ok_pkg {
                    found = Some((blob_pe_off, dsz, pkgs));
                    break 'outer;
                }
            }
        }
    }
    let (blob_pe_off, blob_len, pkgs) = found.ok_or("PE .rsrc 中未找到 HII 资源包")?;
    let blob = &pe[blob_pe_off..blob_pe_off + blob_len];
    let mut form_pkg: Option<(Vec<u8>, usize)> = None;
    let mut lang_pkgs: Vec<(String, HashMap<u16, String>)> = Vec::new();
    for (pt, pos, pl) in &pkgs {
        let pb = &blob[*pos..*pos + *pl];
        match *pt {
            0x02 => {
                if form_pkg.is_none() {
                    form_pkg = Some((pb.to_vec(), blob_pe_off + *pos));
                }
            }
            0x04 if pb.len() >= 0x30 => {
                let hdr_sz = u32_le(pb, 4).unwrap_or(0) as usize;
                if hdr_sz > 0x2E && hdr_sz <= pb.len() {
                    let lang_end = pb[0x2E..hdr_sz]
                        .iter()
                        .position(|&b| b == 0)
                        .unwrap_or(hdr_sz - 0x2E);
                    let lang =
                        String::from_utf8_lossy(&pb[0x2E..0x2E + lang_end]).to_ascii_lowercase();
                    let map = parse_string_package(pb);
                    if !map.is_empty() {
                        lang_pkgs.push((lang, map));
                    }
                }
            }
            _ => {}
        }
    }
    let (form_pkg, form_pkg_pe_off) = form_pkg.ok_or("HII 资源包中未找到 Form Package (0x02)")?;
    let mut languages = Vec::new();
    for (l, _) in &lang_pkgs {
        if !l.is_empty() {
            languages.push(l.clone());
        }
    }
    if lang_pkgs.iter().all(|(l, _)| !l.contains("zh")) {
        // keep as-is
    }
    let pick_zh = lang_pkgs
        .iter()
        .filter(|(l, m)| l.contains("zh") && !m.is_empty())
        .max_by_key(|(_, m)| m.len())
        .map(|(_, m)| m.clone());
    let pick_en = lang_pkgs
        .iter()
        .filter(|(l, m)| (l.starts_with("en") || l == "eng" || l.is_empty()) && !m.is_empty())
        .max_by_key(|(_, m)| m.len())
        .map(|(_, m)| m.clone());
    let pick_any = lang_pkgs
        .iter()
        .filter(|(_, m)| !m.is_empty())
        .max_by_key(|(_, m)| m.len())
        .map(|(_, m)| m.clone());
    let display_strings = pick_zh
        .clone()
        .or_else(|| pick_en.clone())
        .or(pick_any.clone())
        .unwrap_or_default();
    let match_strings = pick_en.unwrap_or_else(|| display_strings.clone());
    Ok(HiiPackage {
        form_pkg,
        form_pkg_pe_off,
        display_strings,
        match_strings,
        languages,
    })
}

// ---------------------------------------------------------------------------
// IFR parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModuleKind {
    Setup,
    Platform,
}

#[derive(Debug, Clone)]
struct VarStoreInfo {
    guid: [u8; 16],
    vsid: u16,
    size: u16,
    name: String,
}

#[derive(Debug, Clone)]
struct IfrOption {
    off: usize,
    text_id: u16,
    flags: u8,
    type_idx: u8,
    value: u32,
    label: String,
}

#[derive(Debug, Clone)]
struct IfrDefault {
    off: usize,
    default_id: u16,
    type_idx: u8,
    value: u32,
}

#[derive(Debug, Clone)]
struct IfrControl {
    module: ModuleKind,
    form_id: u16,
    form_title: String,
    off: usize,
    opcode: u8,
    len: usize,
    prompt_id: u16,
    help_id: u16,
    qid: u16,
    vsid: u16,
    voff: u16,
    question_flags: u8,
    flags: u8,
    data_width: u8,
    min: Option<u32>,
    max: Option<u32>,
    step: Option<u32>,
    options: Vec<IfrOption>,
    defaults: Vec<IfrDefault>,
    suppressed: bool,
    grayed_out: bool,
    varstore_name: String,
    varstore_guid: [u8; 16],
    title: String,
    english_title: String,
    help: String,
}

#[derive(Debug, Clone)]
struct IfrRef {
    off: usize,
    prompt_id: u16,
    target_fid: u16,
    status: String,
    title: String,
}

struct IfrModule {
    kind: ModuleKind,
    pe: Vec<u8>,
    hii: HiiPackage,
    controls: Vec<IfrControl>,
    forms: Vec<(u16, u16)>, // form_id, title_id
    varstores: Vec<VarStoreInfo>,
    refs: Vec<IfrRef>,
    localized_zh: bool,
}

#[derive(Clone)]
enum GateCond {
    True,
    False,
    Equal(u16, u16),
    Other,
}

struct ScopeFrame {
    opcode: u8,
    control_idx: Option<usize>,
    cond: Option<GateCond>,
}

fn read_le_n(data: &[u8], off: usize, n: usize) -> Option<u32> {
    if n == 0 || n > 4 || off + n > data.len() {
        return None;
    }
    let mut v: u32 = 0;
    for i in 0..n {
        v |= (data[off + i] as u32) << (8 * i);
    }
    Some(v)
}

fn write_le_n(data: &mut [u8], off: usize, n: usize, value: u32) -> Result<(), String> {
    if n == 0 || n > 8 || off + n > data.len() {
        return Err(format!("写入越界: off=0x{:X} n={}", off, n));
    }
    let bytes = (value as u64).to_le_bytes();
    data[off..off + n].copy_from_slice(&bytes[..n]);
    Ok(())
}

fn extract_bracket_title(text: &str) -> Option<String> {
    let trimmed = text.trim_start();
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            let inner = rest[..end].trim();
            if !inner.is_empty() {
                return Some(inner.to_string());
            }
        }
    }
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix('[') {
            if let Some(end) = rest.find(']') {
                let inner = rest[..end].trim();
                if !inner.is_empty() {
                    return Some(inner.to_string());
                }
            }
        }
    }
    None
}

fn parse_ifr_module(
    kind: ModuleKind,
    pe: Vec<u8>,
    hii: HiiPackage,
    module_name: &str,
) -> Result<IfrModule, String> {
    let fp = &hii.form_pkg;
    if fp.len() < 8 {
        return Err(format!("{} Form Package 过短", module_name));
    }
    let mut controls: Vec<IfrControl> = Vec::new();
    let mut varstores: Vec<VarStoreInfo> = Vec::new();
    let mut forms: Vec<(u16, u16)> = Vec::new();
    let mut refs: Vec<IfrRef> = Vec::new();
    let mut stack: Vec<ScopeFrame> = Vec::new();
    let mut current_form_id: u16 = 0;
    let mut off = 4usize;
    while off + 2 <= fp.len() {
        let op = fp[off];
        let raw_len = fp[off + 1];
        let ln = (raw_len & 0x7F) as usize;
        let scope = raw_len & 0x80 != 0;
        if ln < 2 || off + ln > fp.len() {
            break;
        }
        let raw = &fp[off..off + ln];

        if op == 0x29 {
            if stack.pop().is_none() {
                // mismatched END; ignore
            }
            off += ln;
            continue;
        }

        // Condition opcodes inside SUPPRESS_IF / GRAYOUT_IF scopes.
        if op == 0x46 || op == 0x47 || op == 0x12 {
            let cond = if op == 0x46 {
                GateCond::True
            } else if op == 0x47 {
                GateCond::False
            } else if ln >= 6 {
                GateCond::Equal(
                    u16_le(fp, off + 2).unwrap_or(0),
                    u16_le(fp, off + 4).unwrap_or(0),
                )
            } else {
                GateCond::Other
            };
            if let Some(top) = stack.last_mut() {
                if top.opcode == 0x0A || top.opcode == 0x19 {
                    top.cond = Some(cond);
                }
            }
        }

        match op {
            0x24 if ln >= 26 => {
                // EFI_IFR_VARSTORE
                let mut guid = [0u8; 16];
                guid.copy_from_slice(&raw[2..18]);
                let vsid = u16_le(raw, 18).unwrap_or(0);
                let size = u16_le(raw, 20).unwrap_or(0);
                let name_bytes = &raw[22..];
                let name_end = name_bytes
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(name_bytes.len());
                let name = String::from_utf8_lossy(&name_bytes[..name_end]).to_string();
                varstores.push(VarStoreInfo {
                    guid,
                    vsid,
                    size,
                    name,
                });
            }
            0x01 if ln >= 6 => {
                let fid = u16_le(raw, 2).unwrap_or(0);
                let tid = u16_le(raw, 4).unwrap_or(0);
                current_form_id = fid;
                forms.push((fid, tid));
            }
            0x05..=0x07 => {
                if ln < 13 {
                    off += ln;
                    continue;
                }
                let prompt_id = u16_le(raw, 2).unwrap_or(0);
                let help_id = u16_le(raw, 4).unwrap_or(0);
                let qid = u16_le(raw, 6).unwrap_or(0);
                let vsid = u16_le(raw, 8).unwrap_or(0);
                let voff = u16_le(raw, 10).unwrap_or(0);
                let question_flags = raw[12];
                let flags = if ln > 13 { raw[13] } else { 0 };
                let data_width = if op == 0x05 || op == 0x07 {
                    1u8 << (flags & 0x03)
                } else {
                    1
                };
                let mut min_v = None;
                let mut max_v = None;
                let mut step_v = None;
                if op == 0x05 || op == 0x07 {
                    let w = data_width as usize;
                    if w <= 4 && ln >= 14 + 3 * w {
                        min_v = read_le_n(raw, 14, w);
                        max_v = read_le_n(raw, 14 + w, w);
                        step_v = read_le_n(raw, 14 + 2 * w, w);
                    }
                }
                let suppressed = stack.iter().any(|f| f.opcode == 0x0A);
                let grayed_out = stack.iter().any(|f| f.opcode == 0x19);
                let idx = controls.len();
                controls.push(IfrControl {
                    module: kind,
                    form_id: current_form_id,
                    form_title: String::new(),
                    off,
                    opcode: op,
                    len: ln,
                    prompt_id,
                    help_id,
                    qid,
                    vsid,
                    voff,
                    question_flags,
                    flags,
                    data_width,
                    min: min_v,
                    max: max_v,
                    step: step_v,
                    options: Vec::new(),
                    defaults: Vec::new(),
                    suppressed,
                    grayed_out,
                    varstore_name: String::new(),
                    varstore_guid: [0u8; 16],
                    title: String::new(),
                    english_title: String::new(),
                    help: String::new(),
                });
                if scope {
                    stack.push(ScopeFrame {
                        opcode: op,
                        control_idx: Some(idx),
                        cond: None,
                    });
                }
            }
            0x09 => {
                // EFI_IFR_ONE_OF_OPTION
                if ln >= 6 {
                    let parent_idx = stack.iter().rev().find_map(|f| f.control_idx);
                    if let Some(ci) = parent_idx {
                        let text_id = u16_le(raw, 2).unwrap_or(0);
                        let flags = raw[4];
                        let type_idx = raw[5];
                        let width = if type_idx <= 3 { 1usize << type_idx } else { 0 };
                        let value = if width > 0 {
                            read_le_n(raw, 6, width).unwrap_or(0)
                        } else {
                            0
                        };
                        let ctrl = &mut controls[ci];
                        if width == 0 {
                            // fall back to parent data width
                            let pw = ctrl.data_width as usize;
                            let v = read_le_n(raw, 6, pw).unwrap_or(0);
                            ctrl.options.push(IfrOption {
                                off,
                                text_id,
                                flags,
                                type_idx,
                                value: v,
                                label: String::new(),
                            });
                        } else {
                            ctrl.options.push(IfrOption {
                                off,
                                text_id,
                                flags,
                                type_idx,
                                value,
                                label: String::new(),
                            });
                        }
                    }
                }
            }
            0x5B => {
                if ln >= 5 {
                    let parent_idx = stack.iter().rev().find_map(|f| f.control_idx);
                    if let Some(ci) = parent_idx {
                        let default_id = u16_le(raw, 2).unwrap_or(0);
                        let type_idx = raw[4];
                        let width = if type_idx <= 3 { 1usize << type_idx } else { 0 };
                        let value = if width > 0 {
                            read_le_n(raw, 5, width).unwrap_or(0)
                        } else {
                            let pw = controls[ci].data_width as usize;
                            read_le_n(raw, 5, pw).unwrap_or(0)
                        };
                        controls[ci].defaults.push(IfrDefault {
                            off,
                            default_id,
                            type_idx,
                            value,
                        });
                    }
                }
            }
            0x0F => {
                // EFI_IFR_REF
                let prompt_id = u16_le(raw, 2).unwrap_or(0);
                let target_fid = if ln >= 15 {
                    u16_le(raw, 13).unwrap_or(0)
                } else if ln >= 8 {
                    u16_le(raw, 6).unwrap_or(0)
                } else {
                    0
                };
                let mut status = "OPEN".to_string();
                if let Some(frame) = stack
                    .iter()
                    .rev()
                    .find(|f| f.opcode == 0x0A)
                    .or_else(|| stack.iter().rev().find(|f| f.opcode == 0x19))
                {
                    status = match &frame.cond {
                        Some(GateCond::False) => "UNLOCKED",
                        Some(GateCond::True) => "LOCKED",
                        Some(GateCond::Equal(_, v)) if *v == 0xFF => "UNLOCKED",
                        Some(GateCond::Equal(_, _)) => "LOCKED",
                        Some(GateCond::Other) | None => "LOCKED",
                    }
                    .to_string();
                }
                refs.push(IfrRef {
                    off,
                    prompt_id,
                    target_fid,
                    status,
                    title: String::new(),
                });
            }
            _ => {}
        }

        if scope {
            // Controls already pushed their own frame with control_idx.
            if op != 0x05 && op != 0x06 && op != 0x07 {
                stack.push(ScopeFrame {
                    opcode: op,
                    control_idx: None,
                    cond: None,
                });
            }
        }
        off += ln;
    }

    // Resolve varstore names/guids and title/help strings.
    let vs_map: HashMap<u16, &VarStoreInfo> = varstores.iter().map(|v| (v.vsid, v)).collect();
    let mut form_titles: HashMap<u16, String> = HashMap::new();
    for &(fid, tid) in &forms {
        let title = hii
            .display_strings
            .get(&tid)
            .cloned()
            .or_else(|| hii.match_strings.get(&tid).cloned())
            .unwrap_or_default();
        form_titles.entry(fid).or_insert(title);
    }
    let mut localized_zh = false;
    for s in hii.display_strings.values() {
        if contains_cjk(s) {
            localized_zh = true;
            break;
        }
    }
    for c in controls.iter_mut() {
        if let Some(vs) = vs_map.get(&c.vsid) {
            c.varstore_name = vs.name.clone();
            c.varstore_guid = vs.guid;
        }
        c.form_title = form_titles
            .get(&c.form_id)
            .filter(|s| !s.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| {
                if c.form_id != 0 {
                    format!("Form 0x{:04X}", c.form_id)
                } else {
                    "未归类表单".to_string()
                }
            });
        c.title = hii
            .display_strings
            .get(&c.prompt_id)
            .cloned()
            .unwrap_or_default();
        c.help = hii
            .display_strings
            .get(&c.help_id)
            .cloned()
            .unwrap_or_default();
        if let Some(br) = extract_bracket_title(&c.help) {
            c.english_title = br;
        } else if let Some(ms) = hii.match_strings.get(&c.prompt_id) {
            if !ms.is_empty() {
                c.english_title = ms.clone();
            } else {
                c.english_title = c.title.clone();
            }
        } else {
            c.english_title = c.title.clone();
        }
        for o in c.options.iter_mut() {
            o.label = hii
                .display_strings
                .get(&o.text_id)
                .cloned()
                .or_else(|| hii.match_strings.get(&o.text_id).cloned())
                .unwrap_or_default();
        }
    }
    for r in refs.iter_mut() {
        r.title = hii
            .display_strings
            .get(&r.prompt_id)
            .cloned()
            .unwrap_or_default();
    }

    Ok(IfrModule {
        kind,
        pe,
        hii,
        controls,
        forms,
        varstores,
        refs,
        localized_zh,
    })
}

struct ModuleSet {
    setup: Option<IfrModule>,
    platform: Option<IfrModule>,
    warnings: Vec<String>,
}

fn load_modules_from_pe(
    pe: Vec<u8>,
    kind: ModuleKind,
    module_name: &str,
) -> Result<IfrModule, String> {
    let hii = parse_pe_hii(&pe)?;
    parse_ifr_module(kind, pe, hii, module_name)
}

fn load_module_set(bios8: &[u8]) -> ModuleSet {
    let mut warnings = Vec::new();
    let mut setup = None;
    let mut platform = None;
    for (guid, kind, name) in [
        (GUID_SETUP, ModuleKind::Setup, "Setup (899407D7)"),
        (GUID_PLATFORM, ModuleKind::Platform, "Platform (ABBCE13D)"),
    ] {
        match find_ffs_in_top_level(bios8, &guid) {
            Some(entry) => {
                let body = ffs_body(bios8, &entry);
                match extract_module_pe(body) {
                    Ok(pe) => match load_modules_from_pe(pe, kind, name) {
                        Ok(m) => {
                            if kind == ModuleKind::Setup {
                                setup = Some(m);
                            } else {
                                platform = Some(m);
                            }
                        }
                        Err(e) => warnings.push(format!("{} IFR 解析失败: {}", name, e)),
                    },
                    Err(e) => warnings.push(format!("{} PE 提取失败: {}", name, e)),
                }
            }
            None => warnings.push(format!("未找到 IFR 模块 {}", name)),
        }
    }
    ModuleSet {
        setup,
        platform,
        warnings,
    }
}

pub(crate) fn summarize_bios_setup(bios8: &[u8]) -> SetupSummary {
    let mods = load_module_set(bios8);
    let setup_var_size = mods
        .setup
        .as_ref()
        .and_then(|m| {
            m.varstores
                .iter()
                .find(|v| v.name == "Setup")
                .map(|v| v.size as usize)
        })
        .or_else(|| {
            mods.platform.as_ref().and_then(|m| {
                m.varstores
                    .iter()
                    .find(|v| v.name == "Setup")
                    .map(|v| v.size as usize)
            })
        });
    let intel_setup_var_size = mods
        .platform
        .as_ref()
        .and_then(|m| {
            m.varstores
                .iter()
                .find(|v| v.name == "IntelSetup")
                .map(|v| v.size as usize)
        })
        .or_else(|| {
            mods.setup.as_ref().and_then(|m| {
                m.varstores
                    .iter()
                    .find(|v| v.name == "IntelSetup")
                    .map(|v| v.size as usize)
            })
        });
    let is_localized_zh = mods.setup.as_ref().map(|m| m.localized_zh).unwrap_or(false)
        || mods
            .platform
            .as_ref()
            .map(|m| m.localized_zh)
            .unwrap_or(false);
    let mut unlocked_menus = Vec::new();
    let mut seen = HashSet::new();
    for m in [&mods.setup, &mods.platform].into_iter().flatten() {
        for r in &m.refs {
            let interesting = matches!(r.target_fid, 0x03F0 | 0x007D | 0x007E | 0x0381 | 0x0081)
                || {
                    let t = format!("{} {}", r.title, r.title.to_lowercase());
                    t.contains("overclocking")
                        || t.contains("page policy")
                        || t.contains("memory training")
                        || t.contains("xe ratio")
                        || t.contains("timings & voltage")
                        || t.contains("超频")
                        || t.contains("页面策略")
                        || t.contains("内存训练")
                        || t.contains("倍频限制")
                        || t.contains("时序与电压")
                };
            if !interesting || r.target_fid == 0 {
                continue;
            }
            let key = (r.target_fid, r.title.clone());
            if seen.insert(key) {
                unlocked_menus.push((
                    format!("0x{:04X}", r.target_fid),
                    r.title.clone(),
                    r.status.clone(),
                ));
            }
        }
    }
    SetupSummary {
        setup_var_size,
        intel_setup_var_size,
        is_localized_zh,
        unlocked_menus,
    }
}

// ---------------------------------------------------------------------------
// NVAR / StdDefaults helpers
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct StdPayloadInfo {
    name: String,
    data_off: usize,
    data_len: usize,
}

#[derive(Debug, Clone)]
struct StdDefaultsInfo {
    payloads: Vec<StdPayloadInfo>,
}

fn find_nvar_stddefaults(data: &[u8], scan_start: usize, limit: usize) -> Option<StdDefaultsInfo> {
    let limit = limit.min(data.len());
    let mut pos = scan_start;
    while pos + 11 <= limit && &data[pos..pos + 4] == b"NVAR" {
        let sz = u16_le(data, pos + 4)? as usize;
        if sz < 12 || pos + sz > limit {
            break;
        }
        let attr = data[pos + 9];
        if attr & 0x02 != 0 && attr & 0x08 == 0 {
            let Some(z_rel) = data[pos + 11..pos + sz].iter().position(|&b| b == 0) else {
                pos += sz;
                continue;
            };
            let z = pos + 11 + z_rel;
            if &data[pos + 11..z] == b"StdDefaults" {
                let mut payloads: Vec<StdPayloadInfo> = Vec::new();
                let mut sp = z + 1;
                while sp + 11 <= pos + sz && &data[sp..sp + 4] == b"NVAR" {
                    let ssz = u16_le(data, sp + 4)? as usize;
                    if ssz < 12 || sp + ssz > pos + sz {
                        break;
                    }
                    let sattr = data[sp + 9];
                    if sattr & 0x08 == 0 {
                        let Some(ze_rel) = data[sp + 11..sp + ssz].iter().position(|&b| b == 0)
                        else {
                            break;
                        };
                        let ze = sp + 11 + ze_rel;
                        let name = String::from_utf8_lossy(&data[sp + 11..ze]).to_string();
                        if name == "Setup" || name == "IntelSetup" {
                            let data_off = ze + 1;
                            let data_len = sp + ssz - data_off;
                            if let Some(existing) = payloads.iter_mut().find(|p| p.name == name) {
                                if data_len > existing.data_len {
                                    existing.data_off = data_off;
                                    existing.data_len = data_len;
                                }
                            } else {
                                payloads.push(StdPayloadInfo {
                                    name,
                                    data_off,
                                    data_len,
                                });
                            }
                        }
                    }
                    sp += ssz;
                }
                return Some(StdDefaultsInfo { payloads });
            }
        }
        pos += sz;
    }
    None
}

fn active_nvram_region_starts(bios8: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    for start in [0usize, 0x4_0000usize] {
        if start + 0x100 > bios8.len() {
            continue;
        }
        if &bios8[start + 0x28..start + 0x2C] == b"_FVH" && bios8[start + 0x48 + 0x17] == 0xF8 {
            out.push(start);
        }
    }
    out
}

fn all_nvram_region_starts(bios8: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    for start in [0usize, 0x4_0000usize] {
        if start + 0x100 > bios8.len() {
            continue;
        }
        if &bios8[start + 0x28..start + 0x2C] == b"_FVH" {
            out.push(start);
        }
    }
    out
}

fn read_payload_by_name(
    data: &[u8],
    scan_start: usize,
    limit: usize,
    name: &str,
) -> Option<Vec<u8>> {
    let info = find_nvar_stddefaults(data, scan_start, limit)?;
    let p = info.payloads.iter().find(|p| p.name == name)?;
    data.get(p.data_off..p.data_off + p.data_len)
        .map(|s| s.to_vec())
}

fn extract_9221315b_inner_raw(bios8: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let Some(entry) = find_ffs_in_top_level(bios8, &GUID_STDDEF_TMPL) else {
        return Ok(None);
    };
    let body = ffs_body(bios8, &entry);
    let outer = parse_outer_sections(body);
    for (st, sd) in &outer {
        if *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA {
            let doff = u16_le(sd, 16).ok_or("9221315B LZMA DataOffset 截断")? as usize;
            if doff < 24 || doff > sd.len() {
                return Err("9221315B LZMA DataOffset 非法".to_string());
            }
            let dec = lzma_decompress_efi(&sd[doff - 4..])?;
            let inner = parse_outer_sections(&dec);
            if let Some((_, raw)) = inner.iter().find(|(t, _)| *t == 0x19) {
                return Ok(Some(raw.to_vec()));
            }
            return Err("9221315B 内层未找到 0x19 RAW 节".to_string());
        }
        if *st == 0x19 {
            return Ok(Some(sd.to_vec()));
        }
    }
    Err("9221315B 中未找到 0x19 或 LZMA 节".to_string())
}

fn read_var_payload(bios8: &[u8], name: &str) -> Option<Vec<u8>> {
    for start in active_nvram_region_starts(bios8) {
        let end = (start + 0x4_0000).min(bios8.len());
        if let Some(v) = read_payload_by_name(bios8, start + 0x60, end, name) {
            return Some(v);
        }
    }
    if let Ok(Some(raw)) = extract_9221315b_inner_raw(bios8) {
        if let Some(v) = read_payload_by_name(&raw, 0, raw.len(), name) {
            return Some(v);
        }
    }
    None
}

fn ifr_default_value(c: &IfrControl) -> u32 {
    if let Some(d) = c.defaults.iter().find(|d| d.default_id == 0) {
        return d.value;
    }
    if let Some(d) = c.defaults.iter().find(|d| d.default_id == 1) {
        return d.value;
    }
    match c.opcode {
        0x05 => {
            if let Some(o) = c.options.iter().find(|o| o.flags & 0x10 != 0) {
                o.value
            } else if let Some(o) = c.options.iter().find(|o| o.flags & 0x20 != 0) {
                o.value
            } else {
                c.options.first().map(|o| o.value).unwrap_or(0)
            }
        }
        0x06 => {
            if c.flags & 0x01 != 0 {
                1
            } else {
                0
            }
        }
        0x07 => c.min.unwrap_or(0),
        _ => 0,
    }
}

// ---------------------------------------------------------------------------
// Current value / quick-control matching
// ---------------------------------------------------------------------------

fn has_bracket(hay: &str, needle: &str) -> bool {
    let n = format!("[{}]", needle.to_ascii_lowercase());
    hay.contains(&n)
}

fn first_bracket_lower(help: &str) -> Option<String> {
    extract_bracket_title(help).map(|s| s.to_ascii_lowercase())
}

fn control_haystack(c: &IfrControl) -> String {
    let mut h = String::new();
    h.push_str(&c.title.to_ascii_lowercase());
    h.push(' ');
    h.push_str(&c.english_title.to_ascii_lowercase());
    h.push(' ');
    h.push_str(&c.help.to_ascii_lowercase());
    h
}

fn match_quick_key(key: &str, c: &IfrControl) -> bool {
    let hay = control_haystack(c);
    let help1 = first_bracket_lower(&c.help).unwrap_or_default();
    let title_l = c.title.to_ascii_lowercase();
    let eng_l = c.english_title.to_ascii_lowercase();
    let is_setup = c.varstore_name == "Setup";
    let is_intel = c.varstore_name == "IntelSetup";
    match key {
        "above_4g" => {
            is_setup
                && (help1 == "above 4g decoding"
                    || eng_l == "above 4g decoding"
                    || hay.contains("above 4g")
                    || title_l.contains("大于 4g"))
        }
        "resize_bar" => {
            is_setup
                && (help1.contains("re-size bar")
                    || help1.contains("resize bar")
                    || hay.contains("re-size bar")
                    || hay.contains("resize bar")
                    || hay.contains("resizable bar")
                    || hay.contains("rebar")
                    || title_l.contains("显存智取"))
        }
        "csm_support" => {
            is_setup
                && (help1 == "csm support"
                    || eng_l == "csm support"
                    || hay.contains("csm support")
                    || title_l.contains("csm 兼容支持"))
        }
        "oprom_video" => {
            is_setup
                && (help1 == "video"
                    || help1 == "vga support"
                    || help1 == "video oprom"
                    || help1.contains("video")
                    || title_l == "视频"
                    || title_l.contains("vga 显卡支持")
                    || title_l.contains("视频"))
        }
        "oprom_storage" => {
            is_setup
                && (help1 == "storage"
                    || help1 == "storage oprom"
                    || title_l == "存储"
                    || title_l == "storage")
        }
        "oprom_other" => {
            is_setup
                && (help1 == "other pci devices"
                    || help1 == "other pci"
                    || title_l.contains("其他 pci")
                    || title_l.contains("other pci"))
        }
        "acpi_sleep" => {
            is_setup
                && (help1 == "acpi sleep state"
                    || eng_l == "acpi sleep state"
                    || hay.contains("acpi sleep state")
                    || title_l.contains("acpi 睡眠"))
        }
        "quiet_boot" => {
            is_setup
                && (help1 == "quiet boot"
                    || eng_l == "quiet boot"
                    || hay.contains("quiet boot")
                    || title_l.contains("安静启动")
                    || title_l.contains("静音启动"))
        }
        "oc_feature" => {
            is_intel
                && (help1 == "overclocking feature"
                    || eng_l == "overclocking feature"
                    || hay.contains("overclocking feature")
                    || title_l.contains("超频功能"))
        }
        "oc_lock" => {
            is_intel
                && (help1 == "overclocking lock"
                    || eng_l == "overclocking lock"
                    || hay.contains("overclocking lock")
                    || title_l.contains("超频锁定"))
        }
        "core_max_ratio" => {
            is_intel
                && (help1 == "core max oc ratio"
                    || eng_l == "core max oc ratio"
                    || title_l.contains("核心最大"))
        }
        "core_volt_mv" => {
            is_intel
                && (help1 == "core voltage offset"
                    || eng_l == "core voltage offset"
                    || (title_l.contains("核心电压偏移") && !title_l.contains("非核心")))
        }
        "clr_max_ratio" => {
            is_intel
                && (help1 == "clr max oc ratio"
                    || eng_l == "clr max oc ratio"
                    || title_l.contains("环形总线最大"))
        }
        "clr_min_ratio" => {
            is_intel
                && (help1 == "clr min ratio"
                    || eng_l == "clr min ratio"
                    || title_l.contains("环形总线最小"))
        }
        "clr_volt_mv" => {
            is_intel
                && (help1 == "clr voltage offset"
                    || eng_l == "clr voltage offset"
                    || (title_l.contains("环形总线电压偏移")))
        }
        "sa_volt_mv" => {
            is_intel
                && (help1 == "uncore voltage offset"
                    || help1 == "sa voltage offset"
                    || eng_l == "uncore voltage offset"
                    || title_l.contains("非核心")
                    || title_l.contains("sa 电压"))
        }
        "pl1_en" => {
            is_intel
                && (help1 == "long pwr limit ovrd"
                    || eng_l == "long pwr limit ovrd"
                    || title_l.contains("长期功耗限制手动"))
        }
        "pl1_watts" => {
            is_intel
                && (help1 == "long dur pwr limit"
                    || eng_l == "long dur pwr limit"
                    || title_l.contains("长期功耗限制 (pl1)"))
        }
        "pl2_en" => {
            is_intel
                && (help1 == "short dur pwr limit en"
                    || eng_l == "short dur pwr limit en"
                    || title_l.contains("短期功耗限制启用"))
        }
        "pl2_watts" => {
            is_intel
                && ((help1 == "short dur pwr limit" || eng_l == "short dur pwr limit")
                    || title_l.contains("短期功耗限制 (pl2)"))
        }
        "pl1_time_window" => {
            is_intel
                && (help1 == "long dur time window"
                    || eng_l == "long dur time window"
                    || hay.contains("long dur time window")
                    || title_l.contains("长期功耗时间窗口"))
        }
        "svid_support" => {
            is_intel
                && (help1 == "svid support"
                    || eng_l == "svid support"
                    || hay.contains("svid support")
                    || title_l.contains("svid"))
        }
        "cpu_c_state" => {
            is_intel
                && (help1 == "cpu c state" || eng_l == "cpu c state" || title_l == "cpu c 状态")
        }
        "pkg_c_limit" => {
            is_intel
                && (help1 == "package c state limit"
                    || eng_l == "package c state limit"
                    || title_l.contains("封装 c 状态限制"))
        }
        "cpu_c3" => {
            is_intel
                && (help1 == "cpu c3 report"
                    || eng_l == "cpu c3 report"
                    || title_l.contains("cpu c3 报告"))
        }
        "cpu_c6" => {
            is_intel
                && (help1 == "cpu c6 report"
                    || eng_l == "cpu c6 report"
                    || title_l.contains("cpu c6 报告"))
        }
        "pch_dmi_aspm" => {
            is_intel
                && (help1 == "pch dmi aspm"
                    || eng_l == "pch dmi aspm"
                    || hay.contains("pch dmi aspm"))
        }
        "memtest" => {
            is_intel
                && (help1 == "memtest" || eng_l == "memtest" || title_l == "内存测试")
                && !help1.contains("loops")
                && !title_l.contains("循环")
                && !title_l.contains("快速启动")
        }
        "cmd_timing" => {
            is_intel
                && (help1 == "command timing"
                    || eng_l == "command timing"
                    || title_l.contains("命令时序"))
        }
        _ => false,
    }
}

fn is_offset_prefix_control(c: &IfrControl) -> bool {
    if c.varstore_name != "IntelSetup" || c.opcode != 0x05 {
        return false;
    }
    let hay = control_haystack(c);
    hay.contains("offset prefix")
        || c.title.contains("偏移符号")
        || c.english_title.eq_ignore_ascii_case("offset prefix")
}

fn bind_prefix_controls(controls: &[IfrControl], matched: &mut HashMap<String, usize>) {
    let prefixes: Vec<(usize, usize)> = controls
        .iter()
        .enumerate()
        .filter(|(_, c)| is_offset_prefix_control(c))
        .map(|(i, c)| (i, c.off))
        .collect();
    for (main_key, prefix_key) in [
        ("core_volt_mv", "core_volt_prefix"),
        ("clr_volt_mv", "clr_volt_prefix"),
        ("sa_volt_mv", "sa_volt_prefix"),
    ] {
        let Some(&main_idx) = matched.get(main_key) else {
            continue;
        };
        let main_off = controls[main_idx].off;
        let best = prefixes
            .iter()
            .filter(|(_, poff)| *poff > main_off)
            .min_by_key(|(_, poff)| *poff - main_off)
            .or_else(|| {
                prefixes
                    .iter()
                    .min_by_key(|(_, poff)| poff.abs_diff(main_off))
            });
        if let Some((pi, _)) = best {
            // Avoid assigning the same prefix control to two domains.
            if !matched.values().any(|v| v == pi) {
                matched.insert(prefix_key.to_string(), *pi);
            }
        }
    }
}

fn find_quick_matches(controls: &[IfrControl]) -> HashMap<String, usize> {
    let mut matched: HashMap<String, usize> = HashMap::new();
    let mut used: HashSet<usize> = HashSet::new();
    for &key in quick_key_list() {
        if key.ends_with("_prefix") {
            continue;
        }
        for (i, c) in controls.iter().enumerate() {
            if used.contains(&i) {
                continue;
            }
            if c.opcode != 0x05 && c.opcode != 0x06 && c.opcode != 0x07 {
                continue;
            }
            if !(c.varstore_name == "Setup" || c.varstore_name == "IntelSetup") {
                continue;
            }
            if match_quick_key(key, c) {
                matched.insert(key.to_string(), i);
                used.insert(i);
                break;
            }
        }
    }
    bind_prefix_controls(controls, &mut matched);
    matched
}

fn option_value_by_labels(c: &IfrControl, labels: &[&str]) -> Option<u32> {
    for target in labels {
        let t = target.to_ascii_lowercase();
        for o in &c.options {
            if o.label.to_ascii_lowercase().trim() == t {
                return Some(o.value);
            }
        }
    }
    for target in labels {
        let t = target.to_ascii_lowercase();
        for o in &c.options {
            if o.label.to_ascii_lowercase().contains(&t) {
                return Some(o.value);
            }
        }
    }
    None
}

fn ifr_valid_value(c: &IfrControl, value: u32) -> bool {
    let w = c.data_width;
    if w != 1 && w != 2 {
        return false;
    }
    let max_bits = 8u32 * w as u32;
    if value >= (1u32 << max_bits) {
        return false;
    }
    match c.opcode {
        0x05 => c.options.is_empty() || c.options.iter().any(|o| o.value == value),
        0x06 => value <= 1,
        0x07 => {
            if let Some(min) = c.min {
                if value < min {
                    return false;
                }
            }
            if let Some(max) = c.max {
                if value > max {
                    return false;
                }
            }
            if let Some(step) = c.step {
                if step > 0 {
                    let min = c.min.unwrap_or(0);
                    if !(value - min).is_multiple_of(step) {
                        return false;
                    }
                }
            }
            true
        }
        _ => false,
    }
}

fn choose_option(c: &IfrControl, labels: &[&str]) -> Option<u32> {
    let v = option_value_by_labels(c, labels)?;
    if ifr_valid_value(c, v) {
        Some(v)
    } else {
        None
    }
}

fn choose_numeric(c: &IfrControl, preferred: &[u32]) -> Option<u32> {
    for &v in preferred {
        if ifr_valid_value(c, v) {
            return Some(v);
        }
    }
    let fallback = ifr_default_value(c);
    if ifr_valid_value(c, fallback) {
        Some(fallback)
    } else {
        c.min.filter(|&min| ifr_valid_value(c, min))
    }
}

fn make_edit(c: &IfrControl, key: &str, value: u32) -> SetupEditRequest {
    SetupEditRequest {
        varstore: c.varstore_name.clone(),
        var_offset: c.voff,
        data_width: Some(c.data_width),
        value,
        label: Some(c.title.clone()),
        key: Some(key.to_string()),
    }
}

fn preset_control_value(c: &IfrControl, key: &str, compat: bool) -> Option<u32> {
    if c.opcode == 0x06 {
        // Checkbox: 0/1 only (none of the fixture target keys are checkboxes,
        // but keep a sane fallback).
        return match key {
            "quiet_boot" => Some(if compat { 0 } else { 1 }),
            _ => Some(if compat { 0 } else { 1 }),
        };
    }
    if c.opcode == 0x07 {
        return match key {
            "core_max_ratio" => choose_numeric(c, &[0]),
            "clr_max_ratio" => choose_numeric(c, &[0]),
            "clr_min_ratio" => {
                // Common OEM default 12 or numeric min/default.
                choose_numeric(c, &[12, 0, ifr_default_value(c)])
            }
            "core_volt_mv" | "clr_volt_mv" | "sa_volt_mv" => choose_numeric(c, &[0]),
            "pl1_watts" | "pl2_watts" => choose_numeric(c, &[0]),
            "pl1_time_window" => choose_numeric(c, &[56]),
            _ => choose_numeric(c, &[ifr_default_value(c), 0]),
        };
    }
    // OneOf
    match key {
        "above_4g" => {
            if compat {
                choose_option(c, &["禁用", "disabled", "disable"])
                    .or_else(|| choose_option(c, &["0"]))
            } else {
                choose_option(c, &["启用", "enabled", "enable"])
            }
        }
        "resize_bar" => {
            if compat {
                choose_option(c, &["禁用", "disabled", "disable"])
            } else {
                choose_option(c, &["启用", "enabled", "enable"])
            }
        }
        "csm_support" => {
            if compat {
                choose_option(c, &["启用", "enabled", "enable"])
            } else {
                choose_option(c, &["禁用", "disabled", "disable"])
            }
        }
        "oprom_video" | "oprom_storage" | "oprom_other" => {
            if compat {
                choose_option(c, &["legacy", "传统"])
                    .or_else(|| choose_option(c, &["不加载", "disabled", "禁用"]))
            } else {
                choose_option(c, &["uefi", "efi 驱动", "efi driver", "efi"])
            }
        }
        "acpi_sleep" => {
            if compat {
                choose_option(c, &["禁用挂起", "disabled", "禁用", "s1"])
                    .or(Some(0))
                    .filter(|v| ifr_valid_value(c, *v))
            } else {
                choose_option(c, &["s3 (挂起到内存)", "s3"])
                    .or_else(|| Some(2).filter(|v| ifr_valid_value(c, *v)))
            }
        }
        "quiet_boot" => {
            if compat {
                choose_option(c, &["禁用", "disabled", "disable"])
            } else {
                choose_option(c, &["启用", "enabled", "enable"])
            }
        }
        "oc_feature" => {
            if compat {
                choose_option(c, &["禁用", "disabled", "disable"])
            } else {
                choose_option(c, &["启用", "enabled", "enable"])
            }
        }
        "oc_lock" => {
            // Overclocking Lock = Disabled, using the IFR's real option value.
            choose_option(c, &["禁用", "disabled", "disable"])
        }
        "core_volt_prefix" | "clr_volt_prefix" | "sa_volt_prefix" => {
            if compat {
                choose_option(c, &["+"])
            } else {
                choose_option(c, &["-"])
            }
        }
        "pl1_en" | "pl2_en" => choose_option(c, &["禁用", "disabled", "disable"]),
        "svid_support" => choose_option(c, &["启用", "enabled", "enable"]),
        "cpu_c_state" => choose_option(c, &["启用", "enabled", "enable"]),
        "pkg_c_limit" => {
            if compat {
                choose_option(c, &["c6 (状态保持)", "c6 (state retain)", "c6"])
            } else {
                choose_option(c, &["c2 状态", "c2 state", "c2"])
            }
        }
        "cpu_c3" => choose_option(c, &["禁用", "disabled", "disable"]),
        "cpu_c6" => {
            if compat {
                choose_option(c, &["启用", "enabled", "enable"])
            } else {
                choose_option(c, &["禁用", "disabled", "disable"])
            }
        }
        "pch_dmi_aspm" => {
            if compat {
                choose_option(c, &["启用", "enabled", "enable"])
            } else {
                choose_option(c, &["禁用", "disabled", "disable"])
            }
        }
        "memtest" => {
            if compat {
                choose_option(c, &["自动", "auto"])
            } else {
                choose_option(c, &["禁用", "disabled", "disable"])
            }
        }
        "cmd_timing" => choose_option(c, &["自动", "auto"]),
        _ => None,
    }
}

fn build_presets(
    matched: &HashMap<String, usize>,
    controls: &[IfrControl],
) -> (Vec<SetupEditRequest>, Vec<SetupEditRequest>, Vec<String>) {
    let mut sweet = Vec::new();
    let mut compat = Vec::new();
    let mut warnings = Vec::new();
    for &key in quick_key_list() {
        let Some(&idx) = matched.get(key) else {
            continue;
        };
        let c = &controls[idx];
        if let Some(v) = preset_control_value(c, key, false) {
            if ifr_valid_value(c, v) {
                sweet.push(make_edit(c, key, v));
            } else {
                warnings.push(format!(
                    "预设 sweetspot 的 {} 值 {} 未通过校验，已跳过",
                    key, v
                ));
            }
        }
        if let Some(v) = preset_control_value(c, key, true) {
            if ifr_valid_value(c, v) {
                compat.push(make_edit(c, key, v));
            } else {
                warnings.push(format!(
                    "预设 compat_def 的 {} 值 {} 未通过校验，已跳过",
                    key, v
                ));
            }
        }
    }
    (sweet, compat, warnings)
}

fn control_opcode_name(op: u8) -> &'static str {
    match op {
        0x05 => "ONE_OF",
        0x06 => "CHECKBOX",
        0x07 => "NUMERIC",
        _ => "OTHER",
    }
}

fn control_to_info(
    key: &str,
    c: &IfrControl,
    payloads: &HashMap<String, Vec<u8>>,
) -> QuickControlInfo {
    let payload = payloads.get(&c.varstore_name);
    let current_value = payload
        .and_then(|p| {
            let w = c.data_width as usize;
            let off = c.voff as usize;
            if w == 1 || w == 2 {
                read_le_n(p, off, w)
            } else {
                None
            }
        })
        .unwrap_or_else(|| ifr_default_value(c));
    let default_value = ifr_default_value(c);
    let options = c
        .options
        .iter()
        .map(|o| SetupOptionInfo {
            label: o.label.clone(),
            value: o.value,
            is_std_default: o.flags & 0x10 != 0,
            is_mfg_default: o.flags & 0x20 != 0,
        })
        .collect();
    QuickControlInfo {
        key: key.to_string(),
        module: match c.module {
            ModuleKind::Setup => "Setup".to_string(),
            ModuleKind::Platform => "Platform".to_string(),
        },
        form_id: c.form_id,
        form_title: c.form_title.clone(),
        varstore: c.varstore_name.clone(),
        varstore_guid: guid_to_string(&c.varstore_guid),
        var_offset: c.voff,
        data_width: c.data_width,
        opcode: control_opcode_name(c.opcode).to_string(),
        question_id: c.qid,
        ifr_offset: c.off,
        title: c.title.clone(),
        english_title: c.english_title.clone(),
        help: c.help.clone(),
        flags: c.flags,
        current_value,
        default_value,
        options,
        min_value: c.min,
        max_value: c.max,
        step: c.step,
        suppressed: c.suppressed,
        grayed_out: c.grayed_out,
    }
}

fn build_quick_controls(
    matched: &HashMap<String, usize>,
    controls: &[IfrControl],
    var_payloads: &HashMap<String, Vec<u8>>,
) -> Vec<QuickControlInfo> {
    let mut out = Vec::new();
    for &key in quick_key_list() {
        let Some(&idx) = matched.get(key) else {
            continue;
        };
        let c = &controls[idx];
        out.push(control_to_info(key, c, var_payloads));
    }
    out
}

fn build_all_controls(
    matched: &HashMap<String, usize>,
    mods: &ModuleSet,
    var_payloads: &HashMap<String, Vec<u8>>,
) -> Vec<QuickControlInfo> {
    let key_by_idx: HashMap<usize, &str> = matched
        .iter()
        .map(|(key, &idx)| (idx, key.as_str()))
        .collect();
    let mut out = Vec::new();
    let mut idx = 0usize;
    for m in [&mods.setup, &mods.platform].into_iter().flatten() {
        for c in &m.controls {
            let i = idx;
            idx += 1;
            if !(c.varstore_name == "Setup" || c.varstore_name == "IntelSetup") {
                continue;
            }
            if !(c.data_width == 1 || c.data_width == 2) {
                continue;
            }
            if c.title.trim().is_empty() {
                continue;
            }
            if !(c.opcode == 0x05 || c.opcode == 0x06 || c.opcode == 0x07) {
                continue;
            }
            let key = key_by_idx.get(&i).copied().unwrap_or("");
            out.push(control_to_info(key, c, var_payloads));
        }
    }
    out
}

fn collect_all_controls(mods: &ModuleSet) -> Vec<IfrControl> {
    let mut out = Vec::new();
    if let Some(m) = &mods.setup {
        out.extend(m.controls.iter().cloned());
    }
    if let Some(m) = &mods.platform {
        out.extend(m.controls.iter().cloned());
    }
    out
}

pub fn inspect_bios_setup_impl(path: &str) -> Result<BiosSetupInfo, GateError> {
    let rom = std::fs::read(path).map_err(|e| {
        GateError::with_detail(
            "bios_read_failed",
            "无法读取 BIOS 镜像文件",
            format!("{} ({})", path, e),
        )
    })?;
    let (_, bios8) = split_rom(&rom).map_err(|e| GateError::new("setup_rom_invalid", e))?;
    let mods = load_module_set(bios8);
    let has_setup_ifr = mods.setup.is_some();
    let has_platform_ifr = mods.platform.is_some();
    let summary = summarize_bios_setup(bios8);
    let controls = collect_all_controls(&mods);
    let matched = find_quick_matches(&controls);

    let mut payloads = HashMap::new();
    for nm in ["Setup", "IntelSetup"] {
        if let Some(p) = read_var_payload(bios8, nm) {
            payloads.insert(nm.to_string(), p);
        }
    }
    let quick_controls = build_quick_controls(&matched, &controls, &payloads);
    let all_controls = build_all_controls(&matched, &mods, &payloads);
    let (sweetspot, compat_def, preset_warnings) = build_presets(&matched, &controls);
    let mut warnings = mods.warnings;
    warnings.extend(preset_warnings);
    if payloads.is_empty() {
        warnings.push(
            "未读取到活跃 NVRAM 或 9221315B 的 Setup/IntelSetup 默认数据，当前值回落为 IFR 默认"
                .to_string(),
        );
    }
    Ok(BiosSetupInfo {
        rom_path: path.to_string(),
        has_setup_ifr,
        has_platform_ifr,
        setup_var_size: summary.setup_var_size,
        intel_setup_var_size: summary.intel_setup_var_size,
        quick_controls,
        all_controls,
        sweetspot,
        compat_def,
        warnings,
    })
}

// ---------------------------------------------------------------------------
// Edit validation
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct ValidatedEdit {
    module: ModuleKind,
    ctrl_idx: usize,
    varstore: String,
    var_offset: u16,
    data_width: u8,
    value: u32,
    qid: u16,
    ifr_off: usize,
}

fn validate_edits(
    mods: &ModuleSet,
    edits: &[SetupEditRequest],
) -> Result<Vec<ValidatedEdit>, String> {
    let mut out = Vec::new();
    for (req_idx, req) in edits.iter().enumerate() {
        let mut varstore = req.varstore.trim().to_string();
        if varstore.is_empty() {
            // Infer unique varstore by voff across both modules.
            let mut found = Vec::new();
            for m in [&mods.setup, &mods.platform].into_iter().flatten() {
                for (ci, c) in m.controls.iter().enumerate() {
                    if c.voff == req.var_offset
                        && (c.varstore_name == "Setup" || c.varstore_name == "IntelSetup")
                        && (req.data_width.is_none() || req.data_width == Some(c.data_width))
                    {
                        found.push((c.varstore_name.clone(), m.kind, ci));
                    }
                }
            }
            if found.len() == 1 {
                varstore = found[0].0.clone();
            } else {
                return Err(format!(
                    "编辑项 #{} 未指定 varstore 且无法按偏移 0x{:04X} 唯一推断",
                    req_idx + 1,
                    req.var_offset
                ));
            }
        }
        if varstore != "Setup" && varstore != "IntelSetup" {
            return Err(format!(
                "编辑项 #{} varstore 必须是 Setup 或 IntelSetup，实际 \"{}\"",
                req_idx + 1,
                varstore
            ));
        }
        let (module, ctrl_idx) = if varstore == "Setup" {
            match &mods.setup {
                Some(m) => {
                    let idx = find_ctrl_for_request(m, &varstore, req, req_idx)?;
                    (m.kind, idx)
                }
                None => return Err("固件缺少 Setup IFR，无法编辑 Setup 变量".to_string()),
            }
        } else {
            match &mods.platform {
                Some(m) => {
                    let idx = find_ctrl_for_request(m, &varstore, req, req_idx)?;
                    (m.kind, idx)
                }
                None => return Err("固件缺少 Platform IFR，无法编辑 IntelSetup 变量".to_string()),
            }
        };
        let c = if module == ModuleKind::Setup {
            &mods.setup.as_ref().unwrap().controls[ctrl_idx]
        } else {
            &mods.platform.as_ref().unwrap().controls[ctrl_idx]
        };
        if let Some(dw) = req.data_width {
            if dw != c.data_width {
                return Err(format!(
                    "编辑项 #{} 声明宽度 {} 与 IFR 控件宽度 {} 不一致（{} @0x{:04X}）",
                    req_idx + 1,
                    dw,
                    c.data_width,
                    c.title,
                    c.voff
                ));
            }
        }
        if c.data_width != 1 && c.data_width != 2 {
            return Err(format!(
                "控件 {} @0x{:04X} 数据宽度 {} 不受支持（仅支持 1/2 字节）",
                c.title, c.voff, c.data_width
            ));
        }
        if !ifr_valid_value(c, req.value) {
            let extra = if c.opcode == 0x05 {
                let opts: Vec<String> = c
                    .options
                    .iter()
                    .map(|o| format!("{}={}", o.label, o.value))
                    .collect();
                format!("，可选值: {}", opts.join(", "))
            } else if c.opcode == 0x07 {
                format!("，范围: {:?}..={:?}，步进 {:?}", c.min, c.max, c.step)
            } else {
                String::new()
            };
            return Err(format!(
                "编辑项 #{} 值 {} 对控件 \"{}\" (0x{:04X}, op=0x{:02X}) 非法{}",
                req_idx + 1,
                req.value,
                c.title,
                c.voff,
                c.opcode,
                extra
            ));
        }
        out.push(ValidatedEdit {
            module,
            ctrl_idx,
            varstore,
            var_offset: req.var_offset,
            data_width: c.data_width,
            value: req.value,
            qid: c.qid,
            ifr_off: c.off,
        });
    }
    Ok(out)
}

fn find_ctrl_for_request(
    m: &IfrModule,
    varstore: &str,
    req: &SetupEditRequest,
    req_idx: usize,
) -> Result<usize, String> {
    let mut cands: Vec<usize> = Vec::new();
    for (i, c) in m.controls.iter().enumerate() {
        if c.varstore_name != varstore || c.voff != req.var_offset {
            continue;
        }
        if let Some(dw) = req.data_width {
            if c.data_width != dw {
                continue;
            }
        }
        if let Some(key) = &req.key {
            if !match_quick_key(key, c) {
                continue;
            }
        }
        if let Some(label) = &req.label {
            if !c.title.contains(label) && !label.contains(&c.title) {
                continue;
            }
        }
        cands.push(i);
    }
    if cands.len() == 1 {
        return Ok(cands[0]);
    }
    if cands.is_empty() {
        // Retry without optional matchers if label/key were stale UI metadata,
        // as long as the (varstore, voff) maps to exactly one control.
        let basic: Vec<usize> = m
            .controls
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                c.varstore_name == varstore
                    && c.voff == req.var_offset
                    && (req.data_width.is_none() || c.data_width == req.data_width.unwrap())
            })
            .map(|(i, _)| i)
            .collect();
        if basic.len() == 1 {
            return Ok(basic[0]);
        }
        return Err(format!(
            "编辑项 #{} 未找到匹配的 IFR 控件 {}[0x{:04X}]",
            req_idx + 1,
            varstore,
            req.var_offset
        ));
    }
    // Multiple matches: prefer qid? SetupEditRequest doesn't carry qid; disambiguate by label/key if possible.
    Err(format!(
        "编辑项 #{} 在 {}[0x{:04X}] 匹配到多个 IFR 控件，请补充 key/label/dataWidth",
        req_idx + 1,
        varstore,
        req.var_offset
    ))
}

// ---------------------------------------------------------------------------
// Layer 1: FV_NVRAM
// ---------------------------------------------------------------------------

fn nvar_tail_offsets(
    buf8: &[u8],
    region_start: usize,
    region_end: usize,
) -> Vec<(String, usize, usize)> {
    // Returns (name, data_abs_off, data_len) for each linked-list tail.
    let mut out = Vec::new();
    let mut pos = region_start + 0x60;
    while pos + 10 < region_end && &buf8[pos..pos + 4] == b"NVAR" {
        let sz = u16_le(buf8, pos + 4).unwrap_or(0) as usize;
        if sz < 10 || pos + sz > region_end {
            break;
        }
        let attr = buf8[pos + 9];
        let is_ascii_head = (attr & 0x02) != 0 && (attr & 0x08) == 0;
        if is_ascii_head {
            let mut name = None;
            for (noff, target) in [(pos + 11usize, "Setup"), (pos + 11usize, "IntelSetup")] {
                let tbytes = target.as_bytes();
                if noff + tbytes.len() < pos + sz
                    && &buf8[noff..noff + tbytes.len()] == tbytes
                    && buf8[noff + tbytes.len()] == 0
                {
                    name = Some(target.to_string());
                }
            }
            if name.is_none() {
                for (noff, target) in [(pos + 26usize, "Setup"), (pos + 26usize, "IntelSetup")] {
                    let tbytes = target.as_bytes();
                    if noff + tbytes.len() < pos + sz
                        && &buf8[noff..noff + tbytes.len()] == tbytes
                        && buf8[noff + tbytes.len()] == 0
                    {
                        name = Some(target.to_string());
                    }
                }
            }
            if let Some(nm) = name {
                let mut cur = pos;
                while let Some(cnxt) = u24_le(buf8, cur + 6) {
                    if cnxt == 0 || cnxt == 0x00FF_FFFF {
                        break;
                    }
                    let nxt = cur + cnxt as usize;
                    if nxt >= region_end || &buf8[nxt..nxt + 4] != b"NVAR" {
                        break;
                    }
                    cur = nxt;
                }
                let tsz = u16_le(buf8, cur + 4).unwrap_or(0) as usize;
                if tsz >= 10 && cur + tsz <= region_end {
                    let tattr = buf8[cur + 9];
                    let hdr = if tattr & 0x08 != 0 {
                        10usize
                    } else if let Some(rel) = buf8[cur + 11..cur + tsz].iter().position(|&b| b == 0)
                    {
                        11 + rel + 1
                    } else {
                        11 + nm.len() + 1
                    };
                    if cur + hdr <= cur + tsz {
                        out.push((nm, cur + hdr, tsz - hdr));
                    }
                }
            }
        }
        pos += sz;
    }
    out
}

fn apply_nvram_edits(buf8: &mut [u8], edits: &[ValidatedEdit]) -> Result<(), String> {
    let mut any_std = false;
    let regions = all_nvram_region_starts(buf8);
    for start in regions {
        let end = (start + 0x4_0000).min(buf8.len());
        let Some(info) = find_nvar_stddefaults(buf8, start + 0x60, end) else {
            continue;
        };
        any_std = true;
        let mut updated_offsets: HashMap<String, (usize, usize)> = HashMap::new();
        for p in &info.payloads {
            updated_offsets.insert(p.name.clone(), (p.data_off, p.data_len));
        }
        for e in edits {
            let Some(&(data_off, data_len)) = updated_offsets.get(&e.varstore) else {
                continue;
            };
            if e.var_offset as usize + e.data_width as usize > data_len {
                return Err(format!(
                    "NVRAM StdDefaults {} 偏移 0x{:04X}+{} 超出长度 {}",
                    e.varstore, e.var_offset, e.data_width, data_len
                ));
            }
            write_le_n(
                buf8,
                data_off + e.var_offset as usize,
                e.data_width as usize,
                e.value,
            )?;
        }
        // Snapshot updated StdDefaults payloads for active tail reset.
        let mut updated_payloads: HashMap<String, Vec<u8>> = HashMap::new();
        for (name, &(data_off, data_len)) in &updated_offsets {
            if name == "Setup" || name == "IntelSetup" {
                let snap = buf8
                    .get(data_off..data_off + data_len)
                    .ok_or("NVRAM payload 越界")?
                    .to_vec();
                updated_payloads.insert(name.clone(), snap);
            }
        }
        if b8_is_active_region(buf8, start) {
            for (name, data_off, data_len) in nvar_tail_offsets(buf8, start, end) {
                if let Some(payload) = updated_payloads.get(&name) {
                    if payload.len() == data_len {
                        buf8[data_off..data_off + data_len].copy_from_slice(payload);
                    } else {
                        return Err(format!(
                            "活跃 NVRAM {} 尾节点长度 {} 与 StdDefaults 长度 {} 不一致，无法同步",
                            name,
                            data_len,
                            payload.len()
                        ));
                    }
                }
            }
        }
    }
    if !any_std {
        return Err("FV_NVRAM 中未找到 StdDefaults，无法同步 NVRAM 默认值".to_string());
    }
    Ok(())
}

fn b8_is_active_region(buf8: &[u8], start: usize) -> bool {
    start + 0x100 <= buf8.len()
        && &buf8[start + 0x28..start + 0x2C] == b"_FVH"
        && buf8[start + 0x48 + 0x17] == 0xF8
}

// ---------------------------------------------------------------------------
// Layer 2: 9221315B
// ---------------------------------------------------------------------------

fn apply_9221315b_edits(
    buf8: &mut [u8],
    edits: &[ValidatedEdit],
) -> Result<Option<String>, String> {
    let Some(entry) = find_ffs_in_top_level(buf8, &GUID_STDDEF_TMPL) else {
        return Ok(None);
    };
    let orig_body = ffs_body(buf8, &entry).to_vec();
    let outer = parse_outer_sections(&orig_body);
    let mut inner_vec: Vec<(u8, Vec<u8>)>;
    let mut lz_payload: Option<Vec<u8>> = None;
    if let Some((_, sd)) = outer
        .iter()
        .find(|(st, sd)| *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA)
    {
        let doff = u16_le(sd, 16).ok_or("9221315B LZMA DataOffset 截断")? as usize;
        if doff < 24 || doff > sd.len() {
            return Err("9221315B LZMA DataOffset 非法".to_string());
        }
        lz_payload = Some(sd[doff - 4..].to_vec());
        let dec = lzma_decompress_efi(&sd[doff - 4..])?;
        inner_vec = parse_outer_sections(&dec)
            .into_iter()
            .map(|(t, d)| (t, d.to_vec()))
            .collect();
    } else {
        inner_vec = outer.iter().map(|(t, d)| (*t, d.to_vec())).collect();
    }
    let raw_idx = inner_vec
        .iter()
        .position(|(t, _)| *t == 0x19)
        .ok_or("9221315B 未找到 0x19 RAW 节")?;
    let mut raw = inner_vec[raw_idx].1.clone();
    let info = find_nvar_stddefaults(&raw, 0, raw.len()).ok_or("9221315B 中未找到 StdDefaults")?;
    for e in edits {
        if let Some(p) = info.payloads.iter().find(|p| p.name == e.varstore) {
            if e.var_offset as usize + e.data_width as usize > p.data_len {
                return Err(format!(
                    "9221315B StdDefaults {} 偏移越界: 0x{:04X}",
                    e.varstore, e.var_offset
                ));
            }
            write_le_n(
                &mut raw,
                p.data_off + e.var_offset as usize,
                e.data_width as usize,
                e.value,
            )?;
        }
    }
    inner_vec[raw_idx].1 = raw;
    let new_body = if lz_payload.is_some() {
        rebuild_lzma_module_with_inner_sections(&orig_body, &inner_vec)?
    } else {
        let refs: Vec<(u8, &[u8])> = inner_vec.iter().map(|(t, d)| (*t, d.as_slice())).collect();
        build_sections(&refs)
    };
    let new_ffs = build_ffs_with_state(&GUID_STDDEF_TMPL, entry.ftype, entry.attr, &new_body, 0xF8);
    replace_or_relocate_ffs(buf8, &GUID_STDDEF_TMPL, &new_ffs)?;
    Ok(Some("9221315B".to_string()))
}

// ---------------------------------------------------------------------------
// Layer 3: $SPF (FE612B72)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct SpfControlBlock {
    cb: usize,
    varid: u32,
    qid: u32,
    ndef: u32,
    control_ptr: u32,
}

fn resolve_spf_varids(spf: &[u8], p_vl: usize) -> Result<(Option<u32>, Option<u32>), String> {
    if p_vl + 4 > spf.len() {
        return Err("$SPF VarList 指针越界".to_string());
    }
    let count = u32_le(spf, p_vl).ok_or("$SPF VarList 截断")? as usize;
    let mut setup_id = None;
    let mut intel_id = None;
    for i in 0..count.min(4096) {
        let Some(rel) = u32_le(spf, p_vl + 4 + i * 4) else {
            break;
        };
        let e = p_vl + rel as usize;
        if e + 16 > spf.len() {
            continue;
        }
        if spf[e..e + 16] != GUID_VARSTORE_SETUP {
            continue;
        }
        let name_start = e + 16;
        let mut name_units = Vec::new();
        let mut p = name_start;
        while p + 1 < spf.len() && name_units.len() < 64 {
            let v = u16::from_le_bytes([spf[p], spf[p + 1]]);
            if v == 0 {
                break;
            }
            name_units.push(v);
            p += 2;
        }
        let name = String::from_utf16_lossy(&name_units);
        if name == "Setup" && setup_id.is_none() {
            setup_id = Some(i as u32);
        } else if name == "IntelSetup" && intel_id.is_none() {
            intel_id = Some(i as u32);
        }
    }
    Ok((setup_id, intel_id))
}

fn collect_spf_control_blocks(
    spf: &[u8],
    p_pl: usize,
    p_cb: usize,
) -> Result<Vec<SpfControlBlock>, String> {
    if p_pl + 4 > spf.len() || p_cb >= spf.len() {
        return Err("$SPF FormList/ControlPool 指针越界".to_string());
    }
    let form_cnt = u32_le(spf, p_pl).ok_or("$SPF FormList 截断")? as usize;
    let mut out = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    for i in 0..form_cnt.min(4096) {
        let Some(foff) = u32_le(spf, p_pl + 4 + i * 4) else {
            break;
        };
        let foff = foff as usize;
        if foff + 0x20 > spf.len() {
            continue;
        }
        let ccnt = u32_le(spf, foff + 0x1C).unwrap_or(0) as usize;
        if ccnt > 16384 || foff + 0x20 + ccnt * 4 > spf.len() {
            continue;
        }
        for j in 0..ccnt {
            let Some(coff) = u32_le(spf, foff + 0x20 + j * 4) else {
                break;
            };
            let cb = p_cb + coff as usize;
            if cb + 0x44 > spf.len() || !seen.insert(cb) {
                continue;
            }
            out.push(SpfControlBlock {
                cb,
                varid: u32_le(spf, cb + 0x08).unwrap_or(0),
                qid: u32_le(spf, cb + 0x0C).unwrap_or(0),
                ndef: u32_le(spf, cb + 0x10).unwrap_or(0),
                control_ptr: u32_le(spf, cb + 0x28).unwrap_or(0),
            });
        }
    }
    Ok(out)
}

fn apply_spf_edits(
    buf8: &mut [u8],
    edits: &[ValidatedEdit],
    controls_by_module: &ModuleSet,
) -> Result<Option<String>, String> {
    let Some(entry) = find_ffs_in_top_level(buf8, &GUID_SPF) else {
        return Ok(None);
    };
    let orig_body = ffs_body(buf8, &entry).to_vec();
    let outer = parse_outer_sections(&orig_body);
    let lz_sec = outer
        .iter()
        .find(|(st, sd)| *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA)
        .ok_or("$SPF 缺少外层 LZMA 节")?;
    let doff = u16_le(lz_sec.1, 16).ok_or("$SPF LZMA DataOffset 截断")? as usize;
    if doff < 24 || doff > lz_sec.1.len() {
        return Err("$SPF LZMA DataOffset 非法".to_string());
    }
    let dec = lzma_decompress_efi(&lz_sec.1[doff - 4..])?;
    let mut inner_vec: Vec<(u8, Vec<u8>)> = parse_outer_sections(&dec)
        .into_iter()
        .map(|(t, d)| (t, d.to_vec()))
        .collect();
    let sec18_idx = inner_vec
        .iter()
        .position(|(t, _)| *t == 0x18)
        .ok_or("$SPF 内层缺少 0x18 节")?;
    let sec18 = &inner_vec[sec18_idx].1;
    if sec18.len() < 16 + 0x48 || sec18[..16] != GUID_SPF {
        return Err("$SPF 0x18 节 Subtype GUID 或长度无效".to_string());
    }
    let mut spf = sec18[16..].to_vec();
    if &spf[..4] != b"$SPF" || u32_le(&spf, 4) != Some(0x200) {
        return Err("$SPF 头部签名/版本无效".to_string());
    }
    let p_pl = u32_le(&spf, 0x2C).ok_or("$SPF p_pl 截断")? as usize;
    let p_cb = u32_le(&spf, 0x30).ok_or("$SPF p_cb 截断")? as usize;
    let p_vl = u32_le(&spf, 0x34).ok_or("$SPF p_vl 截断")? as usize;
    let (varid_setup, varid_intel) = resolve_spf_varids(&spf, p_vl)?;
    let blocks = collect_spf_control_blocks(&spf, p_pl, p_cb)?;

    for e in edits {
        let expected_varid = match e.varstore.as_str() {
            "Setup" => varid_setup.ok_or("$SPF VarList 中未找到 Setup 变量")?,
            "IntelSetup" => varid_intel.ok_or("$SPF VarList 中未找到 IntelSetup 变量")?,
            other => return Err(format!("$SPF 不支持的变量名 {}", other)),
        };
        // Find control block by (varid, ControlPtr == ifr_offset), fallback (varid, qid) when unique.
        let mut cands: Vec<&SpfControlBlock> = blocks
            .iter()
            .filter(|b| b.varid == expected_varid && b.control_ptr == e.ifr_off as u32)
            .collect();
        if cands.len() > 1 {
            let filtered: Vec<&SpfControlBlock> = cands
                .iter()
                .copied()
                .filter(|b| b.qid == e.qid as u32)
                .collect();
            if filtered.len() == 1 {
                cands = filtered;
            }
        }
        let block = if cands.len() == 1 {
            Some(cands[0])
        } else if cands.is_empty() {
            let fallback: Vec<&SpfControlBlock> = blocks
                .iter()
                .filter(|b| b.varid == expected_varid && b.qid == e.qid as u32)
                .collect();
            if fallback.len() == 1 {
                Some(fallback[0])
            } else {
                // Try ControlPtr ignoring varid if unique (some dumps store varid differently)
                let cp_only: Vec<&SpfControlBlock> = blocks
                    .iter()
                    .filter(|b| b.control_ptr == e.ifr_off as u32 && b.qid == e.qid as u32)
                    .collect();
                if cp_only.len() == 1 {
                    Some(cp_only[0])
                } else {
                    None
                }
            }
        } else {
            None
        };
        let block = block.ok_or_else(|| {
            format!(
                "$SPF 未找到匹配的 CONTROL_INFO: {} varid={} ifr=0x{:X} qid=0x{:04X}",
                e.varstore, expected_varid, e.ifr_off, e.qid
            )
        })?;
        let cb = block.cb;
        let dw = e.data_width as usize;
        if cb + 0x40 + 2 * dw > spf.len() {
            return Err("$SPF CONTROL_INFO 默认值区越界".to_string());
        }
        write_le_n(&mut spf, cb + 0x40, dw, e.value)?;
        write_le_n(&mut spf, cb + 0x40 + dw, dw, e.value)?;
        let ndef = block.ndef as usize;
        let stride = 2 + ((dw + 1) & !1);
        let start = cb + 0x40 + 2 * dw;
        for k in 0..ndef {
            let slot = start + k * stride;
            if slot + 2 + dw > spf.len() {
                break;
            }
            let default_id = u16_le(&spf, slot).unwrap_or(0xFFFF);
            if default_id == 0 || default_id == 1 {
                write_le_n(&mut spf, slot + 2, dw, e.value)?;
            }
        }
    }
    let _ = controls_by_module;
    // Put spf body back preserving 16-byte subtype GUID.
    let mut new_sec18 = sec18.clone();
    new_sec18[16..].copy_from_slice(&spf);
    inner_vec[sec18_idx].1 = new_sec18;
    let new_body = rebuild_lzma_module_with_inner_sections(&orig_body, &inner_vec)?;
    let new_ffs = build_ffs_with_state(&GUID_SPF, entry.ftype, entry.attr, &new_body, 0xF8);
    replace_or_relocate_ffs(buf8, &GUID_SPF, &new_ffs)?;
    Ok(Some("$SPF".to_string()))
}

// ---------------------------------------------------------------------------
// Layer 4: Setup / Platform IFR + PE
// ---------------------------------------------------------------------------

fn write_ifr_default_value(pe: &mut [u8], pe_def_off: usize, value: u32) -> Result<(), String> {
    if pe_def_off + 5 > pe.len() {
        return Err("IFR DEFAULT 越界".to_string());
    }
    let type_idx = pe[pe_def_off + 4];
    if type_idx > 3 {
        return Err(format!("IFR DEFAULT type 非法: {}", type_idx));
    }
    let width = 1usize << type_idx;
    if pe_def_off + 5 + width > pe.len() {
        return Err("IFR DEFAULT 值越界".to_string());
    }
    let bytes = (value as u64).to_le_bytes();
    for i in 0..width.min(8) {
        pe[pe_def_off + 5 + i] = bytes[i];
    }
    Ok(())
}

fn apply_ifr_edits_for_module(
    buf8: &mut [u8],
    module: ModuleKind,
    edits: &[ValidatedEdit],
    parsed_module: &IfrModule,
) -> Result<Option<String>, String> {
    let my_edits: Vec<&ValidatedEdit> = edits.iter().filter(|e| e.module == module).collect();
    if my_edits.is_empty() {
        return Ok(None);
    }
    let (guid, name) = match module {
        ModuleKind::Setup => (GUID_SETUP, "Setup"),
        ModuleKind::Platform => (GUID_PLATFORM, "Platform"),
    };
    let entry =
        find_ffs_in_top_level(buf8, &guid).ok_or_else(|| format!("未找到 {} IFR 模块", name))?;
    let orig_body = ffs_body(buf8, &entry).to_vec();
    let mut pe = extract_module_pe(&orig_body)?;
    let fresh_hii = parse_pe_hii(&pe)?;
    let base = fresh_hii.form_pkg_pe_off;
    if base + parsed_module.hii.form_pkg.len() > pe.len() + 16 {
        // Sanity only; use exact bounds below.
    }
    for e in my_edits {
        let c = parsed_module
            .controls
            .get(e.ctrl_idx)
            .ok_or("IFR 控件索引越界")?;
        match c.opcode {
            0x05 => {
                // OneOf: set 0x10|0x20 on matching option, clear on others.
                for opt in &c.options {
                    let flags_off = base + opt.off + 4;
                    if flags_off >= pe.len() {
                        return Err("OneOf 选项 flags 偏移越界".to_string());
                    }
                    let mut f = pe[flags_off];
                    f &= !(0x10 | 0x20);
                    if opt.value == e.value {
                        f |= 0x10 | 0x20;
                    }
                    pe[flags_off] = f;
                }
                for def in &c.defaults {
                    if def.default_id == 0 || def.default_id == 1 {
                        write_ifr_default_value(&mut pe, base + def.off, e.value)?;
                    }
                }
            }
            0x06 => {
                // CheckBox flags live at control offset +13 (len == 14).
                let flags_off = base + c.off + 13;
                if flags_off >= pe.len() {
                    return Err("CheckBox flags 偏移越界".to_string());
                }
                let mut f = pe[flags_off];
                if e.value != 0 {
                    f |= 0x01 | 0x02;
                } else {
                    f &= !(0x01 | 0x02);
                }
                pe[flags_off] = f;
                for def in &c.defaults {
                    if def.default_id == 0 || def.default_id == 1 {
                        write_ifr_default_value(&mut pe, base + def.off, e.value)?;
                    }
                }
            }
            0x07 => {
                // Numeric: update child DEFAULT values only.
                for def in &c.defaults {
                    if def.default_id == 0 || def.default_id == 1 {
                        write_ifr_default_value(&mut pe, base + def.off, e.value)?;
                    }
                }
            }
            _ => {}
        }
    }
    recompute_pe_checksum(&mut pe)?;
    let new_body = rebuild_module_body_with_pe(&orig_body, &pe)?;
    let new_ffs = build_ffs_with_state(&guid, entry.ftype, entry.attr, &new_body, 0xF8);
    replace_or_relocate_ffs(buf8, &guid, &new_ffs)?;
    Ok(Some(format!("{} IFR", name)))
}

// ---------------------------------------------------------------------------
// Apply edits
// ---------------------------------------------------------------------------

pub fn apply_bios_setup_edits_impl(
    rom_path: &str,
    output_path: &str,
    edits: Vec<SetupEditRequest>,
) -> Result<BiosModifyResult, GateError> {
    if edits.is_empty() {
        return Err(GateError::new(
            "setup_edit_invalid",
            "至少需要提供一个 BIOS 设置修改项",
        ));
    }
    let rom = std::fs::read(rom_path).map_err(|e| {
        GateError::with_detail(
            "bios_read_failed",
            "无法读取 BIOS 镜像文件",
            format!("{} ({})", rom_path, e),
        )
    })?;
    let (prefix, bios8_ref) =
        split_rom(&rom).map_err(|e| GateError::new("setup_rom_invalid", e))?;
    let mods = load_module_set(bios8_ref);
    let validated =
        validate_edits(&mods, &edits).map_err(|e| GateError::new("setup_edit_invalid", e))?;
    let mut work = bios8_ref.to_vec();
    let mut layers: Vec<String> = Vec::new();

    apply_nvram_edits(&mut work, &validated)
        .map_err(|e| GateError::new("setup_nvram_sync_failed", e))?;
    layers.push("FV_NVRAM".to_string());

    if let Some(l) = apply_9221315b_edits(&mut work, &validated)
        .map_err(|e| GateError::new("setup_9221315b_sync_failed", e))?
    {
        layers.push(l);
    }
    if let Some(l) = apply_spf_edits(&mut work, &validated, &mods)
        .map_err(|e| GateError::new("setup_spf_sync_failed", e))?
    {
        layers.push(l);
    }
    if let Some(setup_mod) = &mods.setup {
        if let Some(l) =
            apply_ifr_edits_for_module(&mut work, ModuleKind::Setup, &validated, setup_mod)
                .map_err(|e| GateError::new("setup_ifr_sync_failed", e))?
        {
            layers.push(l);
        }
    }
    if let Some(plat_mod) = &mods.platform {
        if let Some(l) =
            apply_ifr_edits_for_module(&mut work, ModuleKind::Platform, &validated, plat_mod)
                .map_err(|e| GateError::new("setup_ifr_sync_failed", e))?
        {
            layers.push(l);
        }
    }
    normalize_fvs_pads_and_alignment(&mut work)
        .map_err(|e| GateError::new("setup_fv_normalize_failed", e))?;
    let new_rom = reassemble_rom(prefix, &work);
    verify_modified_rom(&rom, &new_rom).map_err(|e| GateError::new("setup_verify_failed", e))?;
    write_atomic(output_path, &new_rom).map_err(|e| GateError::new("setup_write_failed", e))?;
    Ok(BiosModifyResult {
        output_path: output_path.to_string(),
        size_bytes: new_rom.len(),
        sha256: crate::guardrails::compute_bytes_sha256(&new_rom),
        applied_edits: validated.len(),
        layers,
        warnings: mods.warnings,
    })
}

// The following helper is used by integration tests to independently verify
// that all four layers carry the edited value.
#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_mod() -> String {
        r"G:\DOWNS\X99-BIOS\repo\Huananzhi-X99-TF-V3.0-ReBAR-Native\TFZH_V3R.ROM".to_string()
    }

    fn temp_file(tag: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "snowmod_setup_test_{}_{}_{}.ROM",
            tag,
            std::process::id(),
            chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        p
    }

    fn control_by_key(info: &BiosSetupInfo, key: &str) -> QuickControlInfo {
        info.quick_controls
            .iter()
            .find(|c| c.key == key)
            .unwrap_or_else(|| panic!("quick control {} not found", key))
            .clone()
    }

    #[test]
    fn test_4_setup_inspect_and_four_way_edit_round_trip() {
        let mod_path = fixture_mod();
        if !std::path::Path::new(&mod_path).exists() {
            eprintln!("[skip] 缺少参考固件: {}", mod_path);
            return;
        }
        let orig = std::fs::read(&mod_path).unwrap();
        let info = inspect_bios_setup_impl(&mod_path).expect("inspect setup");
        assert!(info.has_setup_ifr && info.has_platform_ifr);
        assert_eq!(info.setup_var_size, Some(0x53));
        assert_eq!(info.intel_setup_var_size, Some(0x17CB));
        assert!(
            info.all_controls.len() > info.quick_controls.len(),
            "all_controls ({}) 应包含比 quick_controls ({}) 更多的 BIOS 菜单项",
            info.all_controls.len(),
            info.quick_controls.len()
        );

        let above4g = control_by_key(&info, "above_4g");
        assert_eq!(above4g.varstore, "Setup");
        assert_eq!(above4g.var_offset, 0x1E);
        let csm = control_by_key(&info, "csm_support");
        assert_eq!(csm.var_offset, 0x4A);
        let oc_feature = control_by_key(&info, "oc_feature");
        assert_eq!(oc_feature.varstore, "IntelSetup");
        assert_eq!(oc_feature.var_offset, 0x161E);
        let core_volt = control_by_key(&info, "core_volt_mv");
        assert_eq!(core_volt.var_offset, 0x1644);
        let core_prefix = control_by_key(&info, "core_volt_prefix");
        assert_eq!(core_prefix.var_offset, 0x1646);
        assert_eq!(core_prefix.title, "偏移符号");
        let pl1_time_window = control_by_key(&info, "pl1_time_window");
        assert_eq!(pl1_time_window.varstore, "IntelSetup");
        assert_eq!(pl1_time_window.var_offset, 0x13B8);
        let svid_support = control_by_key(&info, "svid_support");
        assert_eq!(svid_support.varstore, "IntelSetup");
        assert_eq!(svid_support.var_offset, 0x168D);
        // Every X99 quick-control matcher key that exists in this ROM should be
        // discovered dynamically (quiet_boot is absent from this particular IFR).
        for key in [
            "above_4g",
            "resize_bar",
            "csm_support",
            "oprom_video",
            "oprom_storage",
            "oprom_other",
            "acpi_sleep",
            "oc_feature",
            "oc_lock",
            "core_max_ratio",
            "core_volt_mv",
            "core_volt_prefix",
            "clr_max_ratio",
            "clr_min_ratio",
            "clr_volt_mv",
            "clr_volt_prefix",
            "sa_volt_mv",
            "sa_volt_prefix",
            "pl1_en",
            "pl1_watts",
            "pl1_time_window",
            "pl2_en",
            "pl2_watts",
            "svid_support",
            "cpu_c_state",
            "pkg_c_limit",
            "cpu_c3",
            "cpu_c6",
            "pch_dmi_aspm",
            "memtest",
            "cmd_timing",
        ] {
            assert!(
                info.quick_controls.iter().any(|c| c.key == key),
                "quick control {} 未匹配",
                key
            );
        }

        // Presets should be concrete and use the IFR's real option values.
        assert!(!info.sweetspot.is_empty());
        assert!(!info.compat_def.is_empty());
        let sweet_csm = info
            .sweetspot
            .iter()
            .find(|e| e.key.as_deref() == Some("csm_support"))
            .unwrap();
        let compat_csm = info
            .compat_def
            .iter()
            .find(|e| e.key.as_deref() == Some("csm_support"))
            .unwrap();
        assert_eq!(sweet_csm.value, 0); // Disabled
        assert_eq!(compat_csm.value, 1); // Enabled
        let sweet_prefix = info
            .sweetspot
            .iter()
            .find(|e| e.key.as_deref() == Some("core_volt_prefix"))
            .unwrap();
        assert_eq!(sweet_prefix.value, 1); // "-" option raw value
        let sweet_oclock = info
            .sweetspot
            .iter()
            .find(|e| e.key.as_deref() == Some("oc_lock"))
            .unwrap();
        assert_eq!(sweet_oclock.value, 1); // Disabled option raw value in this IFR

        // Edit: CSM Support=Enabled(1), Above4G=Disabled(0), Core Voltage Offset=20mV
        let edits = vec![
            SetupEditRequest {
                varstore: "Setup".to_string(),
                var_offset: csm.var_offset,
                data_width: Some(1),
                value: 1,
                label: None,
                key: Some("csm_support".to_string()),
            },
            SetupEditRequest {
                varstore: "Setup".to_string(),
                var_offset: above4g.var_offset,
                data_width: Some(1),
                value: 0,
                label: None,
                key: Some("above_4g".to_string()),
            },
            SetupEditRequest {
                varstore: "IntelSetup".to_string(),
                var_offset: core_volt.var_offset,
                data_width: Some(2),
                value: 20,
                label: None,
                key: Some("core_volt_mv".to_string()),
            },
        ];
        let out = temp_file("roundtrip");
        let res = apply_bios_setup_edits_impl(&mod_path, &out.to_string_lossy(), edits)
            .expect("apply setup edits");
        assert_eq!(res.applied_edits, 3);
        let new_rom = std::fs::read(&out).unwrap();
        verify_modified_rom(&orig, &new_rom).expect("verify modified rom");

        // 1) Re-inspect via public API.
        let info2 = inspect_bios_setup_impl(&out.to_string_lossy()).expect("re-inspect");
        assert_eq!(control_by_key(&info2, "csm_support").current_value, 1);
        assert_eq!(control_by_key(&info2, "above_4g").current_value, 0);
        assert_eq!(control_by_key(&info2, "core_volt_mv").current_value, 20);

        // 2) Directly verify all four layers.
        let (_, bios8) = split_rom(&new_rom).unwrap();
        // NVRAM StdDefaults
        let nv = find_nvar_stddefaults(bios8, 0x60, 0x4_0000).expect("NVRAM StdDefaults");
        let setup_p = nv.payloads.iter().find(|p| p.name == "Setup").unwrap();
        let intel_p = nv.payloads.iter().find(|p| p.name == "IntelSetup").unwrap();
        assert_eq!(bios8[setup_p.data_off + 0x4A], 1);
        assert_eq!(bios8[setup_p.data_off + 0x1E], 0);
        assert_eq!(read_le_n(bios8, intel_p.data_off + 0x1644, 2), Some(20));
        // 9221315B
        let raw922 = extract_9221315b_inner_raw(bios8).unwrap().unwrap();
        let sd922 = find_nvar_stddefaults(&raw922, 0, raw922.len()).expect("9221315B StdDefaults");
        let setup922 = sd922.payloads.iter().find(|p| p.name == "Setup").unwrap();
        let intel922 = sd922
            .payloads
            .iter()
            .find(|p| p.name == "IntelSetup")
            .unwrap();
        assert_eq!(raw922[setup922.data_off + 0x4A], 1);
        assert_eq!(raw922[setup922.data_off + 0x1E], 0);
        assert_eq!(read_le_n(&raw922, intel922.data_off + 0x1644, 2), Some(20));
        // $SPF
        let spf_entry = find_ffs_in_top_level(bios8, &GUID_SPF).unwrap();
        let spf_body = ffs_body(bios8, &spf_entry);
        let dec = decompress_lzma_section_body(spf_body).expect("spf lzma");
        let secs = parse_outer_sections(&dec);
        let sec18 = secs.iter().find(|(t, _)| *t == 0x18).unwrap().1;
        let spf = &sec18[16..];
        let p_pl = u32_le(spf, 0x2C).unwrap() as usize;
        let p_cb = u32_le(spf, 0x30).unwrap() as usize;
        let p_vl = u32_le(spf, 0x34).unwrap() as usize;
        let (vsid_setup, vsid_intel) = resolve_spf_varids(spf, p_vl).unwrap();
        assert_eq!(vsid_setup, Some(0));
        assert_eq!(vsid_intel, Some(82));
        let blocks = collect_spf_control_blocks(spf, p_pl, p_cb).unwrap();
        let check_spf_cb = |varid: u32, cp: u32, dw: usize, expected: u32, ndef_expected: u32| {
            let b = blocks
                .iter()
                .find(|b| b.varid == varid && b.control_ptr == cp)
                .unwrap_or_else(|| panic!("spf block varid={} cp=0x{:X}", varid, cp));
            assert_eq!(b.ndef, ndef_expected);
            assert_eq!(read_le_n(spf, b.cb + 0x40, dw), Some(expected));
            assert_eq!(read_le_n(spf, b.cb + 0x40 + dw, dw), Some(expected));
            let stride = 2 + ((dw + 1) & !1);
            let start = b.cb + 0x40 + 2 * dw;
            let mut checked = 0;
            for k in 0..b.ndef as usize {
                let slot = start + k * stride;
                let id = u16_le(spf, slot).unwrap();
                if id == 0 || id == 1 {
                    assert_eq!(read_le_n(spf, slot + 2, dw), Some(expected));
                    checked += 1;
                }
            }
            if b.ndef > 0 {
                assert!(checked > 0);
            }
        };
        let setup_mod = load_module_set(bios8).setup.unwrap();
        let plat_mod = load_module_set(bios8).platform.unwrap();
        let c_csm = setup_mod.controls.iter().find(|c| c.voff == 0x4A).unwrap();
        let c_a4g = setup_mod.controls.iter().find(|c| c.voff == 0x1E).unwrap();
        let c_cv = plat_mod.controls.iter().find(|c| c.voff == 0x1644).unwrap();
        check_spf_cb(0, c_csm.off as u32, 1, 1, 0);
        check_spf_cb(0, c_a4g.off as u32, 1, 0, 1);
        check_spf_cb(82, c_cv.off as u32, 2, 20, 2);

        // 3) IFR:
        // - Setup CSM option "启用" has default flags 0x30; Above4G option "禁用" has 0x30.
        // - Platform Core Voltage Offset child DEFAULT values are 20.
        let setup_body =
            ffs_body(bios8, &find_ffs_in_top_level(bios8, &GUID_SETUP).unwrap()).to_vec();
        let setup_pe = extract_module_pe(&setup_body).unwrap();
        let setup_hii = parse_pe_hii(&setup_pe).unwrap();
        let base = setup_hii.form_pkg_pe_off;
        for opt in &c_csm.options {
            let f = setup_pe[base + opt.off + 4];
            if opt.label == "启用" {
                assert_eq!(f & 0x30, 0x30);
            } else {
                assert_eq!(f & 0x30, 0);
            }
        }
        for opt in &c_a4g.options {
            let f = setup_pe[base + opt.off + 4];
            if opt.label == "禁用" {
                assert_eq!(f & 0x30, 0x30);
            } else {
                assert_eq!(f & 0x30, 0);
            }
        }
        assert_eq!(setup_pe[base + c_csm.defaults[0].off + 5], 1);
        let plat_body = ffs_body(
            bios8,
            &find_ffs_in_top_level(bios8, &GUID_PLATFORM).unwrap(),
        )
        .to_vec();
        let plat_pe = extract_module_pe(&plat_body).unwrap();
        let plat_hii = parse_pe_hii(&plat_pe).unwrap();
        let pbase = plat_hii.form_pkg_pe_off;
        for def in &c_cv.defaults {
            assert_eq!(read_le_n(&plat_pe, pbase + def.off + 5, 2), Some(20));
        }
        let (ok, stored, calc) = verify_pe_checksum(&plat_pe);
        assert!(
            ok,
            "Platform PE checksum invalid stored=0x{:X} calc=0x{:X}",
            stored, calc
        );
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn test_5_presets_apply_round_trip() {
        let mod_path = fixture_mod();
        if !std::path::Path::new(&mod_path).exists() {
            eprintln!("[skip] 缺少参考固件: {}", mod_path);
            return;
        }
        let orig = std::fs::read(&mod_path).unwrap();
        let info = inspect_bios_setup_impl(&mod_path).expect("inspect setup");
        for (tag, preset) in [
            ("sweetspot", &info.sweetspot),
            ("compat_def", &info.compat_def),
        ] {
            assert!(!preset.is_empty());
            let out = temp_file(tag);
            let res =
                apply_bios_setup_edits_impl(&mod_path, &out.to_string_lossy(), preset.clone())
                    .unwrap_or_else(|e| panic!("apply {} preset failed: {:?}", tag, e));
            assert_eq!(res.applied_edits, preset.len());
            let new_rom = std::fs::read(&out).unwrap();
            verify_modified_rom(&orig, &new_rom).expect("verify preset rom");
            let info2 = inspect_bios_setup_impl(&out.to_string_lossy()).expect("re-inspect");
            for edit in preset {
                if let Some(key) = &edit.key {
                    let c = info2
                        .quick_controls
                        .iter()
                        .find(|c| &c.key == key)
                        .unwrap_or_else(|| panic!("{} key {} missing after apply", tag, key));
                    assert_eq!(
                        c.current_value, edit.value,
                        "{} key {} value mismatch",
                        tag, key
                    );
                }
            }
            let _ = std::fs::remove_file(&out);
        }
    }
}
