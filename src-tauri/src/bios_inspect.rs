//! Detailed read-only BIOS image inspection for X99 AMI Aptio V ROMs.

use crate::session::GateError;
use crate::uefi_fs::*;
use md5::Digest as _;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrocodeEntryInfo {
    pub cpuid_hex: String,
    pub rev_hex: String,
    pub date: String,
    pub size_bytes: u32,
    pub tag: String,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BiosFeatureSummary {
    #[serde(rename = "hasA134C001")]
    pub has_a134c001: bool,
    pub a134_summary: String,
    pub has_a134_s3_pei: bool,
    pub has_mp_all: bool,
    pub mp_all_name: String,
    pub ppm_patched: bool,
    pub has_ser8989: bool,
    pub rebar_mode: String,
    pub logo_mode: String,
    pub is_localized_zh: bool,
    pub has_spf: bool,
    pub spf_valid: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SmbiosIdentity {
    pub bios_vendor: Option<String>,
    pub bios_version: Option<String>,
    pub bios_date: Option<String>,
    pub system_manufacturer: Option<String>,
    pub system_product: Option<String>,
    pub system_version: Option<String>,
    pub board_manufacturer: Option<String>,
    pub board_product: Option<String>,
    pub board_version: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnlockedMenuStatus {
    pub form_id_hex: String,
    pub title: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BiosRomInfo {
    pub path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub image_kind: String,
    pub sha256: String,
    pub md5: String,
    pub fid: Option<String>,
    pub fid_offset_hex: Option<String>,
    pub pch_family: String,
    pub brand_tag: Option<String>,
    pub brand_bios_date: Option<String>,
    pub brand_vendor: Option<String>,
    pub smbios_static_strings: Vec<String>,
    pub smbios_identity: SmbiosIdentity,
    pub fv_count: usize,
    pub fv_checksums_ok: bool,
    pub fit_offset_hex: Option<String>,
    pub fit_valid: bool,
    pub microcodes: Vec<MicrocodeEntryInfo>,
    pub has_306f2: bool,
    pub has_406f1: bool,
    pub mpdt_present: bool,
    pub features: BiosFeatureSummary,
    pub unlocked_menus: Vec<UnlockedMenuStatus>,
    pub setup_var_size: Option<usize>,
    pub intel_setup_var_size: Option<usize>,
    pub warnings: Vec<String>,
}

fn md5_hex(bytes: &[u8]) -> String {
    let mut hasher = md5::Md5::new();
    md5::Digest::update(&mut hasher, bytes);
    hex::encode(md5::Digest::finalize(hasher))
}

fn extract_microcode_blob(body: &[u8]) -> Vec<u8> {
    let secs = parse_outer_sections(body);
    for (st, sd) in &secs {
        if *st == 0x19 {
            return sd.to_vec();
        }
    }
    for (st, sd) in &secs {
        if *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA {
            let doff = match u16_le(sd, 16) {
                Some(v) => v as usize,
                None => continue,
            };
            if doff < 24 || doff > sd.len() {
                continue;
            }
            if let Ok(dec) = lzma_decompress_efi(&sd[doff - 4..]) {
                for (ist, isd) in parse_outer_sections(&dec) {
                    if ist == 0x19 {
                        return isd.to_vec();
                    }
                }
                return dec;
            }
        }
    }
    body.to_vec()
}

fn microcode_tag(cpuid: u32) -> String {
    match cpuid {
        0x0306F2 => "Haswell-EP E5 v3 正式版（阻碍全核睿频）".to_string(),
        0x0306F1 => "Haswell-EP 早期工程版".to_string(),
        0x0306F0 => "Haswell-EP ES/QS".to_string(),
        0x0406F1 => "Broadwell-EP E5 v4".to_string(),
        0x0406F0 => "Broadwell-EP 早期工程版".to_string(),
        _ => "其他/未知微码".to_string(),
    }
}

fn parse_microcodes(
    bios8: &[u8],
    warnings: &mut Vec<String>,
) -> (Vec<MicrocodeEntryInfo>, bool, bool, bool) {
    let mut entries = Vec::new();
    let mut has_306f2 = false;
    let mut has_406f1 = false;
    let mut mpdt_present = false;
    for fv in find_top_fvs(bios8) {
        let Ok(ffs_entries) = iter_ffs(bios8, &fv) else {
            continue;
        };
        for e in ffs_entries {
            if e.guid != GUID_MICROCODE || e.ftype == 0xF0 {
                continue;
            }
            let body = ffs_body(bios8, &e);
            let blob = extract_microcode_blob(body);
            if find_subslice(&blob, b"MPDT").is_some() || find_subslice(body, b"MPDT").is_some() {
                mpdt_present = true;
            }
            let mut off = 0usize;
            while off + 48 <= blob.len() {
                if &blob[off..off + 4] == b"MPDT" {
                    break;
                }
                let hver = u32_le(&blob, off).unwrap_or(0);
                if hver != 1 {
                    break;
                }
                let rev = u32_le(&blob, off + 4).unwrap_or(0);
                let date_raw = u32_le(&blob, off + 8).unwrap_or(0);
                let cpuid = u32_le(&blob, off + 12).unwrap_or(0);
                let dsz = u32_le(&blob, off + 28).unwrap_or(0);
                let mut tsz = u32_le(&blob, off + 32).unwrap_or(0);
                if tsz == 0 {
                    tsz = 2048;
                }
                if dsz > tsz || tsz < 48 || off + tsz as usize > blob.len() {
                    break;
                }
                let date = format!(
                    "{:04X}-{:02X}-{:02X}",
                    date_raw & 0xFFFF,
                    (date_raw >> 24) & 0xFF,
                    (date_raw >> 16) & 0xFF
                );
                if cpuid == 0x0306F2 {
                    has_306f2 = true;
                }
                if cpuid == 0x0406F1 {
                    has_406f1 = true;
                }
                entries.push(MicrocodeEntryInfo {
                    cpuid_hex: format!("0x{:06X}", cpuid),
                    rev_hex: format!("0x{:08X}", rev),
                    date,
                    size_bytes: tsz,
                    tag: microcode_tag(cpuid),
                });
                off += tsz as usize;
            }
        }
    }
    if has_306f2 {
        warnings.push("固件仍含 0x306F2 微码（会限制 E5 v3 全核睿频）".to_string());
    }
    (entries, has_306f2, has_406f1, mpdt_present)
}

fn detect_pch_family(rom: &[u8]) -> String {
    if rom.len() == ROM_8M {
        return "8 MB 纯 BIOS 镜像（不含 IFD/ME）".to_string();
    }
    if rom.len() != ROM_16M {
        return "未知大小镜像（不含 IFD/ME）".to_string();
    }
    let ifd = &rom[..ROM_8M];
    let mut pchstrap0: Option<u32> = None;
    if ifd.len() >= 0x1000 && u32_le(ifd, 0x10) == Some(0x0FF0_A55A) {
        if let Some(flmap1) = u32_le(ifd, 0x18) {
            let fpsba = (((flmap1 >> 16) & 0xFF) as usize) * 0x10;
            let psl = ((flmap1 >> 24) & 0xFF) as usize;
            if psl >= 1 && fpsba + 4 <= 0x1000 {
                pchstrap0 = u32_le(ifd, fpsba);
            }
        }
    }
    let mut fpt_names: Vec<String> = Vec::new();
    if let Some(fpt_pos) = find_subslice(ifd, b"$FPT") {
        if fpt_pos + 0x30 <= ifd.len() {
            let num = u32_le(ifd, fpt_pos + 4).unwrap_or(0) as usize;
            let mut start = fpt_pos + 0x20;
            // Validate first entry looks like an ASCII partition name; otherwise try +0x10.
            let plausible = |off: usize| -> bool {
                off + 8 <= ifd.len()
                    && ifd[off..off + 8].iter().all(|&b| {
                        b == 0
                            || b == 0xFF
                            || b.is_ascii_uppercase()
                            || b.is_ascii_digit()
                            || b == b'_'
                    })
                    && ifd[off..off + 8].iter().any(|b| b.is_ascii_uppercase())
            };
            if !plausible(start) && plausible(fpt_pos + 0x10) {
                start = fpt_pos + 0x10;
            }
            let max_entries = num.min(64);
            for i in 0..max_entries {
                let off = start + i * 0x20;
                if off + 8 > ifd.len() {
                    break;
                }
                let name_bytes = &ifd[off..off + 8];
                if !plausible(off) {
                    break;
                }
                let end = name_bytes
                    .iter()
                    .position(|&b| b == 0 || b == 0xFF)
                    .unwrap_or(8);
                fpt_names.push(String::from_utf8_lossy(&name_bytes[..end]).to_string());
            }
        }
    }
    let has_name = |n: &str| fpt_names.iter().any(|x| x == n);
    if has_name("FAD0") || has_name("IGRT") || has_name("FAD1") {
        return "ME 6.0".to_string();
    }
    if has_name("MFSB") || has_name("SCA") || has_name("ASAP") {
        return "SPS 3.1".to_string();
    }
    match pchstrap0 {
        Some(0x4120_9783) | Some(0x4120_D783) => "SPS 3.1".to_string(),
        Some(0x0020_D7A2) => "ME 9.1.30".to_string(),
        Some(0x2020_D783) | Some(0x0020_D783) => "ME 9.1.37".to_string(),
        Some(0x0020_D483) => "ME 9.1.40".to_string(),
        _ => {
            if has_name("PSVN") || has_name("MDES") {
                "ME 9.1.x".to_string()
            } else {
                "未知 PCH / ME".to_string()
            }
        }
    }
}

fn get_module_pe(bios8: &[u8], guid: &[u8; 16]) -> Option<Vec<u8>> {
    let entry = find_ffs_in_top_level(bios8, guid)?;
    extract_module_pe(ffs_body(bios8, &entry)).ok()
}

fn extract_pe_ascii_strings(pe: &[u8], min_len: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for (i, &b) in pe.iter().enumerate() {
        if (0x20..=0x7E).contains(&b) {
            if start.is_none() {
                start = Some(i);
            }
        } else {
            if let Some(s) = start.take() {
                if i - s >= min_len {
                    out.push(String::from_utf8_lossy(&pe[s..i]).to_string());
                }
            }
        }
    }
    if let Some(s) = start {
        if pe.len() - s >= min_len {
            out.push(String::from_utf8_lossy(&pe[s..]).to_string());
        }
    }
    out
}

fn extract_brand_info(bios8: &[u8]) -> (Option<String>, Option<String>, Option<String>) {
    let Some(pe) = get_module_pe(bios8, &GUID_BRAND) else {
        return (None, None, None);
    };
    let strings = extract_pe_ascii_strings(&pe, 4);
    let mut vendor = None;
    let mut tag = None;
    let mut date = None;
    for s in &strings {
        if date.is_none() {
            let b = s.as_bytes();
            if b.len() == 10
                && b[2] == b'/'
                && b[5] == b'/'
                && b[0..2].iter().all(|c| c.is_ascii_digit())
                && b[3..5].iter().all(|c| c.is_ascii_digit())
                && b[6..10].iter().all(|c| c.is_ascii_digit())
            {
                date = Some(s.clone());
            }
        }
        if vendor.is_none() && s.contains("SnowMod") && s.contains("(AMI)") && !s.contains('|') {
            vendor = Some(s.clone());
        }
        if tag.is_none()
            && s.starts_with("SnowMod-")
            && s.contains("-v")
            && !s.contains(' ')
            && !s.contains('|')
        {
            tag = Some(s.clone());
        }
    }
    if vendor.is_none() {
        vendor = strings
            .iter()
            .find(|s| s.contains("SnowMod") && s.contains('(') && !s.contains('|'))
            .cloned();
    }
    (vendor, tag, date)
}

fn parse_smbios_strings(payload: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let n = payload.len();
    let mut off = 0usize;
    while off + 4 <= n {
        let stype = payload[off];
        if stype == 0x7F {
            break;
        }
        let len = payload[off + 1] as usize;
        if len < 4 || off + len > n {
            break;
        }
        let mut p = off + len;
        while p < n && payload[p] != 0 {
            let s = p;
            while p < n && payload[p] != 0 {
                p += 1;
            }
            let text: String = payload[s..p]
                .iter()
                .map(|&b| {
                    if b.is_ascii_graphic() || b == b' ' {
                        b as char
                    } else {
                        '?'
                    }
                })
                .collect();
            if !text.trim().is_empty() {
                out.push(text.trim().to_string());
            }
            if p < n {
                p += 1;
            }
        }
        if p < n && payload[p] == 0 {
            p += 1;
            if p < n && payload[p] == 0 {
                p += 1;
            }
        }
        off = p;
    }
    out
}
fn extract_smbios_payload(bios8: &[u8]) -> Option<Vec<u8>> {
    let entry = find_ffs_in_top_level(bios8, &GUID_SMBIOS_STATIC)?;
    let body = ffs_body(bios8, &entry);
    let outer = parse_outer_sections(body);
    let mut payload: Option<Vec<u8>> = None;
    for (st, sd) in &outer {
        if *st == 0x18 || *st == 0x19 {
            payload = Some(sd.to_vec());
            break;
        }
        if *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA {
            let Some(doff) = u16_le(sd, 16) else {
                continue;
            };
            let doff = doff as usize;
            if doff < 24 || doff > sd.len() {
                continue;
            }
            if let Ok(dec) = lzma_decompress_efi(&sd[doff - 4..]) {
                for (ist, isd) in parse_outer_sections(&dec) {
                    if ist == 0x18 || ist == 0x19 {
                        payload = Some(isd.to_vec());
                        break;
                    }
                }
                if payload.is_some() {
                    break;
                }
            }
        }
    }
    let mut payload = payload?;
    if payload.len() > 16 {
        payload.drain(..16); // skip FreeformSubtypeGuid subtype GUID
    }
    Some(payload)
}

fn extract_smbios_static_strings(bios8: &[u8]) -> Vec<String> {
    let Some(payload) = extract_smbios_payload(bios8) else {
        return Vec::new();
    };
    let parsed = parse_smbios_strings(&payload);
    if !parsed.is_empty() {
        return parsed;
    }
    extract_pe_ascii_strings(&payload, 4)
}

fn smbios_clean_string(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty()
        || t.eq_ignore_ascii_case("Default string")
        || t.eq_ignore_ascii_case("To be filled by O.E.M.")
        || t.eq_ignore_ascii_case("System manufacturer")
        || t.eq_ignore_ascii_case("System Product Name")
        || t.eq_ignore_ascii_case("System Version")
    {
        None
    } else {
        Some(t.to_string())
    }
}

fn parse_smbios_identity(payload: &[u8]) -> SmbiosIdentity {
    let mut id = SmbiosIdentity::default();
    let n = payload.len();
    let mut off = 0usize;
    while off + 4 <= n {
        let stype = payload[off];
        if stype == 0x7F {
            break;
        }
        let len = payload[off + 1] as usize;
        if len < 4 || off + len > n {
            break;
        }
        let mut p = off + len;
        let mut strings: Vec<String> = Vec::new();
        while p < n && payload[p] != 0 {
            let s = p;
            while p < n && payload[p] != 0 {
                p += 1;
            }
            strings.push(String::from_utf8_lossy(&payload[s..p]).to_string());
            if p < n {
                p += 1;
            }
        }
        if p < n && payload[p] == 0 {
            p += 1;
            if p < n && payload[p] == 0 {
                p += 1;
            }
        }
        let get = |idx: usize| -> Option<String> {
            idx.checked_sub(1)
                .and_then(|i| strings.get(i))
                .and_then(|s| smbios_clean_string(s))
        };
        if stype == 0 && len >= 9 {
            if id.bios_vendor.is_none() {
                id.bios_vendor = get(payload[off + 4] as usize);
            }
            if id.bios_version.is_none() {
                id.bios_version = get(payload[off + 5] as usize);
            }
            if id.bios_date.is_none() {
                id.bios_date = get(payload[off + 8] as usize);
            }
        } else if stype == 1 && len >= 7 {
            if id.system_manufacturer.is_none() {
                id.system_manufacturer = get(payload[off + 4] as usize);
            }
            if id.system_product.is_none() {
                id.system_product = get(payload[off + 5] as usize);
            }
            if id.system_version.is_none() {
                id.system_version = get(payload[off + 6] as usize);
            }
        } else if stype == 2 && len >= 7 {
            if id.board_manufacturer.is_none() {
                id.board_manufacturer = get(payload[off + 4] as usize);
            }
            if id.board_product.is_none() {
                id.board_product = get(payload[off + 5] as usize);
            }
            if id.board_version.is_none() {
                id.board_version = get(payload[off + 6] as usize);
            }
        }
        off = p;
    }
    id
}

fn validate_spf(bios8: &[u8]) -> bool {
    let Some(entry) = find_ffs_in_top_level(bios8, &GUID_SPF) else {
        return false;
    };
    let body = ffs_body(bios8, &entry);
    let outer = parse_outer_sections(body);
    let mut inner_secs: Option<Vec<(u8, Vec<u8>)>> = None;
    for (st, sd) in &outer {
        if *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA {
            let Some(doff) = u16_le(sd, 16) else {
                return false;
            };
            let doff = doff as usize;
            if doff < 24 || doff > sd.len() {
                return false;
            }
            let Ok(dec) = lzma_decompress_efi(&sd[doff - 4..]) else {
                return false;
            };
            inner_secs = Some(
                parse_outer_sections(&dec)
                    .into_iter()
                    .map(|(t, d)| (t, d.to_vec()))
                    .collect(),
            );
            break;
        }
    }
    let secs = match inner_secs {
        Some(v) => v,
        None => outer.iter().map(|(t, d)| (*t, d.to_vec())).collect(),
    };
    let Some((_, sec18)) = secs.iter().find(|(t, _)| *t == 0x18) else {
        return false;
    };
    if sec18.len() < 16 + 0x48 || sec18[..16] != GUID_SPF {
        return false;
    }
    let spf = &sec18[16..];
    if &spf[..4] != b"$SPF" {
        return false;
    }
    if u32_le(spf, 4) != Some(0x200) || u32_le(spf, 0x44) != Some(spf.len() as u32) {
        return false;
    }
    let (Some(p_pl), Some(p_cb), Some(p_vl)) =
        (u32_le(spf, 0x2C), u32_le(spf, 0x30), u32_le(spf, 0x34))
    else {
        return false;
    };
    let (p_pl, p_cb, p_vl) = (p_pl as usize, p_cb as usize, p_vl as usize);
    if p_pl + 4 > spf.len() || p_cb >= spf.len() || p_vl + 4 > spf.len() {
        return false;
    }
    let form_cnt = u32_le(spf, p_pl).unwrap_or(0) as usize;
    if form_cnt > 4096 || p_pl + 4 + form_cnt * 4 > spf.len() {
        return false;
    }
    for i in 0..form_cnt.min(4096) {
        let Some(foff) = u32_le(spf, p_pl + 4 + i * 4) else {
            return false;
        };
        let foff = foff as usize;
        if foff + 0x20 > spf.len() {
            return false;
        }
        let ccnt = u32_le(spf, foff + 0x1C).unwrap_or(0) as usize;
        if ccnt > 8192 || foff + 0x20 + ccnt * 4 > spf.len() {
            return false;
        }
        for j in 0..ccnt {
            let Some(coff) = u32_le(spf, foff + 0x20 + j * 4) else {
                return false;
            };
            if p_cb + coff as usize + 0x2C > spf.len() {
                return false;
            }
        }
    }
    let var_cnt = u32_le(spf, p_vl).unwrap_or(0) as usize;
    if var_cnt > 4096 || p_vl + 4 + var_cnt * 4 > spf.len() {
        return false;
    }
    for i in 0..var_cnt.min(4096) {
        let Some(rel) = u32_le(spf, p_vl + 4 + i * 4) else {
            return false;
        };
        if p_vl + rel as usize + 16 > spf.len() {
            return false;
        }
    }
    true
}

fn ppm_patched(bios8: &[u8]) -> bool {
    let Some(pe) = get_module_pe(bios8, &GUID_PPM) else {
        return false;
    };
    let sz = pe.len();
    let patched_sig_a = sz == 15040
        && pe.get(0x1FA0..0x1FA2) == Some(&[0xEB, 0x08])
        && pe.get(0x3003..0x3009) == Some(&[0x90, 0xE9, 0xB9, 0x01, 0x00, 0x00])
        && pe.get(0x32D2..0x32D8) == Some(&[0x90, 0xE9, 0xE9, 0x01, 0x00, 0x00]);
    let patched_sig_b = sz == 15008
        && pe.get(0x1F98..0x1F9A) == Some(&[0xEB, 0x08])
        && pe.get(0x2FFB..0x3001) == Some(&[0x90, 0xE9, 0xB9, 0x01, 0x00, 0x00])
        && pe.get(0x32CA..0x32D0) == Some(&[0x90, 0xE9, 0xE9, 0x01, 0x00, 0x00]);
    patched_sig_a || patched_sig_b
}

fn rebar_mode(bios8: &[u8]) -> String {
    if find_subslice(bios8, b"ReBarDxe").is_some() {
        return "LEGACY_REBAR_DXE".to_string();
    }
    if let Some(pe) = get_module_pe(bios8, &GUID_PCIBUS) {
        let hint = find_subslice(&pe, b"Resize").is_some()
            || find_subslice(&pe, b"ReBar").is_some()
            || find_subslice(&pe, b"Re-Bar").is_some()
            || find_subslice(&pe, b"Re-Size").is_some()
            || find_subslice(&pe, b"Resizable").is_some()
            || find_subslice(&pe, &[0x15, 0x00, 0x00, 0x00]).is_some();
        if hint {
            return "NATIVE".to_string();
        }
        return "UNKNOWN".to_string();
    }
    "NONE".to_string()
}

fn a134_summary(bios8: &[u8]) -> (bool, String) {
    let Some(entry) = find_ffs_in_top_level(bios8, &GUID_A134C001) else {
        return (false, String::new());
    };
    let body = ffs_body(bios8, &entry);
    if let Ok(pe) = extract_module_pe(body) {
        let mut diag = String::new();
        for s in extract_pe_ascii_strings(&pe, 5) {
            if (s.ends_with("Dig") || s.ends_with("Dg") || s.contains("A134Dg")) && s.len() <= 32 {
                diag = s;
                break;
            }
        }
        let summary = if diag.is_empty() {
            format!("A134C001 v5 动态鸡血/降压引擎 ({} B PE)", pe.len())
        } else {
            format!(
                "A134C001 v5 动态鸡血/降压引擎 ({} B PE, diag={})",
                pe.len(),
                diag
            )
        };
        return (true, summary);
    }
    (true, "A134C001 已注入".to_string())
}

pub fn inspect_rom_detail_impl(path: &str) -> Result<BiosRomInfo, GateError> {
    let rom = std::fs::read(path).map_err(|e| {
        GateError::with_detail(
            "bios_read_failed",
            "无法读取 BIOS 镜像文件",
            format!("{} ({})", path, e),
        )
    })?;
    let file_name = std::path::Path::new(path)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    let size = rom.len();
    let image_kind = match size {
        ROM_16M => "16MB_FULL",
        ROM_8M => "8MB_BIOS_ONLY",
        _ => "OTHER",
    }
    .to_string();
    let mut warnings: Vec<String> = Vec::new();
    let bios8: &[u8] = match size {
        ROM_16M => &rom[ROM_8M..],
        ROM_8M => &rom[..],
        _ => {
            warnings.push(format!("非常规固件大小 {} 字节（应为 8MB 或 16MB）", size));
            &rom[..]
        }
    };
    let sha256 = crate::guardrails::compute_bytes_sha256(&rom);
    let md5 = md5_hex(&rom);
    let (fid, fid_offset_hex) = match crate::guardrails::extract_ami_fid(&rom) {
        Some((f, o)) => (Some(f), Some(o)),
        None => (None, None),
    };
    let pch_family = detect_pch_family(&rom);

    let (brand_vendor, brand_tag, brand_bios_date) = extract_brand_info(bios8);
    let smbios_static_strings = extract_smbios_static_strings(bios8);
    let smbios_identity = extract_smbios_payload(bios8)
        .map(|payload| parse_smbios_identity(&payload))
        .unwrap_or_default();

    let fvs = find_top_fvs(bios8);
    let fv_count = fvs.len();
    let fv_checksums_ok = !fvs.is_empty()
        && fvs
            .iter()
            .all(|fv| fv_checksum16(&bios8[fv.start..fv.start + fv.len]) == 0);
    if !fv_checksums_ok {
        warnings.push("顶层 FV 16-bit 头校验和不是 0x0000".to_string());
    }

    let fit = parse_fit(&rom);
    let (fit_offset_hex, fit_valid) = if let Some(fit) = &fit {
        let mut ok = true;
        for e in &fit.entries {
            if e.entry_type == 0x01 {
                let Some(off) = e.file_off else {
                    ok = false;
                    break;
                };
                if off + 48 > rom.len() {
                    ok = false;
                    break;
                }
                if u32_le(&rom, off) != Some(1) || u32_le(&rom, off + 20) != Some(1) {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            warnings.push("FIT Type 0x01 微码指针无效".to_string());
        }
        (Some(format!("0x{:06X}", fit.fit_off)), ok)
    } else {
        warnings.push("未找到有效 FIT 表".to_string());
        (None, false)
    };

    let (microcodes, has_306f2, has_406f1, mpdt_present) = parse_microcodes(bios8, &mut warnings);

    let (has_a134c001, a134_summary) = a134_summary(bios8);
    let has_a134_s3_pei = find_ffs_in_top_level(bios8, &GUID_A134S3PEI).is_some();
    let mp_all_entry = find_ffs_in_top_level(bios8, &GUID_MPALL);
    let has_mp_all = mp_all_entry.is_some();
    let mp_all_name = mp_all_entry
        .as_ref()
        .map(|e| extract_module_ui_name(ffs_body(bios8, e)).unwrap_or_else(|| "MpAll".to_string()))
        .unwrap_or_default();
    let has_spf = find_ffs_in_top_level(bios8, &GUID_SPF).is_some();
    let spf_valid = if has_spf { validate_spf(bios8) } else { false };
    if has_spf && !spf_valid {
        warnings.push("$SPF (FE612B72) 结构校验失败".to_string());
    }
    let logo_mode = if find_ffs_in_top_level(bios8, &GUID_GOPLOGO).is_some() {
        "GOP_LOGO_DXE"
    } else if find_ffs_in_top_level(bios8, &GUID_LOGO_BMP).is_some() {
        "STATIC_7BB28B99"
    } else {
        "NONE"
    }
    .to_string();

    let summary = crate::bios_setup::summarize_bios_setup(bios8);
    let features = BiosFeatureSummary {
        has_a134c001,
        a134_summary,
        has_a134_s3_pei,
        has_mp_all,
        mp_all_name,
        ppm_patched: ppm_patched(bios8),
        has_ser8989: find_subslice(bios8, b"Ser8989").is_some(),
        rebar_mode: rebar_mode(bios8),
        logo_mode,
        is_localized_zh: summary.is_localized_zh,
        has_spf,
        spf_valid,
    };
    let unlocked_menus = summary
        .unlocked_menus
        .into_iter()
        .map(|(form_id_hex, title, status)| UnlockedMenuStatus {
            form_id_hex,
            title,
            status,
        })
        .collect();

    Ok(BiosRomInfo {
        path: path.to_string(),
        file_name,
        size_bytes: size as u64,
        image_kind,
        sha256,
        md5,
        fid,
        fid_offset_hex,
        pch_family,
        brand_tag,
        brand_bios_date,
        brand_vendor,
        smbios_static_strings,
        smbios_identity,
        fv_count,
        fv_checksums_ok,
        fit_offset_hex,
        fit_valid,
        microcodes,
        has_306f2,
        has_406f1,
        mpdt_present,
        features,
        unlocked_menus,
        setup_var_size: summary.setup_var_size,
        intel_setup_var_size: summary.intel_setup_var_size,
        warnings,
    })
}
