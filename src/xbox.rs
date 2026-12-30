use vigem_client::{Client, TargetId, XButtons as B, XGamepad, Xbox360Wired};
mod rumble;
pub(crate) use rumble::test_motors;

pub struct Pad {
    // Drop the feedback worker before unplugging the virtual controller.
    rumble: Option<rumble::Feedback>,
    device: Xbox360Wired<Client>,
    last: XGamepad,
}

impl Pad {
    pub fn connect() -> Result<Self, String> {
        let client = Client::connect().map_err(|e| {
            format!(
                "ViGEmBus недоступен ({e}). Установи драйвер или отключи Xbox 360 для этой игры."
            )
        })?;
        let mut device = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
        let last = XGamepad::default();
        device
            .plugin()
            .and_then(|_| device.wait_ready())
            .and_then(|_| device.update(&last))
            .map_err(|e| format!("Не удалось подключить виртуальный Xbox 360 ({e})."))?;
        let rumble = rumble::Feedback::start(&mut device);
        Ok(Self {
            device,
            last,
            rumble,
        })
    }
    pub fn set_output(&mut self, device: Option<(usize, bool)>) {
        if let Some(feedback) = &mut self.rumble {
            feedback.select(device);
        }
    }
    pub fn update(&mut self, state: XGamepad) -> Result<(), String> {
        if self.last != state {
            self.device
                .update(&state)
                .map_err(|e| format!("Потеряна связь с ViGEmBus ({e})."))?;
            self.last = state;
        }
        Ok(())
    }
}

fn axis(value: u8) -> i16 {
    match value {
        127 | 128 => 0,
        _ => (i32::from(value) * 257 - 32768) as i16,
    }
}

pub fn map(
    sticks: [u8; 4],
    triggers: [u8; 2],
    face: u8,
    extra: u8,
    touchpad_pressed: bool,
) -> XGamepad {
    if touchpad_pressed {
        return XGamepad::default();
    }
    let mut buttons = match face & 15 {
        0 => B::UP,
        1 => B::UP | B::RIGHT,
        2 => B::RIGHT,
        3 => B::RIGHT | B::DOWN,
        4 => B::DOWN,
        5 => B::DOWN | B::LEFT,
        6 => B::LEFT,
        7 => B::LEFT | B::UP,
        _ => 0,
    };
    for (bits, mask, button) in [
        (face, 0x10, B::X),
        (face, 0x20, B::A),
        (face, 0x40, B::B),
        (face, 0x80, B::Y),
        (extra, 1, B::LB),
        (extra, 2, B::RB),
        (extra, 0x10, B::BACK),
        (extra, 0x20, B::START),
        (extra, 0x40, B::LTHUMB),
        (extra, 0x80, B::RTHUMB),
    ] {
        if bits & mask != 0 {
            buttons |= button;
        }
    }
    XGamepad {
        buttons: B(buttons),
        left_trigger: triggers[0],
        right_trigger: triggers[1],
        thumb_lx: axis(sticks[0]),
        thumb_ly: axis(255 - sticks[1]),
        thumb_rx: axis(sticks[2]),
        thumb_ry: axis(255 - sticks[3]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mapping() {
        assert_eq!(map([128; 4], [0; 2], 8, 0, false), XGamepad::default());
        let pad = map([0, 0, 255, 255], [34, 240], 0x21, 0x91, false);
        assert_eq!(
            pad.buttons,
            B(B::A | B::UP | B::RIGHT | B::LB | B::BACK | B::RTHUMB)
        );
        assert_eq!(
            (pad.thumb_lx, pad.thumb_ly, pad.thumb_rx, pad.thumb_ry),
            (-32768, 32767, 32767, -32768)
        );
        assert_eq!((pad.left_trigger, pad.right_trigger), (34, 240));
        assert_eq!(map([0; 4], [255; 2], 0x18, 0, true), XGamepad::default());
    }

    #[test]
    #[ignore = "requires installed ViGEmBus, temporarily creates an XInput device"]
    fn live_xinput() {
        use windows_sys::Win32::UI::Input::XboxController::*;
        let read = |index| {
            let mut state = XINPUT_STATE::default();
            (unsafe { XInputGetState(index, &mut state) } == 0).then_some(state.Gamepad)
        };
        let free: Vec<_> = (0..4).filter(|&i| read(i).is_none()).collect();
        let mut pad = Pad::connect().unwrap();
        let wait = |check: &dyn Fn() -> bool| {
            for _ in 0..100 {
                if check() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            panic!("XInput timed out")
        };
        wait(&|| free.iter().any(|&i| read(i).is_some()));
        let index = *free.iter().find(|&&i| read(i).is_some()).unwrap();
        let sample = map([130, 128, 128, 126], [9, 12], 8, 0, false);
        pad.update(sample).unwrap();
        wait(&|| {
            read(index).is_some_and(|s| {
                s.sThumbLX == sample.thumb_lx
                    && s.sThumbRY == sample.thumb_ry
                    && s.bLeftTrigger == 9
                    && s.bRightTrigger == 12
            })
        });
        pad.update(XGamepad::default()).unwrap();
        wait(&|| read(index).is_some_and(|s| s.sThumbLX == 0 && s.bRightTrigger == 0));
        drop(pad);
        wait(&|| read(index).is_none());
        println!("XInput slot {index}: connected, input verified, released");
    }
}
