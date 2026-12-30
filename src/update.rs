use crate::{Action, Result};
use semver::Version;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const API: &str = "https://api.github.com/repos/Tellagor/PCstation/releases/latest";
const MAX_SIZE: usize = 100 * 1024 * 1024;
const INTERVAL: Duration = Duration::from_secs(6 * 3600);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: usize,
    digest: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Update {
    tag: String,
    size: usize,
    sha: String,
}

fn parse(bytes: &[u8], current: &str) -> Result<Option<Update>> {
    let release: Release = serde_json::from_slice(bytes)?;
    let tag = release.tag_name;
    let version = Version::parse(tag.strip_prefix('v').unwrap_or(&tag))?;
    if release.draft
        || release.prerelease
        || !version.pre.is_empty()
        || !version.cmp_precedence(&Version::parse(current)?).is_gt()
    {
        return Ok(None);
    }
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == "pcstation.exe")
        .ok_or("В релизе отсутствует pcstation.exe")?;
    let sha = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("GitHub не предоставил SHA-256 файла")?
        .to_ascii_lowercase();
    if !(1..=MAX_SIZE).contains(&asset.size) {
        return Err("Недопустимый размер обновления".into());
    }
    Ok(Some(Update {
        tag,
        size: asset.size,
        sha,
    }))
}

fn system32() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var_os("SystemRoot").ok_or("Нет SystemRoot")?).join("System32"))
}

fn fetch(url: &str, limit: usize, timeout: u32) -> Result<Vec<u8>> {
    let output = Command::new(system32()?.join("curl.exe"))
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-q",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--connect-timeout",
            "10",
            "--max-time",
            &timeout.to_string(),
            "--max-filesize",
            &limit.to_string(),
            "--user-agent",
            concat!("PCstation/", env!("CARGO_PKG_VERSION")),
            url,
        ])
        .output()?;
    if !output.status.success() || output.stdout.len() > limit {
        return Err(
            "Не удалось получить данные с GitHub. Проверь подключение и повтори попытку.".into(),
        );
    }
    Ok(output.stdout)
}

