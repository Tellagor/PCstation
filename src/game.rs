use crate::settings::Game;
use std::{
    io, mem,
    path::PathBuf,
    ptr,
    time::{Duration, Instant},
};
use tao::monitor::MonitorHandle;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT},
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed,
        SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
        ShowWindow,
    },
};
use windows_sys::core::BOOL;

pub const WINDOW_TIMEOUT: Duration = Duration::from_secs(20);

pub(crate) fn desktop_process(path: &std::path::Path) -> bool {
    let name = path.file_name().unwrap_or_default();
    [
        "chrome.exe",
        "brave.exe",
        "msedge.exe",
        "firefox.exe",
        "opera.exe",
        "vivaldi.exe",
        "browser.exe",
        "explorer.exe",
        "msedgewebview2.exe",
    ]
    .iter()
    .any(|n| name.eq_ignore_ascii_case(n))
}

#[test]
fn excludes_browser_helpers() {
    assert!(desktop_process(std::path::Path::new(r"C:\Apps\Brave.EXE")));
    assert!(!desktop_process(std::path::Path::new(
        "AssassinsCreedIIGame.exe"
    )));
}

pub enum GameChild {
    Local(crate::process::Process),
    Steam(std::cell::RefCell<crate::steam_game::Session>),
}
impl GameChild {
    pub fn try_wait(&self) -> io::Result<Option<u32>> {
        match self {
            Self::Local(p) => p.try_wait(),
            Self::Steam(s) => s.borrow_mut().poll(),
        }
    }
    pub fn members(&self) -> io::Result<Vec<u32>> {
        match self {
            Self::Local(p) => p.members(),
            Self::Steam(s) => Ok(s.borrow().members()),
        }
    }
    fn owns(&self, pid: u32) -> bool {
        match self {
            Self::Local(p) => p.member(pid).is_some(),
            Self::Steam(s) => s.borrow().path(pid).is_some(),
        }
    }
    fn allowed_window(&self, pid: u32) -> bool {
        match self {
            Self::Local(p) => p.member(pid).is_some_and(|child| {
                pid == p.id()
                    || child
                        .image_path()
                        .is_some_and(|path| !desktop_process(&path))
            }),
            Self::Steam(s) => s.borrow().path(pid).is_some(),
        }
    }
}

pub struct RunningGame {
    pub name: String,
    pub source: PathBuf,
    arguments: Vec<String>,
    pub display: String,
    pub primary_tv: Option<crate::topology::PrimaryTv>,
    primary_idle_since: Option<Instant>,
    pub child: GameChild,
    pub launcher: bool,
    pub follow: Option<PathBuf>,
    pub started: Instant,
    pub placed_window: HWND,
    application: bool,
    pointer_target: HWND,
    pub warned: bool,
    pub menu: Option<crate::menu::Menu>,
    raised_windows: Vec<RaisedWindow>,
}

struct RaisedWindow {
    window: HWND,
    pid: u32,
}

impl Drop for RaisedWindow {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(self.window, &mut pid);
            if pid == self.pid {
                SetWindowPos(
                    self.window,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    }
}

impl RunningGame {
    // A bootstrapper may close before the game opens. Background helpers
    // without windows must not keep the TV primary indefinitely after exit.
    pub fn primary_finished(&mut self) -> io::Result<bool> {
        if self.child.try_wait()?.is_none() {
            self.primary_idle_since = None;
            return Ok(false);
        }
        if crate::ac2::matches(&self.source) || self.child.members()?.is_empty() {
            return Ok(true);
        }
        if !self.windows().is_empty() {
            self.primary_idle_since = None;
            return Ok(false);
        }
        Ok(self
            .primary_idle_since
            .get_or_insert_with(Instant::now)
            .elapsed()
            >= WINDOW_TIMEOUT)
    }

    pub fn is_application(&self) -> bool {
        self.application
    }

