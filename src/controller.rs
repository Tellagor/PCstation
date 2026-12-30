use std::{
    io, mem, ptr, slice,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Devices::Bluetooth::{
        BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS, BluetoothFindDeviceClose,
        BluetoothFindFirstDevice, BluetoothFindNextDevice,
    },
    Foundation::{HANDLE, HWND},
    UI::{
        Input::{
            GetRawInputData, GetRawInputDeviceInfoW, GetRawInputDeviceList, HRAWINPUT, RAWHID,
            RAWINPUTDEVICE, RAWINPUTDEVICELIST, RAWINPUTHEADER, RID_DEVICE_INFO, RID_INPUT,
            RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RIDI_DEVICEINFO, RIDI_DEVICENAME, RIM_TYPEHID,
            RegisterRawInputDevices,
        },
        WindowsAndMessaging::{GIDC_ARRIVAL, GIDC_REMOVAL, MSG, WM_INPUT, WM_INPUT_DEVICE_CHANGE},
    },
};

const GENERIC_DESKTOP: u16 = 1;
const GAMEPAD: u16 = 5;
const SONY: u32 = 0x054c;
const DUALSENSE: u32 = 0x0ce6;
const DUALSENSE_EDGE: u32 = 0x0df2;
const INITIAL_REPEAT: Duration = Duration::from_millis(330);
const DIRECTION_REPEAT: Duration = Duration::from_millis(115);
const TOUCHPAD_TAP_LIMIT: Duration = Duration::from_millis(650);
const STICK_DEAD_ZONE: i16 = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Left,
    Right,
    Up,
    Down,
    Confirm,
    Triangle,
    Square,
    Back,
    Open,
    MinimizeWindow,
    CloseWindow,
    Voice,
    Music(&'static str),
    MusicChord(&'static str),
}

#[derive(Clone, Copy)]
pub enum Event {
    Xbox(vigem_client::XGamepad),
    Connected(bool),
    Navigate(Command),
    Motion([i32; 4]),
    Stick(Command),
}

#[derive(Default)]
pub struct RawInput {
    forward_xbox: bool,
    xbox_state: vigem_client::XGamepad,
    blocked_music: u8,
    window: HWND,
    device: Option<Device>,
    connected: bool,
    bluetooth: Option<Arc<Mutex<Option<bool>>>>,
    controls: Controls,
    packet: Vec<u32>,
}

impl RawInput {
    pub fn output_device(&self) -> Option<(usize, bool)> {
        self.device
            .filter(|_| self.connected)
            .map(|d| (d.handle as usize, d.bluetooth))
    }
    pub fn set_forwarding(&mut self, active: bool) {
        if !active {
            self.xbox_state = Default::default();
            self.blocked_music = 0;
        }
        self.forward_xbox = active;
    }
    pub fn register(&mut self, window: HWND) -> io::Result<()> {
        let registration = RAWINPUTDEVICE {
            usUsagePage: GENERIC_DESKTOP,
            usUsage: GAMEPAD,
            dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
            hwndTarget: window,
        };
        // The initialized registration lives until the synchronous call returns.
        if unsafe {
            RegisterRawInputDevices(&registration, 1, mem::size_of::<RAWINPUTDEVICE>() as u32)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        self.window = window;
        self.bluetooth = probe_bluetooth();
        Ok(())
    }

    pub fn refresh(&mut self) -> Option<Event> {
        self.refresh_devices(None)
    }

    fn refresh_devices(&mut self, removed: Option<HANDLE>) -> Option<Event> {
        let previous = self.device;
        if let Ok(devices) = available_devices() {
            self.device = choose_controller(devices, previous, removed);
        } else if previous.is_some_and(|device| Some(device.handle) == removed) {
            self.device = None;
        }
        let connected = self.device.is_some_and(|device| {
            !device.bluetooth
                || self
                    .bluetooth
                    .as_ref()
                    .and_then(|state| *state.lock().ok()?)
                    .unwrap_or(true)
        });
        let replaced = previous != self.device;
        let changed = self.connected != connected;
        self.connected = connected;
        if changed || replaced {
            self.blocked_music = 0;
            self.xbox_state = Default::default();
            self.controls = Controls::default();
        }
        (changed || (connected && replaced)).then_some(Event::Connected(connected))
    }

    pub fn message(&mut self, message: &MSG, mut emit: impl FnMut(Event)) {
        if self.window.is_null() || message.hwnd != self.window {
            return;
        }
        if message.message == WM_INPUT_DEVICE_CHANGE {
            let device = message.lParam as HANDLE;
            let event = match message.wParam as u32 {
                GIDC_ARRIVAL if is_controller(device) => self.refresh(),
                GIDC_REMOVAL if self.device.is_some_and(|current| current.handle == device) => {
                    self.refresh_devices(Some(device))
                }
                _ => None,
            };
            if let Some(event) = event {
                emit(event);
            }
        } else if message.message == WM_INPUT
            && self.connected
            && let Some(device) = self.device
        {
            self.read(message.lParam as HRAWINPUT, device.handle, emit);
        }
    }

    fn read(&mut self, input: HRAWINPUT, device: HANDLE, mut emit: impl FnMut(Event)) {
        let header_size = mem::size_of::<RAWINPUTHEADER>();
        let mut size = 0;
        // GetRawInputData first reports the required byte count, then fills DWORD-aligned storage.
        unsafe {
            if GetRawInputData(
                input,
                RID_INPUT,
                ptr::null_mut(),
                &mut size,
                header_size as u32,
            ) != 0
                || (size as usize) < header_size + mem::offset_of!(RAWHID, bRawData)
            {
                return;
            }
            self.packet.resize((size as usize).div_ceil(4), 0);
            let ptr = self.packet.as_mut_ptr();
            let written =
                GetRawInputData(input, RID_INPUT, ptr.cast(), &mut size, header_size as u32);
            if written == u32::MAX
                || written != size
                || size as usize > self.packet.len() * 4
                || (size as usize) < header_size + mem::offset_of!(RAWHID, bRawData)
            {
                return;
            }
            let header = ptr.cast::<RAWINPUTHEADER>().read_unaligned();
            if header.dwType != RIM_TYPEHID || header.hDevice != device {
                return;
            }
        }
        // Win32 wrote at most `size` bytes into this allocation. No Rust references to
        // the embedded RAWINPUT/RAWHID structures are needed to read the variable-length data.
        let bytes =
            unsafe { slice::from_raw_parts(self.packet.as_ptr().cast::<u8>(), size as usize) };
        let fields = &bytes[header_size..];
        let report_size = u32::from_ne_bytes(fields[0..4].try_into().unwrap()) as usize;
        let count = u32::from_ne_bytes(fields[4..8].try_into().unwrap()) as usize;
        if report_size == 0 {
            return;
        }
        for report in fields[mem::offset_of!(RAWHID, bRawData)..]
            .chunks_exact(report_size)
            .take(count)
        {
            if let Some(state) = Report::decode(report) {
                if self.forward_xbox {
                    let next = state.filtered_xbox(report, &mut self.blocked_music);
                    if next != self.xbox_state {
                        self.xbox_state = next;
                        emit(Event::Xbox(next));
                    }
                }
                let now = Instant::now();
                if let Some(delta) = self.controls.motion(state, now) {
                    emit(Event::Motion(delta));
                }
                self.controls.update(state, now, |command| {
                    if state.buttons & 15 >= 8
                        && matches!(
                            command,
                            Command::Left | Command::Right | Command::Up | Command::Down
                        )
                    {
                        emit(Event::Stick(command));
                    } else {
                        emit(Event::Navigate(command))
                    }
                });
            }
        }
    }
}

fn is_controller(device: HANDLE) -> bool {
    let mut size = mem::size_of::<RID_DEVICE_INFO>() as u32;
    let mut info = RID_DEVICE_INFO {
        cbSize: size,
        ..Default::default()
    };
    // The device handle is supplied by the Raw Input API, and info is an initialized output buffer.
    let read = unsafe {
        GetRawInputDeviceInfoW(
            device,
            RIDI_DEVICEINFO,
            (&mut info as *mut RID_DEVICE_INFO).cast(),
            &mut size,
        )
    };
    if read == u32::MAX || info.dwType != RIM_TYPEHID {
        return false;
    }
    let hid = unsafe { info.Anonymous.hid };
    hid.usUsagePage == GENERIC_DESKTOP
        && hid.usUsage == GAMEPAD
        && hid.dwVendorId == SONY
        && matches!(hid.dwProductId, DUALSENSE | DUALSENSE_EDGE)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Device {
    handle: HANDLE,
    bluetooth: bool,
}

fn choose_controller(
    devices: Vec<RAWINPUTDEVICELIST>,
    current: Option<Device>,
    removed: Option<HANDLE>,
) -> Option<Device> {
    let handles = devices
        .into_iter()
        .filter(|device| device.dwType == RIM_TYPEHID && Some(device.hDevice) != removed);
    if let Some(current) = current
        && handles
            .clone()
            .any(|device| device.hDevice == current.handle)
    {
        return Some(current);
    }
    handles
        .map(|device| device.hDevice)
        .find(|&handle| is_controller(handle))
        .map(|handle| Device {
            handle,
            bluetooth: bluetooth_hid(handle),
        })
}

fn available_devices() -> io::Result<Vec<RAWINPUTDEVICELIST>> {
    let mut count = 0;
    let entry_size = mem::size_of::<RAWINPUTDEVICELIST>() as u32;
    // A device can arrive between calls. Retry once with the updated list size.
    for _ in 0..2 {
        if unsafe { GetRawInputDeviceList(ptr::null_mut(), &mut count, entry_size) } != 0 {
            return Err(io::Error::last_os_error());
        }
        if count == 0 {
            return Ok(Vec::new());
        }
        let mut devices = vec![RAWINPUTDEVICELIST::default(); count as usize];
        let written =
            unsafe { GetRawInputDeviceList(devices.as_mut_ptr(), &mut count, entry_size) };
        if written != u32::MAX {
            devices.truncate(written as usize);
            return Ok(devices);
        }
    }
    Err(io::Error::last_os_error())
}

fn bluetooth_hid(device: HANDLE) -> bool {
    let Some(path) = hid_path(device as usize) else {
        return false;
    };
    let path = path.to_string_lossy().to_ascii_uppercase();
    path.contains("VID&0002054C") || path.contains("{00001124-")
}

pub fn hid_path(device: usize) -> Option<std::ffi::OsString> {
    use std::os::windows::ffi::OsStringExt;
    let device = device as HANDLE;
    let mut length = 0;
    // RIDI_DEVICENAME gives the buffer size in wide characters.
    unsafe {
        if GetRawInputDeviceInfoW(device, RIDI_DEVICENAME, ptr::null_mut(), &mut length) == u32::MAX
            || length == 0
        {
            return None;
        }
        let mut path = vec![0u16; length as usize];
        if GetRawInputDeviceInfoW(
            device,
            RIDI_DEVICENAME,
            path.as_mut_ptr().cast(),
            &mut length,
        ) == u32::MAX
        {
            return None;
        }
        let len = path.iter().position(|&x| x == 0).unwrap_or(path.len());
        Some(std::ffi::OsString::from_wide(&path[..len]))
    }
}

fn bluetooth_connected() -> Option<bool> {
    // A paired Bluetooth HID interface can still be enumerated while the controller is off.
    // Query the cached link state too, without starting radio discovery.
    let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: 1,
        fReturnRemembered: 1,
        fReturnConnected: 1,
        ..Default::default()
    };
    let mut info = BLUETOOTH_DEVICE_INFO {
        dwSize: mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    // Both structures have their required size fields set. The enumeration stays on this thread.
    unsafe {
        let search_handle = BluetoothFindFirstDevice(&search, &mut info);
        if search_handle.is_null() {
            return None;
        }
        let mut connected = None;
        loop {
            let length = info
                .szName
                .iter()
                .position(|&char| char == 0)
                .unwrap_or(info.szName.len());
            let name = String::from_utf16_lossy(&info.szName[..length]);
            if name.to_ascii_lowercase().contains("dualsense") {
                connected = Some(info.fConnected != 0);
                if connected == Some(true) {
                    break;
                }
            }
            if BluetoothFindNextDevice(search_handle, &mut info) == 0 {
                break;
            }
        }
        BluetoothFindDeviceClose(search_handle);
        connected
    }
}

fn probe_bluetooth() -> Option<Arc<Mutex<Option<bool>>>> {
    let state = Arc::new(Mutex::new(None));
    let worker_state = Arc::downgrade(&state);
    thread::Builder::new()
        .name("pcstation-bluetooth".into())
        .spawn(move || {
            while let Some(state) = worker_state.upgrade() {
                let connected = bluetooth_connected();
                if let Ok(mut state) = state.lock() {
                    *state = connected;
                }
                drop(state);
                thread::sleep(Duration::from_millis(250));
            }
        })
        .ok()?;
    Some(state)
}

#[derive(Clone, Copy)]
struct Report {
    x: u8,
    y: u8,
    right: [u8; 2],
    buttons: u8,
    touchpad_pressed: bool,
    extra: u8,
}

impl Report {
    // A chord must not turn into a shot or a shoulder press when the touchpad is released first.
    fn filtered_xbox(self, bytes: &[u8], blocked: &mut u8) -> vigem_client::XGamepad {
        let mut pad = self.xbox(bytes);
        if self.touchpad_pressed {
            *blocked |= self.extra & 0x4f;
            return pad;
        }
        let mut held = self.extra;
        if pad.left_trigger != 0 {
            held |= 4;
        }
        if pad.right_trigger != 0 {
            held |= 8;
        }
        *blocked &= held;
        if *blocked != 0 {
            pad = Self {
                extra: self.extra & !*blocked,
                ..self
            }
            .xbox(bytes);
            if *blocked & 4 != 0 {
                pad.left_trigger = 0;
            }
            if *blocked & 8 != 0 {
                pad.right_trigger = 0;
            }
        }
        pad
    }

    fn xbox(self, bytes: &[u8]) -> vigem_client::XGamepad {
        // The basic Bluetooth report puts L2/R2 after the buttons.
        let triggers = match (bytes[0], bytes.len()) {
            (1, 10 | 78) => 8,
            (1, 64) => 5,
            (0x31, 78) => 6,
            _ => return Default::default(),
        };
        crate::xbox::map(
            [self.x, self.y, self.right[0], self.right[1]],
            [bytes[triggers], bytes[triggers + 1]],
            self.buttons,
            self.extra,
            self.touchpad_pressed,
        )
    }
    fn decode(bytes: &[u8]) -> Option<Self> {
        // Sony report layouts, cross-checked against SDL_hidapi_ps5.c. Windows can pad
        // basic Bluetooth input to the full 78-byte report length.
        let (axis, buttons) = match (*bytes.first()?, bytes.len()) {
            (0x01, 10 | 78) => (1, 5),
            (0x01, 64) => (1, 8),
            (0x31, 78) => (2, 9),
            _ => return None,
        };
        Some(Self {
            x: bytes[axis],
            y: bytes[axis + 1],
            right: [bytes[axis + 2], bytes[axis + 3]],
            buttons: bytes[buttons],
            extra: bytes[buttons + 1],
            // Bit 0 is the PS button handled by Steam. Bit 1 is the physical click.
            touchpad_pressed: bytes[buttons + 2] & 0x02 != 0,
        })
    }

    fn direction(self) -> Option<Command> {
        match self.buttons & 0x0f {
            0 | 1 | 7 => return Some(Command::Up),
            2 => return Some(Command::Right),
            3..=5 => return Some(Command::Down),
            6 => return Some(Command::Left),
            _ => {}
        }
        let x = i16::from(self.x) - 128;
        let y = i16::from(self.y) - 128;
        if x.abs().max(y.abs()) <= STICK_DEAD_ZONE {
            return None;
        }
        Some(
            match (x.abs() >= y.abs(), x.is_negative(), y.is_negative()) {
                (true, true, _) => Command::Left,
                (true, false, _) => Command::Right,
                (false, _, true) => Command::Up,
                (false, _, false) => Command::Down,
            },
        )
    }
}

#[derive(Default)]
struct Controls {
    previous: Option<Report>,
    direction: Option<Command>,
    repeat_at: Option<Instant>,
    touchpad_down_at: Option<Instant>,
    volume_repeat: Option<(u8, bool, Instant)>,
    motion_at: Option<Instant>,
}

impl Controls {
    fn motion(&mut self, r: Report, now: Instant) -> Option<[i32; 4]> {
        let elapsed = self
            .motion_at
            .map_or(16, |t| now.duration_since(t).as_millis().min(35) as i32);
        if elapsed < 14 {
            return None;
        }
        self.motion_at = Some(now);
        let mut delta = [0; 4];
        for (i, v) in [r.x, r.y, r.right[0], r.right[1]].into_iter().enumerate() {
            let d = i32::from(v) - 128;
            let a = (d.abs() - 22).max(0);
            let max = if i < 2 { 1250 } else { 2200 };
            delta[i] = d.signum() * ((a * a * elapsed * max + 5500000) / 11000000);
        }
        (delta != [0; 4]).then_some(delta)
    }

    fn update(&mut self, report: Report, now: Instant, mut emit: impl FnMut(Command)) {
        let direction = report.direction();
        let Some(previous) = self.previous.replace(report) else {
            self.direction = direction;
            return;
        };

        let new_presses = report.buttons & !previous.buttons;
        let extra = report.extra & !previous.extra;
        if let Some((button, touchpad, _)) = self.volume_repeat
            && (touchpad != report.touchpad_pressed || report.extra & 12 != button)
        {
            self.volume_repeat = None;
        }
        if report.touchpad_pressed && !previous.touchpad_pressed {
            self.touchpad_down_at = Some(now);
        }
        if report.touchpad_pressed && new_presses & 0x90 != 0 {
            self.touchpad_down_at = None;
            // Prefer the reversible action when both face buttons arrive together.
            emit(if new_presses & 0x80 != 0 {
                Command::MinimizeWindow
            } else {
                Command::CloseWindow
            });
            return;
        }
        let short_touchpad = !report.touchpad_pressed
            && previous.touchpad_pressed
            && self
                .touchpad_down_at
                .take()
                .is_some_and(|down_at| now.duration_since(down_at) <= TOUCHPAD_TAP_LIMIT);
        let pressed = extra & if report.touchpad_pressed { 0x4f } else { 0x6f };
        let music_button = if pressed != 0 {
            Some(1u8 << pressed.trailing_zeros())
        } else {
            self.volume_repeat
                .and_then(|(button, _, deadline)| (now >= deadline).then_some(button))
        };
        if short_touchpad {
            emit(Command::Open);
        } else if let Some(button) = music_button
            && (report.touchpad_pressed || (new_presses & 0xf0 == 0 && extra & 0x80 == 0))
        {
            if report.touchpad_pressed {
                self.touchpad_down_at = None;
            }
            if matches!(button, 4 | 8) && report.extra & 12 == button {
                let delay = if pressed != 0 {
                    INITIAL_REPEAT
                } else {
                    Duration::from_millis(70)
                };
                self.volume_repeat = Some((button, report.touchpad_pressed, now + delay));
            }
            let key = match button {
                1 => "previous",
                2 => "next",
                4 => "quieter",
                8 => "louder",
                32 => "favorite",
                _ => "toggle",
            };
            emit(if report.touchpad_pressed {
                Command::MusicChord(key)
            } else {
                Command::Music(key)
            });
        } else if extra & 0x80 != 0 {
            emit(Command::Voice);
        } else if new_presses & 0x40 != 0 {
            emit(Command::Back);
        } else if new_presses & 0x20 != 0 {
            emit(Command::Confirm);
        } else if new_presses & 0x80 != 0 {
            emit(Command::Triangle);
        } else if new_presses & 0x10 != 0 {
            emit(Command::Square);
        } else if let Some(direction) = direction {
            if self.direction != Some(direction) {
                emit(direction);
                self.repeat_at = Some(now + INITIAL_REPEAT);
            } else if self.repeat_at.is_some_and(|repeat| now >= repeat) {
                emit(direction);
                self.repeat_at = Some(now + DIRECTION_REPEAT);
            }
        } else {
            self.repeat_at = None;
        }
        self.direction = direction;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a connected DualSense and ViGEmBus in an interactive session"]
    fn live_dualsense_xinput() {
        use windows_sys::Win32::UI::{Input::XboxController::*, WindowsAndMessaging::*};
        use windows_sys::core::w;
        let window = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                w!("PCstation input test"),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        assert!(!window.is_null());
        let mut input = RawInput::default();
        input.register(window).unwrap();
        input.refresh();
        input.set_forwarding(true);
        assert!(input.connected, "DualSense missing");
        let mut state = XINPUT_STATE::default();
        let free: Vec<_> = (0..4)
            .filter(|&i| unsafe { XInputGetState(i, &mut state) != 0 })
            .collect();
        let mut pad = crate::xbox::Pad::connect().unwrap();
        let start = Instant::now();
        let mut changes = 0;
        let mut reports = 0;
        let mut verified = 0;
        while start.elapsed() < Duration::from_secs(3) {
            let mut msg = MSG::default();
            while unsafe { PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
                if msg.message == WM_INPUT {
                    reports += 1;
                }
                input.message(&msg, |event| {
                    if let Event::Xbox(value) = event {
                        changes += 1;
                        pad.update(value).unwrap();
                        for &i in &free {
                            if unsafe { XInputGetState(i, &mut state) } == 0
                                && state.Gamepad.sThumbLX == value.thumb_lx
                                && state.Gamepad.sThumbRY == value.thumb_ry
                                && state.Gamepad.wButtons == value.buttons.raw
                            {
                                verified += 1;
                            }
                        }
                    }
                });
                unsafe {
                    DispatchMessageW(&msg);
                }
            }
            thread::sleep(Duration::from_millis(1));
        }
        unsafe {
            DestroyWindow(window);
        }
        println!(
            "HID reports {reports}, changes {changes}, XInput matches {verified}, Bluetooth {:?}",
            input.device.map(|d| d.bluetooth)
        );
        assert!(verified > 0);
    }

    #[test]
    fn recognizes_supported_packet_layouts() {
        for (id, length, axis, buttons) in [
            (1, 10, 1, 5),
            (1, 78, 1, 5),
            (1, 64, 1, 8),
            (0x31, 78, 2, 9),
        ] {
            let mut bytes = vec![0; length];
            bytes[0] = id;
            bytes[axis] = 128;
            bytes[axis + 1] = 230;
            bytes[axis + 2] = 60;
            bytes[axis + 3] = 240;
            bytes[buttons] = 0x28;
            bytes[buttons + 1] = 0x80;
            let trigger = if buttons == 5 { 8 } else { axis + 4 };
            bytes[trigger] = 37;
            bytes[trigger + 1] = 211;
            let report = Report::decode(&bytes).unwrap();
            let xbox = report.xbox(&bytes);
            assert_eq!((xbox.left_trigger, xbox.right_trigger), (37, 211));
            use vigem_client::XButtons as B;
            assert_eq!(xbox.buttons, B(B::A | B::RTHUMB));
            assert_ne!(report.extra & 0x80, 0);
            assert_eq!(report.direction(), Some(Command::Down));
            assert_eq!(report.buttons, 0x28);
            assert_eq!(report.right, [60, 240]);
            bytes[buttons + 2] = 0x01;
            let guide = Report::decode(&bytes).unwrap();
            assert!(!guide.touchpad_pressed);
            assert_eq!(guide.xbox(&bytes), xbox);
            bytes[buttons + 2] = 0x02;
            let click = Report::decode(&bytes).unwrap();
            assert!(click.touchpad_pressed);
            assert_eq!(click.xbox(&bytes), Default::default());
        }
        assert!(Report::decode(&[1, 0]).is_none());
        assert!(Report::decode(&[0x32; 78]).is_none());
    }

    #[test]
    fn music_chords_do_not_open_launcher_or_leak_into_xbox() {
        let mut bytes = [0u8; 64];
        bytes[0] = 1;
        bytes[1..5].fill(128);
        bytes[8] = 8;
        let now = Instant::now();
        for (mask, key) in [
            (1, "previous"),
            (2, "next"),
            (4, "quieter"),
            (8, "louder"),
            (64, "toggle"),
        ] {
            let mut controls = Controls::default();
            let mut blocked = 0;
            let mut events = Vec::new();
            for (ms, touchpad, button) in [
                (0, 0, 0),
                (5, 1, 0),
                (10, 1, mask),
                (20, 1, mask),
                (30, 0, mask),
                (40, 0, 0),
            ] {
                bytes[9] = button;
                bytes[10] = touchpad << 1;
                bytes[5] = if button == 4 { 220 } else { 0 };
                bytes[6] = if button == 8 { 220 } else { 0 };
                let report = Report::decode(&bytes).unwrap();
                assert!(report.filtered_xbox(&bytes, &mut blocked) == Default::default());
                controls.update(report, now + Duration::from_millis(ms), |e| events.push(e));
            }
            assert_eq!(events, [Command::MusicChord(key)]);
            assert_eq!(blocked, 0);
        }
    }

    #[test]
    fn held_touchpad_volume_repeats_until_either_button_is_released() {
        let mut controls = Controls::default();
        let mut events = Vec::new();
        let now = Instant::now();
        for (ms, touchpad_pressed, extra) in [
            (0, false, 0),
            (10, true, 8),
            (100, true, 8),
            (340, true, 8),
            (410, true, 8),
            (480, false, 8),
            (960, false, 8),
            (980, false, 0),
        ] {
            let report = Report {
                x: 128,
                y: 128,
                right: [128; 2],
                buttons: 8,
                touchpad_pressed,
                extra,
            };
            controls.update(report, now + Duration::from_millis(ms), |e| events.push(e));
        }
        assert_eq!(events, [Command::MusicChord("louder"); 3]);
    }

    #[test]
    fn music_shortcuts_fire_once_per_press() {
        let mut controls = Controls::default();
        let mut bytes = [0u8; 64];
        bytes[0] = 1;
        bytes[1..5].fill(128);
        bytes[8] = 8;
        for (mask, key) in [
            (1, "previous"),
            (2, "next"),
            (4, "quieter"),
            (8, "louder"),
            (32, "favorite"),
            (64, "toggle"),
        ] {
            let mut events = Vec::new();
            for value in [0, mask, mask, 0] {
                bytes[9] = value;
                controls.update(Report::decode(&bytes).unwrap(), Instant::now(), |event| {
                    events.push(event)
                });
            }
            assert_eq!(events, [Command::Music(key)]);
        }
    }

    #[test]
    fn confirms_once_per_press_and_repeats_direction_after_a_delay() {
        let neutral = Report {
            x: 128,
            y: 128,
            right: [128; 2],
            buttons: 8,
            touchpad_pressed: false,
            extra: 0,
        };
        let cross = Report {
            buttons: 0x28,
            ..neutral
        };
        let left = Report {
            buttons: 6,
            ..neutral
        };
        let now = Instant::now();
        let mut controls = Controls::default();
        let mut actions = Vec::new();
        for (state, millis) in [
            (cross, 0),
            (cross, 10),
            (neutral, 20),
            (cross, 30),
            (cross, 40),
            (neutral, 50),
            (left, 60),
            (left, 250),
            (left, 390),
        ] {
            controls.update(state, now + Duration::from_millis(millis), |action| {
                actions.push(action)
            });
        }
        assert_eq!(actions, [Command::Confirm, Command::Left, Command::Left]);
    }

    #[test]
    fn only_a_short_touchpad_press_wakes_the_launcher() {
        let mut bytes = [0; 10];
        bytes[0] = 1;
        bytes[1] = 128;
        bytes[2] = 128;
        bytes[5] = 8;
        let mut controls = Controls::default();
        let mut commands = Vec::new();
        let now = Instant::now();
        for (held, millis) in [
            (0, 0),
            (1, 10),
            (1, 150),
            (0, 200),
            (1, 210),
            (1, 800),
            (0, 1000),
            (1, 1100),
            (0, 1150),
        ] {
            bytes[7] = held << 1;
            controls.update(
                Report::decode(&bytes).unwrap(),
                now + Duration::from_millis(millis),
                |command| commands.push(command),
            );
        }
        assert_eq!(commands, [Command::Open, Command::Open]);
    }

    #[test]
    fn touchpad_chords_emit_once_and_preserve_plain_buttons() {
        let neutral = Report {
            x: 128,
            y: 128,
            right: [128; 2],
            buttons: 8,
            touchpad_pressed: false,
            extra: 0,
        };
        let touchpad = Report {
            touchpad_pressed: true,
            ..neutral
        };
        for (buttons, action, plain) in [
            (0x18, Command::CloseWindow, Command::Square),
            (0x88, Command::MinimizeWindow, Command::Triangle),
        ] {
            let chord = Report {
                buttons,
                ..touchpad
            };
            let face = Report { buttons, ..neutral };
            let mut controls = Controls::default();
            let mut commands = Vec::new();
            let now = Instant::now();
            for (i, report) in [
                neutral, touchpad, chord, chord, face, neutral, face, neutral, chord, touchpad,
                neutral,
            ]
            .into_iter()
            .enumerate()
            {
                controls.update(
                    report,
                    now + Duration::from_millis(i as u64 * 10),
                    |command| commands.push(command),
                );
            }
            assert_eq!(commands, [action, plain, action]);
        }
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;
    #[test]
    fn sticks_are_independent_and_rate_limited() {
        let mut c = Controls::default();
        let now = Instant::now();
        let mut r = Report {
            x: 127,
            y: 132,
            right: [132, 133],
            buttons: 8,
            touchpad_pressed: false,
            extra: 0,
        };
        assert_eq!(c.motion(r, now), None);
        r.right[1] = 255;
        assert_eq!(c.motion(r, now + Duration::from_millis(3)), None);
        let [x, y, sx, sy] = c.motion(r, now + Duration::from_millis(16)).unwrap();
        assert_eq!([x, y, sx], [0; 3]);
        assert!(sy > 0);
        r.x = 0;
        r.right = [128, 128];
        let [x, y, sx, sy] = c.motion(r, now + Duration::from_millis(32)).unwrap();
        assert_eq!([y, sx, sy], [0; 3]);
        assert!(x < 0);
    }
}
