mod pictures;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, os::windows::fs::MetadataExt, path::Path};
use windows_sys::Win32::{
    Devices::Display::*, Foundation::RECT, Graphics::Gdi::*,
    UI::WindowsAndMessaging::MONITORINFOF_PRIMARY,
};

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Request {
    Pictures {
        path: Vec<String>,
        id: u32,
    },
    Picture {
        path: Vec<String>,
        name: String,
        id: u32,
    },
    Storage,
    Screen {
        brightness: Option<u32>,
        temperature: Option<i32>,
    },
}

pub fn read(request: Request, bounds: RECT, display: &str) -> Value {
    match request {
        Request::Pictures { path, id } => pictures::list(&path, id),
        Request::Picture { path, name, id } => {
            json!({"kind":"picture","data":pictures::image(&path,&name),"id":id})
        }
        Request::Storage => storage(),
        Request::Screen {
            brightness,
            temperature,
        } => screen(bounds, display, brightness, temperature)
            .unwrap_or_else(|| json!({"kind":"screen","offline":true})),
    }
}

// Exclude junctions to installed game assets and links outside the profile.
fn bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.file_attributes() & 0x400 != 0 {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| bytes(&entry.path()))
        .sum()
}

fn storage() -> Value {
    let mut sizes = [0u64; 5];
    let entries = crate::settings::directory().and_then(fs::read_dir);
    let Ok(entries) = entries else {
        return json!({"kind":"storage","error":true});
    };
    for entry in entries.flatten() {
        let group = match entry.file_name().to_str() {
            Some("settings.json" | "wallpaper.txt") => 0,
            Some("browser") => 1,
            Some("interface") => 2,
            Some("ac2-tv") => 3,
            _ => 4,
        };
        sizes[group] += bytes(&entry.path());
    }
    json!({"kind":"storage","sizes":sizes})
}

fn screen(
    bounds: RECT,
    display: &str,
    brightness: Option<u32>,
    temperature: Option<i32>,
) -> Option<Value> {
    // Revalidate the source on the worker before opening a single physical HDMI target.
    unsafe {
        let monitor = MonitorFromRect(&bounds, MONITOR_DEFAULTTONULL);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if monitor.is_null()
            || GetMonitorInfoW(monitor, &mut info.monitorInfo) == 0
            || info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0
            || !info
                .szDevice
                .iter()
                .copied()
                .take_while(|c| *c != 0)
                .eq(display.encode_utf16())
        {
            return None;
        }
        let mut count = 0;
        let mut device = PHYSICAL_MONITOR::default();
        if GetNumberOfPhysicalMonitorsFromHMONITOR(monitor, &mut count) == 0
            || count != 1
            || GetPhysicalMonitorsFromHMONITOR(monitor, 1, &mut device) == 0
        {
            return None;
        }
        let handle = device.hPhysicalMonitor;
        let (mut min, mut current, mut max) = (0, 0, 0);
        let (mut caps, mut supported, mut kelvin) = (0, 0, 0);
        let mut failed = false;
        let mut level = None;
        if GetMonitorBrightness(handle, &mut min, &mut current, &mut max) != 0 && min < max {
            if let Some(value) = brightness {
                let raw = min + ((max - min) as u64 * value.clamp(5, 100) as u64 / 100) as u32;
                failed = SetMonitorBrightness(handle, raw) == 0
                    || GetMonitorBrightness(handle, &mut min, &mut current, &mut max) == 0;
            }
            if max > min {
                level = Some((current.clamp(min, max) - min) as u64 * 100 / (max - min) as u64);
            }
        }
        let mut options = Vec::new();
        if GetMonitorCapabilities(handle, &mut caps, &mut supported) != 0
            && caps & MC_CAPS_COLOR_TEMPERATURE != 0
            && GetMonitorColorTemperature(handle, &mut kelvin) != 0
        {
            options.extend((1..=8).filter(|i| supported & (1 << (*i - 1)) != 0));
            if let Some(value) = temperature
                && options.contains(&value)
            {
                failed |= SetMonitorColorTemperature(handle, value) == 0
                    || GetMonitorColorTemperature(handle, &mut kelvin) == 0;
            }
        }
        DestroyPhysicalMonitor(handle);
        Some(
            json!({"kind":"screen","brightness":level,"temperature":kelvin,"options":options,"failed":failed}),
        )
    }
}
