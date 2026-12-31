//! The speaker volume.
use serde::Serialize;
use windows::Win32::{
    Media::Audio::{Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender},
    System::Com::{CLSCTX_ALL, CoCreateInstance},
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Volume {
    pub percent: u8,
    pub muted: bool,
    /// Sound waves on the icon, 0 to 2. None means a cross instead.
    pub waves: u8,
}

/// `None` without a speaker. Asks for the device each time, as headphones come and go.
pub fn read() -> Option<Volume> {
    crate::pins::init_com();
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let speaker = devices.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let volume: IAudioEndpointVolume = speaker.Activate(CLSCTX_ALL, None).ok()?;
        Some(describe(volume.GetMasterVolumeLevelScalar().ok()?, volume.GetMute().ok()?.as_bool()))
    }
}

fn describe(level: f32, muted: bool) -> Volume {
    let percent = (level * 100.0).round() as u8;
    let waves = match percent {
        _ if muted => 0,
        0 => 0,
        1..50 => 1,
        _ => 2,
    };
    Volume { percent, muted, waves }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn louder_means_more_waves_and_mute_means_none() {
        let is = |percent, muted, waves| Volume { percent, muted, waves };
        assert_eq!(describe(1.0, false), is(100, false, 2));
        assert_eq!(describe(0.5, false), is(50, false, 2));
        assert_eq!(describe(0.499, false), is(50, false, 2), "goes by the number people see");
        assert_eq!(describe(0.01, false), is(1, false, 1));
        assert_eq!(describe(0.0, false), is(0, false, 0));
        assert_eq!(describe(0.8, true), is(80, true, 0));
    }
}
