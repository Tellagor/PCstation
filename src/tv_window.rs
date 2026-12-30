use std::{
    cell::{Cell, RefCell},
    io,
    mem::size_of,
    ptr,
};
use tao::event_loop::EventLoopProxy;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MONITORINFOEXW, MonitorFromRect,
    },
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongW, GetWindowRect, HWND_NOTOPMOST, HWND_TOPMOST,
            IsWindowVisible, MONITORINFOF_PRIMARY, SW_HIDE, SWP_HIDEWINDOW, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, ShowWindow,
            WINDOWPOS, WM_DISPLAYCHANGE, WM_WINDOWPOSCHANGED, WM_WINDOWPOSCHANGING, WS_EX_TOPMOST,
        },
    },
};

use crate::{Action, display::Display, topology};

const SUBCLASS: usize = 1;

struct Placement {
    target: String,
    source: String,
    bounds: RECT,
}

impl Placement {
    fn matches_monitor(&self, bounds: RECT) -> bool {
        if !same_bounds(bounds, self.bounds) {
            return false;
        }
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // Use the physical rect and a fresh GDI lookup; a monitor handle can change after HDMI reconnects.
        let read = unsafe {
            let monitor = MonitorFromRect(&bounds, MONITOR_DEFAULTTONULL);
            !monitor.is_null()
                && GetMonitorInfoW(
                    monitor,
                    (&mut info as *mut MONITORINFOEXW).cast::<MONITORINFO>(),
                ) != 0
        };
        if !read
            || info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0
            || !same_bounds(bounds, info.monitorInfo.rcMonitor)
        {
            return false;
        }
        let len = info
            .szDevice
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(info.szDevice.len());
        self.source
            .encode_utf16()
            .eq(info.szDevice[..len].iter().copied())
    }
}

pub struct TvWindow {
    hwnd: HWND,
    placement: Box<Guard>,
}

struct Guard {
    desired: RefCell<Option<Placement>>,
    armed: Cell<bool>,
    backdrop: Cell<bool>,
    app_overlay: Cell<bool>,
    proxy: EventLoopProxy<Action>,
}

impl TvWindow {
    pub fn new(hwnd: HWND, proxy: EventLoopProxy<Action>) -> io::Result<Self> {
        let placement = Box::new(Guard {
            desired: RefCell::new(None),
            armed: Cell::new(false),
            backdrop: Cell::new(false),
            app_overlay: Cell::new(false),
            proxy,
        });
        // The guard is owned by TvWindow and unsubclassed before either it or the HWND is dropped.
        if unsafe {
            SetWindowSubclass(
                hwnd,
                Some(subclass),
                SUBCLASS,
                (&*placement as *const Guard) as usize,
            )
        } == 0
        {
            return Err(io::Error::other("Не удалось установить защиту ТВ-окна"));
        }
        Ok(Self { hwnd, placement })
    }

    pub fn assign(&self, display: &Display, target: &str) {
        self.hide();
        let origin = display.handle.position();
        let size = display.handle.size();
        *self.placement.desired.borrow_mut() = Some(Placement {
            target: target.to_owned(),
            source: display.id.clone(),
            bounds: RECT {
                left: origin.x,
                top: origin.y,
                right: origin.x + size.width as i32,
                bottom: origin.y + size.height as i32,
            },
        });
    }

    pub fn hide(&self) {
        self.placement.armed.set(false);
        unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }

    pub fn set_backdrop(&self, backdrop: bool) {
        self.placement.backdrop.set(backdrop);
    }

    pub fn set_app_overlay(&self, active: bool) {
        self.placement.app_overlay.set(active);
    }

    pub fn is_visible_on_tv(&self) -> bool {
        self.placement.armed.get()
            && self.placement.valid(window_bounds(self.hwnd))
            && unsafe { IsWindowVisible(self.hwnd) } != 0
    }

