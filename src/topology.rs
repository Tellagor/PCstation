use std::{io, mem, ptr};
use windows_sys::Win32::{
    Devices::Display::*,
    Foundation::ERROR_INSUFFICIENT_BUFFER,
    Graphics::Gdi::{DISPLAYCONFIG_PATH_ACTIVE, DISPLAYCONFIG_PATH_MODE_IDX_INVALID},
};

type Path = DISPLAYCONFIG_PATH_INFO;
type Mode = DISPLAYCONFIG_MODE_INFO;

fn check(code: i32) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code))
    }
}

fn query(flags: QUERY_DISPLAY_CONFIG_FLAGS) -> io::Result<(Vec<Path>, Vec<Mode>)> {
    for _ in 0..4 {
        let (mut paths, mut modes) = (0, 0);
        // Windows fills the counts first and then returns the topology into initialized buffers.
        check(unsafe { GetDisplayConfigBufferSizes(flags, &mut paths, &mut modes) } as i32)?;
        let mut path_data = vec![Path::default(); paths.max(1) as usize];
        let mut mode_data = vec![Mode::default(); modes.max(1) as usize];
        let code = unsafe {
            QueryDisplayConfig(
                flags,
                &mut paths,
                path_data.as_mut_ptr(),
                &mut modes,
                mode_data.as_mut_ptr(),
                ptr::null_mut(),
            )
        };
        if code == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        check(code as i32)?;
        path_data.truncate(paths as usize);
        mode_data.truncate(modes as usize);
        return Ok((path_data, mode_data));
    }
    Err(io::Error::other("Конфигурация экранов всё ещё меняется"))
}

fn wide(text: &[u16]) -> String {
    String::from_utf16_lossy(
        &text[..text
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(text.len())],
    )
}

fn source(path: &Path) -> Option<String> {
    let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
    name.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
        size: mem::size_of_val(&name) as u32,
        adapterId: path.sourceInfo.adapterId,
        id: path.sourceInfo.id,
    };
    // The header is the first field of the correctly sized output packet.
    (unsafe { DisplayConfigGetDeviceInfo(&mut name.header) } == 0)
        .then(|| wide(&name.viewGdiDeviceName))
}

fn target(path: &Path) -> Option<String> {
    let mut name = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
    name.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
        size: mem::size_of_val(&name) as u32,
        adapterId: path.targetInfo.adapterId,
        id: path.targetInfo.id,
    };
    if unsafe { DisplayConfigGetDeviceInfo(&mut name.header) } != 0 {
        return None;
    }
    let id = wide(&name.monitorDevicePath);
    (!id.is_empty()).then_some(id)
}

fn is_target(path: &Path, id: &str) -> bool {
    target(path).is_some_and(|path| path.eq_ignore_ascii_case(id))
}

pub fn target_for_source(name: &str) -> io::Result<String> {
    let (paths, _) = query(QDC_ONLY_ACTIVE_PATHS)?;
    let mut targets = paths
        .iter()
        .filter(|path| source(path).as_deref() == Some(name))
        .filter_map(target);
    let first = targets
        .next()
        .ok_or_else(|| io::Error::other("Windows не нашла физический выход выбранного дисплея"))?;
    if targets.next().is_some() {
        return Err(io::Error::other(
            "Переключи телевизор в режим расширения рабочего стола",
        ));
    }
    Ok(first)
}

pub fn active_source(id: &str) -> io::Result<Option<String>> {
    let (paths, _) = query(QDC_ONLY_ACTIVE_PATHS)?;
    Ok(paths
        .iter()
        .find(|path| is_target(path, id))
        .and_then(source))
}

fn configure(paths: &[Path], modes: &[Mode], operation: u32) -> io::Result<()> {
    let flags = SDC_USE_SUPPLIED_DISPLAY_CONFIG | operation;
    // Mode indexes come from the same query as the paths, or are explicitly invalidated.
    check(unsafe {
        SetDisplayConfig(
            paths.len() as u32,
            paths.as_ptr(),
            modes.len() as u32,
            modes.as_ptr(),
            flags,
        )
    })
}

pub fn detach(id: &str, primary: &str) -> io::Result<()> {
    let (mut paths, modes) = query(QDC_ONLY_ACTIVE_PATHS)?;
    let Some(tv) = paths.iter().position(|path| is_target(path, id)) else {
        return Ok(());
    };
    let tv_source = source(&paths[tv]);
    if tv_source.as_deref() == Some(primary) || tv_source.is_none() {
        return Err(io::Error::other(
            "Выбранный телевизор используется как основной экран",
        ));
    }
    paths.remove(tv);
    if !paths
        .iter()
        .any(|path| source(path).as_deref() == Some(primary))
    {
        return Err(io::Error::other(
            "Не удалось подтвердить, что основной монитор останется активным",
        ));
    }
    configure(&paths, &modes, SDC_VALIDATE)?;
    configure(&paths, &modes, SDC_APPLY)
}

