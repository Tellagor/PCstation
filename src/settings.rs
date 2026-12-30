use serde::{Deserialize, Serialize};
use std::{env, fs, io, path::PathBuf};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Settings {
    pub display: Option<String>,
    #[serde(default)]
    pub tv_path: Option<String>,
    pub games: Vec<Game>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub app_covers: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub app_categories: std::collections::BTreeMap<String, Category>,
    #[serde(default = "controller_enabled")]
    pub controller_enabled: bool,
}

const fn controller_enabled() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            display: None,
            tv_path: None,
            games: Vec::new(),
            app_covers: Default::default(),
            app_categories: Default::default(),
            controller_enabled: controller_enabled(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    #[default]
    Game,
    Application,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Game {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_tv: Option<bool>,
    #[serde(default)]
    pub detected_xinput: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xbox360: Option<bool>,
    pub name: String,
    pub executable: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default)]
    pub arguments: Vec<String>,
    #[serde(default)]
    pub category: Category,
}

impl Game {
    pub fn supports_profiles(&self) -> bool {
        matches!(self.category, Category::Game) && !crate::steam::is_client(&self.executable)
    }

    pub fn supports_primary(&self) -> bool {
        self.supports_profiles()
            && !self
                .executable
                .file_name()
                .unwrap_or_default()
                .eq_ignore_ascii_case("vodka-launcher.exe")
    }

    pub fn auto_primary(&self) -> bool {
        crate::ac2::matches(&self.executable)
    }

    pub fn use_primary(&self) -> bool {
        self.supports_primary() && self.primary_tv.unwrap_or_else(|| self.auto_primary())
    }

    pub fn auto_xbox(&self) -> bool {
        self.detected_xinput
            || crate::rdr::is_rdr(&self.executable)
            || crate::ac2::matches(&self.executable)
    }

    pub fn use_xbox(&self) -> bool {
        self.supports_profiles() && self.xbox360.unwrap_or_else(|| self.auto_xbox())
    }
}

// Inspect the executable only on add or explicit re-detection. Never load it as a DLL.
pub fn detect_xinput(path: &std::path::Path) -> bool {
    if crate::steam_game::app_id(path).is_some() {
        return false;
    }
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    let Ok(info) = file.metadata() else {
        return false;
    };
    const LIMIT: u64 = 4 * 1024 * 1024;
    let mut bytes = Vec::with_capacity(info.len().min(2 * LIMIT) as usize);
    for offset in [0, info.len().saturating_sub(LIMIT).max(LIMIT)] {
        if offset != 0 {
            bytes.push(0);
        }
        if file.seek(SeekFrom::Start(offset)).is_err()
            || (&mut file).take(LIMIT).read_to_end(&mut bytes).is_err()
        {
            return false;
        }
        if offset == 0 && !bytes.starts_with(b"MZ") {
            return false;
        }
        if info.len() <= LIMIT {
            break;
        }
    }
    xinput_hint(&mut bytes)
}

fn xinput_hint(bytes: &mut [u8]) -> bool {
    bytes.make_ascii_lowercase();
    let contains = |name: &str| memchr::memmem::find(bytes, name.as_bytes()).is_some();
    !contains("dualsense")
        && !contains("dualshock")
        && [
            "xinput1_1.dll",
            "xinput1_2.dll",
            "xinput1_3.dll",
            "xinput1_4.dll",
            "xinput9_1_0.dll",
            "xinputgetstate",
        ]
        .into_iter()
        .any(contains)
}

#[test]
fn detect_controller_hints() {
    assert!(xinput_hint(&mut b"\x00XINPUT1_3.DLL\x00".to_vec()));
    assert!(!xinput_hint(&mut b"xinputgetstate\x00DualSense".to_vec()));
    assert!(!xinput_hint(&mut b"Other.exe".to_vec()));
}

#[test]
fn compatibility_is_scoped_to_each_game() {
    let mut game: Game =
        serde_json::from_str(r#"{"name":"old","executable":"Another.exe"}"#).unwrap();
    assert!(!game.use_primary() && !game.use_xbox());
    game.detected_xinput = true;
    assert!(!game.use_primary() && game.use_xbox());
    game.primary_tv = Some(true);
    game.xbox360 = Some(false);
    let saved: Game = serde_json::from_slice(&serde_json::to_vec(&game).unwrap()).unwrap();
    assert!(saved.use_primary() && !saved.use_xbox());
    for exe in ["steam.exe", "vodka-launcher.exe"] {
        game.executable = exe.into();
        assert!(!game.use_primary());
    }
    game.executable = "AssassinsCreedIIGame.exe".into();
    game.primary_tv = None;
    assert!(game.use_primary());
    game.primary_tv = Some(false);
    assert!(!game.use_primary());
    game.category = Category::Application;
    game.primary_tv = Some(true);
    game.xbox360 = Some(true);
    assert!(!game.use_primary() && !game.use_xbox());
}

#[test]
fn xbox_profile_defaults_and_overrides() {
    let mut game: Game = serde_json::from_str(r#"{"name":"old","executable":"RDR2.exe"}"#).unwrap();
    assert!(game.use_xbox());
    game.xbox360 = Some(false);
    let saved: Game = serde_json::from_str(&serde_json::to_string(&game).unwrap()).unwrap();
    assert!(!saved.use_xbox());
    game.executable = "AssassinsCreedIIGame.exe".into();
    assert!(!game.use_xbox());
    game.xbox360 = None;
    assert!(game.use_xbox());
    game.executable = "Another.exe".into();
    game.xbox360 = None;
    assert!(!game.use_xbox());
    game.xbox360 = Some(true);
    assert!(game.use_xbox());
    game.category = Category::Application;
    assert!(!game.use_xbox());
}

pub fn directory() -> io::Result<PathBuf> {
    if let Some(path) = env::var_os("PCSTATION_DATA_DIR") {
        return Ok(path.into());
    }
    env::var_os("LOCALAPPDATA")
        .map(|path| PathBuf::from(path).join("PCstation"))
        .ok_or_else(|| io::Error::other("Windows не определила папку LOCALAPPDATA"))
}

pub fn load() -> io::Result<Settings> {
    match fs::read(directory()?.join("settings.json")) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(error),
    }
}

pub fn save(settings: &Settings) -> io::Result<()> {
    let directory = directory()?;
    fs::create_dir_all(&directory)?;
    let temp = directory.join(format!("settings-{}.tmp", std::process::id()));
    fs::write(&temp, serde_json::to_vec_pretty(settings)?)?;
    fs::rename(temp, directory.join("settings.json"))
}
