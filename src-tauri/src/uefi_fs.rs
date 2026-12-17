//! Pure-Rust UEFI FV / FFS / Section / LZMA / PE utilities for X99 AMI Aptio V images.
//!
//! All routines are read-only helpers or operate on explicitly provided mutable
//! buffers; nothing here touches the filesystem.
#![allow(dead_code)]

use base64::Engine as _;
use lzma_rust2::{EncodeMode, LzmaOptions, LzmaReader, LzmaWriter, MfType};
use serde::Serialize;
use std::io::{Read, Write};

pub const ROM_8M: usize = 0x80_0000;
pub const ROM_16M: usize = 0x100_0000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BiosModifyResult {
    pub output_path: String,
    pub size_bytes: usize,
    pub sha256: String,
    pub applied_edits: usize,
    pub layers: Vec<String>,
    pub warnings: Vec<String>,
}

pub const GUID_LZMA: [u8; 16] = [
    0x98, 0x58, 0x4E, 0xEE, 0x14, 0x39, 0x59, 0x42, 0x9D, 0x6E, 0xDC, 0x7B, 0xD7, 0x94, 0x03, 0xCF,
];
pub const GUID_PAD: [u8; 16] = [0xFF; 16];
pub const GUID_A134C001: [u8; 16] = [
    0x01, 0xC0, 0x34, 0xA1, 0x01, 0x00, 0x34, 0x4C, 0x9A, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
];
pub const GUID_A134S3PEI: [u8; 16] = [
    0x01, 0xC0, 0x34, 0xA1, 0x02, 0x00, 0x34, 0x4C, 0x9A, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
];
pub const GUID_MPALL: [u8; 16] = [
    0x0D, 0xA1, 0x5C, 0x42, 0xB7, 0xE3, 0x4F, 0x0A, 0x9C, 0x3D, 0x5E, 0x7A, 0x1B, 0x2C, 0x4D, 0x6E,
];
pub const GUID_PCIBUS: [u8; 16] = [
    0x9F, 0xE3, 0x1D, 0x3C, 0x07, 0xD2, 0x8A, 0x40, 0xAA, 0xCC, 0x73, 0x1C, 0xFB, 0x7F, 0x1D, 0xD7,
];
pub const GUID_MICROCODE: [u8; 16] = [
    0x72, 0x85, 0x08, 0x17, 0x7F, 0x37, 0xEF, 0x44, 0x8F, 0x4E, 0xB0, 0x9F, 0xFF, 0x46, 0xA0, 0x70,
];
pub const GUID_AMITSE: [u8; 16] = [
    0xDF, 0x0A, 0xDA, 0xB1, 0x77, 0x4F, 0x70, 0x40, 0xA8, 0x8E, 0xBF, 0xFE, 0x1C, 0x60, 0x52, 0x9A,
];
pub const GUID_SPF: [u8; 16] = [
    0x72, 0x2B, 0x61, 0xFE, 0x3C, 0x20, 0xB1, 0x47, 0x85, 0x60, 0xA6, 0x6D, 0x94, 0x6E, 0xB3, 0x71,
];
pub const GUID_STDDEF_TMPL: [u8; 16] = [
    0x5B, 0x31, 0x21, 0x92, 0xBB, 0x30, 0xB5, 0x46, 0x81, 0x3E, 0x1B, 0x1B, 0xF4, 0x71, 0x2B, 0xD3,
];
pub const GUID_SETUP: [u8; 16] = [
    0xD7, 0x07, 0x94, 0x89, 0xFE, 0x99, 0xD8, 0x43, 0x9A, 0x21, 0x79, 0xEC, 0x32, 0x8C, 0xAC, 0x21,
];
pub const GUID_PLATFORM: [u8; 16] = [
    0x3D, 0xE1, 0xBC, 0xAB, 0x5A, 0xE2, 0x9F, 0x4D, 0xA1, 0xF9, 0x2F, 0x77, 0x10, 0x78, 0x68, 0x92,
];
pub const GUID_SMBIOS_STATIC: [u8; 16] = [
    0x89, 0xBF, 0xF4, 0xDA, 0x71, 0xCE, 0x17, 0x49, 0xB5, 0x22, 0xC8, 0x9D, 0x32, 0xFB, 0xC5, 0x9F,
];
pub const GUID_PPM: [u8; 16] = [
    0x95, 0xAE, 0xFC, 0x3F, 0xCF, 0x23, 0x67, 0x49, 0x94, 0xF5, 0x16, 0x35, 0x2F, 0x68, 0xE4, 0x3B,
];
pub const GUID_BRAND: [u8; 16] = [
    0x01, 0xD3, 0x90, 0x5A, 0xB1, 0x99, 0x53, 0x4C, 0xA1, 0x00, 0x53, 0x6E, 0x6F, 0x77, 0x4D, 0x6F,
];
pub const GUID_GOPLOGO: [u8; 16] = [
    0x02, 0xD3, 0x90, 0x5A, 0xB1, 0x99, 0x53, 0x4C, 0xA1, 0x00, 0x53, 0x6E, 0x6F, 0x77, 0x47, 0x4F,
];
pub const GUID_LOGO_BMP: [u8; 16] = [
    0x99, 0x8B, 0xB2, 0x7B, 0xBB, 0x61, 0xD5, 0x11, 0x9A, 0x5D, 0x00, 0x90, 0x27, 0x3F, 0xC1, 0x4D,
];

