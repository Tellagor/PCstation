use crate::{Result, Tv};
use std::{
    path::{Path, PathBuf},
    ptr::null_mut,
    time::{Duration, Instant},
};
use tao::platform::windows::WindowExtWindows;
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, GetWindowRgn, HRGN, RGN_AND, SetWindowRgn,
};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::ScreenToClient, System::Threading::*, UI::WindowsAndMessaging::*,
};

pub fn installed() -> Vec<(&'static str, PathBuf)> {
    [
        ("HAPP", "ProgramFiles", r"FlyFrogLLC\Happ\Happ.exe"),
        ("Telegram", "APPDATA", r"Telegram Desktop\Telegram.exe"),
    ]
    .into_iter()
    .filter_map(|(name, root, exe)| {
        let path = PathBuf::from(std::env::var_os(root)?).join(exe);
        path.is_file().then_some((name, path))
    })
    .collect()
}

// Both desktop clients use Qt. The version is part of the window class.
fn qt_client(path: &Path) -> bool {
    path.file_name().is_some_and(|s| {
        s.eq_ignore_ascii_case("Telegram.exe") || s.eq_ignore_ascii_case("Happ.exe")
    })
}
fn qt_main_class(class: &str) -> bool {
    class
        .strip_prefix("Qt")
        .and_then(|s| s.strip_suffix("QWindowIcon"))
        .is_some_and(|version| version.bytes().all(|c| c.is_ascii_digit()))
}
fn is_main(win: HWND) -> bool {
    let mut name = [0u16; 128];
    unsafe {
        let n = GetClassNameW(win, name.as_mut_ptr(), name.len() as i32);
        let style = GetWindowLongW(win, GWL_STYLE) as u32;
        let ex = GetWindowLongW(win, GWL_EXSTYLE) as u32;
        GetWindow(win, GW_OWNER).is_null()
            && style & (WS_CHILD | WS_DISABLED) == 0
            && ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0
            && qt_main_class(&String::from_utf16_lossy(&name[..n as usize]))
    }
}

