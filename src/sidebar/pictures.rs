use base64::prelude::*;
use serde_json::{Value, json};
use std::{
    fs,
    os::windows::{ffi::OsStringExt, fs::MetadataExt},
    path::{Path, PathBuf},
};
use windows_sys::{
    Win32::{
        Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives},
        System::Com::CoTaskMemFree,
        UI::Shell::*,
    },
    core::GUID,
};

const LIMIT: u64 = 16 * 1024 * 1024;

fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut ptr = std::ptr::null_mut();
    unsafe {
        if SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut ptr) < 0 {
            return None;
        }
        let mut len = 0;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        let path = std::ffi::OsString::from_wide(std::slice::from_raw_parts(ptr, len));
        CoTaskMemFree(ptr.cast());
        Some(path.into())
    }
}

fn roots() -> Vec<(String, PathBuf)> {
    let mut entries: Vec<_> = [
        ("Изображения", FOLDERID_Pictures),
        ("Загрузки", FOLDERID_Downloads),
        ("Рабочий стол", FOLDERID_Desktop),
        ("Документы", FOLDERID_Documents),
    ]
    .into_iter()
    .filter_map(|(name, id)| known_folder(&id).map(|p| (name.to_string(), p)))
    .collect();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i) as char;
        let path = format!("{letter}:\\");
        let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
        if matches!(unsafe { GetDriveTypeW(wide.as_ptr()) }, 2 | 3) {
            entries.push((format!("Диск {letter}:"), path.into()));
        }
    }
    entries
}

// Resolve only names returned by Windows. Never append a path from WebView IPC.
fn child(parent: &Path, name: &str) -> Option<(PathBuf, fs::Metadata)> {
    let entry = fs::read_dir(parent)
        .ok()?
        .flatten()
        .find(|e| e.file_name() == name)?;
    let meta = entry.metadata().ok()?;
    visible(&meta).then(|| (entry.path(), meta))
}
fn visible(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & (0x400 | 0x02 | 0x04) == 0
}
fn directory(path: &[String]) -> Option<PathBuf> {
    let (root, parts) = path.split_first()?;
    let mut dir = roots().into_iter().find(|(name, _)| name == root)?.1;
    for part in parts {
        let (next, meta) = child(&dir, part)?;
        if !meta.is_dir() {
            return None;
        }
        dir = next;
    }
    Some(dir)
}
fn format(name: &str) -> Option<&'static str> {
    match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => Some("jpeg"),
        "png" => Some("png"),
        "webp" => Some("webp"),
        "bmp" => Some("bmp"),
        "gif" => Some("gif"),
        "avif" => Some("avif"),
        _ => None,
    }
}
pub fn list(path: &[String], id: u32) -> Value {
    let mut folders = Vec::new();
    let mut files = Vec::new();
    if path.is_empty() {
        folders.extend(roots().into_iter().map(|(name, _)| name));
    } else {
        let Some(entries) = directory(path).and_then(|p| fs::read_dir(p).ok()) else {
            return json!({"kind":"pictures","id":id,"error":true,"folders":[],"files":[]});
        };
        for entry in entries.flatten() {
            let (Ok(name), Ok(meta)) = (entry.file_name().into_string(), entry.metadata()) else {
                continue;
            };
            if !visible(&meta) {
                continue;
            }
            if meta.is_dir() {
                folders.push(name);
            } else if meta.is_file() && format(&name).is_some() && meta.len() <= LIMIT {
                files.push(name);
            }
        }
        folders.sort_by_cached_key(|s| s.to_lowercase());
        files.sort_by_cached_key(|s| s.to_lowercase());
    }
    json!({"kind":"pictures","id":id,"folders":folders,"files":files})
}
pub fn image(path: &[String], name: &str) -> Option<String> {
    let mime = format(name)?;
    let (file, meta) = child(&directory(path)?, name)?;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let data = fs::read(file).ok()?;
    Some(format!(
        "data:image/{mime};base64,{}",
        BASE64_STANDARD.encode(data)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_filters_paths_and_types() {
        assert_eq!(format("cover.JPEG"), Some("jpeg"));
        assert_eq!(format("cover.png.exe"), None);
        assert!(directory(&["..".into()]).is_none());
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(child(root, "src").unwrap().1.is_dir());
        for name in ["..", r"src\main.rs", "src/main.rs", r"C:\Windows"] {
            assert!(child(root, name).is_none());
        }
    }
}
