//! Tauri command layer for read-only BIOS inspection, Logo modification and
//! four-way Setup default synchronization.
#![allow(dead_code)]

use crate::bios_inspect::{inspect_rom_detail_impl, BiosRomInfo};
use crate::bios_logo::{
    export_bios_logo_impl, inspect_bios_logo_impl, replace_bios_logo_impl, BiosLogoInfo,
};
use crate::bios_setup::{
    apply_bios_setup_edits_impl, inspect_bios_setup_impl, BiosSetupInfo, SetupEditRequest,
};
use crate::guardrails::emit_operation_progress;
use crate::session::GateError;
use crate::uefi_fs::{base64_encode, BiosModifyResult};

// ---------------------------------------------------------------------------
// Win32 native file dialogs
// ---------------------------------------------------------------------------

#[cfg(target_os = "windows")]
#[repr(C)]
struct OpenFileNameW {
    l_struct_size: u32,
    hwnd_owner: *mut core::ffi::c_void,
    h_instance: *mut core::ffi::c_void,
    lpstr_filter: *const u16,
    lpstr_custom_filter: *mut u16,
    n_max_cust_filter: u32,
    n_filter_index: u32,
    lpstr_file: *mut u16,
    n_max_file: u32,
    lpstr_file_title: *mut u16,
    n_max_file_title: u32,
    lpstr_initial_dir: *const u16,
    lpstr_title: *const u16,
    flags: u32,
    n_file_offset: u16,
    n_file_extension: u16,
    lpstr_def_ext: *const u16,
    l_cust_data: isize,
    lpfn_hook: *const core::ffi::c_void,
    lp_template_name: *const u16,
    pv_reserved: *mut core::ffi::c_void,
    dw_reserved: u32,
    flags_ex: u32,
}

#[cfg(target_os = "windows")]
fn pick_file_dialog(
    hwnd_owner: isize,
    save: bool,
    default_name: Option<&str>,
    filter: &str,
    title: &str,
    def_ext: Option<&str>,
) -> Result<Option<String>, String> {
    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(pv_reserved: *mut core::ffi::c_void, dw_co_init: u32) -> i32;
        fn CoUninitialize();
    }
    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn GetOpenFileNameW(lpofn: *mut OpenFileNameW) -> i32;
        fn GetSaveFileNameW(lpofn: *mut OpenFileNameW) -> i32;
        fn CommDlgExtendedError() -> u32;
    }
    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_EXPLORER: u32 = 0x0008_0000;
    const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;

    let filter_v: Vec<u16> = filter.encode_utf16().chain(std::iter::once(0)).collect();
    let title_v: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let def_ext_v: Vec<u16> = def_ext
        .map(|s| s.encode_utf16().chain(std::iter::once(0)).collect())
        .unwrap_or_default();
    let mut file_buf: Vec<u16> = vec![0u16; 32768];
    if let Some(name) = default_name {
        for (i, u) in name
            .encode_utf16()
            .take(file_buf.len().saturating_sub(1))
            .enumerate()
        {
            file_buf[i] = u;
        }
    }

    let flags = if save {
        OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
    } else {
        OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
    };

    unsafe {
        let hr = CoInitializeEx(
            std::ptr::null_mut(),
            COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
        );
        let should_uninit = hr == 0 || hr == 1;
        let mut ofn = OpenFileNameW {
            l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
            hwnd_owner: hwnd_owner as *mut core::ffi::c_void,
            h_instance: std::ptr::null_mut(),
            lpstr_filter: filter_v.as_ptr(),
            lpstr_custom_filter: std::ptr::null_mut(),
            n_max_cust_filter: 0,
            n_filter_index: 1,
            lpstr_file: file_buf.as_mut_ptr(),
            n_max_file: file_buf.len() as u32,
            lpstr_file_title: std::ptr::null_mut(),
            n_max_file_title: 0,
            lpstr_initial_dir: std::ptr::null(),
            lpstr_title: title_v.as_ptr(),
            flags,
            n_file_offset: 0,
            n_file_extension: 0,
            lpstr_def_ext: if def_ext_v.is_empty() {
                std::ptr::null()
            } else {
                def_ext_v.as_ptr()
            },
            l_cust_data: 0,
            lpfn_hook: std::ptr::null(),
            lp_template_name: std::ptr::null(),
            pv_reserved: std::ptr::null_mut(),
            dw_reserved: 0,
            flags_ex: 0,
        };
        let ok = if save {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        };
        let result = if ok != 0 {
            let end = file_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(file_buf.len());
            let selected = String::from_utf16_lossy(&file_buf[..end]);
            if selected.is_empty() {
                Ok(None)
            } else {
                Ok(Some(selected))
            }
        } else {
            let err = CommDlgExtendedError();
            if err == 0 {
                Ok(None)
            } else {
                Err(format!("CommDlgExtendedError=0x{:04X}", err))
            }
        };
        if should_uninit {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(target_os = "windows"))]