struct Search<'a> {
    path: &'a Path,
    win: HWND,
    rank: (bool, bool, i64),
}
unsafe extern "system" fn visit(win: HWND, data: LPARAM) -> i32 {
    let search = unsafe { &mut *(data as *mut Search) };
    unsafe {
        let mut r = RECT::default();
        if !GetWindow(win, GW_OWNER).is_null()
            || GetWindowRect(win, &mut r) == 0
            || GetWindowTextLengthW(win) == 0
        {
            return 1;
        }
        let area = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
        let iconic = IsIconic(win) != 0;
        let rank = (IsWindowVisible(win) != 0, !iconic, area);
        if qt_client(search.path) && !is_main(win) {
            return 1;
        }
        if (!iconic && area < 40000) || rank <= search.rank {
            return 1;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(win, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return 1;
        }
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok != 0
            && String::from_utf16_lossy(&path[..len as usize])
                .eq_ignore_ascii_case(&search.path.to_string_lossy())
        {
            search.win = win;
            search.rank = rank;
        }
    }
    1
}
pub(crate) fn find(path: &Path) -> HWND {
    let mut s = Search {
        path,
        win: null_mut(),
        rank: (false, false, 0),
    };
    unsafe {
        EnumWindows(Some(visit), &mut s as *mut Search as isize);
    }
    s.win
}
pub struct Session {
    pub name: &'static str,
    path: PathBuf,
    deadline: Instant,
    win: HWND,
    pid: u32,
    prior: WINDOWPLACEMENT,
    visible: bool,
    original: POINT,
    pos: POINT,
    wheel: i32,
    moved: bool,
    repairs: u8,
    from_tray: bool,
    was_topmost: bool,
    saved_region: Option<HRGN>,
}
impl Session {
    fn uses_overlay(&self) -> bool {
        self.name == "VODKA" || qt_client(&self.path)
    }
    pub fn launcher(win: HWND, tv: &Tv) -> Result<Self> {
        let mut s = Self::new("VODKA", PathBuf::new());
        s.attach(win, tv)?;
        Ok(s)
    }
    fn new(name: &'static str, path: PathBuf) -> Self {
        Self {
            name,
            path,
            deadline: Instant::now() + Duration::from_secs(10),
            win: null_mut(),
            pid: 0,
            prior: WINDOWPLACEMENT::default(),
            visible: false,
            original: POINT::default(),
            pos: POINT::default(),
            wheel: 0,
            moved: false,
            repairs: 0,
            from_tray: false,
            was_topmost: false,
            saved_region: None,
        }
    }
    pub fn start(name: &'static str, path: PathBuf, tv: &Tv) -> Result<Self> {
        if !tv.placement.is_visible_on_tv() {
            return Err("Нет выбранного ТВ.".into());
        }
        let mut s = Self::new(name, path);
        let existing = find(&s.path);
        s.from_tray = !existing.is_null() && unsafe { IsWindowVisible(existing) == 0 };
        // Qt must repaint its hidden surface itself. Ask the single-instance
        // client to open its main window instead of showing a native tray HWND.
        if existing.is_null() || s.from_tray {
            std::process::Command::new(&s.path)
                .current_dir(s.path.parent().unwrap())
                .spawn()?;
        }
        s.poll(tv)?;
        Ok(s)
    }
    pub fn ready(&self) -> bool {
        !self.win.is_null()
    }
    fn owns(&self) -> bool {
        if self.win.is_null() {
            return false;
        }
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(self.win, &mut pid);
        }
        pid != 0 && pid == self.pid
    }
    pub fn can_resume(&self) -> bool {
        self.owns() && unsafe { IsWindowVisible(self.win) != 0 }
    }
    pub fn minimized(&self) -> bool {
        self.can_resume() && unsafe { IsIconic(self.win) != 0 }
    }
    pub fn resume(&mut self, tv: &Tv) -> Result {
        tv.placement.checked_bounds()?;
        if !self.can_resume() {
            return Err("Окно приложения уже закрыто.".into());
        }
        self.repairs = 0;
        unsafe {
            GetCursorPos(&mut self.original);
            ShowWindow(self.win, SW_RESTORE);
        }
        self.resize(tv)?;
        unsafe {
            SetForegroundWindow(self.win);
        }
        self.motion(tv, [0; 4]);
        Ok(())
    }
    pub fn poll(&mut self, tv: &Tv) -> Result<bool> {
        if !tv.placement.is_visible_on_tv() {
            return Ok(false);
        }
        if self.ready() {
            if !self.owns() || unsafe { IsWindowVisible(self.win) == 0 || IsIconic(self.win) != 0 }
            {
                return Ok(false);
            }
            if self.uses_overlay() {
                if qt_client(&self.path) && !is_main(self.win) {
                    return Ok(false);
                }
                let target = Self::target(tv)?;
                let mut r = RECT::default();
                let center = POINT {
                    x: (target.left + target.right) / 2,
                    y: (target.top + target.bottom) / 2,
                };
                let hit = unsafe { GetAncestor(WindowFromPoint(center), GA_ROOT) };
                let covered = hit == tv.window.hwnd() as HWND;
                let misplaced = unsafe { GetWindowRect(self.win, &mut r) == 0 }
                    || (r.left - target.left).abs() > 12
                    || (r.top - target.top).abs() > 12
                    || (r.right - target.right).abs() > 12
                    || r.bottom < target.bottom - 12;
                // Qt may enforce its own minimum size after a DPI change. If the
                // client already fills the TV, size negotiation isn't a failure.
                let accessible = hit == self.win
                    && r.left >= target.left - 12
                    && r.top >= target.top - 12
                    && r.right <= target.right + 12
                    && r.right - r.left >= (target.right - target.left) * 9 / 10
                    && r.bottom - r.top >= (target.bottom - target.top) * 9 / 10;
                if covered || (misplaced && !accessible) {
                    if self.repairs >= 6 {
                        return Err(format!(
                            "Не удалось показать основное окно {} поверх лаунчера.",
                            self.name
                        )
                        .into());
                    }
                    self.repairs += 1;
                    self.resize(tv)?;
                    if covered {
                        unsafe {
                            SetForegroundWindow(self.win);
                        }
                    }
                } else {
                    self.repairs = 0;
                }
            }
            return Ok(true);
        }
        let win = find(&self.path);
        if win.is_null() || unsafe { IsWindowVisible(win) == 0 } {
            if Instant::now() > self.deadline {
                return Err("Окно приложения не найдено.".into());
            }
            return Ok(true);
        }
        self.attach(win, tv)?;
        Ok(true)
    }
    fn attach(&mut self, win: HWND, tv: &Tv) -> Result {
        unsafe {
            self.prior.length = size_of::<WINDOWPLACEMENT>() as u32;
            if GetWindowPlacement(win, &mut self.prior) == 0 {
                return Err("Не удалось прочитать положение окна.".into());
            }
            self.win = win;
            self.was_topmost = GetWindowLongW(win, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            GetWindowThreadProcessId(win, &mut self.pid);
            self.visible = !self.from_tray && IsWindowVisible(win) != 0;
            GetCursorPos(&mut self.original);
            if IsZoomed(win) != 0 || IsIconic(win) != 0 {
                ShowWindow(win, SW_RESTORE);
            }
            self.resize(tv)?;
            ShowWindow(win, SW_SHOW);
            SetForegroundWindow(win);
            self.resize(tv)?;
            let mut r = RECT::default();
            GetWindowRect(win, &mut r);
            self.pos = POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            };
            self.motion(tv, [0; 4]);
        }
        Ok(())
    }
    fn target(tv: &Tv) -> Result<RECT> {
        let mut r = tv.placement.checked_bounds()?;
        if tv.keyboard {
            r.bottom = r.top + ((r.bottom - r.top) as f64 * 0.54) as i32;
        }
        r.top += (40.0 * tv.window.scale_factor()).round() as i32;
        Ok(r)
    }
    pub fn resize(&mut self, tv: &Tv) -> Result {
        if self.win.is_null() {
            return Ok(());
        }
        if !self.owns() || !tv.placement.is_visible_on_tv() {
            return Err("Окно недоступно.".into());
        }
        let r = Self::target(tv)?;
        tv.placement.keep_above_desktop()?;
        if !tv.keyboard {
            self.restore_region();
        }
        if unsafe {
            SetWindowPos(
                self.win,
                HWND_TOPMOST,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE,
            )
        } == 0
        {
            return Err("Windows не разрешила переместить окно.".into());
        }
        if tv.keyboard {
            self.fit_above_keyboard(r)?;
        }
        Ok(())
    }

    fn fit_above_keyboard(&mut self, area: RECT) -> Result {
        unsafe {
            let mut actual = RECT::default();
            if GetWindowRect(self.win, &mut actual) == 0 {
                return Err("Не удалось определить границы окна приложения.".into());
            }
            if actual.bottom <= area.bottom {
                self.restore_region();
                return Ok(());
            }
            let clip = CreateRectRgn(0, 0, actual.right - actual.left, area.bottom - actual.top);
            if clip.is_null() {
                return Err("Не удалось выделить область над клавиатурой.".into());
            }
            if self.saved_region.is_none() {
                let original = CreateRectRgn(0, 0, 0, 0);
                if original.is_null() {
                    DeleteObject(clip);
                    return Err("Не удалось сохранить область окна приложения.".into());
                }
                self.saved_region = Some(if GetWindowRgn(self.win, original) != 0 {
                    original
                } else {
                    DeleteObject(original);
                    null_mut()
                });
            }
            let original = self.saved_region.unwrap_or(null_mut());
            if (!original.is_null() && CombineRgn(clip, clip, original, RGN_AND) == 0)
                || SetWindowRgn(self.win, clip, 1) == 0
            {
                DeleteObject(clip);
                return Err("Не удалось освободить место для клавиатуры.".into());
            }
        }
        Ok(())
    }

    fn restore_region(&mut self) {
        if let Some(region) = self.saved_region.take() {
            unsafe {
                if (!self.owns() || SetWindowRgn(self.win, region, 1) == 0) && !region.is_null() {
                    DeleteObject(region);
                }
            }
        }
    }
    pub fn popup(&self) -> HWND {
        if !self.owns() {
            return null_mut();
        }
        unsafe {
            let popup = GetLastActivePopup(self.win);
            let mut pid = 0;
            GetWindowThreadProcessId(popup, &mut pid);
            if popup != self.win
                && pid == self.pid
                && IsWindowVisible(popup) != 0
                && GetAncestor(popup, GA_ROOTOWNER) == self.win
            {
                return popup;
            }
        }
        null_mut()
    }

    pub fn minimize_on_tv(&self, bounds: RECT) -> bool {
        self.owns()
            && crate::game::input_rect(self.win, bounds).is_some()
            && minimize_window(self.win)
    }

    pub fn close_parked(&self) -> std::io::Result<()> {
        if self.owns() {
            request_parked_close(self.win)?;
        }
        Ok(())
    }

    pub fn close_on_tv(&self, bounds: RECT) -> std::io::Result<()> {
        if self.owns() {
            let popup = self.popup();
            let target = if popup.is_null() { self.win } else { popup };
            request_close(target, bounds)?;
        }
        Ok(())
    }

    fn bounds(&self, tv: &Tv) -> Option<RECT> {
        if !self.owns() || !tv.placement.is_visible_on_tv() {
            return None;
        }
        let mut r = RECT::default();
        let p = tv.window.inner_position().ok()?;
        let size = tv.window.inner_size();
        unsafe {
            if (!self.uses_overlay() && GetForegroundWindow() != self.win)
                || IsWindowVisible(self.win) == 0
                || IsIconic(self.win) != 0
                || GetWindowRect(self.win, &mut r) == 0
            {
                return None;
            }
        }
        r.left = r.left.max(p.x) + 6;
        r.top = r.top.max(p.y) + 6;
        r.right = r.right.min(p.x + size.width as i32) - 6;
        r.bottom = r.bottom.min(p.y + size.height as i32) - 6;
        (r.right > r.left && r.bottom > r.top).then_some(r)
    }
    pub fn motion(&mut self, tv: &Tv, [dx, dy, _, sy]: [i32; 4]) {
        let Some(r) = self.bounds(tv) else { return };
        self.pos.x = (self.pos.x + dx).clamp(r.left, r.right);
        self.pos.y = (self.pos.y + dy).clamp(r.top, r.bottom);
        unsafe {
            let child = WindowFromPoint(self.pos);
            if GetAncestor(child, GA_ROOT) != self.win {
                return;
            }
            self.moved = SetCursorPos(self.pos.x, self.pos.y) != 0;
            self.wheel -= sy;
            if self.wheel.abs() >= 80 {
                let ticks = self.wheel / 80;
                self.wheel %= 80;
                PostMessageW(
                    child,
                    WM_MOUSEWHEEL,
                    ((ticks * 120) as u16 as usize) << 16,
                    pack(self.pos),
                );
            }
        }
    }
    pub fn click(&self, tv: &Tv) {
        // A foreground change never redirects a click to another application.
        // Overlay clients receive clicks only after checking the window under the cursor.
        if self.owns()
            && tv.placement.is_visible_on_tv()
            && unsafe { GetForegroundWindow() != self.win }
        {
            unsafe {
                SetForegroundWindow(self.win);
            }
            if !self.uses_overlay() {
                return;
            }
        }
        let Some(r) = self.bounds(tv) else { return };
        let pt = self.pos;
        if pt.x < r.left || pt.x > r.right || pt.y < r.top || pt.y > r.bottom {
            return;
        }
        unsafe {
            let mut actual = POINT::default();
            if GetCursorPos(&mut actual) == 0 || actual.x != pt.x || actual.y != pt.y {
                SetCursorPos(pt.x, pt.y);
                return;
            }
            click_at(self.win, pt);
        }
    }
    pub fn key(&self, tv: &Tv, key: &str) {
        if self.bounds(tv).is_none() {
            return;
        }
        unsafe {
            let mut gui = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            let thread = GetWindowThreadProcessId(self.win, null_mut());
            if thread == 0
                || GetGUIThreadInfo(thread, &mut gui) == 0
                || GetAncestor(gui.hwndFocus, GA_ROOT) != self.win
            {
                return;
            }
            let code = match key {
                "⌫" => 8,
                "Escape" => 27,
                "Tab" => 9,
                "ArrowUp" => 38,
                "ArrowDown" => 40,
                "ArrowLeft" => 37,
                "ArrowRight" => 39,
                _ => 0,
            };
            if code != 0 {
                PostMessageW(gui.hwndFocus, WM_KEYDOWN, code, 1);
                PostMessageW(gui.hwndFocus, WM_KEYUP, code, 0xc0000001u32 as isize);
            } else if key.chars().count() == 1 {
                for ch in key.encode_utf16() {
                    PostMessageW(gui.hwndFocus, WM_CHAR, ch as usize, 1);
                }
            }
        }
    }
}
pub(crate) fn click_at(root: HWND, mut pt: POINT) {
    unsafe {
        let child = WindowFromPoint(pt);
        if child.is_null() || GetAncestor(child, GA_ROOT) != root {
            return;
        }
        if child == root {
            let screen_point = pack(pt);
            let mut hit = 0;
            if SendMessageTimeoutW(
                root,
                WM_NCHITTEST,
                0,
                screen_point,
                SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                50,
                &mut hit,
            ) == 0
                || WindowFromPoint(pt) != root
            {
                return;
            }
            if hit == HTMINBUTTON as usize {
                minimize_window(root);
                return;
            }
            if hit == HTCLOSE as usize {
                let menu = GetSystemMenu(root, 0);
                if !menu.is_null()
                    && GetMenuState(menu, SC_CLOSE, MF_BYCOMMAND) & (MF_DISABLED | MF_GRAYED) == 0
                {
                    PostMessageW(root, WM_SYSCOMMAND, SC_CLOSE as usize, screen_point);
                }
                return;
            }
        }
        if ScreenToClient(child, &mut pt) == 0 {
            return;
        }
        PostMessageW(child, WM_LBUTTONDOWN, 1, pack(pt));
        PostMessageW(child, WM_LBUTTONUP, 0, pack(pt));
    }
}
pub(crate) fn request_close(window: HWND, bounds: RECT) -> std::io::Result<()> {
    if window.is_null() || crate::game::input_rect(window, bounds).is_none() {
        return Ok(());
    }
    post_close(window)
}