    pub fn layer_windows(&mut self, windows: &[(HWND, u32)]) {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        self.raised_windows
            .retain(|entry| windows.contains(&(entry.window, entry.pid)));
        for &(window, pid) in windows {
            let mut current_pid = 0;
            unsafe {
                GetWindowThreadProcessId(window, &mut current_pid);
                if current_pid != pid
                    || !self.owns(window)
                    || GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
                {
                    continue;
                }
                if SetWindowPos(
                    window,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                ) != 0
                    && !self
                        .raised_windows
                        .iter()
                        .any(|entry| entry.window == window && entry.pid == pid)
                {
                    self.raised_windows.push(RaisedWindow { window, pid });
                }
            }
        }
    }

    pub fn clear_layer(&mut self) {
        self.pointer_target = ptr::null_mut();
        self.raised_windows.clear();
    }

    pub fn launcher_window(&self) -> HWND {
        let GameChild::Local(child) = &self.child else {
            return ptr::null_mut();
        };
        if !self.launcher {
            return ptr::null_mut();
        }
        self.windows()
            .into_iter()
            .find_map(|(w, pid)| {
                let process = child.member(pid)?;
                if pid != child.id()
                    && !process
                        .image_path()?
                        .as_os_str()
                        .eq_ignore_ascii_case(self.source.as_os_str())
                {
                    return None;
                }
                use windows_sys::Win32::UI::WindowsAndMessaging::*;
                unsafe {
                    let mut r = RECT::default();
                    (GetWindowRect(w, &mut r) != 0
                        && r.right - r.left >= 320
                        && r.bottom - r.top >= 200
                        && GetWindow(w, GW_OWNER).is_null()
                        && GetWindowLongW(w, GWL_EXSTYLE) as u32
                            & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
                            == 0)
                        .then_some(w)
                }
            })
            .unwrap_or(ptr::null_mut())
    }
    pub fn follow_game(&mut self) -> bool {
        let GameChild::Local(parent) = &self.child else {
            return false;
        };
        let Some(child) = self
            .follow
            .as_ref()
            .and_then(|path| parent.game_child(path))
        else {
            return false;
        };
        if self.launcher && main_window(child.id()).is_null() {
            return false;
        }
        self.child = GameChild::Local(child);
        self.follow = None;
        self.launcher = false;
        self.application = false;
        self.pointer_target = ptr::null_mut();
        self.placed_window = ptr::null_mut();
        self.warned = false;
        self.started = Instant::now();
        true
    }

    pub fn matches_tile(&self, game: &Game) -> bool {
        self.source
            .as_os_str()
            .eq_ignore_ascii_case(game.executable.as_os_str())
            && self.arguments == game.arguments
    }

    pub fn can_resume(&self) -> bool {
        !matches!(self.child.try_wait(), Ok(Some(_)))
            || self.owns_window()
            || self
                .child
                .members()
                .is_ok_and(|members| !members.is_empty())
    }

    pub fn owns_window(&self) -> bool {
        self.owns(self.placed_window)
    }

    pub fn owns(&self, window: HWND) -> bool {
        if window.is_null() {
            return false;
        }
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(window, &mut process) };
        self.child.owns(process)
    }

    pub fn update_pointer_target(
        &mut self,
        placed: &[(HWND, u32)],
        display: &MonitorHandle,
    ) -> HWND {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let origin = display.position();
        let size = display.size();
        let tv = RECT {
            left: origin.x,
            top: origin.y,
            right: origin.x + size.width as i32,
            bottom: origin.y + size.height as i32,
        };
        // Only consider windows placed by this launch, even when focus moves to the PC.
        let mut target = ptr::null_mut();
        let mut best = None;
        for &(window, _) in placed {
            let Some(rect) = input_rect(window, tv) else {
                continue;
            };
            let style = unsafe { GetWindowLongW(window, GWL_STYLE) } as u32;
            let floating = rect.right - rect.left < tv.right - tv.left - 24
                || rect.bottom - rect.top < tv.bottom - tv.top - 24;
            let modal = is_dialog(window);
            let dialog = modal || floating_prompt(style, floating, self.menu.is_some());
            if !dialog && !self.application {
                continue;
            }
            let rank = (
                modal,
                unsafe { GetForegroundWindow() == window },
                dialog,
                std::cmp::Reverse(
                    i64::from(rect.right - rect.left) * i64::from(rect.bottom - rect.top),
                ),
            );
            if best.is_none_or(|prior| rank > prior) {
                best = Some(rank);
                target = window;
            }
        }
        self.pointer_target = target;
        target
    }