    pub fn keep_above_desktop(&self) -> io::Result<()> {
        self.checked_bounds()?;
        unsafe {
            if GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0
                && SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                ) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    pub fn checked_bounds(&self) -> io::Result<RECT> {
        let bounds = {
            let desired = self.placement.desired.borrow();
            let place = desired.as_ref().ok_or_else(unavailable)?;
            if topology::active_source(&place.target)?.as_deref() != Some(&place.source)
                || !place.matches_monitor(place.bounds)
            {
                drop(desired);
                self.hide();
                return Err(unavailable());
            }
            place.bounds
        };
        Ok(bounds)
    }
    pub fn show(&self, topmost: bool) -> io::Result<()> {
        let bounds = self.checked_bounds()?;
        self.hide();
        // Size and move the hidden window before arming visibility. No fullscreen toggle or restore rect.
        // A first move across DPI boundaries can trigger a synchronous resize by the windowing library.
        for _ in 0..2 {
            let moved = unsafe {
                SetWindowPos(
                    self.hwnd,
                    ptr::null_mut(),
                    bounds.left,
                    bounds.top,
                    bounds.right - bounds.left,
                    bounds.bottom - bounds.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            if moved == 0 {
                return Err(io::Error::last_os_error());
            }
            if self.placement.valid(window_bounds(self.hwnd)) {
                break;
            }
        }
        if !self.placement.valid(window_bounds(self.hwnd)) {
            return Err(io::Error::other(format!(
                "Лаунчер скрыт: Windows разместила окно вне границ ТВ. Окно: {:?}. ТВ: {:?}.",
                window_bounds(self.hwnd).map(rect_coords),
                rect_coords(bounds)
            )));
        }
        {
            let desired = self.placement.desired.borrow();
            let place = desired.as_ref().ok_or_else(unavailable)?;
            if topology::active_source(&place.target)?.as_deref() != Some(&place.source) {
                return Err(unavailable());
            }
        }
        self.placement.armed.set(true);
        let order = if topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let shown = unsafe {
            SetWindowPos(
                self.hwnd,
                order,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
        if shown == 0 || !self.is_visible_on_tv() {
            self.hide();
            return Err(unavailable());
        }
        Ok(())
    }
}

impl Drop for TvWindow {
    fn drop(&mut self) {
        unsafe { RemoveWindowSubclass(self.hwnd, Some(subclass), SUBCLASS) };
    }
}

impl Guard {
    fn valid(&self, bounds: Option<RECT>) -> bool {
        self.desired
            .borrow()
            .as_ref()
            .is_some_and(|place| bounds.is_some_and(|bounds| place.matches_monitor(bounds)))
    }

    fn invalidate(&self) {
        if self.armed.replace(false) {
            let _ = self.proxy.send_event(Action::TvPlacementLost);
        }
    }
}

fn same_bounds(first: RECT, second: RECT) -> bool {
    rect_coords(first) == rect_coords(second)
}

fn rect_coords(rect: RECT) -> (i32, i32, i32, i32) {
    (rect.left, rect.top, rect.right, rect.bottom)
}

fn window_bounds(hwnd: HWND) -> Option<RECT> {
    let mut bounds = RECT::default();
    (unsafe { GetWindowRect(hwnd, &mut bounds) } != 0).then_some(bounds)
}

fn proposed_bounds(current: RECT, change: &WINDOWPOS) -> Option<RECT> {
    let (left, top) = if change.flags & SWP_NOMOVE != 0 {
        (current.left, current.top)
    } else {
        (change.x, change.y)
    };
    let (width, height) = if change.flags & SWP_NOSIZE != 0 {
        (
            current.right.checked_sub(current.left)?,
            current.bottom.checked_sub(current.top)?,
        )
    } else {
        (change.cx, change.cy)
    };
    Some(RECT {
        left,
        top,
        right: left.checked_add(width)?,
        bottom: top.checked_add(height)?,
    })
}

fn unavailable() -> io::Error {
    io::Error::other(
        "Лаунчер скрыт: Windows не подтвердила полноэкранное размещение на выбранном телевизоре.",
    )
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // comctl32 passes our live guard pointer and, for WM_WINDOWPOSCHANGING, a writable WINDOWPOS.
    let guard = unsafe { &*(data as *const Guard) };
    if message == windows_sys::Win32::UI::WindowsAndMessaging::WM_MOUSEACTIVATE {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MA_NOACTIVATE, MA_NOACTIVATEANDEAT};
        if guard.backdrop.get() {
            return MA_NOACTIVATEANDEAT as LRESULT;
        }
        if guard.app_overlay.get() {
            return MA_NOACTIVATE as LRESULT;
        }
    }
    if message == WM_WINDOWPOSCHANGING && lparam != 0 {
        let change = unsafe { &mut *(lparam as *mut WINDOWPOS) };
        if change.flags & SWP_HIDEWINDOW == 0 {
            if guard.armed.get()
                && !guard
                    .valid(window_bounds(hwnd).and_then(|current| proposed_bounds(current, change)))
            {
                guard.invalidate();
                change.flags |= SWP_HIDEWINDOW;
            }
            if !guard.armed.get() {
                change.flags &= !SWP_SHOWWINDOW;
            }
        }
    } else if guard.armed.get()
        && (message == WM_DISPLAYCHANGE
            || (message == WM_WINDOWPOSCHANGED && !guard.valid(window_bounds(hwnd))))
    {
        guard.invalidate();
        unsafe { ShowWindow(hwnd, SW_HIDE) };
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tao::{
        event_loop::EventLoopBuilder,
        platform::windows::{EventLoopBuilderExtWindows, WindowExtWindows},
        window::WindowBuilder,
    };

    #[test]
    #[ignore = "temporarily uses the configured secondary display in the Windows desktop session"]
    fn keeps_a_window_off_the_primary_when_windows_moves_and_shrinks_it() {
        let name = std::env::var("PCSTATION_CHECK_TV").unwrap();
        let events = EventLoopBuilder::<Action>::with_user_event()
            .with_any_thread(true)
            .build();
        let window = WindowBuilder::new()
            .with_visible(false)
            .with_decorations(false)
            .with_resizable(false)
            .build(&events)
            .unwrap();
        let initial = crate::display::connected(&window);
        let primary = initial.iter().find(|display| display.primary).unwrap();
        let main = primary.handle.position();
        let physical = topology::target_for_source(&name).unwrap_or_else(|_| {
            crate::settings::load()
                .unwrap()
                .tv_path
                .expect("configure the TV in PCstation first")
        });
        struct Restore(String, Option<String>);
        impl Drop for Restore {
            fn drop(&mut self) {
                if let Some(physical) = &self.1 {
                    topology::detach(physical, &self.0).expect("restore desktop");
                }
            }
        }
        let _restore = Restore(
            primary.id.clone(),
            topology::active_source(&physical)
                .unwrap()
                .is_none()
                .then(|| physical.clone()),
        );
        topology::attach(&physical).unwrap();
        let source = topology::active_source(&physical).unwrap().unwrap();
        let displays = crate::display::connected(&window);
        let tv = displays
            .iter()
            .find(|display| !display.primary && display.id == source)
            .unwrap();
        let hwnd = window.hwnd() as HWND;
        let guard = TvWindow::new(hwnd, events.create_proxy()).unwrap();
        guard.assign(tv, &physical);
        show_when_ready(&guard);
        assert!(guard.is_visible_on_tv());

        // Reproduce the reported transition to a smaller window on the primary display.
        assert_ne!(
            unsafe {
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    main.x + 40,
                    main.y + 40,
                    640,
                    480,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )
            },
            0
        );
        assert_eq!(unsafe { IsWindowVisible(hwnd) }, 0);
        show_when_ready(&guard);
        assert!(guard.is_visible_on_tv());
    }

    fn show_when_ready(guard: &TvWindow) {
        for _ in 0..10 {
            if guard.show(false).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        guard.show(false).unwrap();
    }
}
