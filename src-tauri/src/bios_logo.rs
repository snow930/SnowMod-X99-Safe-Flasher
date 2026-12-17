//! Boot Logo inspection / export / replacement for both SnowModGopLogoDxe
//! (`5A90D302`) and AMI static `7BB28B99` Logo.bmp.
#![allow(dead_code)]

use crate::session::GateError;
use crate::uefi_fs::*;
use serde::Serialize;

pub const GOP_LOGO_DIMS: (u32, u32) = (492, 400);
pub const GOP_LOGO_MASTER_SIZE: usize = 492 * 400; // 196,800 bytes

/// 5A90D302-99B1-4C53-A100-536E6F77474F (bytes_le)
const GOP_LOGO_GUID: [u8; 16] = [
    0x02, 0xD3, 0x90, 0x5A, 0xB1, 0x99, 0x53, 0x4C, 0xA1, 0x00, 0x53, 0x6E, 0x6F, 0x77, 0x47, 0x4F,
];
/// Legacy PciBus/Graphics GOP GUID anchor at .rdata[0]
const GOP_GUID_ANCHOR: [u8; 16] = [
    0xDE, 0xA9, 0x42, 0x90, 0xDC, 0x23, 0x38, 0x4A, 0x96, 0xFB, 0x7A, 0xDE, 0xD0, 0x80, 0x51, 0x6A,
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BiosLogoInfo {
    pub rom_path: String,
    pub mode: String,
    pub module_guid: String,
    pub ui_name: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub bpp: u16,
    pub raw_size_bytes: usize,
    pub compressed_size_bytes: usize,
    pub preview_data_url: Option<String>,
    pub notes: String,
}

#[derive(Debug, Clone)]
struct PeRdata {
    raw_off: usize,
    raw_size: usize,
    virtual_size: usize,
    avail: usize,
}

fn parse_rdata(pe: &[u8]) -> Result<PeRdata, String> {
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
    for i in 0..nsec {
        let so = sec_off + i * 40;
        if so + 40 > pe.len() {
            break;
        }
        let name = &pe[so..so + 8];
        let name_end = name.iter().position(|&b| b == 0).unwrap_or(8);
        if &name[..name_end] != b".rdata" {
            continue;
        }
        let vs = u32_le(pe, so + 8).ok_or("节头截断")? as usize;
        let rs = u32_le(pe, so + 16).ok_or("节头截断")? as usize;
        let rp = u32_le(pe, so + 20).ok_or("节头截断")? as usize;
        if rp > pe.len() {
            return Err("PE .rdata 原始偏移越界".to_string());
        }
        let avail = vs.min(rs).min(pe.len() - rp);
        return Ok(PeRdata {
            raw_off: rp,
            raw_size: rs,
            virtual_size: vs,
            avail,
        });
    }
    Err("PE 中未找到 .rdata 节".to_string())
}

/// Locate `gLogoMaster` in the PE and return its PE file offset.
fn locate_gop_master(pe: &[u8]) -> Result<(usize, PeRdata), String> {
    let rdata = parse_rdata(pe)?;
    if rdata.raw_size < GOP_LOGO_MASTER_SIZE || rdata.virtual_size < GOP_LOGO_MASTER_SIZE {
        return Err(format!(
            ".rdata 尺寸不足（raw=0x{:X}, vs=0x{:X}，需要 >= {}）",
            rdata.raw_size, rdata.virtual_size, GOP_LOGO_MASTER_SIZE
        ));
    }
    let rd = &pe[rdata.raw_off..rdata.raw_off + rdata.avail];
    let anchor = find_subslice(rd, &GOP_GUID_ANCHOR).ok_or(
        "SnowModGopLogoDxe .rdata 中未找到 9042A9DE-23DC-4A38-96FB-7ADED080516A GUID 锚点",
    )?;
    let master_rel = if anchor == 0 { 0xB0 } else { anchor + 0xB0 };
    if master_rel + GOP_LOGO_MASTER_SIZE > rd.len() {
        return Err(format!(
            "gLogoMaster 越界：.rdata 偏移 0x{:X} + {} > 可用 0x{:X}",
            master_rel,
            GOP_LOGO_MASTER_SIZE,
            rd.len()
        ));
    }
    // If the diagnostic marker exists in .rdata, ensure it is not inside the pixel array.
    if let Some(diag_pos) = find_subslice(rd, &utf16le_bytes("SnowModGopDiag")) {
        if diag_pos >= master_rel && diag_pos < master_rel + GOP_LOGO_MASTER_SIZE {
            return Err("SnowModGopDiag 标记落在 gLogoMaster 像素区内，布局异常".to_string());
        }
    }
    Ok((rdata.raw_off + master_rel, rdata))
}

pub fn utf16le_bytes(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 2);
    for u in s.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

pub fn grayscale_to_bmp(gray_top_down: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || gray_top_down.len() != w * h {
        return Err(format!(
            "灰度数据尺寸不匹配：期望 {}x{}={}，实际 {}",
            w,
            h,
            w * h,
            gray_top_down.len()
        ));
    }
    let row_stride = (w + 3) & !3;
    let pixel_bytes = row_stride * h;
    let file_size = 54 + 1024 + pixel_bytes;
    let mut out = Vec::with_capacity(file_size);
    // BITMAPFILEHEADER
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((54 + 1024) as u32).to_le_bytes());
    // BITMAPINFOHEADER
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes()); // positive => bottom-up
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(pixel_bytes as u32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&256u32.to_le_bytes());
    out.extend_from_slice(&256u32.to_le_bytes());
    // grayscale palette
    for i in 0..256u32 {
        out.push(i as u8);
        out.push(i as u8);
        out.push(i as u8);
        out.push(0);
    }
    // bottom-up rows
    let mut row = vec![0u8; row_stride];
    for y in (0..h).rev() {
        let src = &gray_top_down[y * w..(y + 1) * w];
        row.fill(0);
        row[..w].copy_from_slice(src);
        out.extend_from_slice(&row);
    }
    Ok(out)
}