    pub fn pointer_target(&self) -> HWND {
        if self.owns(self.pointer_target) {
            self.pointer_target
        } else {
            ptr::null_mut()
        }
    }

    pub fn close_parked(&self) -> io::Result<()> {
        if self.owns_window() {
            crate::apps::request_parked_close(self.placed_window)?;
        }
        Ok(())
    }

    pub fn close_on_tv(&self, bounds: RECT) -> io::Result<()> {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        let foreground = unsafe { GetForegroundWindow() };
        let dialog = self.pointer_target();
        let windows = self.windows();
        // Never fall back to an arbitrary desktop foreground window.
        for target in [foreground, dialog, self.placed_window] {
            if windows.iter().any(|&(w, _)| w == target)
                && input_rect(target, bounds).is_some()
                && self.owns(target)
            {
                return crate::apps::request_close(target, bounds);
            }
        }
        Ok(())
    }

    pub fn minimize(&mut self) {
        for (window, _) in self.windows() {
            unsafe {
                ShowWindow(window, SW_MINIMIZE);
            }
        }
        self.clear_layer();
    }

    pub fn windows(&self) -> Vec<(HWND, u32)> {
        let Ok(ids) = self.child.members() else {
            return Vec::new();
        };
        let mut search = WindowSearch {
            ids,
            windows: Vec::new(),
        };
        unsafe {
            EnumWindows(
                Some(find_window),
                (&mut search as *mut WindowSearch) as LPARAM,
            );
        }
        search
            .windows
            .sort_unstable_by_key(|item| std::cmp::Reverse(item.2));
        search
            .windows
            .into_iter()
            .filter_map(|(w, p, _)| {
                if !self.child.allowed_window(p) {
                    return None;
                }
                let mut current = 0;
                unsafe {
                    GetWindowThreadProcessId(w, &mut current);
                }
                (current == p).then_some((w, p))
            })
            .collect()
    }

    pub fn restore(&self) {
        if self.owns_window()
            && unsafe {
                IsIconic(self.placed_window) != 0
                    || (self.application && IsWindowVisible(self.placed_window) == 0)
            }
        {
            unsafe { ShowWindow(self.placed_window, SW_RESTORE) };
        }
    }

    pub fn restore_on(&mut self, display: &MonitorHandle) {
        self.restore();
        if !self.owns_window() || !place_window(self.placed_window, display) {
            self.placed_window = ptr::null_mut();
            self.warned = false;
            self.started = Instant::now();
        }
    }

    pub fn spawn(
        game: &Game,
        display: String,
        origin: (i32, i32),
        controller_connected: bool,
    ) -> io::Result<Self> {
        let parent = game
            .executable
            .parent()
            .ok_or_else(|| io::Error::other("Укажите полный путь к игре"))?;
        let file = game
            .executable
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let launcher = file.eq_ignore_ascii_case("vodka-launcher.exe");
        let follow = if launcher {
            Some(parent.join("vodka.exe"))
        } else if file.eq_ignore_ascii_case("Launcher.exe") && parent.join("RDR2.exe").is_file() {
            Some(parent.join("RDR2.exe"))
        } else {
            None
        };
        if launcher && !crate::apps::find(&game.executable).is_null() {
            return Err(io::Error::other(
                "VODKA уже открыта вне этой сессии. Закрой её перед запуском на ТВ.",
            ));
        }
        crate::rdr::capture(&game.executable)?;
        crate::ac2::prepare(
            &game.executable,
            &display,
            crate::ac2::Input::for_game(game, controller_connected),
        )?;
        let primary_tv = game
            .use_primary()
            .then(|| crate::topology::PrimaryTv::switch(&display))
            .transpose()
            .inspect_err(|_| {
                if crate::ac2::matches(&game.executable) {
                    let _ = crate::ac2::restore();
                }
                if crate::rdr::is_rdr(&game.executable) {
                    let _ = crate::rdr::restore();
                }
            })?;
        let origin = if primary_tv.is_some() { (0, 0) } else { origin };
        let child = if let Some(id) = crate::steam_game::app_id(&game.executable) {
            crate::steam_game::Session::start(id).map(|s| GameChild::Steam(s.into()))
        } else {
            crate::process::Process::launch(game, parent, origin).map(GameChild::Local)
        }
        .inspect_err(|_| {
            if crate::ac2::matches(&game.executable) {
                let _ = crate::ac2::restore();
            }
            if crate::rdr::is_rdr(&game.executable) {
                let _ = crate::rdr::restore();
            }
        })?;
        Ok(Self {
            primary_tv,
            primary_idle_since: None,
            name: game.name.clone(),
            application: matches!(game.category, crate::settings::Category::Application),
            pointer_target: ptr::null_mut(),
            source: game.executable.clone(),
            arguments: game.arguments.clone(),
            display,
            child,
            launcher,
            follow,
            started: Instant::now(),
            placed_window: ptr::null_mut(),
            warned: false,
            menu: crate::rdr::is_rdr(&game.executable).then(crate::menu::Menu::new),
            raised_windows: Vec::new(),
        })
    }
}

