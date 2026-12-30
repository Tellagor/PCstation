use crate::controller::Command;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    UI::{
        Input::{KeyboardAndMouse::*, XboxController::*},
        WindowsAndMessaging::*,
    },
};

pub struct Menu {
    enabled: Option<bool>,
    held: Option<(u16, Instant)>,
}
fn scan(command: Command) -> u16 {
    match command {
        Command::Left => 0x4b,
        Command::Right => 0x4d,
        Command::Up => 0x48,
        Command::Down => 0x50,
        Command::Confirm => 0x1c,
        Command::Back => 0x0e,
        Command::Square => 1,
        Command::Triangle => 0x39,
        Command::Open
        | Command::MinimizeWindow
        | Command::CloseWindow
        | Command::Voice
        | Command::MusicChord(_)
        | Command::Music(_) => 0,
    }
}
fn send(code: u16, up: bool) -> bool {
    let mut flags = KEYEVENTF_SCANCODE;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if code >= 0x48 {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wScan: code,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) == 1 }
}
impl Menu {
    pub fn new() -> Self {
        Self {
            enabled: None,
            held: None,
        }
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.held.map(|(_, time)| time)
    }
    pub fn release(&mut self) {
        if let Some((code, _)) = self.held.take() {
            send(code, true);
        }
    }
    pub fn press(&mut self, win: HWND, tv: RECT, command: Command) {
        let mut r = RECT::default();
        unsafe {
            if win.is_null()
                || GetForegroundWindow() != win
                || IsIconic(win) != 0
                || IsWindowVisible(win) == 0
                || GetWindowRect(win, &mut r) == 0
                || r.left < tv.left - 12
                || r.top < tv.top - 12
                || r.right > tv.right + 12
                || r.bottom > tv.bottom + 12
            {
                return;
            }
        }
        let enabled = self.enabled.unwrap_or_else(|| {
            !(0..4).any(|i| unsafe { XInputGetState(i, &mut XINPUT_STATE::default()) == 0 })
        });
        self.release();
        if command == Command::Open {
            self.enabled = Some(!enabled);
            return;
        }
        let code = scan(command);
        if enabled && unsafe { GetForegroundWindow() == win } && send(code, false) {
            self.held = Some((code, Instant::now() + Duration::from_millis(85)));
        }
    }
}
impl Drop for Menu {
    fn drop(&mut self) {
        self.release();
    }
}
#[test]
fn menu_keys() {
    assert_eq!(scan(Command::Confirm), 0x1c);
    assert_eq!(scan(Command::Back), 0x0e);
    assert_eq!(scan(Command::Square), 1);
    assert_eq!(scan(Command::Open), 0);
    for cmd in [Command::Left, Command::Right, Command::Up, Command::Down] {
        assert!(scan(cmd) >= 0x48);
    }
}
