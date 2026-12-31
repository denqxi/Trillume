//! The choices from the right-click menu, kept between runs.
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub always_open: bool,
    pub hide_taskbar: bool,
    /// The Windows taskbar's own auto-hide state from before we hid it.
    pub taskbar_before: Option<isize>,
    pub music_island: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { always_open: false, hide_taskbar: false, taskbar_before: None, music_island: true }
    }
}

impl Settings {
    /// Missing or damaged files give the defaults.
    pub fn load(file: &Path) -> Self {
        std::fs::read(file).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(file, serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_survive_a_restart() {
        let file = std::env::temp_dir().join(format!("pills-{}", std::process::id())).join("settings.json");
        let chosen = Settings { always_open: true, hide_taskbar: true, taskbar_before: Some(0), music_island: false };
        chosen.save(&file).unwrap();
        assert_eq!(Settings::load(&file), chosen);
        std::fs::write(&file, "{ broken").unwrap();
        assert_eq!(Settings::load(&file), Settings::default());
        std::fs::write(&file, r#"{"always_open":true}"#).unwrap();
        assert_eq!(Settings::load(&file), Settings { always_open: true, ..Default::default() });
        assert!(Settings::load(&file).music_island, "older files have no island choice");
        std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
        assert_eq!(Settings::load(&file), Settings::default());
    }
}