fn floating_prompt(style: u32, floating: bool, native_menu: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    floating
        && (style & WS_CAPTION == WS_CAPTION || style & WS_POPUP != 0)
        && (!native_menu || style & WS_THICKFRAME == 0)
}

#[test]
fn ownerless_prompt_on_tv() {
    // Observed on the Qt "OBS already running" prompt, with no GW_OWNER.
    let style = 0x96c80000;
    assert!(floating_prompt(style, true, false));
    assert!(!floating_prompt(style, false, false));
    assert!(!floating_prompt(0x96cf0000, true, true));
}

fn is_dialog(window: HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    if window.is_null() {
        return false;
    }
    unsafe {
        let mut class = [0; 32];
        let len = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
        if class[..len as usize]
            .iter()
            .copied()
            .eq("#32770".encode_utf16())
        {
            return true;
        }
        let owner = GetWindow(window, GW_OWNER);
        let mut owner_pid = 0;
        let mut pid = 0;
        GetWindowThreadProcessId(owner, &mut owner_pid);
        GetWindowThreadProcessId(window, &mut pid);
        owner_pid != 0
            && owner_pid == pid
            && GetWindowLongW(owner, GWL_STYLE) as u32 & WS_DISABLED != 0
    }
}

pub fn input_rect(window: HWND, tv: RECT) -> Option<RECT> {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let mut rect = RECT::default();
    unsafe {
        if IsIconic(window) != 0
            || IsWindowVisible(window) == 0
            || GetWindowLongW(window, GWL_STYLE) as u32 & WS_DISABLED != 0
            || GetWindowLongW(window, GWL_EXSTYLE) as u32 & (WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)
                != 0
            || GetWindowRect(window, &mut rect) == 0
            || rect.left < tv.left - 12
            || rect.top < tv.top - 12
            || rect.right > tv.right + 12
            || rect.bottom > tv.bottom + 12
        {
            return None;
        }
    }
    rect.left = rect.left.max(tv.left);
    rect.top = rect.top.max(tv.top);
    rect.right = rect.right.min(tv.right);
    rect.bottom = rect.bottom.min(tv.bottom);
    (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
}

pub fn dialog_input(window: HWND, rect: RECT, motion: Option<(i32, i32)>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let mut cursor = POINT::default();
    unsafe {
        if GetCursorPos(&mut cursor) == 0 {
            return;
        }
        let inside = cursor.x >= rect.left
            && cursor.x < rect.right
            && cursor.y >= rect.top
            && cursor.y < rect.bottom;
        if let Some((dx, dy)) = motion {
            if dx == 0 && dy == 0 {
                return;
            }
            if !inside {
                cursor.x = rect.left + (rect.right - rect.left) / 2;
                cursor.y = rect.top + (rect.bottom - rect.top) / 2;
            }
            cursor.x = (cursor.x + dx).clamp(rect.left, rect.right - 1);
            cursor.y = (cursor.y + dy).clamp(rect.top, rect.bottom - 1);
            if GetAncestor(WindowFromPoint(cursor), GA_ROOT) == window {
                SetCursorPos(cursor.x, cursor.y);
            }
        } else if inside {
            crate::apps::click_at(window, cursor);
        }
    }
}

struct WindowSearch {
    ids: Vec<u32>,
    windows: Vec<(HWND, u32, i64)>,
}

unsafe extern "system" fn find_window(window: HWND, data: LPARAM) -> BOOL {
    // EnumWindows calls back synchronously while the search lives on this thread.
    let search = unsafe { &mut *(data as *mut WindowSearch) };
    let mut process = 0;
    let mut rect = RECT::default();
    unsafe {
        GetWindowThreadProcessId(window, &mut process);
        if !search.ids.contains(&process)
            || IsWindowVisible(window) == 0
            || IsIconic(window) != 0
            || GetWindowRect(window, &mut rect) == 0
        {
            return 1;
        }
        // The D3D runtime owns this presentation surface. It can be the
        // same size as the engine window but cannot handle focus or close.
        let mut class = [0u16; 64];
        let n = windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW(
            window,
            class.as_mut_ptr(),
            class.len() as i32,
        );
        if class[..n as usize]
            .iter()
            .copied()
            .eq("D3DProxyWindow".encode_utf16())
        {
            return 1;
        }
    }
    let area = i64::from(rect.right - rect.left) * i64::from(rect.bottom - rect.top);
    if area > 0 {
        search.windows.push((window, process, area));
    }
    1
}
pub fn main_window(process: u32) -> HWND {
    let mut search = WindowSearch {
        ids: vec![process],
        windows: Vec::new(),
    };
    unsafe {
        EnumWindows(
            Some(find_window),
            (&mut search as *mut WindowSearch) as LPARAM,
        );
    }
    search
        .windows
        .into_iter()
        .max_by_key(|entry| entry.2)
        .map_or(ptr::null_mut(), |entry| entry.0)
}

pub fn place_window(window: HWND, display: &MonitorHandle) -> bool {
    let point = display.position();
    let target = unsafe {
        MonitorFromPoint(
            POINT {
                x: point.x,
                y: point.y,
            },
            MONITOR_DEFAULTTONULL,
        )
    };
    if target.is_null() {
        return false;
    }
    // These functions act on the top-level window returned by EnumWindows. A game can
    // destroy it between calls, so each operation can fail and the caller can retry.
    unsafe {
        let mut info = MONITORINFO {
            cbSize: mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(target, &mut info) == 0 {
            return false;
        }
        if info.dwFlags & windows_sys::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY != 0 {
            return false;
        }
        let work = info.rcMonitor;
        let mut current = RECT::default();
        if GetWindowRect(window, &mut current) == 0 {
            return false;
        }
        if current.left >= work.left - 12
            && current.top >= work.top - 12
            && current.right <= work.right + 12
            && current.bottom <= work.bottom + 12
            && MonitorFromWindow(window, MONITOR_DEFAULTTONULL) == target
        {
            return true;
        }

        let available_width = work.right - work.left;
        let available_height = work.bottom - work.top;
        if available_width < 1 || available_height < 1 {
            return false;
        }
        let maximized = IsZoomed(window) != 0;
        if maximized {
            ShowWindow(window, SW_RESTORE);
        }
        let mut rect = RECT::default();
        let moved = GetWindowRect(window, &mut rect) != 0 && {
            let width = (rect.right - rect.left).clamp(1, available_width);
            let height = (rect.bottom - rect.top).clamp(1, available_height);
            let x = work.left + (available_width - width) / 2;
            let y = work.top + (available_height - height) / 2;
            SetWindowPos(
                window,
                ptr::null_mut(),
                x,
                y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            ) != 0
        };
        if maximized {
            ShowWindow(window, SW_MAXIMIZE);
        }
        moved && MonitorFromWindow(window, MONITOR_DEFAULTTONULL) == target
    }
}