#[derive(Debug, Clone)]
struct BmpHeaderInfo {
    width: u32,
    height: u32,
    bpp: u16,
    dib_size: u32,
    pixel_offset: usize,
    compression: u32,
}

fn parse_bmp_header(data: &[u8]) -> Result<BmpHeaderInfo, String> {
    if data.len() < 54 {
        return Err("BMP 文件过短".to_string());
    }
    if &data[..2] != b"BM" {
        return Err("BMP 缺少 BM 签名".to_string());
    }
    let pixel_offset = u32_le(data, 10).ok_or("BMP 截断")? as usize;
    let dib_size = u32_le(data, 14).ok_or("BMP 截断")?;
    if dib_size < 40 {
        return Err(format!("BMP DIB 头过小: {}", dib_size));
    }
    if 14 + dib_size as usize > data.len() {
        return Err("BMP DIB 头越界".to_string());
    }
    let width_i = u32_le(data, 18).ok_or("BMP 截断")? as i32;
    let height_i = u32_le(data, 22).ok_or("BMP 截断")? as i32;
    let bpp = u16_le(data, 28).ok_or("BMP 截断")?;
    let compression = u32_le(data, 30).ok_or("BMP 截断")?;
    if width_i <= 0 || height_i == 0 {
        return Err("BMP 尺寸非法".to_string());
    }
    Ok(BmpHeaderInfo {
        width: width_i as u32,
        height: height_i.unsigned_abs(),
        bpp,
        dib_size,
        pixel_offset,
        compression,
    })
}

fn validate_replace_bmp(data: &[u8]) -> Result<BmpHeaderInfo, String> {
    let info = parse_bmp_header(data)?;
    if info.width < 64 || info.width > 1920 {
        return Err(format!("BMP 宽度必须在 64..=1920，实际 {}", info.width));
    }
    if info.height < 64 || info.height > 1200 {
        return Err(format!("BMP 高度必须在 64..=1200，实际 {}", info.height));
    }
    if info.bpp != 8 && info.bpp != 24 {
        return Err(format!("BMP 位深必须为 8 或 24，实际 {}", info.bpp));
    }
    if info.compression != 0 {
        return Err(format!(
            "BMP 必须为无压缩 BI_RGB (0)，实际压缩类型 {}",
            info.compression
        ));
    }
    if data.len() > 8 * 1024 * 1024 {
        return Err(format!("BMP 文件过大: {} 字节（上限 8MB）", data.len()));
    }
    if info.pixel_offset < 14 + info.dib_size as usize {
        return Err("BMP 像素偏移小于文件+DIB 头".to_string());
    }
    let raw_height = u32_le(data, 22).ok_or("BMP 截断")? as i32;
    if raw_height <= 0 {
        return Err(format!("BMP 高度必须为正数（当前为 {}）", raw_height));
    }
    let row_stride = (info.width as usize * info.bpp as usize).div_ceil(32) * 4;
    let pixel_bytes = row_stride * info.height as usize;
    if info.pixel_offset + pixel_bytes != data.len() {
        return Err(format!(
            "BMP 像素负载长度不精确：offset {} + pixels {} != file {}",
            info.pixel_offset,
            pixel_bytes,
            data.len()
        ));
    }
    Ok(info)
}

fn decode_utf16_le_trim(data: &[u8]) -> String {
    let mut units = Vec::new();
    let mut i = 0;
    while i + 1 < data.len() {
        let v = u16::from_le_bytes([data[i], data[i + 1]]);
        if v == 0 {
            break;
        }
        units.push(v);
        i += 2;
    }
    String::from_utf16_lossy(&units)
}