impl Update {
    fn verify(&self, bytes: &[u8]) -> Result {
        if bytes.len() != self.size
            || !bytes.starts_with(b"MZ")
            || format!("{:x}", Sha256::digest(bytes)) != self.sha
        {
            return Err("Проверка обновления не пройдена. Текущая версия сохранена.".into());
        }
        Ok(())
    }
    fn download(&self) -> Result<Staged> {
        let url = format!(
            "https://github.com/Tellagor/PCstation/releases/download/{}/pcstation.exe",
            self.tag
        );
        let bytes = fetch(&url, self.size, 180)?;
        self.verify(&bytes)?;
        let path =
            std::env::current_exe()?.with_extension(format!("{}.update", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        let staged = Staged(path);
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        Ok(staged)
    }
}

pub struct Staged(PathBuf);
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub enum Message {
    Checked(std::result::Result<Option<Update>, String>),
    Downloaded(std::result::Result<Staged, String>),
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Check,
    Later,
    Install,
}

pub struct Updater {
    next: Instant,
    available: Option<Update>,
    later: Option<String>,
    busy: bool,
    notice: bool,
    message: String,
}

impl Updater {
    pub fn new() -> Self {
        let failed = std::env::var_os("PCSTATION_ROLLBACK").is_some();
        Self {
            next: Instant::now() + if failed { INTERVAL } else { Duration::ZERO },
            available: None,
            later: None,
            busy: false,
            notice: failed,
            message: if failed {
                "Обновление не запустилось. Восстановлена предыдущая версия.".into()
            } else {
                String::new()
            },
        }
    }
    pub fn state(&self, blocked: bool) -> serde_json::Value {
        let tag = self.available.as_ref().map(|u| &u.tag);
        json!({"notice":self.notice,"current":CURRENT,"tag":tag,"busy":self.busy,"message":self.message,
            "blocked":blocked,"prompt":!blocked && !self.busy && tag.is_some() && self.later.as_ref()!=tag})
    }
    pub fn deadline(&self) -> Option<Instant> {
        (!self.busy).then_some(self.next)
    }
    pub fn tick(&mut self, proxy: &EventLoopProxy<Action>) {
        if Instant::now() >= self.next && !self.busy {
            self.check(proxy);
        }
    }
    fn check(&mut self, proxy: &EventLoopProxy<Action>) {
        self.notice = false;
        self.next = Instant::now() + INTERVAL;
        self.busy = true;
        self.message = "Проверяю GitHub…".into();
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            let result = fetch(API, 2 * 1024 * 1024, 30)
                .and_then(|bytes| parse(&bytes, CURRENT))
                .map_err(|e| e.to_string());
            let _ = proxy.send_event(Action::Update(Message::Checked(result)));
        });
    }
    pub fn request(&mut self, request: Request, blocked: bool, proxy: &EventLoopProxy<Action>) {
        if self.busy {
            return;
        }
        match request {
            Request::Check => {
                self.later = None;
                self.check(proxy);
            }
            Request::Later => self.later = self.available.as_ref().map(|u| u.tag.clone()),
            Request::Install => {
                let Some(update) = self.available.clone() else {
                    return;
                };
                if blocked {
                    return;
                }
                self.busy = true;
                self.notice = true;
                self.message = "Скачиваю и проверяю обновление…".into();
                let proxy = proxy.clone();
                std::thread::spawn(move || {
                    let result = update.download().map_err(|e| e.to_string());
                    let _ = proxy.send_event(Action::Update(Message::Downloaded(result)));
                });
            }
        }
    }
    // Return true only after the independent installer is ready to take over.
    pub fn receive(&mut self, message: Message, blocked: bool, background: bool) -> bool {
        self.busy = false;
        match message {
            Message::Checked(Ok(update)) => {
                self.available = update;
                self.message = if self.available.is_some() {
                    "Доступно обновление".into()
                } else {
                    "Установлена последняя версия".into()
                };
            }
            Message::Checked(Err(error)) => {
                self.message = error;
                self.next = Instant::now() + Duration::from_secs(900);
            }
            Message::Downloaded(result) => {
                let Some(update) = &self.available else {
                    return false;
                };
                let install = result.and_then(|staged| {
                    if blocked {
                        return Err("Установка отложена. Заверши игру и повтори попытку.".into());
                    }
                    start_installer(staged, &update.sha, background).map_err(|e| e.to_string())
                });
                match install {
                    Ok(()) => return true,
                    Err(error) => {
                        self.message = error;
                        self.later = Some(update.tag.clone());
                    }
                }
            }
        }
        false
    }
}

fn installer(exe: &Path, file: &Path, sha: &str, background: bool) -> Result<Command> {
    let mut command = Command::new(system32()?.join(r"WindowsPowerShell\v1.0\powershell.exe"));
    command
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("../scripts/apply-update.ps1"),
        ])
        .env("PCS_TARGET", exe)
        .env("PCS_FILE", file)
        .env("PCS_HASH", sha)
        .env("PCS_PID", std::process::id().to_string())
        .env("PCS_BACKGROUND", if background { "1" } else { "0" });
    Ok(command)
}

fn start_installer(staged: Staged, sha: &str, background: bool) -> Result {
    let mut child = installer(&std::env::current_exe()?, &staged.0, sha, background)?
        .stdout(Stdio::piped())
        .spawn()?;
    let mut response = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut response)?;
    if response.trim() != "ready" {
        return Err("Установщик не запустился".into());
    }
    std::mem::forget(staged);
    Ok(())
}

