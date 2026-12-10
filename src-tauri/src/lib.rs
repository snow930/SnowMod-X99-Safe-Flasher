mod guardrails;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            guardrails::check_runtime_env,
            guardrails::probe_hardware,
            guardrails::inspect_rom_file,
            guardrails::backup_original_bios,
            guardrails::execute_guarded_flash,
            guardrails::toggle_win11_mcupdate,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SnowMod X99 Safety Assistant");
}