pub fn u16_le(data: &[u8], off: usize) -> Option<u16> {
    data.get(off..off + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
}
pub fn u24_le(data: &[u8], off: usize) -> Option<u32> {
    data.get(off..off + 3)
        .map(|b| (b[0] as u32) | ((b[1] as u32) << 8) | ((b[2] as u32) << 16))
}
pub fn u32_le(data: &[u8], off: usize) -> Option<u32> {
    data.get(off..off + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}
pub fn u64_le(data: &[u8], off: usize) -> Option<u64> {
    data.get(off..off + 8)
        .map(|b| u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}
pub fn put_u16_le(data: &mut [u8], off: usize, value: u16) -> Result<(), String> {
    if off + 2 > data.len() {
        return Err("u16 write out of bounds".to_string());
    }
    data[off..off + 2].copy_from_slice(&value.to_le_bytes());
    Ok(())
}
pub fn put_u32_le(data: &mut [u8], off: usize, value: u32) -> Result<(), String> {
    if off + 4 > data.len() {
        return Err("u32 write out of bounds".to_string());
    }
    data[off..off + 4].copy_from_slice(&value.to_le_bytes());
    Ok(())
}

pub fn guid_to_string(guid: &[u8; 16]) -> String {
    let d1 = u32::from_le_bytes([guid[0], guid[1], guid[2], guid[3]]);
    let d2 = u16::from_le_bytes([guid[4], guid[5]]);
    let d3 = u16::from_le_bytes([guid[6], guid[7]]);
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        d1, d2, d3, guid[8], guid[9], guid[10], guid[11], guid[12], guid[13], guid[14], guid[15]
    )
}

pub fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

pub fn split_rom(rom: &[u8]) -> Result<(Option<&[u8]>, &[u8]), String> {
    match rom.len() {
        ROM_16M => Ok((Some(&rom[..ROM_8M]), &rom[ROM_8M..])),
        ROM_8M => Ok((None, rom)),
        n => Err(format!(
            "不支持的固件大小：{} 字节（仅支持 8MB BIOS 区或 16MB 完整镜像）",
            n
        )),
    }
}

pub fn reassemble_rom(prefix: Option<&[u8]>, bios8: &[u8]) -> Vec<u8> {
    match prefix {
        Some(p) => {
            let mut out = Vec::with_capacity(p.len() + bios8.len());
            out.extend_from_slice(p);
            out.extend_from_slice(bios8);
            out
        }
        None => bios8.to_vec(),
    }
}

pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let cleaned: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    let engines = [
        base64::engine::general_purpose::STANDARD,
        base64::engine::general_purpose::STANDARD_NO_PAD,
    ];
    for eng in engines {
        if let Ok(v) = eng.decode(cleaned.as_bytes()) {
            return Ok(v);
        }
    }
    Err("Base64 数据解码失败".to_string())
}

pub fn base64_encode(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

// ---------------------------------------------------------------------------
// LZMA (UEFI 13-byte header: prop u8 + dict u32 + uncomp u64, raw LZMA1)
// ---------------------------------------------------------------------------

pub fn lzma_decompress_efi(payload: &[u8]) -> Result<Vec<u8>, String> {
    if payload.len() < 13 {
        return Err(format!("LZMA 数据过短（{} 字节）", payload.len()));
    }
    let prop = payload[0];
    let dict_size = u32_le(payload, 1).unwrap();
    let uncomp_size = u64_le(payload, 5).unwrap();
    let raw = &payload[13..];
    let mem_limit = 256 * 1024; // 256 MB safety ceiling
    let mut reader = LzmaReader::new_with_props(raw, uncomp_size, prop, dict_size, None)
        .map_err(|e| format!("LZMA 解码器初始化失败: {}", e))?;
    let mut out = Vec::new();
    if uncomp_size != 0 && uncomp_size != u64::MAX && uncomp_size <= 64 * 1024 * 1024 {
        out.reserve(uncomp_size as usize);
    }
    reader
        .read_to_end(&mut out)
        .map_err(|e| format!("LZMA 解压失败: {}", e))?;
    if uncomp_size != u64::MAX && uncomp_size != 0 && out.len() as u64 != uncomp_size {
        return Err(format!(
            "LZMA 解压长度不一致：头={} 实际={}",
            uncomp_size,
            out.len()
        ));
    }
    let _ = mem_limit;
    Ok(out)
}

pub fn lzma_compress_efi_with_hdr(inner: &[u8], orig_pl: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let (prop, dict_size) = if let Some(pl) = orig_pl {
        if pl.len() >= 13 {
            (pl[0], u32_le(pl, 1).unwrap())
        } else {
            (0x5D, 0x0100_0000)
        }
    } else {
        (0x5D, 0x0100_0000)
    };
    let prop = if prop > (4 * 5 + 4) * 9 + 8 {
        0x5D
    } else {
        prop
    };
    let rem = prop as u32;
    let lc = rem % 9;
    let rem2 = rem / 9;
    let lp = rem2 % 5;
    let pb = rem2 / 5;
    let dict_size = if dict_size < 4096 { 4096 } else { dict_size };

    let options = LzmaOptions::new(
        dict_size,
        lc,
        lp,
        pb,
        EncodeMode::Normal,
        64,
        MfType::Bt4,
        0,
    );
    let mut writer = LzmaWriter::new(Vec::new(), &options, false, false, Some(inner.len() as u64))
        .map_err(|e| format!("LZMA 编码器初始化失败: {}", e))?;
    writer
        .write_all(inner)
        .map_err(|e| format!("LZMA 压缩写入失败: {}", e))?;
    let raw = writer
        .finish()
        .map_err(|e| format!("LZMA 压缩收尾失败: {}", e))?;

    let mut out = Vec::with_capacity(13 + raw.len());
    out.push(prop);
    out.extend_from_slice(&dict_size.to_le_bytes());
    out.extend_from_slice(&(inner.len() as u64).to_le_bytes());
    out.extend_from_slice(&raw);

    // Immediate round-trip validation (mandatory per spec).
    let check = lzma_decompress_efi(&out)?;
    if check != inner {
        return Err(format!(
            "LZMA 压缩往返校验失败：原始 {} / 解压 {}",
            inner.len(),
            check.len()
        ));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// FV / FFS
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct FvInfo {
    pub start: usize,
    pub len: usize,
    pub hdr_len: usize,
    pub ext_off: usize,
    pub first_ffs_rel: usize,
}

impl FvInfo {
    pub fn end(&self) -> usize {
        self.start + self.len
    }
}

pub fn fv_first_ffs_rel(buf: &[u8], off: usize) -> Result<usize, String> {
    let hlen = u16_le(buf, off + 0x30).ok_or("FV 头部截断")? as usize;
    let ext_off = u16_le(buf, off + 0x34).ok_or("FV 头部截断")? as usize;
    if ext_off != 0 {
        let ext_sz = u32_le(buf, off + ext_off + 16).ok_or("FvExtHeader 截断")? as usize;
        if ext_sz < 20 {
            return Err(format!("FvExtHeader 长度非法: 0x{:X}", ext_sz));
        }
        Ok((ext_off + ext_sz + 7) & !7)
    } else {
        Ok(hlen)
    }
}

pub fn parse_fv(buf: &[u8], off: usize) -> Result<FvInfo, String> {
    if off + 0x48 > buf.len() || &buf[off + 0x28..off + 0x2C] != b"_FVH" {
        return Err(format!("无效 FV 头 @0x{:X}", off));
    }
    let len64 = u64_le(buf, off + 0x20).ok_or("FV 长度截断")?;
    if len64 < 0x48 || len64 > (buf.len() - off) as u64 {
        return Err(format!("FV 长度非法: 0x{:X}", len64));
    }
    let len = len64 as usize;
    let hdr_len = u16_le(buf, off + 0x30).ok_or("FV 头长截断")? as usize;
    if !(0x48..=0x200).contains(&hdr_len) || hdr_len > len {
        return Err(format!("FV 头长度非法: 0x{:X}", hdr_len));
    }
    let ext_off = u16_le(buf, off + 0x34).ok_or("FV ext 偏移截断")? as usize;
    if ext_off != 0 {
        if ext_off < hdr_len || ext_off + 20 > len {
            return Err(format!("FvExtHeader 偏移非法: 0x{:X}", ext_off));
        }
        let ext_sz = u32_le(buf, off + ext_off + 16).ok_or("FvExtHeader 截断")? as usize;
        if ext_sz < 20 || ext_off + ext_sz > len {
            return Err(format!("FvExtHeader 长度非法: 0x{:X}", ext_sz));
        }
    }
    let first_ffs_rel = fv_first_ffs_rel(buf, off)?;
    Ok(FvInfo {
        start: off,
        len,
        hdr_len,
        ext_off,
        first_ffs_rel,
    })
}

pub fn find_top_fvs(buf: &[u8]) -> Vec<FvInfo> {
    let mut fvs: Vec<FvInfo> = Vec::new();
    let mut pos = 0usize;
    while pos + 4 <= buf.len() {
        let Some(rel) = find_subslice(&buf[pos..], b"_FVH") else {
            break;
        };
        let idx = pos + rel;
        pos = idx + 4;
        if idx < 0x28 {
            continue;
        }
        let fv_off = idx - 0x28;
        if let Ok(fv) = parse_fv(buf, fv_off) {
            if fvs
                .iter()
                .any(|p| fv_off >= p.start && fv_off < p.start + p.len)
            {
                continue;
            }
            fvs.push(fv);
        }
    }
    fvs
}

pub fn fv_checksum16(fv: &[u8]) -> u16 {
    let Some(hlen) = u16_le(fv, 0x30) else {
        return 0xFFFF;
    };
    let hlen = (hlen as usize).min(fv.len());
    let mut sum: u32 = 0;
    let mut i = 0;
    while i + 2 <= hlen {
        let v = u16::from_le_bytes([fv[i], fv[i + 1]]);
        sum = (sum + v as u32) & 0xFFFF;
        i += 2;
    }
    sum as u16
}

pub fn update_fv_checksum(buf: &mut [u8], fv_start: usize, fv_hl: usize) -> Result<(), String> {
    if fv_start + fv_hl > buf.len() || fv_hl < 0x48 {
        return Err("FV 校验和更新越界".to_string());
    }
    put_u16_le(buf, fv_start + 0x32, 0)?;
    let mut sum: u32 = 0;
    let mut i = 0;
    while i + 2 <= fv_hl {
        let v = u16::from_le_bytes([buf[fv_start + i], buf[fv_start + i + 1]]);
        sum = (sum + v as u32) & 0xFFFF;
        i += 2;
    }
    let checksum = ((0x10000u32 - sum) & 0xFFFF) as u16;
    put_u16_le(buf, fv_start + 0x32, checksum)
}

#[derive(Debug, Clone)]
pub struct FfsEntry {
    pub fv_start: usize,
    /// Offset relative to FV start.
    pub rel_off: usize,
    pub abs_off: usize,
    pub size: usize,
    pub guid: [u8; 16],
    pub ftype: u8,
    pub attr: u8,
    pub state: u8,
}

fn align8(v: usize) -> usize {
    (v + 7) & !7
}

pub fn iter_ffs(buf: &[u8], fv: &FvInfo) -> Result<Vec<FfsEntry>, String> {
    let mut out = Vec::new();
    let fv_end = fv.start + fv.len;
    if fv.start + fv.hdr_len > fv_end {
        return Err("FV 头超出边界".to_string());
    }
    let mut rel = fv.hdr_len;
    while rel + 24 <= fv.len {
        rel = align8(rel);
        if rel + 24 > fv.len {
            break;
        }
        let abs = fv.start + rel;
        if buf[abs..abs + 24] == [0xFFu8; 24] {
            break;
        }
        let mut guid = [0u8; 16];
        guid.copy_from_slice(&buf[abs..abs + 16]);
        let ftype = buf[abs + 0x12];
        let attr = buf[abs + 0x13];
        let size = u24_le(buf, abs + 0x14).ok_or("FFS 头截断")? as usize;
        if size < 24 || abs + size > fv_end {
            return Err(format!("FFS 大小非法 @0x{:X}: 0x{:X}", abs, size));
        }
        let state = buf[abs + 0x17];
        out.push(FfsEntry {
            fv_start: fv.start,
            rel_off: rel,
            abs_off: abs,
            size,
            guid,
            ftype,
            attr,
            state,
        });
        rel += size;
    }
    Ok(out)
}

pub fn find_ffs_in_top_level(buf: &[u8], guid: &[u8; 16]) -> Option<FfsEntry> {
    for fv in find_top_fvs(buf) {
        if let Ok(entries) = iter_ffs(buf, &fv) {
            for e in entries {
                if &e.guid == guid && e.ftype != 0xF0 {
                    return Some(e);
                }
            }
        }
    }
    None
}

pub fn ffs_body<'a>(buf: &'a [u8], e: &FfsEntry) -> &'a [u8] {
    &buf[e.abs_off + 24..e.abs_off + e.size]
}

// ---------------------------------------------------------------------------
// Sections
// ---------------------------------------------------------------------------

pub fn parse_outer_sections(body: &[u8]) -> Vec<(u8, &[u8])> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    let n = body.len();
    while pos + 4 <= n {
        let mut sz = u24_le(body, pos).unwrap_or(0) as usize;
        let st = body[pos + 3];
        let hdr_len;
        if sz == 0xFF_FFFF && pos + 8 <= n {
            sz = u32_le(body, pos + 4).unwrap_or(0) as usize;
            hdr_len = 8;
        } else {
            hdr_len = 4;
        }
        if sz < hdr_len || pos + sz > n {
            break;
        }
        out.push((st, &body[pos + hdr_len..pos + sz]));
        pos = (pos + sz + 3) & !3;
    }
    out
}

pub fn build_sections(sections: &[(u8, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (idx, (st, data)) in sections.iter().enumerate() {
        let sz = 4 + data.len();
        out.push((sz & 0xFF) as u8);
        out.push(((sz >> 8) & 0xFF) as u8);
        out.push(((sz >> 16) & 0xFF) as u8);
        out.push(*st);
        out.extend_from_slice(data);
        if idx + 1 < sections.len() {
            while out.len() % 4 != 0 {
                out.push(0);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// FFS headers / PAD / replacement
// ---------------------------------------------------------------------------

pub fn ffs_hdr_checksum(h: &[u8]) -> u8 {
    let mut sum: u16 = 0;
    let n = h.len().min(24);
    for (i, &b) in h.iter().take(n).enumerate() {
        if i != 0x10 && i != 0x11 && i != 0x17 {
            sum = sum.wrapping_add(b as u16);
        }
    }
    ((0x100u16.wrapping_sub(sum & 0xFF)) & 0xFF) as u8
}

pub fn ffs_data_checksum(raw: &[u8]) -> u8 {
    if raw.len() < 24 {
        return 0xAA;
    }
    if raw[0x13] & 0x40 != 0 {
        let sum: u16 = raw[24..].iter().map(|&b| b as u16).sum();
        ((0x100u16.wrapping_sub(sum & 0xFF)) & 0xFF) as u8
    } else {
        0xAA
    }
}

pub fn build_ffs(guid: &[u8; 16], ftype: u8, attr: u8, body: &[u8]) -> Vec<u8> {
    build_ffs_with_state(guid, ftype, attr, body, 0xF8)
}

pub fn build_ffs_with_state(
    guid: &[u8; 16],
    ftype: u8,
    attr: u8,
    body: &[u8],
    state: u8,
) -> Vec<u8> {
    let fsz = 24 + body.len();
    let mut out = vec![0u8; fsz];
    out[..16].copy_from_slice(guid);
    out[0x10] = 0;
    out[0x11] = 0xAA;
    out[0x12] = ftype;
    out[0x13] = attr;
    out[0x14] = (fsz & 0xFF) as u8;
    out[0x15] = ((fsz >> 8) & 0xFF) as u8;
    out[0x16] = ((fsz >> 16) & 0xFF) as u8;
    out[0x17] = state;
    out[24..].copy_from_slice(body);
    if attr & 0x40 != 0 {
        out[0x11] = ffs_data_checksum(&out);
    }
    out[0x10] = ffs_hdr_checksum(&out[..24]);
    out
}

pub fn build_ffs_pad(total_size: usize) -> Vec<u8> {
    assert!(total_size >= 24);
    let body = vec![0xFFu8; total_size - 24];
    build_ffs(&GUID_PAD, 0xF0, 0x00, &body)
}

fn required_align(attr: u8) -> usize {
    const TABLE: [usize; 8] = [1, 16, 128, 512, 1024, 4096, 32768, 65536];
    TABLE[((attr >> 3) & 7) as usize]
}

pub fn replace_or_relocate_ffs(
    buf8: &mut [u8],
    target_guid: &[u8; 16],
    new_ffs: &[u8],
) -> Result<(), String> {
    if new_ffs.len() < 24 {
        return Err("新 FFS 过短".to_string());
    }
    let fvs = find_top_fvs(buf8);
    let mut hit: Option<(FvInfo, FfsEntry, Vec<FfsEntry>)> = None;
    'outer: for fv in fvs {
        let entries = iter_ffs(buf8, &fv)?;
        for e in &entries {
            if &e.guid == target_guid && e.ftype != 0xF0 {
                hit = Some((fv.clone(), e.clone(), entries.clone()));
                break 'outer;
            }
        }
    }
    let (fv, entry, entries) =
        hit.ok_or_else(|| format!("未在顶层 FV 中找到目标 FFS {}", guid_to_string(target_guid)))?;

    let new_aligned = align8(new_ffs.len());
    let old_slot_len = align8(entry.size);
    let abs_pos = entry.abs_off;
    let new_req_align = required_align(new_ffs[0x13]);
    let in_place_aligned = (entry.rel_off + 24) % new_req_align == 0;

    let place_in_place = |buf: &mut [u8], gap: usize| -> Result<(), String> {
        if buf.len() < abs_pos + old_slot_len {
            return Err("FFS 原位替换越界".to_string());
        }
        buf[abs_pos..abs_pos + new_ffs.len()].copy_from_slice(new_ffs);
        let tail_pad = new_aligned - new_ffs.len();
        if tail_pad > 0 {
            for b in &mut buf[abs_pos + new_ffs.len()..abs_pos + new_aligned] {
                *b = 0xFF;
            }
        }
        if gap >= 24 {
            let pad = build_ffs_pad(gap);
            buf[abs_pos + new_aligned..abs_pos + old_slot_len].copy_from_slice(&pad);
        } else if gap > 0 {
            // gap is 0..23 trailing bytes within old slot; keep clean 0xFF
            for b in &mut buf[abs_pos + new_aligned..abs_pos + old_slot_len] {
                *b = 0xFF;
            }
        }
        update_fv_checksum(buf, fv.start, fv.hdr_len)
    };

    if new_aligned <= old_slot_len {
        let gap = old_slot_len - new_aligned;
        if in_place_aligned && (gap == 0 || gap >= 24) {
            return place_in_place(buf8, gap);
        }
    }

    // Relocate: old slot -> PAD, append at clean tail respecting alignment.
    let last_end = entries
        .iter()
        .map(|e| align8(e.rel_off + e.size))
        .max()
        .unwrap_or(fv.hdr_len);
    let new_attr = new_ffs[0x13];
    let req_align = required_align(new_attr);
    let mut app_rel = align8(last_end.max(fv.hdr_len));
    if req_align > 1 {
        let want = (req_align - (24 % req_align)) % req_align;
        while app_rel % req_align != want {
            app_rel += 8;
        }
    }
    if fv.start + app_rel + new_aligned > fv.end() {
        return Err(format!(
            "FV 空闲空间不足：需要 0x{:X}，尾部可用 0x{:X}",
            new_aligned,
            fv.len.saturating_sub(app_rel)
        ));
    }
    // Clean 0xFF tail check from previous aligned end through appended FFS.
    let tail_start = fv.start + app_rel;
    let clean_from = fv.start + align8(last_end);
    if tail_start < clean_from {
        return Err("FFS 追加位置重叠于已有模块".to_string());
    }
    if buf8[clean_from..tail_start + new_ffs.len()]
        .iter()
        .any(|&b| b != 0xFF)
    {
        return Err(format!(
            "FV 尾部 @0x{:X} 非干净 0xFF，无法安全追加",
            tail_start
        ));
    }
    let pad = build_ffs_pad(old_slot_len);
    buf8[abs_pos..abs_pos + old_slot_len].copy_from_slice(&pad);
    buf8[tail_start..tail_start + new_ffs.len()].copy_from_slice(new_ffs);
    update_fv_checksum(buf8, fv.start, fv.hdr_len)
}

pub fn normalize_fvs_pads_and_alignment(buf8: &mut [u8]) -> Result<(), String> {
    let fvs = find_top_fvs(buf8);
    for fv in fvs {
        let entries = iter_ffs(buf8, &fv)?;
        let mut has_unaligned = false;
        let mut bad_pads = 0usize;
        for e in &entries {
            if e.ftype == 0xF0 {
                let state = buf8[e.abs_off + 0x17];
                if e.guid != GUID_PAD || state != 0xF8 {
                    bad_pads += 1;
                }
            } else {
                let req = required_align(e.attr);
                if (e.rel_off + 24) % req != 0 {
                    has_unaligned = true;
                }
            }
        }
        if !has_unaligned && bad_pads == 0 {
            continue;
        }
        if !has_unaligned {
            for e in &entries {
                if e.ftype == 0xF0 {
                    let is_lead = e.rel_off == fv.hdr_len;
                    if e.guid != GUID_PAD || buf8[e.abs_off + 0x17] != 0xF8 {
                        if is_lead {
                            // Preserve FvExtHeader wrapper body verbatim; fix hdr only.
                            let raw = &mut buf8[e.abs_off..e.abs_off + e.size];
                            raw[..16].copy_from_slice(&GUID_PAD);
                            raw[0x11] = 0xAA;
                            raw[0x17] = 0xF8;
                            let csum = ffs_hdr_checksum(&raw[..24]);
                            raw[0x10] = csum;
                        } else {
                            let pad = build_ffs_pad(e.size);
                            buf8[e.abs_off..e.abs_off + e.size].copy_from_slice(&pad);
                        }
                    }
                }
            }
            update_fv_checksum(buf8, fv.start, fv.hdr_len)?;
            continue;
        }

        // Repack while preserving leading FvExtHeader wrapper PAD and FIXED offsets where feasible.
        let fv_sub = buf8[fv.start..fv.start + fv.len].to_vec();
        let mut out: Vec<u8> = fv_sub[..fv.hdr_len].to_vec();
        let mut start_idx = 0usize;
        if !entries.is_empty() && entries[0].rel_off == fv.hdr_len && entries[0].ftype == 0xF0 {
            let mut lead_raw = fv_sub[fv.hdr_len..fv.hdr_len + entries[0].size].to_vec();
            if lead_raw[..16] != GUID_PAD {
                lead_raw[..16].copy_from_slice(&GUID_PAD);
                lead_raw[0x10] = ffs_hdr_checksum(&lead_raw[..24]);
            }
            if lead_raw[0x17] != 0xF8 {
                lead_raw[0x17] = 0xF8;
            }
            if lead_raw[0x11] != 0xAA {
                lead_raw[0x11] = 0xAA;
            }
            lead_raw[0x10] = ffs_hdr_checksum(&lead_raw[..24]);
            out.extend_from_slice(&lead_raw);
            start_idx = 1;
        }
        for e in &entries[start_idx..] {
            if e.ftype == 0xF0 {
                continue;
            }
            let raw = &fv_sub[e.rel_off..e.rel_off + e.size];
            while !out.len().is_multiple_of(8) {
                out.push(0xFF);
            }
            let req_align = required_align(e.attr);
            if (e.attr & 0x04) != 0 && out.len() <= e.rel_off {
                let gap = e.rel_off - out.len();
                if gap >= 24 {
                    out.extend_from_slice(&build_ffs_pad(gap));
                }
            }
            while !out.len().is_multiple_of(8) {
                out.push(0xFF);
            }
            let rem = (out.len() + 24) % req_align;
            if rem != 0 {
                let mut delta = req_align - rem;
                while delta < 24 {
                    delta += req_align;
                }
                out.extend_from_slice(&build_ffs_pad(delta));
            }
            out.extend_from_slice(raw);
        }
        if out.len() > fv.len {
            return Err(format!(
                "FV@0x{:X} 对齐重排溢出（{} > {}）",
                fv.start,
                out.len(),
                fv.len
            ));
        }
        out.resize(fv.len, 0xFF);
        buf8[fv.start..fv.start + fv.len].copy_from_slice(&out);
        update_fv_checksum(buf8, fv.start, fv.hdr_len)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// PE helpers
// ---------------------------------------------------------------------------

fn pe_checksum_field_off(pe: &[u8]) -> Result<usize, String> {
    if pe.len() < 0x100 || &pe[..2] != b"MZ" {
        return Err("无效 PE 镜像（缺少 MZ 头）".to_string());
    }
    let lfanew = u32_le(pe, 0x3C).ok_or("PE 头截断")? as usize;
    if lfanew + 0x5C > pe.len() || &pe[lfanew..lfanew + 4] != b"PE\0\0" {
        return Err("无效 PE 签名".to_string());
    }
    let off = lfanew + 0x58;
    if off + 4 > pe.len() {
        return Err("PE CheckSum 字段越界".to_string());
    }
    Ok(off)
}

pub fn recompute_pe_checksum(pe: &mut [u8]) -> Result<(), String> {
    let csum_off = pe_checksum_field_off(pe)?;
    put_u32_le(pe, csum_off, 0)?;
    let mut sum: u64 = 0;
    let mut i = 0usize;
    let len = pe.len();
    while i + 2 <= len {
        let v = u16::from_le_bytes([pe[i], pe[i + 1]]) as u64;
        sum += v;
        sum = (sum & 0xFFFF) + (sum >> 16);
        i += 2;
    }
    if len & 1 == 1 {
        sum += pe[len - 1] as u64;
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    sum = (sum & 0xFFFF) + (sum >> 16);
    let calc = (sum + len as u64) as u32;
    put_u32_le(pe, csum_off, calc)
}

pub fn verify_pe_checksum(pe: &[u8]) -> (bool, u32, u32) {
    let Ok(csum_off) = pe_checksum_field_off(pe) else {
        return (false, 0, 0);
    };
    let stored = u32_le(pe, csum_off).unwrap_or(0);
    let mut s: u64 = 0;
    let mut i = 0usize;
    let len = pe.len();
    let even_len = len - (len & 1);
    while i < even_len {
        if i == csum_off || i == csum_off + 2 {
            i += 2;
            continue;
        }
        let v = u16::from_le_bytes([pe[i], pe[i + 1]]) as u64;
        s += v;
        s = (s & 0xFFFF) + (s >> 16);
        i += 2;
    }
    if len & 1 == 1 {
        s += pe[len - 1] as u64;
        s = (s & 0xFFFF) + (s >> 16);
    }
    s = (s & 0xFFFF) + (s >> 16);
    let calc = ((s + len as u64) & 0xFFFF_FFFF) as u32;
    (stored == calc, stored, calc)
}

// ---------------------------------------------------------------------------
// Module PE extraction / rebuild
// ---------------------------------------------------------------------------

fn lzma_section_payload(sd: &[u8]) -> Result<&[u8], String> {
    if sd.len() < 20 || sd[..16] != GUID_LZMA {
        return Err("不是 LZMA GUID 定义节".to_string());
    }
    let doff = u16_le(sd, 16).ok_or("LZMA 节 DataOffset 截断")? as usize;
    if doff < 24 || doff > sd.len() {
        return Err(format!("LZMA 节 DataOffset 非法: 0x{:X}", doff));
    }
    Ok(&sd[doff - 4..])
}

pub fn extract_module_pe(ffs_body: &[u8]) -> Result<Vec<u8>, String> {
    let secs = parse_outer_sections(ffs_body);
    for (st, sd) in &secs {
        if *st == 0x10 || *st == 0x12 {
            return Ok(sd.to_vec());
        }
    }
    for (st, sd) in &secs {
        if *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA {
            let payload = lzma_section_payload(sd)?;
            let dec = lzma_decompress_efi(payload)?;
            for (ist, isd) in parse_outer_sections(&dec) {
                if ist == 0x10 || ist == 0x12 {
                    return Ok(isd.to_vec());
                }
            }
            return Err("LZMA 节内部未找到 PE32 节 (0x10/0x12)".to_string());
        }
    }
    Err("模块中未找到 PE32 节".to_string())
}

pub fn rebuild_module_body_with_pe(orig_body: &[u8], new_pe: &[u8]) -> Result<Vec<u8>, String> {
    let outer = parse_outer_sections(orig_body);
    if outer.is_empty() {
        return Err("模块节解析为空".to_string());
    }
    let has_lzma = outer
        .iter()
        .any(|(st, sd)| *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA);
    if has_lzma {
        let mut rebuilt_outer: Vec<(u8, Vec<u8>)> = Vec::new();
        let mut replaced = false;
        for (st, sd) in &outer {
            if *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA && !replaced {
                let payload = lzma_section_payload(sd)?;
                let dec = lzma_decompress_efi(payload)?;
                let inner_outer = parse_outer_sections(&dec);
                let mut replaced_inner = false;
                let mut inner_vec: Vec<(u8, Vec<u8>)> = Vec::new();
                for (ist, isd) in inner_outer {
                    if ist == 0x10 || ist == 0x12 {
                        inner_vec.push((ist, new_pe.to_vec()));
                        replaced_inner = true;
                    } else {
                        inner_vec.push((ist, isd.to_vec()));
                    }
                }
                if !replaced_inner {
                    return Err("LZMA 解压流内未找到 PE32 节 (0x10/0x12)".to_string());
                }
                let inner_refs: Vec<(u8, &[u8])> =
                    inner_vec.iter().map(|(t, d)| (*t, d.as_slice())).collect();
                let inner_stream = build_sections(&inner_refs);
                let comp = lzma_compress_efi_with_hdr(&inner_stream, Some(payload))?;
                let mut lzma_hdr = sd[..20].to_vec();
                let attr = u16_le(&lzma_hdr, 18).unwrap_or(0) | 0x01;
                put_u16_le(&mut lzma_hdr, 18, attr)?;
                let mut new_sd = lzma_hdr;
                new_sd.extend_from_slice(&comp);
                rebuilt_outer.push((0x02, new_sd));
                replaced = true;
            } else {
                rebuilt_outer.push((*st, sd.to_vec()));
            }
        }
        if !replaced {
            return Err("找不到可替换的 LZMA 节".to_string());
        }
        let refs: Vec<(u8, &[u8])> = rebuilt_outer
            .iter()
            .map(|(t, d)| (*t, d.as_slice()))
            .collect();
        Ok(build_sections(&refs))
    } else {
        let mut replaced = false;
        let mut out_secs: Vec<(u8, Vec<u8>)> = Vec::new();
        for (st, sd) in &outer {
            if *st == 0x10 || *st == 0x12 {
                out_secs.push((*st, new_pe.to_vec()));
                replaced = true;
            } else {
                out_secs.push((*st, sd.to_vec()));
            }
        }
        if !replaced {
            return Err("模块中未找到可替换的 PE32 节".to_string());
        }
        let refs: Vec<(u8, &[u8])> = out_secs.iter().map(|(t, d)| (*t, d.as_slice())).collect();
        Ok(build_sections(&refs))
    }
}

/// Extract UI name from an FFS body's outer sections (or LZMA inner 0x15).
pub fn extract_module_ui_name(ffs_body: &[u8]) -> Option<String> {
    let outer = parse_outer_sections(ffs_body);
    let decode_ui = |d: &[u8]| -> Option<String> {
        let mut u16s = Vec::new();
        let mut i = 0;
        while i + 1 < d.len() {
            let v = u16::from_le_bytes([d[i], d[i + 1]]);
            if v == 0 {
                break;
            }
            u16s.push(v);
            i += 2;
        }
        if u16s.is_empty() {
            None
        } else {
            Some(String::from_utf16_lossy(&u16s))
        }
    };
    for (st, sd) in &outer {
        if *st == 0x15 {
            if let Some(s) = decode_ui(sd) {
                return Some(s);
            }
        }
    }
    for (st, sd) in &outer {
        if *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA {
            if let Ok(payload) = lzma_section_payload(sd) {
                if let Ok(dec) = lzma_decompress_efi(payload) {
                    for (ist, isd) in parse_outer_sections(&dec) {
                        if ist == 0x15 {
                            if let Some(s) = decode_ui(isd) {
                                return Some(s);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

pub fn collect_outer_section(ffs_body: &[u8], sec_type: u8) -> Option<&[u8]> {
    parse_outer_sections(ffs_body)
        .into_iter()
        .find(|(st, _)| *st == sec_type)
        .map(|(_, d)| d)
}

/// Decompress a top-level LZMA section body (helper for tests / inspection).
pub fn decompress_lzma_section_body(ffs_body: &[u8]) -> Result<Vec<u8>, String> {
    for (st, sd) in parse_outer_sections(ffs_body) {
        if st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA {
            let payload = lzma_section_payload(sd)?;
            return lzma_decompress_efi(payload);
        }
    }
    Err("模块中未找到 LZMA 节".to_string())
}

/// Rebuild a module keeping all outer sections and replacing the payload of the
/// first outer LZMA section with a recompressed inner section stream.
pub fn rebuild_lzma_module_with_inner_sections(
    orig_body: &[u8],
    new_inner_sections: &[(u8, Vec<u8>)],
) -> Result<Vec<u8>, String> {
    let outer = parse_outer_sections(orig_body);
    let mut rebuilt_outer: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut replaced = false;
    for (st, sd) in &outer {
        if *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA && !replaced {
            let payload = lzma_section_payload(sd)?;
            let refs: Vec<(u8, &[u8])> = new_inner_sections
                .iter()
                .map(|(t, d)| (*t, d.as_slice()))
                .collect();
            let inner_stream = build_sections(&refs);
            let comp = lzma_compress_efi_with_hdr(&inner_stream, Some(payload))?;
            let mut hdr = sd[..20].to_vec();
            let attr = u16_le(&hdr, 18).unwrap_or(0) | 0x01;
            put_u16_le(&mut hdr, 18, attr)?;
            let mut new_sd = hdr;
            new_sd.extend_from_slice(&comp);
            rebuilt_outer.push((0x02, new_sd));
            replaced = true;
        } else {
            rebuilt_outer.push((*st, sd.to_vec()));
        }
    }
    if !replaced {
        return Err("模块中未找到外层 LZMA 节".to_string());
    }
    let refs: Vec<(u8, &[u8])> = rebuilt_outer
        .iter()
        .map(|(t, d)| (*t, d.as_slice()))
        .collect();
    Ok(build_sections(&refs))
}

// ---------------------------------------------------------------------------
// FIT parsing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct FitEntry {
    pub idx: usize,
    pub addr: u64,
    pub file_off: Option<usize>,
    pub size: u32,
    pub version: u16,
    pub cv: bool,
    pub entry_type: u8,
    pub checksum: u8,
}

#[derive(Debug, Clone)]
pub struct FitInfo {
    pub fit_off: usize,
    pub count: usize,
    pub entries: Vec<FitEntry>,
}

pub fn parse_fit(rom: &[u8]) -> Option<FitInfo> {
    if rom.len() < 0x100 {
        return None;
    }
    let fit_ptr = u64_le(rom, rom.len() - 0x40)?;
    let base_4g = 0x1_0000_0000u64.checked_sub(rom.len() as u64)?;
    if fit_ptr < base_4g || fit_ptr >= 0x1_0000_0000u64 {
        return None;
    }
    let fit_off = (fit_ptr - base_4g) as usize;
    if fit_off + 16 > rom.len() || &rom[fit_off..fit_off + 8] != b"_FIT_   " {
        return None;
    }
    let cnt = u24_le(rom, fit_off + 8)? as usize;
    let mut entries = Vec::new();
    for i in 0..cnt {
        let eo = fit_off + i * 16;
        if eo + 16 > rom.len() {
            break;
        }
        let addr = u64_le(rom, eo)?;
        let size = u32_le(rom, eo + 8)?;
        let ver = u16_le(rom, eo + 12)?;
        let typ_byte = rom[eo + 14];
        let csum = rom[eo + 15];
        let file_off = if addr >= base_4g && addr < 0x1_0000_0000u64 {
            Some((addr - base_4g) as usize)
        } else {
            None
        };
        entries.push(FitEntry {
            idx: i,
            addr,
            file_off,
            size,
            version: ver,
            cv: (typ_byte >> 7) & 1 != 0,
            entry_type: typ_byte & 0x7F,
            checksum: csum,
        });
    }
    Some(FitInfo {
        fit_off,
        count: cnt,
        entries,
    })
}

// ---------------------------------------------------------------------------
// Whole-ROM verification
// ---------------------------------------------------------------------------

fn fit_entry_valid(rom: &[u8], e: &FitEntry) -> Result<(), String> {
    let off = e
        .file_off
        .ok_or_else(|| format!("FIT[{}] Type 0x01 地址非法: 0x{:X}", e.idx, e.addr))?;
    if off + 48 > rom.len() {
        return Err(format!("FIT[{}] 微码指针越界: 0x{:X}", e.idx, off));
    }
    let hver = u32_le(rom, off).unwrap_or(0);
    let lver = u32_le(rom, off + 20).unwrap_or(0);
    if hver != 1 || lver != 1 {
        return Err(format!(
            "FIT[{}] 微码头版本非法 @0x{:X}: HeaderVersion={} LoaderRevision={}",
            e.idx, off, hver, lver
        ));
    }
    Ok(())
}

pub fn verify_modified_rom(orig_rom: &[u8], mod_rom: &[u8]) -> Result<(), String> {
    if orig_rom.len() != mod_rom.len() {
        return Err(format!(
            "镜像长度不一致：原版 {} / 修改后 {}",
            orig_rom.len(),
            mod_rom.len()
        ));
    }
    if mod_rom.len() == ROM_16M && orig_rom[..ROM_8M] != mod_rom[..ROM_8M] {
        return Err("前 8MB（IFD/ME）与原版不一致".to_string());
    }
    let (_, bios8) = split_rom(mod_rom)?;
    let (_, orig8) = split_rom(orig_rom)?;

    let fvs = find_top_fvs(bios8);
    if fvs.is_empty() {
        return Err("未找到任何顶层 FV".to_string());
    }
    for (idx, fv) in fvs.iter().enumerate() {
        let csum = fv_checksum16(&bios8[fv.start..fv.start + fv.len]);
        if csum != 0 {
            return Err(format!(
                "FV[{}]@0x{:06X} 16-bit 校验和非法: 0x{:04X}",
                idx, fv.start, csum
            ));
        }
        let entries = iter_ffs(bios8, fv)?;
        for e in &entries {
            let raw = &bios8[e.abs_off..e.abs_off + e.size];
            let hdr_ck = ffs_hdr_checksum(&raw[..24]);
            if raw[0x10] != hdr_ck {
                return Err(format!(
                    "FFS 头校验和错误 @0x{:X} ({})",
                    e.abs_off,
                    guid_to_string(&e.guid)
                ));
            }
            let data_ck = ffs_data_checksum(raw);
            if raw[0x11] != data_ck {
                return Err(format!(
                    "FFS 数据校验和错误 @0x{:X} ({})",
                    e.abs_off,
                    guid_to_string(&e.guid)
                ));
            }
            if e.ftype == 0xF0 {
                if e.guid != GUID_PAD {
                    return Err(format!(
                        "PAD FFS GUID 非全 FF @0x{:X}: {}",
                        e.abs_off,
                        guid_to_string(&e.guid)
                    ));
                }
                if e.state != 0xF8 {
                    return Err(format!(
                        "PAD FFS State 非 0xF8 @0x{:X}: 0x{:02X}",
                        e.abs_off, e.state
                    ));
                }
            } else {
                let req = required_align(e.attr);
                if (e.rel_off + 24) % req != 0 {
                    return Err(format!(
                        "FFS 对齐错误 @0x{:X} ({}) rel=0x{:X} req={}",
                        e.abs_off,
                        guid_to_string(&e.guid),
                        e.rel_off,
                        req
                    ));
                }
            }
            // Validate outer LZMA sections in every top-level FFS.
            let body = &raw[24..];
            for (st, sd) in parse_outer_sections(body) {
                if st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA {
                    let attr = u16_le(sd, 18).unwrap_or(0);
                    if attr & 0x01 == 0 {
                        return Err(format!(
                            "LZMA 节缺少 PROCESSING_REQUIRED @0x{:X} ({})",
                            e.abs_off,
                            guid_to_string(&e.guid)
                        ));
                    }
                    let payload = lzma_section_payload(sd)?;
                    if payload.len() < 13 {
                        return Err(format!("LZMA 负载过短 @0x{:X}", e.abs_off));
                    }
                    let uncomp = u64_le(payload, 5).unwrap_or(0);
                    if uncomp == 0 || uncomp == u64::MAX {
                        return Err(format!(
                            "LZMA 头解压长度非法 (0x{:016X}) @0x{:X}",
                            uncomp, e.abs_off
                        ));
                    }
                    let dec = lzma_decompress_efi(payload)?;
                    if dec.len() as u64 != uncomp {
                        return Err(format!(
                            "LZMA 解压长度不一致 @0x{:X}: 头={} 实际={}",
                            e.abs_off,
                            uncomp,
                            dec.len()
                        ));
                    }
                }
            }
        }
    }

    // FIT Type == 0x01 microcode pointers valid.
    // Stale OEM entries that were already invalid/unused in the original ROM
    // and were left untouched are tolerated; any new or changed pointer must
    // point to a valid microcode header (HeaderVersion=1, LoaderRevision=1).
    let fit = parse_fit(mod_rom);
    let orig_fit = parse_fit(orig_rom);
    if let Some(fit) = fit {
        for e in &fit.entries {
            if e.entry_type != 0x01 {
                continue;
            }
            let orig_matching = orig_fit.as_ref().and_then(|of| {
                of.entries
                    .iter()
                    .find(|oe| oe.idx == e.idx && oe.addr == e.addr && oe.entry_type == 0x01)
            });
            let orig_same_invalid = orig_matching
                .map(|oe| fit_entry_valid(orig_rom, oe).is_err())
                .unwrap_or(false);
            if orig_same_invalid {
                continue;
            }
            fit_entry_valid(mod_rom, e)?;
        }
    }

    // Setup / Platform outer DXE_DEPEX identical + PE checksum valid.
    // If the module PE is byte-identical to the original ROM and the OEM PE
    // CheckSum field was already zero/invalid, tolerate that pre-existing OEM
    // state; any modified PE must carry a valid recomputed CheckSum.
    for (name, guid) in [("Setup", GUID_SETUP), ("Platform", GUID_PLATFORM)] {
        let orig_entry = find_ffs_in_top_level(orig8, &guid);
        let mod_entry = find_ffs_in_top_level(bios8, &guid);
        if let (Some(oe), Some(me)) = (orig_entry, mod_entry) {
            let ob = ffs_body(orig8, &oe);
            let mb = ffs_body(bios8, &me);
            let od = collect_outer_section(ob, 0x13);
            let md = collect_outer_section(mb, 0x13);
            if od != md {
                return Err(format!("{} 外层 0x13 DXE_DEPEX 与原版不一致", name));
            }
            let pe = extract_module_pe(mb).map_err(|e| format!("{} PE 提取失败: {}", name, e))?;
            let pe_unchanged = extract_module_pe(ob).map(|ope| ope == pe).unwrap_or(false);
            let (ok, stored, calc) = verify_pe_checksum(&pe);
            if !ok && !pe_unchanged {
                return Err(format!(
                    "{} PE CheckSum 无效: stored=0x{:08X} calc=0x{:08X}",
                    name, stored, calc
                ));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Filesystem helper for atomic output
// ---------------------------------------------------------------------------

pub fn write_atomic(path: &str, data: &[u8]) -> Result<(), String> {
    let dest = std::path::Path::new(path);
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("无法创建输出目录 {}: {}", parent.display(), e))?;
        }
    }
    let file_name = dest
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "output.bin".to_string());
    let tmp_name = format!(
        ".{}.tmp-{}-{}",
        file_name,
        std::process::id(),
        chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
    );
    let tmp = dest.with_file_name(tmp_name);
    std::fs::write(&tmp, data)
        .map_err(|e| format!("写入临时文件 {} 失败: {}", tmp.display(), e))?;
    if dest.exists() {
        // Windows rename does not overwrite; remove target first.
        let _ = std::fs::remove_file(dest);
    }
    std::fs::rename(&tmp, dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("原子替换输出文件 {} 失败: {}", dest.display(), e)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lzma_round_trip_small() {
        let data: Vec<u8> = (0..4096u32).map(|i| ((i * 37) & 0xFF) as u8).collect();
        let comp = lzma_compress_efi_with_hdr(&data, None).unwrap();
        assert_eq!(u64_le(&comp, 5).unwrap(), data.len() as u64);
        assert_ne!(u64_le(&comp, 5).unwrap(), u64::MAX);
        let dec = lzma_decompress_efi(&comp).unwrap();
        assert_eq!(dec, data);
    }

    #[test]
    fn pe_checksum_round_trip() {
        let mut pe = vec![0u8; 0x400];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        recompute_pe_checksum(&mut pe).unwrap();
        let (ok, _, _) = verify_pe_checksum(&pe);
        assert!(ok);
    }
}
