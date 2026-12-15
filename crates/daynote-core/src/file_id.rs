use std::path::Path;

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    type Handle = *mut c_void;
    type Bool = i32;
    type Dword = u32;

    const FILE_READ_ATTRIBUTES: Dword = 0x0080;
    const FILE_SHARE_READ: Dword = 0x0000_0001;
    const FILE_SHARE_WRITE: Dword = 0x0000_0002;
    const FILE_SHARE_DELETE: Dword = 0x0000_0004;
    const OPEN_EXISTING: Dword = 3;
    const FILE_FLAG_BACKUP_SEMANTICS: Dword = 0x0200_0000;
    const FILE_ID_INFO_CLASS: i32 = 18;

    #[repr(C)]
    #[allow(non_snake_case)]
    struct ByHandleFileInformation {
        dwFileAttributes: Dword,
        ftCreationTimeLow: Dword,
        ftCreationTimeHigh: Dword,
        ftLastAccessTimeLow: Dword,
        ftLastAccessTimeHigh: Dword,
        ftLastWriteTimeLow: Dword,
        ftLastWriteTimeHigh: Dword,
        dwVolumeSerialNumber: Dword,
        nFileSizeHigh: Dword,
        nFileSizeLow: Dword,
        nNumberOfLinks: Dword,
        nFileIndexHigh: Dword,
        nFileIndexLow: Dword,
    }

    #[repr(C)]
    struct FileIdInfo {
        volume_serial_number: u64,
        file_id: [u8; 16],
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: Dword,
            dw_share_mode: Dword,
            lp_security_attributes: *mut c_void,
            dw_creation_disposition: Dword,
            dw_flags_and_attributes: Dword,
            h_template_file: Handle,
        ) -> Handle;
        fn GetFileInformationByHandleEx(
            h_file: Handle,
            file_information_class: i32,
            lp_file_information: *mut c_void,
            dw_buffer_size: Dword,
        ) -> Bool;
        fn GetFileInformationByHandle(
            h_file: Handle,
            lp_file_information: *mut ByHandleFileInformation,
        ) -> Bool;
        fn CloseHandle(h_object: Handle) -> Bool;
    }

    pub(super) fn read(path: &Path) -> Option<String> {
        use std::ptr;

        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let handle = CreateFileW(
                wide.as_ptr(),
                FILE_READ_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                ptr::null_mut(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                ptr::null_mut(),
            );
            if handle.is_null() || handle == (-1isize as Handle) {
                return None;
            }

            let mut info = FileIdInfo {
                volume_serial_number: 0,
                file_id: [0u8; 16],
            };
            let ok = GetFileInformationByHandleEx(
                handle,
                FILE_ID_INFO_CLASS,
                (&mut info as *mut FileIdInfo).cast::<c_void>(),
                std::mem::size_of::<FileIdInfo>() as Dword,
            );

            let result = if ok != 0 && info.file_id.iter().any(|&byte| byte != 0) {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                let mut id_hex = String::with_capacity(32);
                for byte in info.file_id {
                    id_hex.push(HEX[(byte >> 4) as usize] as char);
                    id_hex.push(HEX[(byte & 0x0f) as usize] as char);
                }
                Some(format!("win:{:x}:{id_hex}", info.volume_serial_number))
            } else {
                let mut basic: ByHandleFileInformation = std::mem::zeroed();
                if GetFileInformationByHandle(handle, &mut basic) != 0 {
                    let file_index = ((basic.nFileIndexHigh as u64) << 32)
                        | basic.nFileIndexLow as u64;
                    Some(format!(
                        "win:{:x}:{file_index:x}",
                        basic.dwVolumeSerialNumber
                    ))
                } else {
                    None
                }
            };

            CloseHandle(handle);
            result
        }
    }
}

#[cfg(unix)]
mod platform {
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    pub(super) fn read(path: &Path) -> Option<String> {
        let metadata = std::fs::metadata(path).ok()?;
        Some(format!("unix:{}:{}", metadata.dev(), metadata.ino()))
    }
}

#[cfg(not(any(windows, unix)))]
mod platform {
    use std::path::Path;

    pub(super) fn read(_path: &Path) -> Option<String> {
        None
    }
}

/// Returns a stable, cross-platform serialized OS file identity string, e.g.
/// `win:<volume>:<id_hex>` or `unix:<dev>:<ino>`.
pub fn read_file_id(path: &Path) -> Option<String> {
    platform::read(path)
}