// Minimized windows have no usable screen rectangle. Callers verify ownership.
pub(crate) fn request_parked_close(window: HWND) -> std::io::Result<()> {
    if window.is_null() || unsafe { IsIconic(window) == 0 && IsWindowVisible(window) != 0 } {
        return Ok(());
    }
    post_close(window)
}

fn post_close(window: HWND) -> std::io::Result<()> {
    if unsafe { PostMessageW(window, WM_CLOSE, 0, 0) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

pub(crate) fn minimize_window(window: HWND) -> bool {
    // Let Windows change the window state even if the client handles SC_MINIMIZE itself.
    unsafe { ShowWindowAsync(window, SW_SHOWMINNOACTIVE) != 0 }
}

fn pack(p: POINT) -> isize {
    (p.x as u16 as isize) | ((p.y as u16 as isize) << 16)
}
impl Drop for Session {
    fn drop(&mut self) {
        self.restore_region();
        unsafe {
            let mut pt = POINT::default();
            if self.moved && GetCursorPos(&mut pt) != 0 && pt.x == self.pos.x && pt.y == self.pos.y
            {
                SetCursorPos(self.original.x, self.original.y);
            }
            if self.owns() {
                if !self.was_topmost {
                    SetWindowPos(
                        self.win,
                        HWND_NOTOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                    );
                }
                if self.name == "VODKA" {
                    if IsWindowVisible(self.win) != 0 {
                        ShowWindow(self.win, SW_MINIMIZE);
                    }
                    return;
                }
                if !self.visible || IsWindowVisible(self.win) == 0 {
                    self.prior.showCmd = SW_HIDE as u32;
                } else if IsIconic(self.win) != 0 {
                    self.prior.showCmd = SW_SHOWMINNOACTIVE as u32;
                }
                SetWindowPlacement(self.win, &self.prior);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minimize_restore_and_close_only_inside_target_bounds() {
        use windows_sys::core::w;
        // Off-screen fixture owned by this test thread. No user windows involved.
        unsafe {
            let win = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("PCstation close test"),
                WS_POPUP,
                -20000,
                -20000,
                64,
                64,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            assert!(!win.is_null());
            ShowWindow(win, SW_SHOWNOACTIVATE);
            let mut bounds = RECT::default();
            assert_ne!(GetWindowRect(win, &mut bounds), 0);
            let mut msg = MSG::default();
            let mut session = Session::new("Test", PathBuf::new());
            session.win = win;
            GetWindowThreadProcessId(win, &mut session.pid);
            assert!(!session.minimize_on_tv(RECT::default()));
            assert!(session.minimize_on_tv(bounds));
            while PeekMessageW(&mut msg, win, 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
            assert_ne!(IsIconic(win), 0);
            assert!(session.minimized());
            assert_ne!(IsWindow(win), 0);
            session.pid += 1;
            session.close_parked().unwrap();
            assert_eq!(
                PeekMessageW(&mut msg, win, WM_CLOSE, WM_CLOSE, PM_REMOVE),
                0
            );
            session.pid -= 1;
            session.close_parked().unwrap();
            assert_ne!(
                PeekMessageW(&mut msg, win, WM_CLOSE, WM_CLOSE, PM_REMOVE),
                0
            );
            assert_ne!(IsIconic(win), 0);
            // Simulate a cancelled close, then check the normal visible-window path.
            ShowWindow(win, SW_SHOWNOACTIVATE);
            assert_eq!(IsIconic(win), 0);
            session.close_parked().unwrap();
            assert_ne!(GetWindowRect(win, &mut bounds), 0);
            request_close(win, RECT::default()).unwrap();
            assert_eq!(
                PeekMessageW(&mut msg, win, WM_CLOSE, WM_CLOSE, PM_REMOVE),
                0
            );
            request_close(win, bounds).unwrap();
            assert_ne!(
                PeekMessageW(&mut msg, win, WM_CLOSE, WM_CLOSE, PM_REMOVE),
                0
            );
            assert_eq!(IsIconic(win), 0);
            DispatchMessageW(&msg);
            assert_eq!(IsWindow(win), 0);
            assert!(!session.can_resume());
        }
    }

    #[test]
    fn vodka_uses_native_overlay() {
        assert!(Session::new("VODKA", PathBuf::new()).uses_overlay());
    }
    #[test]
    fn qt_filters_service_windows() {
        for c in ["Qt6121QWindowIcon", "Qt6112QWindowIcon", "Qt6QWindowIcon"] {
            assert!(qt_main_class(c))
        }
        for c in [
            "Qt6121TrayIconMessageWindowClass",
            "Qt6121ThemeChangeObserverWindow",
            "Qt6112ScreenChangeObserverWindow",
            "_q_titlebar",
            "Qt6121QWindowToolSaveBits",
            "QtFakeQWindowIcon",
        ] {
            assert!(!qt_main_class(c))
        }
    }
    #[test]
    #[ignore = "checks desktop installations without opening them"]
    fn installed_apps() {
        let programs = installed();
        assert!(!programs.is_empty());
        for (name, path) in programs {
            let win = find(&path);
            assert!(!win.is_null() && is_main(win), "{name}");
            eprintln!("{name}: main window {}", win as usize);
            assert!(crate::art::icon(&path).is_some());
        }
    }
}

#[cfg(test)]
mod desktop_check {
    use super::*;
    use crate::{Action, display, settings, topology, tv_window::TvWindow};
    use tao::{
        event_loop::EventLoopBuilder, platform::windows::EventLoopBuilderExtWindows,
        window::WindowBuilder,
    };

    fn wait_for_windows() {
        std::thread::sleep(Duration::from_millis(100));
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    fn window_info(window: HWND) -> (u32, String, String) {
        let mut pid = 0;
        let mut class = [0; 128];
        let mut title = [0; 256];
        unsafe {
            GetWindowThreadProcessId(window, &mut pid);
            let cn = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
            let tn = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32);
            (
                pid,
                String::from_utf16_lossy(&class[..cn as usize]),
                String::from_utf16_lossy(&title[..tn as usize]),
            )
        }
    }

    #[test]
    #[ignore = "temporarily places running desktop clients on the configured TV"]
    fn check_tv_clients() {
        check_clients(false);
    }

    #[test]
    #[ignore = "opens the configured VODKA launcher on the TV, without starting the game"]
    fn check_vodka() {
        check_clients(true);
    }

    fn check_backdrop_before_poll(session: &Session, tv: &Tv) {
        let area = Session::target(tv).unwrap();
        let center = POINT {
            x: (area.left + area.right) / 2,
            y: (area.top + area.bottom) / 2,
        };
        unsafe {
            ShowWindow(session.win, SW_HIDE);
            let exposed = GetAncestor(WindowFromPoint(center), GA_ROOT);
            ShowWindow(session.win, SW_SHOWNA);
            assert_eq!(
                exposed,
                tv.window.hwnd() as HWND,
                "backdrop uncovered for {}: {:?}",
                session.name,
                window_info(exposed)
            );
        }
    }

    fn check_clients(vodka: bool) {
        let check_cursor = std::env::var_os("PCSTATION_BACKDROP_ONLY").is_none();
        let events = EventLoopBuilder::<Action>::with_user_event()
            .with_any_thread(true)
            .build();
        let probe = WindowBuilder::new()
            .with_visible(false)
            .build(&events)
            .unwrap();
        let path = settings::load().unwrap().tv_path.unwrap();
        let source = topology::active_source(&path).unwrap().unwrap();
        let displays = display::connected(&probe);
        let display = displays
            .iter()
            .find(|d| !d.primary && d.id == source)
            .unwrap();
        let window = WindowBuilder::new()
            .with_title("PCstation TV check")
            .with_visible(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_position(display.handle.position())
            .with_inner_size(display.handle.size())
            .build(&events)
            .unwrap();
        let placement = TvWindow::new(window.hwnd() as _, events.create_proxy()).unwrap();
        placement.assign(display, &path);
        let mut tv = Tv {
            placement,
            ui: wry::WebViewBuilder::new()
                .with_html("<body style='background:#101820'>")
                .build(&window)
                .unwrap(),
            window,
            browsers: Default::default(),
            active_tab: Default::default(),
            music_site: false,
            music_video: false,
            pending_track: None,
            keyboard: false,
            google_prompt: false,
            google_offer_shown: false,
            cursor: None,
            display: source,
        };
        tv.placement.show(false).unwrap();
        if vodka {
            let config = settings::load().unwrap();
            let game = config
                .games
                .iter()
                .find(|g| {
                    g.executable
                        .file_name()
                        .is_some_and(|s| s.eq_ignore_ascii_case("vodka-launcher.exe"))
                })
                .unwrap();
            assert!(game.arguments.is_empty());
            let area = tv.placement.checked_bounds().unwrap();
            let mut running = crate::game::RunningGame::spawn(
                game,
                tv.display.clone(),
                (area.left, area.top),
                false,
            )
            .unwrap();
            for _ in 0..100 {
                wait_for_windows();
                assert!(!running.follow_game(), "mistook launcher for game");
                let w = running.launcher_window();
                if w.is_null() {
                    continue;
                }
                let mut session = Session::launcher(w, &tv).unwrap();
                for kb in [false, true, false] {
                    tv.keyboard = kb;
                    session.resize(&tv).unwrap();
                    for _ in 0..15 {
                        wait_for_windows();
                        assert!(session.poll(&tv).unwrap());
                    }
                    let r = Session::target(&tv).unwrap();
                    let hit =
                        |x, y| unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
                    let x = (r.left + r.right) / 2;
                    assert_eq!(hit(x, r.bottom - 25), w, "VODKA covered");
                    if kb {
                        assert_eq!(hit(x, r.bottom + 70), tv.window.hwnd() as HWND);
                    } else if check_cursor {
                        let before = session.pos.x;
                        session.motion(&tv, [19, 0, 0, 0]);
                        let mut pt = POINT::default();
                        assert_ne!(unsafe { GetCursorPos(&mut pt) }, 0);
                        assert_eq!(pt.x, before + 19);
                        assert_eq!(hit(pt.x, pt.y), w);
                    }
                }
                check_backdrop_before_poll(&session, &tv);
                running.placed_window = w;
                drop(session);
                assert_ne!(unsafe { IsIconic(w) }, 0);
                running.restore_on(&display.handle);
                assert_eq!(running.launcher_window(), w);
                let mut resumed = Session::launcher(w, &tv).unwrap();
                assert!(resumed.poll(&tv).unwrap());
                if check_cursor {
                    resumed.motion(&tv, [12, 6, 0, 20]);
                    assert_eq!(resumed.wheel, -20);
                }
                drop(resumed);
                if running.owns_window() {
                    unsafe {
                        PostMessageW(w, WM_CLOSE, 0, 0);
                    }
                }
                return;
            }
            panic!("VODKA window missing");
        }
        for (name, path) in installed() {
            if std::env::var_os("PCSTATION_TELEGRAM_TEST").is_some() && name != "Telegram" {
                continue;
            }
            if std::env::var_os("PCSTATION_HAPP_TEST").is_some() && name != "HAPP" {
                continue;
            }
            let existing = find(&path);
            assert!(
                !existing.is_null() && is_main(existing),
                "{name} not running"
            );
            let original_order =
                unsafe { GetWindowLongW(existing, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST };
            let mut session = Session::start(name, path, &tv).unwrap();
            for kb in [false, true, false] {
                tv.keyboard = kb;
                session.resize(&tv).unwrap();
                if session.ready() {
                    // Reproduce PCstation coming to the front while the pad
                    // opens a minimized client without a mouse activation.
                    unsafe {
                        SetWindowPos(
                            tv.window.hwnd() as HWND,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                        );
                    }
                }
                for _ in 0..20 {
                    wait_for_windows();
                    assert!(session.poll(&tv).unwrap(), "{name} closed");
                }
                let rect = Session::target(&tv).unwrap();
                let mut actual = RECT::default();
                unsafe {
                    GetWindowRect(session.win, &mut actual);
                    let center = POINT {
                        x: (rect.left + rect.right) / 2,
                        y: (rect.top + rect.bottom) / 2,
                    };
                    let root = GetAncestor(WindowFromPoint(center), GA_ROOT);
                    eprintln!(
                        "{name} keyboard={kb} expected={:?} actual={:?} hit={} foreground={}",
                        (rect.left, rect.top, rect.right, rect.bottom),
                        (actual.left, actual.top, actual.right, actual.bottom),
                        root == session.win,
                        GetForegroundWindow() == session.win
                    );
                    assert!(session.ready() && is_main(session.win));
                    assert_eq!(root, session.win);
                    if !kb {
                        if name == "Telegram" {
                            for offset in [-250, 0, 250] {
                                let bottom = POINT {
                                    x: center.x + offset,
                                    y: rect.bottom - 24,
                                };
                                assert_eq!(
                                    GetAncestor(WindowFromPoint(bottom), GA_ROOT),
                                    session.win,
                                    "taskbar covering Telegram"
                                );
                            }
                        }
                        if check_cursor {
                            let before = session.pos.x;
                            session.motion(&tv, [19, 0, 0, 0]);
                            let mut pt = POINT::default();
                            assert_ne!(GetCursorPos(&mut pt), 0);
                            assert_eq!(pt.x, before + 19, "{name} stick motion");
                            assert_eq!(GetAncestor(WindowFromPoint(pt), GA_ROOT), session.win);
                        }
                    }
                    if kb {
                        let lower = POINT {
                            x: center.x,
                            y: rect.bottom + 70,
                        };
                        assert_eq!(
                            GetAncestor(WindowFromPoint(lower), GA_ROOT),
                            tv.window.hwnd() as HWND,
                            "keyboard covered in {name}"
                        );
                    }
                }
            }
            check_backdrop_before_poll(&session, &tv);
            drop(session);
            assert_eq!(
                unsafe { GetWindowLongW(existing, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST },
                original_order
            );
        }
    }
}
