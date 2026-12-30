use crate::{Result, settings::Game, tv_window::TvWindow};
use std::{
    path::{Path, PathBuf},
    process::Command,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::*, System::Threading::*, UI::WindowsAndMessaging::*};

pub fn is_client(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("steam.exe"))
}

fn matches(path: &Path, class: &str, title: &str, actual: &str) -> bool {
    if class != "SDL_app" || !title.to_ascii_lowercase().contains("big picture") {
        return false;
    }
    let Some(root) = path.parent() else {
        return false;
    };
    [
        path.to_path_buf(),
        root.join(r"bin\cef\cef.win64\steamwebhelper.exe"),
        root.join(r"bin\cef\cef.win32\steamwebhelper.exe"),
    ]
    .iter()
    .any(|p| actual.eq_ignore_ascii_case(&p.to_string_lossy()))
}

fn big_picture(win: HWND, path: &Path) -> bool {
    unsafe {
        let mut class = [0; 64];
        let n = GetClassNameW(win, class.as_mut_ptr(), 64);
        let class = String::from_utf16_lossy(&class[..n as usize]);
        if class != "SDL_app" {
            return false;
        }
        let mut text = [0; 256];
        let n = GetWindowTextW(win, text.as_mut_ptr(), 256);
        let title = String::from_utf16_lossy(&text[..n as usize]);
        let mut pid = 0;
        GetWindowThreadProcessId(win, &mut pid);
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut buf = [0; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        ok != 0
            && matches(
                path,
                &class,
                &title,
                &String::from_utf16_lossy(&buf[..len as usize]),
            )
    }
}

unsafe extern "system" fn visit(win: HWND, data: LPARAM) -> i32 {
    let session = unsafe { &mut *(data as *mut Session) };
    if unsafe { IsWindowVisible(win) } != 0 && big_picture(win, &session.path) {
        session.win = win;
        return 0;
    }
    1
}

pub struct Session {
    path: PathBuf,
    win: HWND,
    deadline: Instant,
    pub placed: bool,
    missing: Option<Instant>,
}

impl Session {
    pub fn start(game: &Game) -> Result<Self> {
        let path = game.executable.clone();
        Command::new(&path)
            .current_dir(path.parent().ok_or("Не найдена папка Steam.")?)
            .args(&game.arguments)
            .arg("steam://open/bigpicture")
            .spawn()?;
        Ok(Self {
            path,
            win: null_mut(),
            deadline: Instant::now() + Duration::from_secs(60),
            placed: false,
            missing: None,
        })
    }
    pub fn close_parked(&self) -> std::io::Result<()> {
        if self.can_resume() {
            crate::apps::request_parked_close(self.win)?;
        }
        Ok(())
    }
    pub fn close_on_tv(&self, bounds: RECT) -> std::io::Result<()> {
        if !self.win.is_null() && big_picture(self.win, &self.path) {
            crate::apps::request_close(self.win, bounds)?;
        }
        Ok(())
    }
    pub fn can_resume(&self) -> bool {
        !self.win.is_null()
            && unsafe { IsWindowVisible(self.win) != 0 }
            && big_picture(self.win, &self.path)
    }
    pub fn matches_tile(&self, game: &Game) -> bool {
        self.path
            .as_os_str()
            .eq_ignore_ascii_case(game.executable.as_os_str())
    }
    pub fn resume(mut self) -> Self {
        self.placed = false;
        self.missing = None;
        self.deadline = Instant::now() + Duration::from_secs(60);
        self
    }
    pub fn minimize(&self) {
        if !self.win.is_null() && big_picture(self.win, &self.path) {
            unsafe {
                ShowWindowAsync(self.win, SW_MINIMIZE);
            }
        }
    }
    pub fn poll(&mut self, tv: &TvWindow) -> Result<bool> {
        let old = self.win;
        if old.is_null() || !big_picture(old, &self.path) || unsafe { IsWindowVisible(old) } == 0 {
            self.win = null_mut();
            unsafe {
                EnumWindows(Some(visit), self as *mut Self as isize);
            }
        }
        let win = self.win;
        if win.is_null() || (self.placed && unsafe { IsIconic(win) } != 0) {
            if self.placed {
                return Ok(self.missing.get_or_insert_with(Instant::now).elapsed()
                    < Duration::from_millis(850));
            }
            if Instant::now() >= self.deadline {
                return Err("Steam не открыл Big Picture. Проверь вход в Steam на ПК.".into());
            }
            return Ok(true);
        }
        self.missing = None;
        let bounds = tv.checked_bounds()?;
        let mut current = RECT::default();
        unsafe {
            if IsIconic(win) != 0 {
                ShowWindow(win, SW_RESTORE);
            }
            for _ in 0..2 {
                if GetWindowRect(win, &mut current) == 0 {
                    return Ok(true);
                }
                if (current.left, current.top, current.right, current.bottom)
                    == (bounds.left, bounds.top, bounds.right, bounds.bottom)
                {
                    break;
                }
                if SetWindowPos(
                    win,
                    null_mut(),
                    bounds.left,
                    bounds.top,
                    bounds.right - bounds.left,
                    bounds.bottom - bounds.top,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                ) == 0
                {
                    return Err("Не удалось перенести Steam Big Picture на ТВ.".into());
                }
            }
            if GetWindowRect(win, &mut current) == 0
                || (current.left, current.top, current.right, current.bottom)
                    != (bounds.left, bounds.top, bounds.right, bounds.bottom)
            {
                return Err("Steam изменил размер окна за пределы ТВ.".into());
            }
            if !self.placed || win != old {
                SetForegroundWindow(win);
            }
        }
        self.placed = true;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_big_picture_from_selected_installation() {
        let path = Path::new(r"C:\Steam\Steam.exe");
        let helper = r"C:\Steam\bin\cef\cef.win64\steamwebhelper.exe";
        assert!(is_client(path));
        assert!(!is_client(Path::new("steamwebhelper.exe")));
        assert!(matches(path, "SDL_app", "Режим Big Picture", helper));
        assert!(matches(path, "SDL_app", "Steam Big Picture Mode", helper));
        assert!(!matches(path, "SDL_app", "Steam", helper));
        assert!(!matches(
            path,
            "SDL_app",
            "Steam Big Picture",
            r"D:\other\steamwebhelper.exe"
        ));
        assert!(!matches(
            path,
            "Chrome_WidgetWin_1",
            "Steam Big Picture",
            helper
        ));
    }
}
