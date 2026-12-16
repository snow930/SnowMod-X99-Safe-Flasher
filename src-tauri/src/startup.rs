//! Windows startup guard: single-instance mutex, elevation check/relaunch, and WebView2 data-dir recovery.

#[cfg(target_os = "windows")]
use std::sync::atomic::{AtomicIsize, Ordering};

#[cfg(target_os = "windows")]
static INSTANCE_MUTEX: AtomicIsize = AtomicIsize::new(0);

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
        fn CloseHandle(h_object: *mut core::ffi::c_void) -> i32;
    }
    let name: Vec<u16> = "Local\\SnowMod-X99-Safe-Flasher-SingleInstance\0"
        .encode_utf16()
        .collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        if h.is_null() {
            return false;
        }
        if GetLastError() == 183 {
            CloseHandle(h);
            return true;
        }
        INSTANCE_MUTEX.store(h as isize, Ordering::SeqCst);
        false
    }
}

#[cfg(not(target_os = "windows"))]
pub fn already_running() -> bool {
    false
}

#[cfg(target_os = "windows")]
pub fn release_single_instance_lock() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CloseHandle(h_object: *mut core::ffi::c_void) -> i32;
    }
    let raw = INSTANCE_MUTEX.swap(0, Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            CloseHandle(raw as *mut core::ffi::c_void);
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub fn release_single_instance_lock() {}

#[cfg(target_os = "windows")]
pub fn is_running_as_admin() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn CloseHandle(h_object: *mut core::ffi::c_void) -> i32;
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenProcessToken(
            process_handle: *mut core::ffi::c_void,
            desired_access: u32,
            token_handle: *mut *mut core::ffi::c_void,
        ) -> i32;
        fn GetTokenInformation(
            token_handle: *mut core::ffi::c_void,
            token_information_class: u32,
            token_information: *mut core::ffi::c_void,
            token_information_length: u32,
            return_length: *mut u32,
        ) -> i32;
    }

    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_ELEVATION_CLASS: u32 = 20;

    unsafe {
        let mut token: *mut core::ffi::c_void = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 || token.is_null() {
            return false;
        }
        let mut elevation: u32 = 0;
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TOKEN_ELEVATION_CLASS,
            (&mut elevation as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elevation != 0
    }
}

#[cfg(not(target_os = "windows"))]
pub fn is_running_as_admin() -> bool {
    false
}

#[cfg(target_os = "windows")]
pub fn relaunch_elevated() -> Result<(), String> {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut core::ffi::c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> *mut core::ffi::c_void;
    }
    use std::os::windows::ffi::OsStrExt;

    let exe = std::env::current_exe().map_err(|e| format!("获取程序路径失败: {}", e))?;
    let exe_w: Vec<u16> = exe.as_os_str().encode_wide().chain(Some(0)).collect();
    let dir_w: Vec<u16> = exe
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let verb_w: Vec<u16> = "runas\0".encode_utf16().collect();

    release_single_instance_lock();
    let res = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb_w.as_ptr(),
            exe_w.as_ptr(),
            std::ptr::null(),
            dir_w.as_ptr(),
            1,
        )
    };
    if (res as isize) > 32 {
        Ok(())
    } else {
        let _ = already_running();
        Err("未能以管理员身份重启（可能取消了 UAC 授权）".to_string())
    }
}

#[cfg(not(target_os = "windows"))]
pub fn relaunch_elevated() -> Result<(), String> {
    Err("仅支持在 Windows 上以管理员身份重启".to_string())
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
