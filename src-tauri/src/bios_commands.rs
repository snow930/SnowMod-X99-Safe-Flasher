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
use crate::win_dialog::{hwnd_of_window, pick_file_dialog};

fn normalize_path_for_compare(raw: &str) -> String {
    let resolved = std::fs::canonicalize(raw)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| {
            let p = std::path::Path::new(raw);
            if p.is_absolute() {
                p.display().to_string()
            } else if let Ok(cwd) = std::env::current_dir() {
                cwd.join(p).display().to_string()
            } else {
                raw.to_string()
            }
        });
    resolved
        .trim_start_matches(r"\\?\")
        .replace('/', "\\")
        .to_ascii_lowercase()
}

fn ensure_different_output_path(rom_path: &str, output_path: &str) -> Result<(), GateError> {
    if normalize_path_for_compare(rom_path) == normalize_path_for_compare(output_path) {
        return Err(GateError::new(
            "output_same_as_input",
            "为防止破坏原始固件，请另存为新文件名，不要直接覆盖原文件",
        ));
    }
    Ok(())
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
pub async fn read_image_data_url(path: String) -> Result<String, GateError> {
    tauri::async_runtime::spawn_blocking(move || {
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
    })
    .await
    .map_err(|e| GateError::with_detail("image_read_failed", "读取图片任务异常", e.to_string()))?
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

#[tauri::command]
pub async fn pick_and_read_text_file(
    window: tauri::WebviewWindow,
    title: String,
) -> Result<Option<String>, GateError> {
    let hwnd = hwnd_of_window(&window);
    let dialog_title = if title.trim().is_empty() {
        "选择配置文件".to_string()
    } else {
        title
    };
    let filter = "JSON 文件 (*.json)\0*.json\0所有文件 (*.*)\0*.*\0\0";
    let picked = tauri::async_runtime::spawn_blocking(move || {
        pick_file_dialog(hwnd, false, None, filter, &dialog_title, Some("json"))
    })
    .await
    .map_err(|e| GateError::with_detail("file_dialog_failed", "打开文件选择框失败", e.to_string()))?
    .map_err(|e| GateError::with_detail("file_dialog_failed", "打开文件选择框失败", e))?;
    let Some(path) = picked else {
        return Ok(None);
    };
    let content = tauri::async_runtime::spawn_blocking(move || std::fs::read_to_string(&path))
        .await
        .map_err(|e| GateError::with_detail("file_read_failed", "读取文件异常", e.to_string()))?
        .map_err(|e| GateError::with_detail("file_read_failed", "读取文件失败", e.to_string()))?;
    Ok(Some(content))
}

#[tauri::command]
pub async fn save_text_file_via_dialog(
    window: tauri::WebviewWindow,
    default_name: String,
    title: String,
    content: String,
    avoid_path: Option<String>,
) -> Result<Option<String>, GateError> {
    let hwnd = hwnd_of_window(&window);
    let dialog_title = if title.trim().is_empty() {
        "保存文件".to_string()
    } else {
        title
    };
    let is_json = default_name.to_ascii_lowercase().ends_with(".json");
    let filter = if is_json {
        "JSON 文件 (*.json)\0*.json\0所有文件 (*.*)\0*.*\0\0"
    } else {
        "文本文件 (*.txt)\0*.txt\0所有文件 (*.*)\0*.*\0\0"
    };
    let def_ext = if is_json { "json" } else { "txt" };
    let picked = tauri::async_runtime::spawn_blocking(move || {
        pick_file_dialog(
            hwnd,
            true,
            Some(&default_name),
            filter,
            &dialog_title,
            Some(def_ext),
        )
    })
    .await
    .map_err(|e| GateError::with_detail("file_dialog_failed", "打开保存框失败", e.to_string()))?
    .map_err(|e| GateError::with_detail("file_dialog_failed", "打开保存框失败", e))?;
    let Some(path) = picked else {
        return Ok(None);
    };
    if let Some(src) = avoid_path.as_deref().filter(|s| !s.trim().is_empty()) {
        ensure_different_output_path(src, &path)?;
    }
    let lower_out = path.to_ascii_lowercase();
    if lower_out.ends_with(".rom")
        || lower_out.ends_with(".bin")
        || lower_out.ends_with(".cap")
        || lower_out.ends_with(".fd")
    {
        return Err(GateError::new(
            "output_forbidden_ext",
            "为防止误覆盖固件镜像，请不要将文本或配置直接保存为 .rom/.bin/.cap/.fd 文件",
        ));
    }
    let out_path = path.clone();
    tauri::async_runtime::spawn_blocking(move || std::fs::write(&path, content))
        .await
        .map_err(|e| GateError::with_detail("file_write_failed", "写入文件异常", e.to_string()))?
        .map_err(|e| GateError::with_detail("file_write_failed", "写入文件失败", e.to_string()))?;
    Ok(Some(out_path))
}

// ---------------------------------------------------------------------------
// BIOS commands (async + spawn_blocking)
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn inspect_bios_rom_detail(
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
    let result = tauri::async_runtime::spawn_blocking(move || inspect_rom_detail_impl(&path))
        .await
        .map_err(|e| {
            GateError::with_detail("bios_inspect_failed", "解析任务异常", e.to_string())
        })?;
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
pub async fn inspect_bios_logo(
    app: tauri::AppHandle,
    path: String,
) -> Result<BiosLogoInfo, GateError> {
    emit_operation_progress(
        &app,
        "bios-logo",
        "开机 Logo 读取",
        1,
        2,
        None,
        "1/2 正在读取固件内开机 Logo 信息…",
    );
    let result = tauri::async_runtime::spawn_blocking(move || inspect_bios_logo_impl(&path))
        .await
        .map_err(|e| {
            GateError::with_detail("logo_inspect_failed", "Logo 读取任务异常", e.to_string())
        })?;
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
pub async fn export_bios_logo(
    app: tauri::AppHandle,
    rom_path: String,
    output_path: String,
) -> Result<BiosModifyResult, GateError> {
    ensure_different_output_path(&rom_path, &output_path)?;
    emit_operation_progress(
        &app,
        "bios-logo",
        "导出开机 Logo",
        1,
        2,
        None,
        "1/2 正在导出并校验开机 Logo 图片…",
    );
    let result = tauri::async_runtime::spawn_blocking(move || {
        export_bios_logo_impl(&rom_path, &output_path)
    })
    .await
    .map_err(|e| {
        GateError::with_detail("logo_export_failed", "导出 Logo 任务异常", e.to_string())
    })?;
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
pub async fn replace_bios_logo(
    app: tauri::AppHandle,
    rom_path: String,
    output_path: String,
    payload_kind: String,
    payload_base64: String,
) -> Result<BiosModifyResult, GateError> {
    ensure_different_output_path(&rom_path, &output_path)?;
    emit_operation_progress(
        &app,
        "bios-logo",
        "写入开机 Logo",
        1,
        2,
        None,
        "1/2 正在写入新 Logo 并另存 BIOS…",
    );
    let result = tauri::async_runtime::spawn_blocking(move || {
        replace_bios_logo_impl(&rom_path, &output_path, &payload_kind, &payload_base64)
    })
    .await
    .map_err(|e| {
        GateError::with_detail("logo_replace_failed", "写入 Logo 任务异常", e.to_string())
    })?;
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
pub async fn inspect_bios_setup(
    app: tauri::AppHandle,
    path: String,
) -> Result<BiosSetupInfo, GateError> {
    emit_operation_progress(
        &app,
        "bios-setup",
        "BIOS 菜单解析",
        1,
        2,
        None,
        "1/2 正在解析 BIOS 菜单与 IFR 表单…",
    );
    let result = tauri::async_runtime::spawn_blocking(move || inspect_bios_setup_impl(&path))
        .await
        .map_err(|e| {
            GateError::with_detail("setup_inspect_failed", "菜单解析任务异常", e.to_string())
        })?;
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
pub async fn apply_bios_setup_edits(
    app: tauri::AppHandle,
    rom_path: String,
    output_path: String,
    edits: Vec<SetupEditRequest>,
) -> Result<BiosModifyResult, GateError> {
    ensure_different_output_path(&rom_path, &output_path)?;
    emit_operation_progress(
        &app,
        "bios-setup",
        "写入 BIOS 菜单预设",
        1,
        2,
        None,
        "1/2 正在写入 BIOS 菜单预设并另存…",
    );
    let result = tauri::async_runtime::spawn_blocking(move || {
        apply_bios_setup_edits_impl(&rom_path, &output_path, edits)
    })
    .await
    .map_err(|e| GateError::with_detail("setup_apply_failed", "写入预设任务异常", e.to_string()))?;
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