pub fn attach(id: &str) -> io::Result<()> {
    let (mut active, modes) = query(QDC_ONLY_ACTIVE_PATHS)?;
    if active.iter().any(|path| is_target(path, id)) {
        return Ok(());
    }
    if active.is_empty() {
        return Err(io::Error::other(
            "Windows не сообщила об активном основном мониторе",
        ));
    }
    let (paths, _) = query(QDC_ALL_PATHS)?;
    let mut error =
        io::Error::other("Телевизор недоступен на HDMI. Проверь питание и вход телевизора");
    for mut path in paths
        .into_iter()
        .filter(|path| path.targetInfo.targetAvailable != 0 && is_target(path, id))
    {
        let source = path.sourceInfo;
        if active.iter().any(|p| {
            let other = p.sourceInfo;
            source.id == other.id
                && source.adapterId.LowPart == other.adapterId.LowPart
                && source.adapterId.HighPart == other.adapterId.HighPart
        }) {
            continue;
        }
        path.flags |= DISPLAYCONFIG_PATH_ACTIVE;
        path.sourceInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
        path.targetInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
        path.targetInfo.refreshRate = Default::default();
        path.targetInfo.scanLineOrdering = 0;
        active.push(path);
        match configure(&active, &modes, SDC_VALIDATE)
            .and_then(|_| configure(&active, &modes, SDC_APPLY))
        {
            Ok(()) => return Ok(()),
            Err(reason) => error = reason,
        }
        active.pop();
    }
    Err(error)
}

fn position(paths: &[Path], modes: &[Mode], id: &str) -> io::Result<(i32, i32)> {
    let path = paths
        .iter()
        .find(|p| is_target(p, id))
        .ok_or_else(|| io::Error::other("ТВ отключён"))?;
    let idx = unsafe { path.sourceInfo.Anonymous.modeInfoIdx } as usize;
    let mode = modes
        .get(idx)
        .filter(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE)
        .ok_or_else(|| io::Error::other("Windows не сообщила позицию ТВ"))?;
    let pt = unsafe { mode.Anonymous.sourceMode.position };
    Ok((pt.x, pt.y))
}

// A temporary layout, never saved to the Windows display database.
pub struct PrimaryTv {
    paths: Vec<Path>,
    modes: Vec<Mode>,
    id: String,
    active: bool,
}

impl PrimaryTv {
    pub fn switch(name: &str) -> io::Result<Self> {
        let id = target_for_source(name)?;
        let (paths, modes) = query(QDC_ONLY_ACTIVE_PATHS)?;
        let (x, y) = position(&paths, &modes, &id)?;
        if (x, y) == (0, 0) || paths.len() != 2 {
            return Err(io::Error::other(
                "Для смены основного экрана нужны монитор и отдельный телевизор в режиме расширения",
            ));
        }
        let mut shifted = modes.clone();
        for mode in &mut shifted {
            if mode.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
                let pt = unsafe { &mut mode.Anonymous.sourceMode.position };
                pt.x -= x;
                pt.y -= y;
            }
        }
        configure(&paths, &shifted, SDC_VALIDATE)?;
        let guard = Self {
            paths,
            modes,
            id,
            active: true,
        };
        configure(&guard.paths, &shifted, SDC_APPLY)?;
        if !guard.is_primary()? {
            return Err(io::Error::other("Не удалось сделать ТВ основным экраном"));
        }
        Ok(guard)
    }

    pub fn is_primary(&self) -> io::Result<bool> {
        let (p, m) = query(QDC_ONLY_ACTIVE_PATHS)?;
        Ok(position(&p, &m, &self.id)? == (0, 0))
    }

    pub fn restore(&mut self) -> io::Result<()> {
        if !self.active {
            return Ok(());
        }
        let (paths, _) = query(QDC_ONLY_ACTIVE_PATHS)?;
        if paths.len() != self.paths.len()
            || !self.paths.iter().all(|saved| {
                target(saved).is_some_and(|id| paths.iter().any(|p| is_target(p, &id)))
            })
        {
            // Never reconnect a removed display or overwrite a new layout.
            self.active = false;
            return Ok(());
        }
        configure(&self.paths, &self.modes, SDC_APPLY)?;
        let (p, m) = query(QDC_ONLY_ACTIVE_PATHS)?;
        if position(&p, &m, &self.id)? != position(&self.paths, &self.modes, &self.id)? {
            return Err(io::Error::other("Не удалось вернуть основной монитор"));
        }
        self.active = false;
        Ok(())
    }
}

impl Drop for PrimaryTv {
    fn drop(&mut self) {
        for _ in 0..3 {
            if self.restore().is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
    }
}

#[cfg(test)]
mod hardware_check {
    use super::*;

    #[test]
    #[ignore = "temporarily changes the live Windows desktop"]
    fn cycles_explicit_secondary_display() {
        let tv = std::env::var("PCSTATION_CHECK_TV").unwrap();
        let primary = std::env::var("PCSTATION_CHECK_PRIMARY").unwrap();
        let id = target_for_source(&tv).unwrap();
        let (before, modes) = query(QDC_ONLY_ACTIVE_PATHS).unwrap();
        detach(&id, &primary).unwrap();
        let off = query(QDC_ONLY_ACTIVE_PATHS);
        let restored = attach(&id);
        if restored.is_err() {
            // This test checks a live desktop, so try to recover immediately.
            configure(&before, &modes, SDC_APPLY).expect("restore original desktop");
        }
        let (off, _) = off.unwrap();
        assert_eq!(off.len() + 1, before.len());
        assert!(!off.iter().any(|path| is_target(path, &id)));
        assert!(
            off.iter()
                .any(|path| source(path).as_deref() == Some(&primary))
        );
        restored.unwrap();
        assert!(active_source(&id).unwrap().is_some());
    }
}
