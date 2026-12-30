use std::{
    io::Write,
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    time::Duration,
};
use windows_sys::Win32::Media::Audio::*;

type Result<T> = std::result::Result<T, &'static str>;
const MIC_ERROR: &str =
    "Микрофон DualSense недоступен. Подключи геймпад по USB и проверь доступ к микрофону.";
const ENGINE_ERROR: &str = "Распознавание недоступно. Проверь установку Whisper.";
const SILENCE: &str = "Не расслышал. Проверь кнопку микрофона и повтори запрос.";
const RATE: u32 = 16000;
const SECONDS: u64 = 10;

pub fn start(report: impl Fn(serde_json::Value) + Send + 'static) -> Sender<()> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let run = || {
            let engine = std::env::current_exe()
                .map_err(|_| ENGINE_ERROR)?
                .with_file_name("voice");
            if !engine.join("whisper-cli.exe").is_file() || !engine.join("model.bin").is_file() {
                return Err(ENGINE_ERROR);
            }
            let samples = capture(rx)?;
            report(serde_json::json!({"processing":true}));
            recognize(&engine, &samples)
        };
        match run() {
            Ok(text) => report(serde_json::json!({"text":text})),
            Err("") => (),
            Err(error) => report(serde_json::json!({"error":error})),
        }
    });
    tx
}

fn controller_mic(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("dualsense")
        || name.contains("wireless controller")
        || name.contains("беспроводной контрол")
}

fn capture(stop: Receiver<()>) -> Result<Vec<u8>> {
    let format = WAVEFORMATEX {
        wFormatTag: 1,
        nChannels: 1,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 2,
        nBlockAlign: 2,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let mut device = std::ptr::null_mut();
    let mut pcm = vec![0u8; RATE as usize * 2 * SECONDS as usize];
    let mut header = WAVEHDR {
        lpData: pcm.as_mut_ptr(),
        dwBufferLength: pcm.len() as u32,
        ..Default::default()
    };
    let size = size_of::<WAVEHDR>() as u32;
    // The buffer and header stay alive until reset returns all buffers to this thread.
    unsafe {
        let id = (0..waveInGetNumDevs())
            .find(|&id| {
                let mut caps = WAVEINCAPSW::default();
                if waveInGetDevCapsW(id as usize, &mut caps, size_of::<WAVEINCAPSW>() as u32) != 0 {
                    return false;
                }
                let name = caps.szPname;
                controller_mic(&String::from_utf16_lossy(&name))
            })
            .ok_or(MIC_ERROR)?;
        if waveInOpen(&mut device, id, &format, 0, 0, 0) != 0 {
            return Err(MIC_ERROR);
        }
        if waveInPrepareHeader(device, &mut header, size) != 0 {
            waveInClose(device);
            return Err(MIC_ERROR);
        }
        let started = waveInAddBuffer(device, &mut header, size) == 0 && waveInStart(device) == 0;
        let cancelled = started
            && matches!(
                stop.recv_timeout(Duration::from_secs(SECONDS)),
                Err(RecvTimeoutError::Disconnected)
            );
        waveInReset(device);
        waveInUnprepareHeader(device, &mut header, size);
        waveInClose(device);
        if cancelled {
            return Err("");
        }
        if !started {
            return Err(MIC_ERROR);
        }
        pcm.truncate(header.dwBytesRecorded as usize);
    }
    Ok(pcm)
}

fn wav(pcm: &[u8]) -> Vec<u8> {
    let len = pcm.len() as u32;
    let mut data = b"RIFF".to_vec();
    data.extend((36 + len).to_le_bytes());
    data.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    data.extend(RATE.to_le_bytes());
    data.extend((RATE * 2).to_le_bytes());
    data.extend(b"\x02\0\x10\0data");
    data.extend(len.to_le_bytes());
    data.extend(pcm);
    data
}

fn recognize(dir: &Path, samples: &[u8]) -> Result<String> {
    if samples.len() < 8000
        || !samples
            .as_chunks::<2>()
            .0
            .iter()
            .any(|s| i16::from_le_bytes(*s).unsigned_abs() > 200)
    {
        return Err(SILENCE);
    }
    let mut child = Command::new(dir.join("whisper-cli.exe"))
        .current_dir(dir)
        .creation_flags(0x08000000)
        .args([
            "-m",
            "model.bin",
            "-l",
            "ru",
            "-nt",
            "-np",
            "-ng",
            "-otxt",
            "-of",
            "-",
            "-f",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| ENGINE_ERROR)?;
    let written = child.stdin.take().unwrap().write_all(&wav(samples));
    let out = child.wait_with_output().map_err(|_| ENGINE_ERROR)?;
    if !out.status.success() || written.is_err() {
        return Err(ENGINE_ERROR);
    }
    let text = String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() || text.starts_with('[') {
        Err(SILENCE)
    } else {
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_controller_inputs() {
        assert!(controller_mic("Microphone (DualSense Wireless"));
        assert!(controller_mic("Микрофон (Wireless Controller)"));
        assert!(!controller_mic("Микрофон (HD Pro Webcam C920)"));
        assert!(!controller_mic("USB Microphone"));
        assert_eq!(wav(&[0; 32000]).len(), 32044);
        assert_eq!(recognize(Path::new("."), &[0; 32000]), Err(SILENCE));
    }
}