pub fn signal_ready() {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent},
    };
    let Ok(id) = std::env::var("PCS_READY") else {
        return;
    };
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return;
    }
    let name: Vec<u16> = format!("Local\\PCstation.Update.{id}\0")
        .encode_utf16()
        .collect();
    unsafe {
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        if !event.is_null() {
            SetEvent(event);
            CloseHandle(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release() -> serde_json::Value {
        json!({"tag_name":"v1.10.0","draft":false,"prerelease":false,
          "assets":[{"name":"pcstation.exe","size":4,"digest":format!("sha256:{:x}",Sha256::digest(b"MZok"))}]})
    }
    #[test]
    fn stable_upgrade_only() {
        let mut r = release();
        for current in ["1.10.0", "2.0.0", "1.10.0+build"] {
            assert!(parse(r.to_string().as_bytes(), current).unwrap().is_none());
        }
        for key in ["draft", "prerelease"] {
            r[key] = json!(true);
            assert!(parse(r.to_string().as_bytes(), "1.9.0").unwrap().is_none());
            r[key] = json!(false);
        }
        r["tag_name"] = json!("v2.0.0-beta.1");
        assert!(parse(r.to_string().as_bytes(), "1.9.0").unwrap().is_none());
    }
    #[test]
    fn validates_asset() {
        let mut r = release();
        let update = parse(r.to_string().as_bytes(), "1.9.0").unwrap().unwrap();
        update.verify(b"MZok").unwrap();
        assert!(update.verify(b"MZno").is_err());
        assert!(update.verify(b"MZ").is_err());
        for (field, value) in [
            ("name", json!("setup.exe")),
            ("size", json!(0)),
            ("digest", json!(null)),
            ("digest", json!("sha256:abcd")),
        ] {
            r["assets"][0][field] = value;
            assert!(parse(r.to_string().as_bytes(), "1.9.0").is_err());
            r = release();
        }
    }
    #[test]
    fn prompt_waits_for_home_and_respects_later() {
        let mut updater = Updater::new();
        updater.receive(
            Message::Checked(Ok(parse(release().to_string().as_bytes(), "1.9.0").unwrap())),
            true,
            true,
        );
        assert_eq!(updater.state(true)["prompt"], false);
        assert_eq!(updater.state(false)["prompt"], true);
        updater.later = Some("v1.10.0".into());
        assert_eq!(updater.state(false)["prompt"], false);
    }
    #[test]
    #[ignore = "Downloads the public binary without launching it"]
    fn public_release() -> Result {
        let info = fetch(API, 2 * 1024 * 1024, 30)?;
        let update = parse(&info, "0.0.0")?.unwrap();
        let staged = update.download()?;
        update.verify(&fs::read(&staged.0)?)
    }
    #[test]
    #[ignore = "Runs the installer on isolated Windows test executables"]
    fn installer_roundtrip() -> Result {
        let dir = std::env::temp_dir().join(format!(
            "PCstation test {}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&dir)?;

        let file = dir.join("pcstation.update");
        let fixture = dir.join("probe.rs");
        let probe = dir.join("probe.exe");
        let settings = dir.join("settings.json");
        fs::write(&settings, b"unchanged")?;
        fs::write(
            &fixture,
            r#"
        #[link(name="kernel32")]
        extern "system" { fn OpenEventW(a:u32,b:i32,c:*const u16)->usize; fn SetEvent(h:usize)->i32; }
        fn main(){
            assert_eq!(std::env::args().nth(1).unwrap(),"--background");
            let id=std::env::var("PCS_READY").unwrap();
            let name:Vec<u16>=format!("Local\\PCstation.Update.{}\0",id).encode_utf16().collect();
            unsafe {assert_ne!(SetEvent(OpenEventW(2,0,name.as_ptr())),0);}
        }"#,
        )?;
        assert!(
            Command::new("rustc")
                .arg(&fixture)
                .arg("-o")
                .arg(&probe)
                .status()?
                .success()
        );
        let old = fs::read(system32()?.join("hostname.exe"))?;
        let new = fs::read(probe)?;
        for case in ["success", "crash", "corrupt"] {
            let exe = dir.join(format!("{case}.exe"));
            fs::write(&exe, &old)?;
            let bytes = if case == "crash" {
                fs::read(system32()?.join("whoami.exe"))?
            } else {
                new.clone()
            };
            fs::write(&file, &bytes)?;
            let hash = if case == "corrupt" {
                String::new()
            } else {
                format!("{:x}", Sha256::digest(&bytes))
            };
            let output = installer(&exe, &file, &hash, true)?
                .env("PCS_PID", "2147483646")
                .output()?;
            assert_eq!(
                output.status.success(),
                case == "success",
                "{case} {}",
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(output.stdout.starts_with(b"ready"));
            assert!(fs::read(&exe)? == if case == "success" { &new } else { &old }.as_slice());
            assert_eq!(fs::read(&settings)?, b"unchanged");
            assert!(!file.exists());
        }
        for _ in 0..50 {
            match fs::remove_dir_all(&dir) {
                Ok(()) => return Ok(()),
                Err(e) if matches!(e.raw_os_error(), Some(32 | 5)) => {
                    std::thread::sleep(Duration::from_millis(100))
                }
                Err(e) => return Err(e.into()),
            }
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
