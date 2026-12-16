mod guardrails;
mod manifest;
mod session;

use session::AppState;
use std::sync::{Arc, Mutex};

#[cfg(target_os = "windows")]
fn show_fatal_error(message: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: *mut core::ffi::c_void, lp_text: *const u16, lp_caption: *const u16, u_type: u32) -> i32;
    }
    let text: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let caption: Vec<u16> = "SnowMod X99 安全助手".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), 0x10); }
}

#[cfg(not(target_os = "windows"))]
fn show_fatal_error(message: &str) {
    eprintln!("{}", message);
}

fn fatal_hint(detail: &str) -> String {
    format!(
        "无法创建应用窗口（WebView2 错误）：\n{}\n\n请尝试：\n1. 重启 Windows 后重试\n2. 设置 → 应用 → 已安装的应用 → Microsoft Edge WebView2 Runtime → 修改 → 修复\n3. 仍不行时，重新安装 WebView2 Runtime",
        detail
    )
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            guardrails::check_runtime_env,
            guardrails::get_snapshot,
            guardrails::reset_session,
            guardrails::probe_hardware,
            guardrails::inspect_rom_file,
            guardrails::bind_artifact,
            guardrails::set_flash_mode,
            guardrails::backup_original_bios,
            guardrails::arm_flash,
            guardrails::execute_guarded_flash,
            guardrails::toggle_win11_mcupdate,
            guardrails::get_manifest,
            guardrails::refresh_manifest,
            guardrails::download_manifest_variant,
        ]);

    // tauri panics inside the event loop when WebView2 cannot create a window.
    // Catch that panic (release profile uses unwind) and show an actionable dialog
    // instead of "window flashes and closes".
    let panic_message: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let panic_message_clone = Arc::clone(&panic_message);
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        *panic_message_clone.lock().unwrap_or_else(|e| e.into_inner()) = format!("{info}");
        eprintln!("{info}");
    }));

    match builder.build(tauri::generate_context!()) {
        Ok(app) => {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                app.run(|_app_handle, _event| {});
            }));
            std::panic::set_hook(previous_hook);
            if result.is_err() {
                let message = panic_message.lock().unwrap_or_else(|e| e.into_inner()).clone();
                show_fatal_error(&fatal_hint(&message));
            }
        }
        Err(e) => {
            std::panic::set_hook(previous_hook);
            show_fatal_error(&fatal_hint(&e.to_string()));
        }
    }
}
