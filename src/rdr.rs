use crate::settings;
use std::{
    ffi::OsString,
    fs, io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::null_mut,
};
use windows_sys::Win32::UI::Shell::{CSIDL_PERSONAL, SHGetFolderPathW};

// RDR2 persists the monitor and window size even after an external window move.
// Keep only the display fields, so graphics and gameplay edits survive a TV session.
const FIELDS: [&str; 9] = [
    "outputIndex",
    "resolutionIndexWindowed",
    "screenWidthWindowed",
    "screenHeightWindowed",
    "adapterIndex",
    "resolutionIndex",
    "screenWidth",
    "screenHeight",
    "windowed",
];
type Values = [Option<u32>; FIELDS.len()];
fn config() -> io::Result<PathBuf> {
    let mut path = [0u16; 260];
    if unsafe {
        SHGetFolderPathW(
            null_mut(),
            CSIDL_PERSONAL as i32,
            null_mut(),
            0,
            path.as_mut_ptr(),
        )
    } < 0
    {
        return Err(io::Error::other("Не найдена папка документов Windows."));
    }
    let n = path.iter().position(|v| *v == 0).unwrap_or(path.len());
    Ok(PathBuf::from(OsString::from_wide(&path[..n]))
        .join(r"Rockstar Games\Red Dead Redemption 2\Settings\system.xml"))
}
fn pending() -> io::Result<PathBuf> {
    Ok(settings::directory()?.join("rdr-display.json"))
}
fn range(xml: &str, field: &str) -> Option<std::ops::Range<usize>> {
    let start = format!("<{field} value=\"");
    let i = xml.find(&start)? + start.len();
    let j = i + xml[i..].find('"')?;
    xml[i..j].parse::<u32>().ok()?;
    Some(i..j)
}
fn read(xml: &str) -> Values {
    FIELDS.map(|field| range(xml, field).and_then(|r| xml[r].parse().ok()))
}
fn merge(mut xml: String, values: Values) -> String {
    for (field, val) in FIELDS.into_iter().zip(values) {
        if let (Some(n), Some(r)) = (val, range(&xml, field)) {
            xml.replace_range(r, &n.to_string());
        }
    }
    xml
}
pub(crate) fn atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension(format!("pcstation-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, path)
}
pub fn is_rdr(exe: &Path) -> bool {
    let name = exe.file_name().unwrap_or_default();
    name.eq_ignore_ascii_case("RDR2.exe")
        || (name.eq_ignore_ascii_case("Launcher.exe") && exe.with_file_name("RDR2.exe").is_file())
}
pub fn capture(exe: &Path) -> io::Result<()> {
    if !is_rdr(exe) {
        return Ok(());
    }
    if !crate::apps::find(&exe.with_file_name("RDR2.exe")).is_null() {
        return Err(io::Error::other(
            "RDR2 уже открыта. Сначала закрой игру на ПК.",
        ));
    }
    let path = config()?;
    if !path.try_exists()? {
        return Ok(());
    }
    restore()?;
    let xml = fs::read_to_string(path)?;
    let saved = read(&xml);
    if saved[0].is_some() {
        atomic(&pending()?, &serde_json::to_vec(&saved)?)?;
    }
    Ok(())
}
pub fn restore() -> io::Result<()> {
    let file = pending()?;
    if !file.try_exists()? {
        return Ok(());
    }
    let values: Values = serde_json::from_slice(&fs::read(&file)?)?;
    let path = config()?;
    let xml = fs::read_to_string(&path)?;
    let restored = merge(xml.clone(), values);
    if restored != xml {
        atomic(&path, restored.as_bytes())?;
    }
    fs::remove_file(file)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_unrelated_edits() {
        let old = read(
            r#"<outputIndex value="0"/><screenWidthWindowed value="2560"/><quality value="3"/>"#,
        );
        let tv =
            r#"<outputIndex value="1"/><screenWidthWindowed value="1920"/><quality value="7"/>"#;
        assert_eq!(
            merge(tv.to_owned(), old),
            r#"<outputIndex value="0"/><screenWidthWindowed value="2560"/><quality value="7"/>"#
        );
    }
}
