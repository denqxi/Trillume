//! What Windows shows when Start is right-clicked. Its entries are shortcuts in a folder,
//! so this list follows the user's own changes to them.
use crate::pins::{self, take_string};
use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{
            AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
            SE_SHUTDOWN_NAME, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
        },
        System::{
            Power::SetSuspendState,
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
        UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY},
    },
    core::HSTRING,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Session {
    SignOut,
    Sleep,
    ShutDown,
    Restart,
}

pub const SESSION: [(&str, Session); 4] = [
    ("Sign out", Session::SignOut),
    ("Sleep", Session::Sleep),
    ("Shut down", Session::ShutDown),
    ("Restart", Session::Restart),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub file: String,
    pub admin: bool,
}

/// The entries above "Shut down or sign out", group by group, and the ones below it.
pub fn read() -> (Vec<Vec<Entry>>, Vec<Entry>) {
    pins::init_com();
    let folder = std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
    let terminal = folder.join(r"Microsoft\WindowsApps\wt.exe").exists();
    let group = |name: &str| -> Vec<Entry> {
        let files = std::fs::read_dir(folder.join(r"Microsoft\Windows\WinX").join(name));
        let files = files.into_iter().flatten().flatten().map(|file| file.path()).collect();
        in_order(files).iter().filter_map(|file| entry(file, terminal)).collect()
    };
    (vec![group("Group3"), group("Group2")], group("Group1"))
}

/// Windows numbers the shortcuts from the bottom up.
fn in_order(mut files: Vec<PathBuf>) -> Vec<PathBuf> {
    files.retain(|file| file.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("lnk")));
    files.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    files
}

fn entry(file: &Path, terminal: bool) -> Option<Entry> {
    let shown = unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file), None).ok()?;
        take_string(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?)?
    };
    let stem = file.file_stem()?.to_string_lossy();
    Some(named(&stem, &shown, &file.to_string_lossy(), terminal))
}

/// `stem` is the shortcut's file name, `shown` what Windows calls it.
fn named(stem: &str, shown: &str, file: &str, terminal: bool) -> Entry {
    // The two PowerShell shortcuts differ only in this number.
    let admin = stem.starts_with("01a");
    if terminal && (admin || stem.starts_with("02a")) {
        let name = if admin { "Terminal (Admin)" } else { "Terminal" };
        return Entry { name: name.into(), file: "wt.exe".into(), admin };
    }
    // These shortcuts lead into Settings, and two still carry a name from older versions.
    let number = stem.split(' ').next().unwrap_or_default();
    let (name, page) = match (number, stem.rsplit(' ').next().unwrap_or_default()) {
        ("10", "AppsAndFeatures") => ("Installed apps", "appsfeatures"),
        (_, "PowerAndSleep") => (shown, "powersleep"),
        (_, "SystemAbout") => (shown, "about"),
        (_, "NetworkStatus") => (shown, "network-status"),
        ("4", "Panel") => ("Settings", ""),
        _ => return Entry { name: shown.into(), file: file.into(), admin },
    };
    Entry { name: name.into(), file: format!("ms-settings:{page}"), admin: false }
}

pub fn end_session(what: Session) -> Result<(), String> {
    let arguments: &[&str] = match what {
        Session::Sleep => {
            allow_shutdown();
            let slept = unsafe { SetSuspendState(false, false, false) };
            return if slept { Ok(()) } else { Err(windows::core::Error::from_thread().to_string()) };
        }
        Session::SignOut => &["/l"],
        // As Windows' own button does, so the next start is quick.
        Session::ShutDown => &["/s", "/hybrid", "/t", "0"],
        Session::Restart => &["/r", "/t", "0"],
    };
    use std::os::windows::process::CommandExt;
    const NO_CONSOLE: u32 = 0x0800_0000;
    let tool = format!(r"{}\System32\shutdown.exe", std::env::var("WINDIR").unwrap_or_default());
    std::process::Command::new(tool)
        .args(arguments)
        .creation_flags(NO_CONSOLE)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Sleep needs a permission every user has but programs must switch on.
fn allow_shutdown() {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
            return;
        }
        let mut wanted = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            Privileges: [LUID_AND_ATTRIBUTES { Attributes: SE_PRIVILEGE_ENABLED, ..Default::default() }],
        };
        if LookupPrivilegeValueW(None, SE_SHUTDOWN_NAME, &mut wanted.Privileges[0].Luid).is_ok() {
            let _ = AdjustTokenPrivileges(token, false, Some(&wanted), 0, None, None);
        }
        let _ = CloseHandle(token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_run_from_the_highest_number_down() {
        let files = ["01a - A.lnk", "10 - B.lnk", "04 - C.lnk", "desktop.ini", "04-1 - D.lnk", "02a - E.lnk"];
        let sorted = in_order(files.iter().map(PathBuf::from).collect());
        let names: Vec<_> = sorted.iter().map(|f| f.to_str().unwrap()).collect();
        assert_eq!(names, ["10 - B.lnk", "04-1 - D.lnk", "04 - C.lnk", "02a - E.lnk", "01a - A.lnk"]);
    }

    #[test]
    fn powershell_gives_way_to_terminal_where_there_is_one() {
        let made = |stem, terminal| named(stem, "Shown", "x.lnk", terminal);
        let is = |name: &str, file: &str, admin| Entry { name: name.into(), file: file.into(), admin };
        assert_eq!(made("02a - Windows PowerShell", true), is("Terminal", "wt.exe", false));
        assert_eq!(made("01a - Windows PowerShell", true), is("Terminal (Admin)", "wt.exe", true));
        assert_eq!(made("02a - Windows PowerShell", false), is("Shown", "x.lnk", false));
        assert_eq!(made("01a - Windows PowerShell", false), is("Shown", "x.lnk", true));
        assert_eq!(made("5 - Task Manager", true), is("Shown", "x.lnk", false));
    }

    #[test]
    fn settings_pages_open_in_settings() {
        let made = |stem| named(stem, "Shown", "x.lnk", true);
        let is = |name: &str, page: &str| Entry { name: name.into(), file: format!("ms-settings:{page}"), admin: false };
        assert_eq!(made("10 - AppsAndFeatures"), is("Installed apps", "appsfeatures"));
        assert_eq!(made("08 - PowerAndSleep"), is("Shown", "powersleep"));
        assert_eq!(made("06 - SystemAbout"), is("Shown", "about"));
        assert_eq!(made("04-1 - NetworkStatus"), is("Shown", "network-status"));
        assert_eq!(made("4 - Control Panel"), is("Settings", ""));
    }

    #[test]
    #[ignore = "reads this PC"]
    fn prints_the_menu() {
        println!("{:#?}", read());
        let mut power = Default::default();
        unsafe { windows::Win32::System::Power::GetPwrCapabilities(&mut power) };
        println!("sleep S3 {} modern standby {} hibernate {}", power.SystemS3, power.AoAc, power.HiberFilePresent);
    }
}
