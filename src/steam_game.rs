use base64::prelude::*;
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Seek, SeekFrom},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant, SystemTime},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{Registry::*, Threading::*},
    },
    core::w,
};

pub fn app_id(path: &Path) -> Option<u32> {
    let url = path.to_str()?.trim_end_matches('/').to_ascii_lowercase();
    let value = url
        .strip_prefix("steam://rungameid/")
        .or_else(|| url.strip_prefix("steam://run/"))?;
    if !value.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    value.parse().ok().filter(|v| *v != 0)
}

fn client() -> io::Result<PathBuf> {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Valve\\Steam"),
            w!("SteamExe"),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if code == 0 {
        let path = PathBuf::from(
            String::from_utf16_lossy(&buffer[..(size as usize / 2).saturating_sub(1)])
                .replace('/', "\\"),
        );
        if path.is_absolute() && crate::steam::is_client(&path) && path.is_file() {
            return Ok(path);
        }
    }
    let path = PathBuf::from(r"C:\Program Files (x86)\Steam\steam.exe");
    if path.is_file() {
        Ok(path)
    } else {
        Err(io::Error::other(
            "Не найден Steam. Запусти клиент и повтори попытку.",
        ))
    }
}

fn values<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = &'a str> {
    text.lines().filter_map(move |line| {
        let mut fields = line.trim().split('"');
        (fields.next()?.is_empty()
            && fields.next()?.eq_ignore_ascii_case(key)
            && fields.next()?.trim().is_empty())
        .then(|| fields.next())
        .flatten()
    })
}

pub fn title(id: u32) -> Option<String> {
    let exe = client().ok()?;
    let root = exe.parent()?;
    let libraries =
        fs::read_to_string(root.join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    std::iter::once(root.to_owned())
        .chain(values(&libraries, "path").map(|v| PathBuf::from(v.replace("\\\\", "\\"))))
        .filter(|p| p.is_absolute())
        .find_map(|dir| {
            let manifest =
                fs::read_to_string(dir.join(format!(r"steamapps\appmanifest_{id}.acf"))).ok()?;
            if values(&manifest, "appid").next()?.parse::<u32>().ok()? != id {
                return None;
            }
            values(&manifest, "name").next().map(str::to_owned)
        })
}

pub fn cover(id: u32) -> Option<String> {
    let exe = client().ok()?;
    let cache = exe.parent()?.join(r"appcache\librarycache");
    let dir = cache.join(id.to_string());
    let mut candidates = vec![
        dir.join("library_capsule.jpg"),
        cache.join(format!("{id}_library_600x900.jpg")),
    ];
    if let Ok(files) = fs::read_dir(dir) {
        candidates.extend(
            files
                .flatten()
                .map(|f| f.path().join("library_capsule.jpg")),
        );
    }
    candidates.into_iter().find_map(|p| {
        if fs::metadata(&p).ok()?.len() > 4 * 1024 * 1024 {
            return None;
        }
        let bytes = fs::read(p).ok()?;
        bytes
            .starts_with(&[0xff, 0xd8])
            .then(|| format!("data:image/jpeg;base64,{}", BASE64_STANDARD.encode(bytes)))
    })
}

// Steam launches games from its existing client, outside our Windows job.
// Only consume new events for the requested AppID and retain real process handles.
fn added_pid(line: &str, id: u32) -> Option<u32> {
    let (_, msg) = line.split_once("] ")?;
    let mut words = msg.strip_prefix("AppID ")?.split_ascii_whitespace();
    if words.next()?.parse::<u32>().ok()? != id
        || words.next()? != "adding"
        || words.next()? != "PID"
    {
        return None;
    }
    let pid = words.next()?.parse().ok()?;
    (words.take(4).eq(["as", "a", "tracked", "process"])).then_some(pid)
}

struct Tracked {
    handle: OwnedHandle,
    path: PathBuf,
}
impl Tracked {
    fn open(pid: u32, since: u64) -> Option<Self> {
        unsafe {
            let raw = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            );
            if raw.is_null() {
                return None;
            }
            let handle = OwnedHandle::from_raw_handle(raw);
            let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
            if GetProcessTimes(raw, &mut start, &mut end, &mut kernel, &mut user) == 0
                || ((start.dwHighDateTime as u64) << 32 | start.dwLowDateTime as u64) < since
            {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut n = buf.len() as u32;
            if QueryFullProcessImageNameW(raw, 0, buf.as_mut_ptr(), &mut n) == 0 {
                return None;
            }
            let path = PathBuf::from(String::from_utf16_lossy(&buf[..n as usize]));
            let file = path.file_name()?;
            if crate::game::desktop_process(&path)
                || [
                    "steam.exe",
                    "steamwebhelper.exe",
                    "gameoverlayui.exe",
                    "crashpad_handler.exe",
                    "pcstation.exe",
                    "steamservice.exe",
                ]
                .iter()
                .any(|name| file.eq_ignore_ascii_case(name))
            {
                return None;
            }
            Some(Self { handle, path })
        }
    }
    fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) == WAIT_TIMEOUT }
    }
}

