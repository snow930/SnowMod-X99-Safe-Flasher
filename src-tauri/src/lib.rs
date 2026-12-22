mod bios_commands;
mod bios_inspect;
mod bios_logo;
mod bios_setup;
mod github_mirror;
mod gpu_preset;
mod guardrails;
mod manifest;
mod microcode;
mod session;
mod startup;
mod system_guard;
mod uefi_fs;
mod win_dialog;

use session::AppState;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager};

#[cfg(target_os = "windows")]
fn show_fatal_error(message: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            hwnd: *mut core::ffi::c_void,
            lp_text: *const u16,
            lp_caption: *const u16,
            u_type: u32,
        ) -> i32;
    }
    let text: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let caption: Vec<u16> = "SnowMod 助手"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), 0x10);
    }
}

#[cfg(not(target_os = "windows"))]
fn show_fatal_error(message: &str) {
    eprintln!("{}", message);
}

fn fatal_hint(detail: &str) -> String {
    format!(
        "无法创建应用窗口（WebView2 错误）：\n{}\n\n已尝试自动重置 WebView2 用户数据目录。请再试：\n1. 关闭所有 SnowMod 助手窗口后重开（已加单实例锁，不会同时开两个）\n2. 重启 Windows 后重试\n3. 设置 → 应用 → 已安装的应用 → Microsoft Edge WebView2 Runtime → 修改 → 修复\n4. 仍不行时，重新安装 WebView2 Runtime",
        detail
    )
}

fn build_app() -> tauri::Builder<tauri::Wry> {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            guardrails::check_runtime_env,
            guardrails::relaunch_as_admin,
            guardrails::get_system_guard_status,
            guardrails::disable_vbs_temporarily,
            guardrails::restore_vbs_from_snapshot,
            guardrails::cleanup_pmxdrv_service,
            guardrails::reboot_windows_now,
            guardrails::get_snapshot,
            guardrails::reset_session,
            guardrails::probe_hardware,
            guardrails::inspect_rom_file,
            guardrails::pick_firmware_file,
            guardrails::bind_artifact,
            guardrails::set_flash_mode,
            guardrails::set_fid_override,
            guardrails::backup_original_bios,
            guardrails::arm_flash,
            guardrails::execute_guarded_flash,
            guardrails::get_microcode_status,
            guardrails::set_microcode_bypass,
            guardrails::sample_all_core_turbo,
            guardrails::toggle_win11_mcupdate,
            guardrails::get_manifest,
            guardrails::refresh_manifest,
            guardrails::download_manifest_variant,
            guardrails::open_download_directory,
            guardrails::open_backup_directory,
            guardrails::export_diagnostic_report,
            guardrails::check_latest_release,
            guardrails::open_external_url,
            github_mirror::get_github_mirrors,
            github_mirror::probe_github_mirrors,
            bios_commands::pick_image_file,
            bios_commands::read_image_data_url,
            bios_commands::pick_save_rom_file,
            bios_commands::pick_save_image_file,
            bios_commands::pick_and_read_text_file,
            bios_commands::save_text_file_via_dialog,
            bios_commands::inspect_bios_rom_detail,
            bios_commands::inspect_bios_logo,
            bios_commands::export_bios_logo,
            bios_commands::replace_bios_logo,
            bios_commands::inspect_bios_setup,
            bios_commands::apply_bios_setup_edits,
        ])
}

/// Build and run once. Returns Err with the panic text / tauri error text.
fn run_once(panic_slot: &Arc<Mutex<String>>) -> Result<(), String> {
    match build_app().build(tauri::generate_context!()) {
        Ok(app) => {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                app.run(|app_handle, event| {
                    if let tauri::RunEvent::WindowEvent {
                        event: tauri::WindowEvent::CloseRequested { api, .. },
                        ..
                    } = event
                    {
                        let state = app_handle.state::<AppState>();
                        if state.is_flashing.load(Ordering::SeqCst) {
                            api.prevent_close();
                            let _ = app_handle.emit(
                                "flash-close-blocked",
                                "正在写入 SPI Flash，严禁关闭窗口或断电！请等待写入与回读校验完成。",
                            );
                        }
                    }
                });
            }));
            if result.is_err() {
                let msg = panic_slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
                Err(if msg.is_empty() {
                    "WebView2 初始化失败".to_string()
                } else {
                    msg
                })
            } else {
                Ok(())
            }
        }
        Err(e) => Err(e.to_string()),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // 单实例锁：两个 SnowMod 实例同时启动会各自抢同一个 WebView2 user data folder，
    // 第二个会直接得到 0x800700AA (ERROR_BUSY)。在这里提前拦下并提示。
    if startup::already_running() {
        show_fatal_error("SnowMod 助手已经在运行。\n请切换到已打开的窗口；若看不到窗口，请在任务管理器结束 snowmod-x99-helper 后重试。");
        return;
    }

    // tauri panics inside the event loop when WebView2 cannot create a window.
    // Catch that panic (release profile uses unwind) and show an actionable dialog
    // instead of "window flashes and closes".
    let panic_message: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let panic_message_clone = Arc::clone(&panic_message);
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        *panic_message_clone
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = format!("{info}");
        eprintln!("{info}");
    }));

    let first = run_once(&panic_message);
    if first.is_ok() {
        std::panic::set_hook(previous_hook);
        return;
    }
    let first_err = first.err().unwrap_or_default();
    startup::write_startup_log(&format!("attempt 1 failed: {}", first_err));

    // WebView2 0x800700AA 的已知修复：删掉/改名损坏的 user data folder 后重试。
    // 常见于旧版本 EBWebView 缓存与升级后的 WebView2 Runtime 不兼容。
    let mut last_err = first_err.clone();
    if let Some(backup) = startup::quarantine_webview_data_dir() {
        startup::write_startup_log(&format!(
            "quarantined WebView2 data dir -> {}",
            backup.display()
        ));
        panic_message
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        match run_once(&panic_message) {
            Ok(()) => {
                std::panic::set_hook(previous_hook);
                return;
            }
            Err(e) => {
                last_err = format!(
                    "{}\n\n已把旧的 WebView2 数据目录备份到：{}",
                    e,
                    backup.display()
                );
            }
        }
    }

    std::panic::set_hook(previous_hook);
    show_fatal_error(&fatal_hint(&last_err));
}