fn pick_file_dialog(
    _hwnd_owner: isize,
    _save: bool,
    _default_name: Option<&str>,
    _filter: &str,
    _title: &str,
    _def_ext: Option<&str>,
) -> Result<Option<String>, String> {
    Err("仅支持在 Windows 上弹出原生文件对话框".to_string())
}

fn hwnd_of_window(window: &tauri::WebviewWindow) -> isize {
    #[cfg(target_os = "windows")]
    {
        window.hwnd().map(|h| h.0 as isize).unwrap_or(0)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        0isize
    }
}

#[tauri::command]
pub async fn pick_image_file(window: tauri::WebviewWindow) -> Result<Option<String>, GateError> {
    let hwnd = hwnd_of_window(&window);
    let filter =
        "图片文件 (*.bmp;*.jpg;*.jpeg;*.png;*.webp)\0*.bmp;*.jpg;*.jpeg;*.png;*.webp\0所有文件 (*.*)\0*.*\0\0";
    tauri::async_runtime::spawn_blocking(move || {
        pick_file_dialog(
            hwnd,
            false,
            None,
            filter,
            "请选择 Logo 图片文件",
            Some("bmp"),
        )
    })
    .await
    .map_err(|e| GateError::with_detail("file_dialog_failed", "打开图片选择框失败", e.to_string()))?
    .map_err(|e| GateError::with_detail("file_dialog_failed", "打开图片选择框失败", e))
}

/// 把刚通过原生文件选择框选中的图片读成 data URL，供 WebView 直接解码预览。
#[tauri::command]
pub fn read_image_data_url(path: String) -> Result<String, GateError> {
    let bytes = std::fs::read(&path).map_err(|e| {
        GateError::with_detail(
            "image_read_failed",
            "读取图片文件失败",
            format!("{} ({})", path, e),
        )
    })?;
    let ext = std::path::Path::new(&path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    };
    Ok(format!("data:{};base64,{}", mime, base64_encode(&bytes)))
}

#[tauri::command]
pub async fn pick_save_rom_file(
    window: tauri::WebviewWindow,
    default_name: String,
) -> Result<Option<String>, GateError> {
    let hwnd = hwnd_of_window(&window);
    let filter =
        "BIOS 固件 (*.rom;*.bin;*.cap;*.fd)\0*.rom;*.bin;*.cap;*.fd\0所有文件 (*.*)\0*.*\0\0";
    let name = if default_name.trim().is_empty() {
        "SnowMod_Modified.ROM".to_string()
    } else {
        default_name
    };
    tauri::async_runtime::spawn_blocking(move || {
        pick_file_dialog(
            hwnd,
            true,
            Some(&name),
            filter,
            "保存修改后的 BIOS 固件",
            Some("rom"),
        )
    })
    .await
    .map_err(|e| GateError::with_detail("file_dialog_failed", "打开固件保存框失败", e.to_string()))?
    .map_err(|e| GateError::with_detail("file_dialog_failed", "打开固件保存框失败", e))
}

#[tauri::command]
pub async fn pick_save_image_file(
    window: tauri::WebviewWindow,
    default_name: String,
) -> Result<Option<String>, GateError> {
    let hwnd = hwnd_of_window(&window);
    let filter =
        "图片文件 (*.bmp;*.jpg;*.jpeg;*.png)\0*.bmp;*.jpg;*.jpeg;*.png\0所有文件 (*.*)\0*.*\0\0";
    let name = if default_name.trim().is_empty() {
        "SnowMod_Logo.bmp".to_string()
    } else {
        default_name
    };
    tauri::async_runtime::spawn_blocking(move || {
        pick_file_dialog(
            hwnd,
            true,
            Some(&name),
            filter,
            "保存 Logo 图片",
            Some("bmp"),
        )
    })
    .await
    .map_err(|e| GateError::with_detail("file_dialog_failed", "打开图片保存框失败", e.to_string()))?
    .map_err(|e| GateError::with_detail("file_dialog_failed", "打开图片保存框失败", e))
}

