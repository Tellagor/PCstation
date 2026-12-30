use crate::{rdr::atomic, settings};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};

pub fn matches(path: &Path) -> bool {
    path.file_name()
        .unwrap_or_default()
        .eq_ignore_ascii_case("AssassinsCreedIIGame.exe")
}
fn config() -> io::Result<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("APPDATA").ok_or_else(|| io::Error::other("APPDATA недоступна"))?,
    )
    .join(r"Ubisoft\Assassin's Creed 2\Assassin2.ini"))
}
fn pending() -> io::Result<PathBuf> {
    Ok(settings::directory()?.join("ac2-display.json"))
}
pub fn tv_exe() -> io::Result<PathBuf> {
    Ok(settings::directory()?
        .join("ac2-tv")
        .join("AssassinsCreedIIGame.exe"))
}
const FIELDS: [&[u8]; 3] = [b"DisplayWidth=", b"DisplayHeight=", b"RefreshRate="];
// Preserve the original encoding, key bindings and all other sections.
fn exchange(data: &mut Vec<u8>, values: [u32; 3]) -> io::Result<[u32; 3]> {
    let mut before = [0; 3];
    let mut graphics = false;
    let mut result = Vec::new();
    for line in data.split_inclusive(|&b| b == b'\n') {
        let text = line.trim_ascii();
        if text.starts_with(b"[") {
            graphics = text == b"[Graphics]";
        }
        if graphics && let Some(i) = FIELDS.iter().position(|key| line.starts_with(key)) {
            let n = FIELDS[i].len();
            let digits = &text[n..];
            before[i] = std::str::from_utf8(digits)
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|v| *v > 0)
                .ok_or_else(|| io::Error::other("Некорректный видеорежим AC II"))?;
            result.extend(&line[..n]);
            result.extend(values[i].to_string().as_bytes());
            result.extend(&line[n + digits.len()..]);
        } else {
            result.extend(line);
        }
    }
    if before.contains(&0) {
        return Err(io::Error::other("В Assassin2.ini нет параметров экрана"));
    }
    *data = result;
    Ok(before)
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum Backup {
    // Older versions saved only three display parameters.
    Display([u32; 3]),
    Session { display: [u32; 3], input: Vec<u8> },
}

fn select_input(data: &mut Vec<u8>, name: &[u8]) -> Option<Vec<u8>> {
    let mut input = false;
    let mut offset = 0;
    for line in data.split_inclusive(|&b| b == b'\n') {
        let text = line.trim_ascii_end();
        if text.starts_with(b"[") {
            input = text == b"[Input]";
        }
        if input && let Some(old) = text.strip_prefix(b"SelectedInput=") {
            if old == name {
                return None;
            }
            let end = offset + text.len();
            return Some(
                data.splice(end - old.len()..end, name.iter().copied())
                    .collect(),
            );
        }
        offset += line.len();
    }
    None
}

#[derive(Clone, Copy, PartialEq)]
pub enum Input {
    Unchanged,
    DualSense,
    Xbox,
}

impl Input {
    pub fn for_game(game: &settings::Game, connected: bool) -> Self {
        if !connected {
            Self::Unchanged
        } else if game.use_xbox() {
            Self::Xbox
        } else {
            Self::DualSense
        }
    }
}

fn xbox_name(data: &[u8]) -> &[u8] {
    data.split(|&b| b == b'\n')
        .filter_map(|line| line.trim_ascii().strip_prefix(b"[")?.strip_suffix(b"]"))
        .find(|name| {
            name.windows(4).any(|s| s.eq_ignore_ascii_case(b"xbox"))
                && name.windows(3).any(|s| s == b"360")
        })
        .unwrap_or(b"Controller (XBOX 360 For Windows)")
}

fn prepare_data(data: &mut Vec<u8>, tv: [u32; 3], input_mode: Input) -> io::Result<Option<Backup>> {
    let display = exchange(data, tv)?;
    // DirectInput profiles are named by AC II. Keep the game's own button bindings.
    if input_mode == Input::Xbox {
        let name = xbox_name(data).to_vec();
        if let Some(input) = select_input(data, &name) {
            return Ok(Some(Backup::Session { display, input }));
        }
    }
    if input_mode == Input::DualSense
        && data
            .split(|&b| b == b'\n')
            .any(|line| line.trim_ascii() == b"[DualSense Wireless Controller]")
        && let Some(input) = select_input(data, b"DualSense Wireless Controller")
    {
        return Ok(Some(Backup::Session { display, input }));
    }
    Ok((display != tv).then_some(Backup::Display(display)))
}

fn restore_data(data: &mut Vec<u8>, backup: Backup) -> io::Result<()> {
    let display = match backup {
        Backup::Display(display) => display,
        Backup::Session { display, input } => {
            select_input(data, &input);
            display
        }
    };
    exchange(data, display)?;
    Ok(())
}

pub fn prepare(exe: &Path, display: &str, input_mode: Input) -> io::Result<()> {
    if !matches(exe) {
        return Ok(());
    }
    if !crate::apps::find(exe).is_null() {
        return Err(io::Error::other("Сначала закрой Assassin’s Creed II на ПК"));
    }
    prepare_parked(display, input_mode)
}

