use base64::prelude::*;
use std::{os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*};

// Decode the executable's icon as a resource, without launching the executable.
pub fn icon(path: &Path) -> Option<String> {
    const N: i32 = 192;
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let mut icon = null_mut();
        if PrivateExtractIconsW(path.as_ptr(), 0, N, N, &mut icon, null_mut(), 1, 0) != 1
            || icon.is_null()
        {
            return None;
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = 40;
        info.bmiHeader.biWidth = N;
        info.bmiHeader.biHeight = -N;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let dc = CreateCompatibleDC(null_mut());
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut result = None;
        if !dc.is_null() && !bitmap.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bitmap);
            let len = (N * N * 4) as usize;
            std::slice::from_raw_parts_mut(bits.cast::<u32>(), len / 4).fill(0x00172336);
            if DrawIconEx(dc, 0, 0, icon, N, N, 0, null_mut(), DI_NORMAL) != 0 {
                GdiFlush();
                let mut bmp = vec![0u8; 54];
                bmp[..2].copy_from_slice(b"BM");
                for (offset, num) in [
                    (2, len as i32 + 54),
                    (10, 54),
                    (14, 40),
                    (18, N),
                    (22, -N),
                    (26, 1 + (32 << 16)),
                ] {
                    bmp[offset..offset + 4].copy_from_slice(&num.to_le_bytes());
                }
                bmp.extend_from_slice(std::slice::from_raw_parts(bits.cast::<u8>(), len));
                result = Some(format!(
                    "data:image/bmp;base64,{}",
                    BASE64_STANDARD.encode(bmp)
                ));
            }
            SelectObject(dc, old);
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
        DestroyIcon(icon);
        result
    }
}