pub struct Session {
    id: u32,
    log: PathBuf,
    offset: u64,
    since: u64,
    deadline: Instant,
    processes: HashMap<u32, Tracked>,
    empty_since: Option<Instant>,
    seen: bool,
}
impl Session {
    pub fn start(id: u32) -> io::Result<Self> {
        let key: Vec<u16> = format!(r"Software\Valve\Steam\Apps\{id}")
            .encode_utf16()
            .chain([0])
            .collect();
        let mut active = 0u32;
        let mut size = 4;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                w!("Running"),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut active as *mut u32).cast(),
                &mut size,
            )
        };
        if status == 0 && active != 0 {
            return Err(io::Error::other(
                "Игра уже запущена в Steam. Закрой её перед запуском на ТВ.",
            ));
        }
        let exe = client()?;
        let root = exe.parent().unwrap();
        let log = root.join(r"logs\gameprocess_log.txt");
        let offset = fs::metadata(&log).map(|m| m.len()).unwrap_or_default();
        let since = (SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
            / 100) as u64
            + 116444736000000000;
        let session = Self::watch(id, log, offset, since);
        Command::new(&exe)
            .current_dir(root)
            .arg(format!("steam://rungameid/{id}"))
            .spawn()?;
        Ok(session)
    }

    fn watch(id: u32, log: PathBuf, offset: u64, since: u64) -> Self {
        Self {
            id,
            log,
            offset,
            since,
            deadline: Instant::now() + Duration::from_secs(120),
            processes: HashMap::new(),
            empty_since: None,
            seen: false,
        }
    }

    fn read_events(&mut self) -> io::Result<()> {
        let mut file = fs::File::open(&self.log)?;
        let len = file.metadata()?.len();
        if len == self.offset {
            return Ok(());
        }
        if len < self.offset {
            self.offset = 0;
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        file.take(256 * 1024).read_to_end(&mut bytes)?;
        let Some(last) = bytes.iter().rposition(|b| *b == 10) else {
            if bytes.len() == 256 * 1024 {
                self.offset += bytes.len() as u64;
            }
            return Ok(());
        };
        self.offset += last as u64 + 1;
        for line in String::from_utf8_lossy(&bytes[..=last]).lines() {
            if let Some(pid) = added_pid(line, self.id)
                && let Some(proc) = Tracked::open(pid, self.since)
            {
                self.seen = true;
                self.processes.insert(pid, proc);
            }
        }
        Ok(())
    }

    pub fn poll(&mut self) -> io::Result<Option<u32>> {
        let _ = self.read_events();
        self.processes.retain(|_, p| p.alive());
        if !self.processes.is_empty() {
            self.empty_since = None;
            return Ok(None);
        }
        if !self.seen && Instant::now() >= self.deadline {
            return Err(io::Error::other(format!(
                "Steam не сообщил о запуске игры {}. Проверь установку, вход в Steam и открытые окна игры.",
                self.id
            )));
        }
        Ok((self.seen
            && self.empty_since.get_or_insert_with(Instant::now).elapsed()
                >= Duration::from_secs(3))
        .then_some(0))
    }
    pub fn members(&self) -> Vec<u32> {
        self.processes.keys().copied().collect()
    }
    pub fn path(&self, pid: u32) -> Option<PathBuf> {
        self.processes
            .get(&pid)
            .filter(|p| p.alive())
            .map(|p| p.path.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_numeric_launch_links() {
        for value in ["steam://rungameid/2996040", "STEAM://run/2996040/"] {
            assert_eq!(app_id(Path::new(value)), Some(2996040));
        }
        for value in [
            "steam://open/bigpicture",
            "steam://run/0",
            "steam://run/123/args",
            "steam://rungameid/123?x",
            "steam://run/+123",
            "steam://run/4294967296",
        ] {
            assert_eq!(app_id(Path::new(value)), None);
        }
    }
    #[test]
    fn only_selected_launch() {
        let line = "[2026-12-29 11:45:35] AppID 2996040 adding PID 33456 as a tracked process \"game.exe\"";
        assert_eq!(added_pid(line, 2996040), Some(33456));
        assert_eq!(added_pid(line, 299604), None);
        assert_eq!(
            added_pid("[time] AppID 2996040 no longer tracking PID 33456", 2996040),
            None
        );
    }

    #[test]
    fn ignores_old_and_unrelated_steam_events() {
        use std::io::Write;
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("pcstation-steam-{}.txt", pid));
        let mut file = fs::File::create_new(&path).unwrap();
        let event = format!("[time] AppID 2996040 adding PID {pid} as a tracked process");
        writeln!(file, "{event}").unwrap();
        let mut session = Session::watch(2996040, path.clone(), file.metadata().unwrap().len(), 0);
        writeln!(file, "{}", event.replace("2996040", "777")).unwrap();
        write!(file, "{event}").unwrap();
        session.poll().unwrap();
        assert!(session.members().is_empty());
        writeln!(file).unwrap();
        session.poll().unwrap();
        assert_eq!(session.members(), vec![pid]);
        assert!(Tracked::open(pid, u64::MAX).is_none());
        drop(file);
        fs::remove_file(path).unwrap();
    }
    #[test]
    #[ignore = "requires local Steam library"]
    fn installed_example() {
        let id = 2996040;
        println!("{:?}", title(id));
        assert!(title(id).is_some());
        assert!(cover(id).is_some());
    }
}
