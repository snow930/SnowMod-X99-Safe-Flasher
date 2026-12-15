mod guardrails;
mod manifest;
mod session;

use session::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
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
        ])
        .run(tauri::generate_context!())
        .expect("error while running SnowMod X99 Safety Assistant");
}
