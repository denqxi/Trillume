//! Starting with Windows, through the same per-user list that Task Manager shows.

use windows::{
    Win32::{
        Foundation::ERROR_FILE_NOT_FOUND,
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
            RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
        },
    },
    core::{HSTRING, PCWSTR, Result, w},
};
#[cfg(test)]
use windows::Win32::System::Registry::{REG_BINARY, RegDeleteTreeW};

const NAME: PCWSTR = w!("Trillume");

pub struct Startup {
    run: HSTRING,
    /// Where Task Manager notes the apps switched off there.
    approved: HSTRING,
}

impl Startup {
    pub fn new() -> Self {
        Self::at(r"Software\Microsoft\Windows\CurrentVersion")
    }

    fn at(root: &str) -> Self {
        Self {
            run: format!(r"{root}\Run").into(),
            approved: format!(r"{root}\Explorer\StartupApproved\Run").into(),
        }
    }

    /// Whether Windows will start exactly this program.
    pub fn is_on(&self, exe: &str) -> bool {
        let mut line = [0u16; 1024];
        let mut size = size_of_val(&line) as u32;
        let found = unsafe {
            let into = Some(line.as_mut_ptr().cast());
            RegGetValueW(HKEY_CURRENT_USER, &self.run, NAME, RRF_RT_REG_SZ, None, into, Some(&mut size))
        };
        let end = line.iter().position(|&u| u == 0).unwrap_or(0);
        let same = String::from_utf16_lossy(&line[..end]).eq_ignore_ascii_case(&command(exe));
        found.is_ok() && same && !self.switched_off()
    }

    fn switched_off(&self) -> bool {
        let mut note = [0u8; 12];
        let mut size = note.len() as u32;
        let found = unsafe {
            let into = Some(note.as_mut_ptr().cast());
            RegGetValueW(
                HKEY_CURRENT_USER, &self.approved, NAME, RRF_RT_REG_BINARY, None, into, Some(&mut size),
            )
        };
        found.is_ok() && note[0] & 1 == 1
    }

    pub fn turn_on(&self, exe: &str) -> Result<()> {
        let line: Vec<u8> = command(exe).encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        write(&self.run, REG_SZ, &line)?;
        remove(&self.approved)
    }

    pub fn turn_off(&self) -> Result<()> {
        remove(&self.run)?;
        remove(&self.approved)
    }
}

fn command(exe: &str) -> String {
    format!("\"{exe}\"")
}

fn write(key: &HSTRING, kind: REG_VALUE_TYPE, data: &[u8]) -> Result<()> {
    let size = data.len() as u32;
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, NAME, kind.0, Some(data.as_ptr().cast()), size) }.ok()
}

fn remove(key: &HSTRING) -> Result<()> {
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, NAME) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        result => result.ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_it_on_and_off_for_this_program() {
        let root = format!(r"Software\TrillumeTest{}", std::process::id());
        let list = Startup::at(&root);
        let (here, elsewhere) = (r"C:\My Apps\pills.exe", r"C:\Old\pills.exe");
        let on_first = list.is_on(here);

        list.turn_on(here).unwrap();
        let on = list.is_on(here);
        let on_for_other = list.is_on(elsewhere);

        // Task Manager's own switch: an odd first byte means disabled.
        write(&list.approved, REG_BINARY, &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
        let switched_off = list.is_on(here);
        list.turn_on(here).unwrap();
        let on_again = list.is_on(here);

        list.turn_off().unwrap();
        let off = list.is_on(here);
        let twice = list.turn_off().is_ok();
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&root)) };
        assert_eq!((on_first, on, on_for_other), (false, true, false));
        assert_eq!((switched_off, on_again, off, twice), (false, true, false, true));
    }
}
