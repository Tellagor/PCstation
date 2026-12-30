use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    os::windows::io::AsRawHandle,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::Duration,
};
use vigem_client::{XRequestNotification, XTarget};
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;

type Device = (usize, bool);
type Motors = [u8; 2];
const OFF: Motors = [0, 0];

pub(crate) fn test_motors(device: Device) -> io::Result<()> {
    let mut output = Output::new(device);
    for motors in [[192, 112], [112, 192]] {
        output.send(motors)?;
        output.last = motors;
        thread::sleep(Duration::from_millis(750));
    }
    output.send(OFF)?;
    output.last = OFF;
    Ok(())
}

pub(super) struct Feedback {
    selected: Option<Device>,
    sender: Option<Sender<Option<Device>>>,
    worker: Option<JoinHandle<()>>,
}

impl Feedback {
    pub fn start(target: &mut XTarget) -> Option<Self> {
        let request = target.request_notification().ok()?;
        let (sender, receiver) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("DualSense rumble".into())
            .spawn(move || run(request, receiver))
            .ok()?;
        Some(Self {
            selected: None,
            sender: Some(sender),
            worker: Some(worker),
        })
    }
    pub fn select(&mut self, device: Option<Device>) {
        if device != self.selected {
            self.selected = device;
            if let Some(tx) = &self.sender {
                let _ = tx.send(device);
            }
        }
    }
}
impl Drop for Feedback {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn run(request: XRequestNotification, receiver: Receiver<Option<Device>>) {
    let mut request = std::pin::pin!(request);
    let mut output: Option<Output> = None;
    request.as_mut().request();
    loop {
        match receiver.recv_timeout(Duration::from_millis(4)) {
            Ok(device) => {
                output = device.map(Output::new);
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        match request.as_mut().poll(false) {
            Ok(Some(note)) => {
                request.as_mut().request();
                if let Some(out) = &mut output {
                    out.set([note.large_motor, note.small_motor]);
                }
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }
}

struct Output {
    device: Device,
    file: Option<File>,
    last: Motors,
    seq: u8,
    size: usize,
}
impl Output {
    fn new(device: Device) -> Self {
        Self {
            device,
            file: None,
            last: OFF,
            seq: 0,
            size: if device.1 { 78 } else { 48 },
        }
    }
    fn set(&mut self, motors: Motors) {
        if motors == self.last {
            return;
        }
        if self.send(motors).is_ok() {
            self.last = motors;
            #[cfg(test)]
            WRITES.store(
                u16::from_be_bytes(motors) as usize + 1,
                std::sync::atomic::Ordering::Release,
            );
        } else {
            self.file = None;
            #[cfg(test)]
            eprintln!(
                "Failed to write DualSense report: {}",
                io::Error::last_os_error()
            );
        }
    }
    fn send(&mut self, motors: Motors) -> io::Result<()> {
        if self.file.is_none() {
            let path = crate::controller::hid_path(self.device.0).ok_or(io::ErrorKind::NotFound)?;
            let file = OpenOptions::new().write(true).open(path)?;
            let mut caps = HIDP_CAPS::default();
            let mut data = 0;
            // Windows requires the HID collection's full output report length.
            unsafe {
                if HidD_GetPreparsedData(file.as_raw_handle(), &mut data) {
                    if HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS {
                        self.size = self.size.max(caps.OutputReportByteLength as usize);
                    }
                    HidD_FreePreparsedData(data);
                }
            }
            #[cfg(test)]
            println!("HID output size: {}", self.size);
            self.file = Some(file);
        }
        let mut bytes = report(self.device.1, self.seq, motors);
        self.seq = self.seq.wrapping_add(1);
        bytes.resize(self.size, 0);
        let sent = self.file.as_mut().unwrap().write(&bytes)?;
        if sent != bytes.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        Ok(())
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        self.set(OFF);
    }
}

// DualSense compatible rumble, without lightbar, speaker or adaptive trigger changes.
// Layout: SDL_hidapi_ps5.c, DS5EffectsState_t and HIDAPI_DriverPS5_SendJoystickEffect.
fn report(bluetooth: bool, seq: u8, [large, small]: Motors) -> Vec<u8> {
    let mut bytes = vec![0; if bluetooth { 78 } else { 48 }];
    let start = if bluetooth {
        bytes[..3].copy_from_slice(&[0x31, seq << 4, 0x10]);
        3
    } else {
        bytes[0] = 0x02;
        1
    };
    if [large, small] != OFF {
        bytes[start] = 0x02;
        bytes[start + 38] = 0x04;
        bytes[start + 2] = small;
        bytes[start + 3] = large;
    }
    if bluetooth {
        let mut crc = crc32fast::Hasher::new();
        crc.update(&[0xa2]);
        crc.update(&bytes[..74]);
        bytes[74..].copy_from_slice(&crc.finalize().to_le_bytes());
    }
    bytes
}

#[cfg(test)]
static WRITES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usb_and_bluetooth() {
        let usb = report(false, 0, [128, 40]);
        assert_eq!(usb.len(), 48);
        assert_eq!(&usb[..5], &[2, 2, 0, 40, 128]);
        assert_eq!(usb[39], 4);
        let bt = report(true, 18, [128, 40]);
        assert_eq!(bt.len(), 78);
        assert_eq!(&bt[..7], &[0x31, 0x20, 0x10, 2, 0, 40, 128]);
        assert_eq!(bt[41], 4);
        assert_eq!(
            &bt[74..],
            &crc32fast::hash(&[&[0xa2][..], &bt[..74]].concat()).to_le_bytes()
        );
        assert!(report(true, 0, OFF)[3..74].iter().all(|&b| b == 0));
        assert!(report(false, 0, OFF)[1..].iter().all(|&b| b == 0));
    }
    #[test]
    #[ignore = "briefly vibrates a connected DualSense via XInput"]
    fn live_rumble() {
        use std::sync::atomic::Ordering;
        use windows_sys::Win32::UI::Input::XboxController::*;
        let mut raw = crate::controller::RawInput::default();
        raw.refresh();
        let device = raw.output_device().expect("connect DualSense");
        let present = |i| unsafe { XInputGetState(i, &mut XINPUT_STATE::default()) == 0 };
        let free: Vec<_> = (0..4).filter(|&i| !present(i)).collect();
        let mut pad = crate::xbox::Pad::connect().unwrap();
        pad.set_output(Some(device));
        thread::sleep(Duration::from_millis(350));
        let index = free.into_iter().find(|&i| present(i)).unwrap();
        let pulse = |large, small| {
            let vibration = XINPUT_VIBRATION {
                wLeftMotorSpeed: large,
                wRightMotorSpeed: small,
            };
            assert_eq!(unsafe { XInputSetState(index, &vibration) }, 0);
            thread::sleep(Duration::from_millis(750));
            WRITES.load(Ordering::Acquire)
        };
        let left = pulse(0xc000, 0x7000);
        let right = pulse(0x7000, 0xc000);
        let stop = pulse(0, 0);
        println!("Bluetooth: {}, writes {left} {right} {stop}", device.1);
        assert_eq!((left, right, stop), (0xc071, 0x70c1, 1));
    }
}
