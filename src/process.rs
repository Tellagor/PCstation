use crate::settings::Game;
use std::{
    ffi::OsStr,
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{ERROR_ELEVATION_REQUIRED, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::{JobObjects::*, Threading::*},
};

pub struct Process {
    handle: OwnedHandle,
    job: OwnedHandle,
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}
fn environment(layer: &str) -> Vec<u16> {
    let mut vars: Vec<_> = std::env::vars_os()
        .filter(|(k, _)| !k.eq_ignore_ascii_case("__COMPAT_LAYER"))
        .collect();
    // Only the child gets this compatibility choice. Never request an administrator token.
    vars.push(("__COMPAT_LAYER".into(), layer.into()));
    vars.sort_by_cached_key(|(k, _)| k.to_string_lossy().to_uppercase());
    let mut block = Vec::new();
    for (mut key, value) in vars {
        key.push("=");
        key.push(value);
        block.extend(wide(&key));
    }
    block.push(0);
    block
}
// CreateProcessW accepts a single Windows command line, unlike Command::args.
fn params(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            let mut out = String::from("\"");
            let mut slashes = 0;
            for c in arg.chars() {
                if c == '\\' {
                    slashes += 1;
                    continue;
                }
                let count = if c == '"' { slashes * 2 + 1 } else { slashes };
                out.extend(std::iter::repeat_n('\\', count));
                out.push(c);
                slashes = 0;
            }
            out.extend(std::iter::repeat_n('\\', slashes * 2));
            out.push('"');
            out
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl Process {
    fn raw(&self) -> HANDLE {
        self.handle.as_raw_handle()
    }
    pub fn id(&self) -> u32 {
        unsafe { GetProcessId(self.raw()) }
    }
    pub fn try_wait(&self) -> io::Result<Option<u32>> {
        unsafe {
            match WaitForSingleObject(self.raw(), 0) {
                WAIT_TIMEOUT => Ok(None),
                WAIT_OBJECT_0 => {
                    let mut code = 0;
                    if GetExitCodeProcess(self.raw(), &mut code) == 0 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(Some(code))
                }
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
    pub fn launch(game: &Game, dir: &Path, origin: (i32, i32)) -> io::Result<Self> {
        Self::create(game, dir, origin, true)
    }
    fn create(game: &Game, dir: &Path, origin: (i32, i32), start: bool) -> io::Result<Self> {
        let file = wide(game.executable.as_os_str());
        let cwd = wide(dir.as_os_str());
        let line = || {
            let mut s = std::ffi::OsString::from("\"");
            s.push(&game.executable);
            s.push("\" ");
            s.push(params(&game.arguments));
            wide(&s)
        };
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USEPOSITION,
            dwX: origin.0 as u32,
            dwY: origin.1 as u32,
            ..Default::default()
        };
        let mut info = PROCESS_INFORMATION::default();
        unsafe {
            let job = CreateJobObjectW(ptr::null(), ptr::null());
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = OwnedHandle::from_raw_handle(job);
            let mut create = |env| {
                CreateProcessW(
                    file.as_ptr(),
                    line().as_mut_ptr(),
                    ptr::null(),
                    ptr::null(),
                    0,
                    CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT,
                    env,
                    cwd.as_ptr(),
                    &startup,
                    &mut info,
                )
            };
            let ac2 = crate::ac2::matches(&game.executable);
            let dpi = ac2.then(|| environment("HIGHDPIAWARE"));
            if create(dpi.as_ref().map_or(ptr::null(), |v| v.as_ptr().cast())) == 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() != Some(ERROR_ELEVATION_REQUIRED as i32) {
                    return Err(err);
                }
                let env = environment(if ac2 {
                    "RunAsInvoker HIGHDPIAWARE"
                } else {
                    "RunAsInvoker"
                });
                if create(env.as_ptr().cast()) == 0 {
                    let err = io::Error::last_os_error();
                    if err.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED as i32) {
                        return Err(io::Error::other(
                            "Windows требует права администратора. Запуск на ТВ отменён без запроса UAC.",
                        ));
                    }
                    return Err(err);
                }
            }
            let handle = OwnedHandle::from_raw_handle(info.hProcess);
            let thread = OwnedHandle::from_raw_handle(info.hThread);
            // Bind before the launcher can start children or exit. No kill-on-close flag.
            if AssignProcessToJobObject(job.as_raw_handle(), handle.as_raw_handle()) == 0
                || (start && ResumeThread(thread.as_raw_handle()) == u32::MAX)
            {
                let err = io::Error::last_os_error();
                TerminateProcess(handle.as_raw_handle(), 1);
                return Err(err);
            }
            if !start {
                TerminateProcess(handle.as_raw_handle(), 0);
            }
            Ok(Self { handle, job })
        }
    }
    pub fn members(&self) -> io::Result<Vec<u32>> {
        #[repr(C)]
        struct List {
            assigned: u32,
            count: u32,
            ids: [usize; 1024],
        }
        let mut list = List {
            assigned: 0,
            count: 0,
            ids: [0; 1024],
        };
        if unsafe {
            QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectBasicProcessIdList,
                (&mut list as *mut List).cast(),
                size_of::<List>() as u32,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(list.ids[..list.count as usize]
            .iter()
            .map(|id| *id as u32)
            .collect())
    }
    pub fn member(&self, pid: u32) -> Option<Self> {
        unsafe {
            let h = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            );
            if h.is_null() {
                return None;
            }
            let handle = OwnedHandle::from_raw_handle(h);
            let mut belongs = 0;
            if IsProcessInJob(h, self.job.as_raw_handle(), &mut belongs) == 0 || belongs == 0 {
                return None;
            }
            Some(Self {
                handle,
                job: self.job.try_clone().ok()?,
            })
        }
    }
    pub fn image_path(&self) -> Option<std::path::PathBuf> {
        let mut buffer = [0; 1024];
        let mut len = buffer.len() as u32;
        (unsafe { QueryFullProcessImageNameW(self.raw(), 0, buffer.as_mut_ptr(), &mut len) } != 0)
            .then(|| std::path::PathBuf::from(String::from_utf16_lossy(&buffer[..len as usize])))
    }
    pub fn game_child(&self, expected: &Path) -> Option<Self> {
        let parent = self.id();
        for pid in self.members().ok()? {
            if pid == parent {
                continue;
            }
            if let Some(child) = self.member(pid)
                && child
                    .image_path()
                    .is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(expected.as_os_str()))
            {
                return Some(child);
            }
        }
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    static CHILD_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());
    #[test]
    #[ignore = "checks RDR launcher creation as the current user without running game code"]
    fn check_rdr_token() {
        let settings = crate::settings::load().unwrap();
        let game = settings
            .games
            .iter()
            .find(|g| {
                g.executable.ends_with("Launcher.exe")
                    && g.executable.with_file_name("RDR2.exe").is_file()
            })
            .unwrap();
        assert_eq!(unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() }, 0);
        Process::create(game, game.executable.parent().unwrap(), (0, 0), false).unwrap();
    }
    #[test]
    fn windows_arguments() {
        let text = params(&[
            "".into(),
            "два слова".into(),
            r#"a"b"#.into(),
            r"dir\".into(),
        ]);
        assert_eq!(text, r#""" "два слова" "a\"b" "dir\\""#);
    }
    #[test]
    fn excludes_independent_launch_of_identical_executable() {
        let path = std::env::current_exe().unwrap();
        let args = ["--exact", "process::tests::hold_child"];
        let mut manual = std::process::Command::new(&path)
            .args(args)
            .spawn()
            .unwrap();
        let g = Game {
            primary_tv: None,
            detected_xinput: false,
            xbox360: None,
            name: String::new(),
            executable: path.clone(),
            arguments: args.map(String::from).to_vec(),
            cover: None,
            category: Default::default(),
        };
        let child = Process::launch(&g, path.parent().unwrap(), (-1920, 0)).unwrap();
        assert_eq!(child.members().unwrap(), [child.id()]);
        assert!(child.member(manual.id()).is_none());
        manual.wait().unwrap();
    }
    #[test]
    fn hold_child() {
        if std::env::args().any(|a| a == "process::tests::hold_child") {
            std::thread::sleep(std::time::Duration::from_millis(450));
        }
    }
    #[test]
    fn waits_for_non_elevated_child() {
        let _lock = CHILD_TEST.lock().unwrap();
        let path = std::env::current_exe().unwrap();
        let g = Game {
            primary_tv: None,
            detected_xinput: false,
            xbox360: None,
            name: String::new(),
            executable: path.clone(),
            arguments: vec!["--list".into()],
            cover: None,
            category: Default::default(),
        };
        let child = Process::launch(&g, path.parent().unwrap(), (0, 0)).unwrap();
        assert_ne!(child.id(), 0);
        assert_eq!(
            unsafe { WaitForSingleObject(child.raw(), 5000) },
            WAIT_OBJECT_0
        );
        assert_eq!(child.try_wait().unwrap(), Some(0));
    }
}
