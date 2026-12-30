use serde::Serialize;
use tao::{monitor::MonitorHandle, window::Window};

#[derive(Serialize)]
pub struct Display {
    pub id: String,
    pub label: String,
    pub primary: bool,
    #[serde(skip)]
    pub handle: MonitorHandle,
}

pub fn connected(window: &Window) -> Vec<Display> {
    let primary = window.primary_monitor();
    let mut displays: Vec<_> = window
        .available_monitors()
        .filter_map(|handle| {
            let id = handle.name()?;
            let size = handle.size();
            let primary = Some(&handle) == primary.as_ref();
            let name = id.trim_start_matches("\\\\.\\");
            let suffix = if primary { " · основной" } else { "" };
            Some(Display {
                label: format!("{} · {} × {}{}", name, size.width, size.height, suffix),
                id,
                primary,
                handle,
            })
        })
        .collect();
    displays.sort_by(|first, second| first.id.cmp(&second.id));
    displays
}

pub fn selected<'a>(displays: &'a [Display], saved: Option<&str>) -> Option<&'a Display> {
    if let Some(saved) = saved {
        return displays.iter().find(|display| display.id == saved);
    }
    displays
        .iter()
        .find(|display| !display.primary)
        .or_else(|| displays.first())
}