fn detect_image_format(data: &[u8]) -> (String, u32, u32, u16) {
    if data.len() >= 54 && &data[..2] == b"BM" {
        if let Ok(b) = parse_bmp_header(data) {
            return ("BMP".to_string(), b.width, b.height, b.bpp);
        }
    }
    if data.len() >= 4 && data[..3] == [0xFF, 0xD8, 0xFF] {
        // Parse JPEG SOF marker for dimensions.
        let mut i = 2usize;
        while i + 4 <= data.len() {
            if data[i] != 0xFF {
                i += 1;
                continue;
            }
            while i < data.len() && data[i] == 0xFF {
                i += 1;
            }
            if i >= data.len() {
                break;
            }
            let marker = data[i];
            i += 1;
            if marker == 0xD9 || marker == 0xDA {
                break;
            }
            if (0xD0..=0xD7).contains(&marker) || marker == 0x01 || marker == 0xD8 {
                continue;
            }
            if i + 2 > data.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([data[i], data[i + 1]]) as usize;
            if seg_len < 2 || i + seg_len > data.len() {
                break;
            }
            let is_sof = matches!(
                marker,
                0xC0 | 0xC1
                    | 0xC2
                    | 0xC3
                    | 0xC5
                    | 0xC6
                    | 0xC7
                    | 0xC9
                    | 0xCA
                    | 0xCB
                    | 0xCD
                    | 0xCE
                    | 0xCF
            );
            if is_sof && seg_len >= 8 {
                let precision = data[i + 2] as u16;
                let h = u16::from_be_bytes([data[i + 3], data[i + 4]]) as u32;
                let w = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
                let comps = data[i + 7] as u16;
                return (
                    "JPEG".to_string(),
                    w,
                    h,
                    if precision > 0 {
                        precision * comps.max(1)
                    } else {
                        24
                    },
                );
            }
            i += seg_len;
        }
        return ("JPEG".to_string(), 0, 0, 24);
    }
    let png_sig = [0x89u8, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
    if data.len() >= 33 && data[..8] == png_sig {
        let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
        let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
        let bit_depth = data[24] as u16;
        let color_type = data[25];
        let channels: u16 = match color_type {
            0 => 1,
            2 => 3,
            3 => 1,
            4 => 2,
            6 => 4,
            _ => 3,
        };
        return ("PNG".to_string(), w, h, bit_depth.saturating_mul(channels));
    }
    ("BIN".to_string(), 0, 0, 0)
}

struct LogoExtract {
    info: BiosLogoInfo,
    preview_bytes: Vec<u8>,
    raw_image: Vec<u8>,
    master_pe_off: Option<usize>,
    ffs_ftype: u8,
    ffs_attr: u8,
    ffs_state: u8,
}

fn extract_gop_logo(rom_path: &str, bios8: &[u8]) -> Result<LogoExtract, String> {
    let entry = find_ffs_in_top_level(bios8, &GUID_GOPLOGO)
        .ok_or("未找到 SnowModGopLogoDxe (5A90D302) 模块")?;
    let body = ffs_body(bios8, &entry).to_vec();
    let pe = extract_module_pe(&body)?;
    let (master_off, _rdata) = locate_gop_master(&pe)?;
    let gray = pe[master_off..master_off + GOP_LOGO_MASTER_SIZE].to_vec();
    let bmp = grayscale_to_bmp(&gray, GOP_LOGO_DIMS.0, GOP_LOGO_DIMS.1)?;
    let ui = extract_module_ui_name(&body).unwrap_or_else(|| "SnowModGopLogoDxe".to_string());
    let preview_data_url = format!("data:image/bmp;base64,{}", base64_encode(&bmp));
    let info = BiosLogoInfo {
        rom_path: rom_path.to_string(),
        mode: "GOP_LOGO_DXE".to_string(),
        module_guid: guid_to_string(&GUID_GOPLOGO),
        ui_name: ui,
        format: "GRAY8_MASTER".to_string(),
        width: GOP_LOGO_DIMS.0,
        height: GOP_LOGO_DIMS.1,
        bpp: 8,
        raw_size_bytes: GOP_LOGO_MASTER_SIZE,
        compressed_size_bytes: entry.size,
        preview_data_url: Some(preview_data_url),
        notes: format!(
            "gLogoMaster @ PE 偏移 0x{:X}（.rdata GUID 锚点 + 0xB0），492x400 顶到底 8-bit 灰度；预览为底部向上的标准 8-bit BMP",
            master_off
        ),
    };
    Ok(LogoExtract {
        info,
        preview_bytes: bmp,
        raw_image: gray,
        master_pe_off: Some(master_off),
        ffs_ftype: entry.ftype,
        ffs_attr: entry.attr,
        ffs_state: entry.state,
    })
}

fn extract_static_logo(rom_path: &str, bios8: &[u8]) -> Result<LogoExtract, String> {
    let entry = find_ffs_in_top_level(bios8, &GUID_LOGO_BMP)
        .ok_or("未找到静态 Logo 模块 (7BB28B99)（可能位于嵌套 LZMA FV 中或不存在）")?;
    let body = ffs_body(bios8, &entry).to_vec();
    let outer = parse_outer_sections(&body);
    let lzma_sec = outer
        .iter()
        .find(|(st, sd)| *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA);
    let (raw_image, ui_name) = if let Some((_, sd)) = lzma_sec {
        let doff = u16_le(sd, 16).ok_or("LZMA DataOffset 截断")? as usize;
        if doff < 24 || doff > sd.len() {
            return Err(format!("LZMA DataOffset 非法: 0x{:X}", doff));
        }
        let dec = lzma_decompress_efi(&sd[doff - 4..])?;
        let inner = parse_outer_sections(&dec);
        let raw = inner
            .iter()
            .find(|(st, _)| *st == 0x19)
            .map(|(_, d)| d.to_vec())
            .ok_or("7BB28B99 内层未找到 0x19 RAW 图像节")?;
        let ui = inner
            .iter()
            .find(|(st, _)| *st == 0x15)
            .map(|(_, d)| decode_utf16_le_trim(d))
            .unwrap_or_else(|| "Logo.bmp".to_string());
        (raw, ui)
    } else {
        let raw = outer
            .iter()
            .find(|(st, _)| *st == 0x19)
            .map(|(_, d)| d.to_vec())
            .ok_or("7BB28B99 未找到 0x19 RAW 图像节")?;
        let ui = outer
            .iter()
            .find(|(st, _)| *st == 0x15)
            .map(|(_, d)| decode_utf16_le_trim(d))
            .unwrap_or_else(|| "Logo.bmp".to_string());
        (raw, ui)
    };
    let (format, width, height, bpp) = detect_image_format(&raw_image);
    let preview_bytes = raw_image.clone();
    let mime = match format.as_str() {
        "BMP" => "image/bmp",
        "JPEG" => "image/jpeg",
        "PNG" => "image/png",
        _ => "application/octet-stream",
    };
    let preview_data_url = Some(format!(
        "data:{};base64,{}",
        mime,
        base64_encode(&preview_bytes)
    ));
    let info = BiosLogoInfo {
        rom_path: rom_path.to_string(),
        mode: "STATIC_7BB28B99".to_string(),
        module_guid: guid_to_string(&GUID_LOGO_BMP),
        ui_name,
        format: format.clone(),
        width,
        height,
        bpp,
        raw_size_bytes: raw_image.len(),
        compressed_size_bytes: entry.size,
        preview_data_url,
        notes: format!(
            "AMI 静态开机 Logo（7BB28B99，FFS 0x{:X} 字节）；{} {}x{} {}bpp",
            entry.size, format, width, height, bpp
        ),
    };
    Ok(LogoExtract {
        info,
        preview_bytes,
        raw_image,
        master_pe_off: None,
        ffs_ftype: entry.ftype,
        ffs_attr: entry.attr,
        ffs_state: entry.state,
    })
}

fn extract_logo(rom_path: &str, rom: &[u8]) -> Result<LogoExtract, String> {
    let (_, bios8) = split_rom(rom)?;
    if find_ffs_in_top_level(bios8, &GUID_GOPLOGO).is_some() {
        return extract_gop_logo(rom_path, bios8);
    }
    if find_ffs_in_top_level(bios8, &GUID_LOGO_BMP).is_some() {
        return extract_static_logo(rom_path, bios8);
    }
    Err("固件中既未找到 SnowModGopLogoDxe (5A90D302)，也未找到静态 Logo (7BB28B99)".to_string())
}

pub fn inspect_bios_logo_impl(path: &str) -> Result<BiosLogoInfo, GateError> {
    let rom = std::fs::read(path).map_err(|e| {
        GateError::with_detail(
            "logo_read_failed",
            "无法读取固件文件",
            format!("{} ({})", path, e),
        )
    })?;
    let res = extract_logo(path, &rom).map_err(|e| GateError::new("logo_inspect_failed", e))?;
    Ok(res.info)
}

pub fn export_bios_logo_impl(
    rom_path: &str,
    output_path: &str,
) -> Result<BiosModifyResult, GateError> {
    let rom = std::fs::read(rom_path).map_err(|e| {
        GateError::with_detail(
            "logo_read_failed",
            "无法读取固件文件",
            format!("{} ({})", rom_path, e),
        )
    })?;
    let ex = extract_logo(rom_path, &rom).map_err(|e| GateError::new("logo_export_failed", e))?;
    let bytes = if ex.info.mode == "GOP_LOGO_DXE" {
        ex.preview_bytes
    } else {
        ex.raw_image
    };
    write_atomic(output_path, &bytes).map_err(|e| GateError::new("logo_write_failed", e))?;
    Ok(BiosModifyResult {
        output_path: output_path.to_string(),
        size_bytes: bytes.len(),
        sha256: crate::guardrails::compute_bytes_sha256(&bytes),
        applied_edits: 0,
        layers: vec![format!("export:{}", ex.info.mode)],
        warnings: Vec::new(),
    })
}

fn replace_gop_logo_inner(
    rom: &[u8],
    payload_kind: &str,
    payload: &[u8],
) -> Result<Vec<u8>, String> {
    if payload_kind != "gray492x400" {
        return Err(format!(
            "SnowModGopLogoDxe 仅支持 payload_kind=\"gray492x400\"，实际 \"{}\"",
            payload_kind
        ));
    }
    if payload.len() != GOP_LOGO_MASTER_SIZE {
        return Err(format!(
            "gLogoMaster 数据必须正好 {} 字节，实际 {}",
            GOP_LOGO_MASTER_SIZE,
            payload.len()
        ));
    }
    let (prefix, bios8_ref) = split_rom(rom)?;
    let mut bios8 = bios8_ref.to_vec();
    let entry = find_ffs_in_top_level(&bios8, &GUID_GOPLOGO)
        .ok_or("未找到 SnowModGopLogoDxe (5A90D302) 模块")?;
    let orig_body = ffs_body(&bios8, &entry).to_vec();
    let mut pe = extract_module_pe(&orig_body)?;
    let (master_off, _rdata) = locate_gop_master(&pe)?;
    pe[master_off..master_off + GOP_LOGO_MASTER_SIZE].copy_from_slice(payload);
    recompute_pe_checksum(&mut pe)?;
    let new_body = rebuild_module_body_with_pe(&orig_body, &pe)?;
    let new_ffs = build_ffs_with_state(&GUID_GOPLOGO, entry.ftype, entry.attr, &new_body, 0xF8);
    replace_or_relocate_ffs(&mut bios8, &GUID_GOPLOGO, &new_ffs)?;
    normalize_fvs_pads_and_alignment(&mut bios8)?;
    let new_rom = reassemble_rom(prefix, &bios8);
    verify_modified_rom(rom, &new_rom)?;
    Ok(new_rom)
}

fn replace_static_logo_inner(
    rom: &[u8],
    payload_kind: &str,
    payload: &[u8],
) -> Result<Vec<u8>, String> {
    if payload_kind != "bmp" {
        return Err(format!(
            "静态 Logo (7BB28B99) 仅支持 payload_kind=\"bmp\"，实际 \"{}\"",
            payload_kind
        ));
    }
    let info = validate_replace_bmp(payload)?;
    let _ = info;
    let (prefix, bios8_ref) = split_rom(rom)?;
    let mut bios8 = bios8_ref.to_vec();
    let entry = find_ffs_in_top_level(&bios8, &GUID_LOGO_BMP)
        .ok_or("未找到静态 Logo 模块 (7BB28B99)（若位于嵌套 LZMA FV，暂不支持安全重建）")?;
    let orig_body = ffs_body(&bios8, &entry).to_vec();
    let outer = parse_outer_sections(&orig_body);
    let has_lzma = outer
        .iter()
        .any(|(st, sd)| *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA);
    let mut ui_payload: Option<Vec<u8>> = outer
        .iter()
        .find(|(st, _)| *st == 0x15)
        .map(|(_, d)| d.to_vec());

    let new_ffs_body = if has_lzma {
        // Decompress original inner sections, rebuild inner, recompress.
        let lz = outer
            .iter()
            .find(|(st, sd)| *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA)
            .ok_or("缺少 LZMA 节")?;
        let doff = u16_le(lz.1, 16).ok_or("LZMA DataOffset 截断")? as usize;
        if doff < 24 || doff > lz.1.len() {
            return Err(format!("LZMA DataOffset 非法: 0x{:X}", doff));
        }
        let dec = lzma_decompress_efi(&lz.1[doff - 4..])?;
        let inner = parse_outer_sections(&dec);
        let mut inner_vec: Vec<(u8, Vec<u8>)> = Vec::new();
        let mut replaced_raw = false;
        for (ist, isd) in &inner {
            if *ist == 0x19 {
                inner_vec.push((0x19, payload.to_vec()));
                replaced_raw = true;
            } else {
                if *ist == 0x15 && ui_payload.is_none() {
                    ui_payload = Some(isd.to_vec());
                }
                inner_vec.push((*ist, isd.to_vec()));
            }
        }
        if !replaced_raw {
            return Err("7BB28B99 内层未找到 0x19 RAW 图像节".to_string());
        }
        if !inner_vec.iter().any(|(t, _)| *t == 0x15) {
            let ui = ui_payload.unwrap_or_else(|| utf16le_bytes("Logo.bmp\0"));
            inner_vec.push((0x15, ui));
        }
        let refs: Vec<(u8, &[u8])> = inner_vec.iter().map(|(t, d)| (*t, d.as_slice())).collect();
        let inner_stream = build_sections(&refs);
        let comp = lzma_compress_efi_with_hdr(&inner_stream, Some(&lz.1[doff - 4..]))?;
        let mut hdr = lz.1[..20].to_vec();
        let attr = u16_le(&hdr, 18).unwrap_or(0) | 0x01;
        put_u16_le(&mut hdr, 18, attr)?;
        let mut new_lz = hdr;
        new_lz.extend_from_slice(&comp);
        let mut new_outer: Vec<(u8, Vec<u8>)> = Vec::new();
        let mut replaced_lz = false;
        for (st, sd) in &outer {
            if *st == 0x02 && sd.len() >= 20 && sd[..16] == GUID_LZMA && !replaced_lz {
                new_outer.push((0x02, new_lz.clone()));
                replaced_lz = true;
            } else {
                new_outer.push((*st, sd.to_vec()));
            }
        }
        let refs: Vec<(u8, &[u8])> = new_outer.iter().map(|(t, d)| (*t, d.as_slice())).collect();
        build_sections(&refs)
    } else {
        let mut secs: Vec<(u8, Vec<u8>)> = Vec::new();
        let mut replaced_raw = false;
        for (st, sd) in &outer {
            if *st == 0x19 {
                secs.push((0x19, payload.to_vec()));
                replaced_raw = true;
            } else {
                secs.push((*st, sd.to_vec()));
            }
        }
        if !replaced_raw {
            return Err("7BB28B99 未找到 0x19 RAW 图像节".to_string());
        }
        if !secs.iter().any(|(t, _)| *t == 0x15) {
            let ui = ui_payload.unwrap_or_else(|| utf16le_bytes("Logo.bmp\0"));
            secs.push((0x15, ui));
        }
        let refs: Vec<(u8, &[u8])> = secs.iter().map(|(t, d)| (*t, d.as_slice())).collect();
        build_sections(&refs)
    };

    let new_ffs =
        build_ffs_with_state(&GUID_LOGO_BMP, entry.ftype, entry.attr, &new_ffs_body, 0xF8);
    replace_or_relocate_ffs(&mut bios8, &GUID_LOGO_BMP, &new_ffs)?;
    normalize_fvs_pads_and_alignment(&mut bios8)?;
    let new_rom = reassemble_rom(prefix, &bios8);
    verify_modified_rom(rom, &new_rom)?;
    Ok(new_rom)
}

pub fn replace_bios_logo_impl(
    rom_path: &str,
    output_path: &str,
    payload_kind: &str,
    payload_base64: &str,
) -> Result<BiosModifyResult, GateError> {
    let rom = std::fs::read(rom_path).map_err(|e| {
        GateError::with_detail(
            "logo_read_failed",
            "无法读取固件文件",
            format!("{} ({})", rom_path, e),
        )
    })?;
    let payload =
        base64_decode(payload_base64).map_err(|e| GateError::new("logo_payload_invalid", e))?;
    let (_, bios8) = split_rom(&rom).map_err(|e| GateError::new("logo_rom_invalid", e))?;
    let new_rom = if find_ffs_in_top_level(bios8, &GUID_GOPLOGO).is_some() {
        replace_gop_logo_inner(&rom, payload_kind, &payload)
    } else if find_ffs_in_top_level(bios8, &GUID_LOGO_BMP).is_some() {
        replace_static_logo_inner(&rom, payload_kind, &payload)
    } else {
        Err("固件中未找到可替换的 Logo 模块".to_string())
    }
    .map_err(|e| GateError::new("logo_replace_failed", e))?;
    write_atomic(output_path, &new_rom).map_err(|e| GateError::new("logo_write_failed", e))?;
    Ok(BiosModifyResult {
        output_path: output_path.to_string(),
        size_bytes: new_rom.len(),
        sha256: crate::guardrails::compute_bytes_sha256(&new_rom),
        applied_edits: 1,
        layers: vec!["Logo FFS".to_string()],
        warnings: Vec::new(),
    })
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use crate::bios_inspect::inspect_rom_detail_impl;
    use crate::uefi_fs::{base64_decode, base64_encode, verify_modified_rom};
    use std::path::Path;

    fn fixture_mod() -> String {
        r"G:\DOWNS\X99-BIOS\repo\Huananzhi-X99-TF-V3.0-ReBAR-Native\TFZH_V3R.ROM".to_string()
    }
    fn fixture_stock() -> String {
        r"G:\DOWNS\X99-BIOS\repo\Huananzhi-X99-TF-V3.0-ReBAR-Native\bak\TFV30JX.bin".to_string()
    }
    fn temp_file(tag: &str, ext: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "snowmod_test_{}_{}_{}.{}",
            tag,
            std::process::id(),
            chrono::Local::now().timestamp_nanos_opt().unwrap_or(0),
            ext
        ));
        p
    }

    #[test]
    fn test_1_detail_inspect_rom() {
        let mod_path = fixture_mod();
        if !Path::new(&mod_path).exists() {
            eprintln!("[skip] 缺少参考固件: {}", mod_path);
            return;
        }
        let info = inspect_rom_detail_impl(&mod_path).expect("inspect detail");
        assert_eq!(info.image_kind, "16MB_FULL");
        assert_eq!(info.fid.as_deref(), Some("G3X99916"));
        assert_eq!(info.fv_count, 3);
        assert!(info.fv_checksums_ok);
        assert!(info.features.has_a134c001);
        // serde camelCase 会把 a134c001 序列化成 hasA134c001，前端按 hasA134C001 读取；
        // 这里用显式 rename 固定键名，防止「A134C001 未检出」的静默误报回归。
        let feat_json = serde_json::to_value(&info.features).unwrap();
        assert_eq!(
            feat_json.get("hasA134C001").and_then(|v| v.as_bool()),
            Some(true)
        );
        assert!(feat_json.get("hasA134c001").is_none());
        assert_eq!(info.features.rebar_mode, "NATIVE");
        assert_eq!(info.features.logo_mode, "GOP_LOGO_DXE");
        assert!(info.features.has_spf && info.features.spf_valid);
        assert!(info.features.ppm_patched);
        assert_eq!(info.pch_family, "ME 9.1.40");
        assert_eq!(info.brand_vendor.as_deref(), Some("SnowMod-X99BIOS (AMI)"));
        assert_eq!(info.brand_tag.as_deref(), Some("SnowMod-TF-V3R-v5.1"));
        assert_eq!(info.brand_bios_date.as_deref(), Some("12/12/2026"));
        assert!(info
            .smbios_static_strings
            .iter()
            .any(|s| s.contains("X99-TF")));
        assert_eq!(
            info.smbios_identity.board_manufacturer.as_deref(),
            Some("HUANANZHI")
        );
        assert_eq!(
            info.smbios_identity.board_product.as_deref(),
            Some("X99-TF")
        );
        assert_eq!(
            info.smbios_identity.board_version.as_deref(),
            Some("V3.0 JX")
        );
        assert_eq!(
            info.smbios_identity.bios_vendor.as_deref(),
            Some("American Megatrends Inc.")
        );
        assert_eq!(info.smbios_identity.bios_version.as_deref(), Some("5.11"));
        assert_eq!(
            info.smbios_identity.bios_date.as_deref(),
            Some("09/16/2022")
        );
        assert_eq!(info.setup_var_size, Some(0x53));
        assert_eq!(info.intel_setup_var_size, Some(0x17CB));
        assert!(info
            .unlocked_menus
            .iter()
            .any(|m| m.form_id_hex == "0x03F0" && m.status == "UNLOCKED"));
        assert!(info
            .unlocked_menus
            .iter()
            .any(|m| m.form_id_hex == "0x0381" && m.status == "UNLOCKED"));
        assert!(!info.microcodes.is_empty());
        assert!(info.has_406f1);
        assert!(info.mpdt_present);
    }

    #[test]
    fn test_2_gop_logo_replace_round_trip() {
        let mod_path = fixture_mod();
        if !Path::new(&mod_path).exists() {
            eprintln!("[skip] 缺少参考固件: {}", mod_path);
            return;
        }
        let orig = std::fs::read(&mod_path).unwrap();
        let logo = inspect_bios_logo_impl(&mod_path).expect("inspect logo");
        assert_eq!(logo.mode, "GOP_LOGO_DXE");
        assert_eq!(logo.format, "GRAY8_MASTER");
        assert_eq!((logo.width, logo.height, logo.bpp), (492, 400, 8));
        assert_eq!(logo.raw_size_bytes, 492 * 400);
        assert!(logo
            .preview_data_url
            .as_deref()
            .unwrap()
            .starts_with("data:image/bmp;base64,"));

        let mut payload = vec![0u8; 492 * 400];
        for y in 0..400usize {
            for x in 0..492usize {
                payload[y * 492 + x] = ((x * 3 + y * 5) & 0xFF) as u8;
            }
        }
        let encoded = base64_encode(&payload);
        let out = temp_file("gop_logo", "ROM");
        let res =
            replace_bios_logo_impl(&mod_path, &out.to_string_lossy(), "gray492x400", &encoded)
                .expect("replace gop logo");
        assert_eq!(res.size_bytes, orig.len());
        let new_rom = std::fs::read(&out).unwrap();
        verify_modified_rom(&orig, &new_rom).expect("verify modified rom");
        let new_logo = inspect_bios_logo_impl(&out.to_string_lossy()).expect("re-inspect");
        assert_eq!(new_logo.mode, "GOP_LOGO_DXE");
        assert_eq!(new_logo.format, "GRAY8_MASTER");
        // Decode preview BMP and verify top-to-bottom payload matches.
        let url = new_logo.preview_data_url.unwrap();
        let b64 = url.strip_prefix("data:image/bmp;base64,").unwrap();
        let bmp = base64_decode(b64).unwrap();
        assert_eq!(bmp.len(), 54 + 1024 + 492 * 400);
        for y in 0..400usize {
            let bmp_row_start = 54 + 1024 + (399 - y) * 492;
            assert_eq!(
                &bmp[bmp_row_start..bmp_row_start + 492],
                &payload[y * 492..(y + 1) * 492]
            );
        }
        let _ = std::fs::remove_file(&out);

        // Export preview BMP to disk as well.
        let exp = temp_file("gop_export", "bmp");
        export_bios_logo_impl(&mod_path, &exp.to_string_lossy()).expect("export gop logo");
        let exported = std::fs::read(&exp).unwrap();
        assert_eq!(exported.len(), 54 + 1024 + 492 * 400);
        assert_eq!(&exported[..2], b"BM");
        let _ = std::fs::remove_file(&exp);
    }

    #[test]
    fn test_3_static_logo_replace_round_trip() {
        let stock_path = fixture_stock();
        if !Path::new(&stock_path).exists() {
            eprintln!("[skip] 缺少参考固件: {}", stock_path);
            return;
        }
        let orig = std::fs::read(&stock_path).unwrap();
        let logo = inspect_bios_logo_impl(&stock_path).expect("inspect static logo");
        assert_eq!(logo.mode, "STATIC_7BB28B99");
        assert_eq!(logo.format, "BMP");
        assert_eq!((logo.width, logo.height), (1200, 900));
        assert!(logo.raw_size_bytes > 0);

        // Synthetic 8-bit 256x192 BMP (bottom-up), exact pixel payload.
        let w: u32 = 256;
        let h: u32 = 192;
        let row_stride = (w * 8).div_ceil(32) * 4;
        let pixel_bytes = row_stride * h;
        let file_size = (54 + 1024 + pixel_bytes) as usize;
        let mut bmp = Vec::with_capacity(file_size);
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&(file_size as u32).to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&((54 + 1024) as u32).to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&(w as i32).to_le_bytes());
        bmp.extend_from_slice(&(h as i32).to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&8u16.to_le_bytes());
        bmp.extend_from_slice(&0u32.to_le_bytes());
        bmp.extend_from_slice(&pixel_bytes.to_le_bytes());
        bmp.extend_from_slice(&0i32.to_le_bytes());
        bmp.extend_from_slice(&0i32.to_le_bytes());
        bmp.extend_from_slice(&256u32.to_le_bytes());
        bmp.extend_from_slice(&256u32.to_le_bytes());
        for i in 0..256u32 {
            bmp.extend_from_slice(&[i as u8, i as u8, i as u8, 0]);
        }
        for y in 0..h {
            for x in 0..w {
                bmp.push(((x + y * 2) & 0xFF) as u8);
            }
            bmp.resize(bmp.len() + (row_stride - w) as usize, 0);
        }
        assert_eq!(bmp.len(), file_size);

        let out = temp_file("static_logo", "ROM");
        let res = replace_bios_logo_impl(
            &stock_path,
            &out.to_string_lossy(),
            "bmp",
            &base64_encode(&bmp),
        )
        .expect("replace static logo");
        assert_eq!(res.size_bytes, orig.len());
        let new_rom = std::fs::read(&out).unwrap();
        verify_modified_rom(&orig, &new_rom).expect("verify modified stock rom");
        let new_logo = inspect_bios_logo_impl(&out.to_string_lossy()).expect("re-inspect");
        assert_eq!(new_logo.mode, "STATIC_7BB28B99");
        assert_eq!(new_logo.format, "BMP");
        assert_eq!(
            (new_logo.width, new_logo.height, new_logo.bpp),
            (256, 192, 8)
        );
        let _ = std::fs::remove_file(&out);
    }
}
