//! Windows startup guard: single-instance mutex and WebView2 data-dir recovery.

#[cfg(target_os = "windows")]
pub fn already_running() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *const core::ffi::c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> *mut core::ffi::c_void;
        fn GetLastError() -> u32;
    }
    let name: Vec<u16> = "Local\\SnowMod-X99-Safe-Flasher-SingleInstance\0"
        .encode_utf16()
        .collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        if h.is_null() {
            return false;
        }
        // 183 = ERROR_ALREADY_EXISTS. Keep the handle alive for the process lifetime.
        GetLastError() == 183
    }
}

#[cfg(not(target_os = "windows"))]
pub fn already_running() -> bool {
    false
}

/// Tauri's default WebView2 user data directory on Windows (app_local_data_dir).
pub fn webview_data_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|p| std::path::PathBuf::from(p).join("com.snowmod.x99helper"))
}

/// Rename a (possibly corrupted) WebView2 data directory out of the way.
/// Returns the backup path when a rename happened. This is the known fix for
/// WebView2 0x800700AA / stale EBWebView state: delete or rename the folder.
pub fn quarantine_webview_data_dir() -> Option<std::path::PathBuf> {
    let dir = webview_data_dir()?;
    if !dir.exists() {
        return None;
    }
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let backup = dir.with_file_name(format!("com.snowmod.x99helper.broken-{}", stamp));
    std::fs::rename(&dir, &backup).ok()?;
    Some(backup)
}

pub fn write_startup_log(line: &str) {
    let Some(appdata) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let dir = std::path::PathBuf::from(appdata).join("SnowMod");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("startup.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = writeln!(
            f,
            "{} {}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            line
        );
    }
}