// ---------------------------------------------------------------------------
// BIOS commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn inspect_bios_rom_detail(
    app: tauri::AppHandle,
    path: String,
) -> Result<BiosRomInfo, GateError> {
    emit_operation_progress(
        &app,
        "bios-rom",
        "BIOS 固件信息解析",
        1,
        2,
        None,
        "1/2 正在解析 BIOS 固件结构…",
    );
    let result = inspect_rom_detail_impl(&path);
    emit_operation_progress(
        &app,
        "bios-rom",
        "BIOS 固件信息解析",
        2,
        2,
        Some(100),
        "2/2 BIOS 固件信息解析完成",
    );
    result
}

#[tauri::command]
pub fn inspect_bios_logo(app: tauri::AppHandle, path: String) -> Result<BiosLogoInfo, GateError> {
    emit_operation_progress(
        &app,
        "bios-logo",
        "开机 Logo 读取",
        1,
        2,
        None,
        "1/2 正在读取固件内开机 Logo 信息…",
    );
    let result = inspect_bios_logo_impl(&path);
    emit_operation_progress(
        &app,
        "bios-logo",
        "开机 Logo 读取",
        2,
        2,
        Some(100),
        "2/2 开机 Logo 信息读取完成",
    );
    result
}

#[tauri::command]
pub fn export_bios_logo(
    app: tauri::AppHandle,
    rom_path: String,
    output_path: String,
) -> Result<BiosModifyResult, GateError> {
    emit_operation_progress(
        &app,
        "bios-logo",
        "导出开机 Logo",
        1,
        2,
        None,
        "1/2 正在导出并校验开机 Logo 图片…",
    );
    let result = export_bios_logo_impl(&rom_path, &output_path);
    emit_operation_progress(
        &app,
        "bios-logo",
        "导出开机 Logo",
        2,
        2,
        Some(100),
        "2/2 开机 Logo 图片导出完成",
    );
    result
}

#[tauri::command]
pub fn replace_bios_logo(
    app: tauri::AppHandle,
    rom_path: String,
    output_path: String,
    payload_kind: String,
    payload_base64: String,
) -> Result<BiosModifyResult, GateError> {
    emit_operation_progress(
        &app,
        "bios-logo",
        "写入开机 Logo",
        1,
        2,
        None,
        "1/2 正在写入新 Logo 并另存 BIOS…",
    );
    let result = replace_bios_logo_impl(&rom_path, &output_path, &payload_kind, &payload_base64);
    emit_operation_progress(
        &app,
        "bios-logo",
        "写入开机 Logo",
        2,
        2,
        Some(100),
        "2/2 新 Logo 已写入并校验完成",
    );
    result
}

#[tauri::command]
pub fn inspect_bios_setup(app: tauri::AppHandle, path: String) -> Result<BiosSetupInfo, GateError> {
    emit_operation_progress(
        &app,
        "bios-setup",
        "BIOS 菜单解析",
        1,
        2,
        None,
        "1/2 正在解析 BIOS 菜单与 IFR 表单…",
    );
    let result = inspect_bios_setup_impl(&path);
    emit_operation_progress(
        &app,
        "bios-setup",
        "BIOS 菜单解析",
        2,
        2,
        Some(100),
        "2/2 BIOS 菜单解析完成",
    );
    result
}

#[tauri::command]
pub fn apply_bios_setup_edits(
    app: tauri::AppHandle,
    rom_path: String,
    output_path: String,
    edits: Vec<SetupEditRequest>,
) -> Result<BiosModifyResult, GateError> {
    emit_operation_progress(
        &app,
        "bios-setup",
        "写入 BIOS 菜单预设",
        1,
        2,
        None,
        "1/2 正在写入 BIOS 菜单预设并另存…",
    );
    let result = apply_bios_setup_edits_impl(&rom_path, &output_path, edits);
    emit_operation_progress(
        &app,
        "bios-setup",
        "写入 BIOS 菜单预设",
        2,
        2,
        Some(100),
        "2/2 BIOS 菜单预设已写入并校验完成",
    );
    result
}
