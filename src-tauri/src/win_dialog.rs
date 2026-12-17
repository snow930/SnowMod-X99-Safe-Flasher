//! Shared Win32 native Open/Save file dialog helpers.

#[cfg(target_os = "windows")]
#[repr(C)]
pub(crate) struct OpenFileNameW {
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

pub fn hwnd_of_window(window: &tauri::WebviewWindow) -> isize {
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

#[cfg(target_os = "windows")]
pub fn pick_file_dialog(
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
pub fn pick_file_dialog(
    _hwnd_owner: isize,
    _save: bool,
    _default_name: Option<&str>,
    _filter: &str,
    _title: &str,
    _def_ext: Option<&str>,
) -> Result<Option<String>, String> {
    Err("仅支持在 Windows 上弹出原生文件对话框".to_string())
}

#[cfg(all(test, target_os = "windows", target_pointer_width = "64"))]
mod tests {
    use super::OpenFileNameW;

    #[test]
    fn open_file_name_w_win64_size_matches_sdk() {
        assert_eq!(std::mem::size_of::<OpenFileNameW>(), 152);
    }
}