pub fn prepare_parked(display: &str, input_mode: Input) -> io::Result<()> {
    restore()?;
    let path = config()?;
    if !path.try_exists()? {
        return Ok(());
    }
    let mut data = fs::read(&path)?;
    let name: Vec<_> = display.encode_utf16().chain([0]).collect();
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    if unsafe { EnumDisplaySettingsW(name.as_ptr(), ENUM_CURRENT_SETTINGS, &mut mode) } == 0
        || mode.dmDisplayFrequency < 2
    {
        return Err(io::Error::other("Не удалось определить видеорежим ТВ"));
    }
    let tv = [mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency];
    if let Some(old) = prepare_data(&mut data, tv, input_mode)? {
        atomic(&pending()?, &serde_json::to_vec(&old)?)?;
        atomic(&path, &data)?;
    }
    Ok(())
}
pub fn restore() -> io::Result<()> {
    let backup = pending()?;
    if !backup.try_exists()? {
        return Ok(());
    }
    let path = config()?;
    let mut data = fs::read(&path)?;
    restore_data(&mut data, serde_json::from_slice(&fs::read(&backup)?)?)?;
    atomic(&path, &data)?;
    fs::remove_file(backup)
}
#[test]
fn xbox_input_round_trip() {
    let original=b"[Graphics]\nDisplayWidth=2560\nDisplayHeight=1440\nRefreshRate=180\n[Input]\nSelectedInput=KeyboardMouse2\n[DualSense Wireless Controller]\nButton1=0\n";
    let mut data = original.to_vec();
    let backup = prepare_data(&mut data, [1280, 720, 60], Input::Xbox)
        .unwrap()
        .unwrap();
    assert!(
        data.split(|&b| b == 10)
            .any(|l| l == b"SelectedInput=Controller (XBOX 360 For Windows)")
    );
    restore_data(&mut data, backup).unwrap();
    assert_eq!(data, original);
}
#[test]
fn native_input_round_trip() {
    let original=b"[Graphics]\r\nDisplayWidth=1920\r\nDisplayHeight=1080\r\nRefreshRate=60\r\n[Input]\r\nSelectedInput=KeyboardMouse2\r\n[DualSense Wireless Controller]\r\nButton1=0\r\n\xff";
    let mut data = original.to_vec();
    let tv = [1920, 1080, 60];
    assert!(
        prepare_data(&mut data, tv, Input::Unchanged)
            .unwrap()
            .is_none()
    );
    let backup = prepare_data(&mut data, tv, Input::DualSense)
        .unwrap()
        .unwrap();
    assert!(
        data.split(|&b| b == b'\n')
            .any(|l| l == b"SelectedInput=DualSense Wireless Controller\r")
    );
    let json = serde_json::to_vec(&backup).unwrap();
    restore_data(&mut data, serde_json::from_slice(&json).unwrap()).unwrap();
    assert_eq!(data, original);
    restore_data(&mut data, serde_json::from_str("[1920,1080,60]").unwrap()).unwrap();
    assert_eq!(data, original);
}
#[test]
fn round_trip() {
    let original=b"[Graphics]\r\nDisplayWidth=2560\r\nDisplayHeight=1440\r\nRefreshRate=180\r\n[Input]\r\nRefreshRate=45\r\n\xff";
    let mut data = original.to_vec();
    let old = exchange(&mut data, [1920, 1080, 60]).unwrap();
    assert_eq!(old, [2560, 1440, 180]);
    assert_eq!(exchange(&mut data, old).unwrap(), [1920, 1080, 60]);
    assert_eq!(data, original);
}
#[test]
#[ignore = "temporarily switches primary display and launches the original AC II"]
fn live_primary() -> io::Result<()> {
    use std::{thread::sleep, time::Duration};
    let settings = settings::load()?;
    let game = settings
        .games
        .iter()
        .find(|g| matches(&g.executable))
        .unwrap();
    let display = crate::topology::active_source(settings.tv_path.as_deref().unwrap())?.unwrap();
    let mut pad = game
        .use_xbox()
        .then(crate::xbox::Pad::connect)
        .transpose()
        .map_err(io::Error::other)?;
    let mut session = crate::game::RunningGame::spawn(game, display, (0, 0), true)?;
    let mut visible = false;
    for second in 0..45 {
        sleep(Duration::from_secs(1));
        if session.child.try_wait()?.is_some() {
            break;
        }
        if let Some((w, _)) = session.windows().first() {
            let mut r = Default::default();
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(*w, &mut r);
            }
            visible = r.left == 0
                && r.top == 0
                && r.right > 800
                && r.bottom > 500
                && session.primary_tv.as_ref().unwrap().is_primary()?;
            if second == 29
                && visible
                && unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() == *w
                }
                && let Some(pad) = pad.as_mut()
            {
                eprintln!("Sending one START to AC2");
                pad.update(crate::xbox::map([128; 4], [0; 2], 8, 0x20, false))
                    .unwrap();
                sleep(Duration::from_millis(180));
                pad.update(Default::default()).unwrap();
            }
            if visible {
                eprintln!("AC2 on primary TV {}x{}", r.right, r.bottom);
            }
        }
    }
    if let Some((w, _)) = session.windows().first() {
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(*w, 0x10, 0, 0);
        }
    }
    for _ in 0..50 {
        if session.child.try_wait()?.is_some() {
            break;
        }
        sleep(Duration::from_millis(100));
    }
    for line in fs::read(config()?)?.split(|&b| b == 10) {
        if line.starts_with(b"[") || line.starts_with(b"SelectedInput=") {
            eprintln!("{}", String::from_utf8_lossy(line));
        }
    }
    session.primary_tv.as_mut().unwrap().restore()?;
    restore()?;
    assert!(session.child.try_wait()?.is_some(), "AC2 still running");
    assert!(visible);
    Ok(())
}
