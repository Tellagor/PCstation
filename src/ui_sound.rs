use serde::Deserialize;
use std::{os::windows::ffi::OsStrExt, path::PathBuf, ptr::null_mut, sync::OnceLock};
use windows_sys::Win32::Media::Audio::{
    PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT, SND_NOSTOP,
};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cue {
    Move,
    Confirm,
    Back,
}

impl Cue {
    pub fn play(self) {
        static SOUNDS: OnceLock<Option<[Vec<u16>; 3]>> = OnceLock::new();
        let paths = SOUNDS.get_or_init(|| {
            let media = PathBuf::from(std::env::var_os("SystemRoot")?).join("Media");
            Some(
                [
                    "Windows Navigation Start.wav",
                    "Windows Menu Command.wav",
                    "Windows Information Bar.wav",
                ]
                .map(|name| {
                    media
                        .join(name)
                        .as_os_str()
                        .encode_wide()
                        .chain([0])
                        .collect()
                }),
            )
        });
        if let Some(paths) = paths {
            let (index, extra_flags) = match self {
                Self::Move => (0, SND_NOSTOP),
                Self::Confirm => (1, 0),
                Self::Back => (2, 0),
            };
            // Windows supplies the files. A missing file must stay silent.
            unsafe {
                PlaySoundW(
                    paths[index].as_ptr(),
                    null_mut(),
                    SND_ASYNC | SND_FILENAME | SND_NODEFAULT | extra_flags,
                );
            }
        }
    }
}
