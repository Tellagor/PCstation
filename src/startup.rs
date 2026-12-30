use std::{io, os::windows::ffi::OsStrExt, ptr};
use windows_sys::{
    Win32::{
        Foundation::ERROR_FILE_NOT_FOUND,
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
            RegSetKeyValueW,
        },
    },
    core::w,
};

const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: *const u16 = w!("PCstation");

fn command() -> io::Result<Vec<u16>> {
    let exe = std::env::current_exe()?;
    let command: Vec<u16> = [b'"' as u16]
        .into_iter()
        .chain(exe.as_os_str().encode_wide())
        .chain("\" --background".encode_utf16())
        .chain([0])
        .collect();
    if command.len() > 261 {
        return Err(io::Error::other(
            "Путь к PCstation слишком длинный для автозапуска Windows",
        ));
    }
    Ok(command)
}

pub fn enabled() -> io::Result<bool> {
    let expected = command()?;
    let mut buffer = [0u16; 261];
    let mut size = size_of_val(&buffer) as u32;
    // The UTF-16 buffer can hold a Windows Run command and its terminator.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            RRF_RT_REG_SZ,
            ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    match code {
        0 => Ok(buffer.get(..size as usize / 2) == Some(expected.as_slice())),
        ERROR_FILE_NOT_FOUND => Ok(false),
        code => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

pub fn set(enabled: bool) -> io::Result<()> {
    let code = if enabled {
        let command = command()?;
        // The byte count includes the UTF-16 terminator required by REG_SZ.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN,
                NAME,
                REG_SZ,
                command.as_ptr().cast(),
                size_of_val(command.as_slice()) as u32,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) }
    };
    if code == 0 || (!enabled && code == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}
