//! Pinned and open apps: listing, merging and clicking.
use crate::{
    glass::Rect,
    motion,
    pins::{self, Pin},
};
use std::{mem::size_of, path::Path};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, WIN32_ERROR, WPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        Storage::Packaging::Appx::GetApplicationUserModelId,
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
        UI::{
            Shell::{PropertiesSystem::SHGetPropertyStoreForWindow, ShellExecuteW},
            WindowsAndMessaging::{
                EnumWindows, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowRect, GetShellWindow, GetWindow,
                GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
                IsWindowVisible, PostMessageW, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL, SetForegroundWindow,
                ShowWindowAsync, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
                WS_THICKFRAME,
            },
        },
    },
    core::{BOOL, HSTRING, PWSTR, w},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
    pub exe: String,
    pub aumid: Option<String>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct App {
    pub key: String,
    pub name: String,
    pub pinned: bool,
    pub windows: Vec<isize>,
    pub last_used: Option<isize>,
    pub active: bool,
    pub exe: Option<String>,
    pub launch: Option<String>,
    /// What Windows calls the app, where a pin or a window says so.
    pub aumid: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Launch,
    Focus(isize),
    Minimize(isize),
    Nothing,
}

fn stem(exe: &str) -> String {
    Path::new(exe).file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// The app id, where the program says nothing: Store apps share one host program,
/// and web apps run inside their browser.
fn own_id(win: &Win) -> Option<&String> {
    let id = win.aumid.as_ref()?;
    let hosted = stem(&win.exe).eq_ignore_ascii_case("ApplicationFrameHost");
    (hosted || id.contains("_crx_")).then_some(id)
}

/// `wins` comes most recently used first, as Windows lists them.
pub fn merge(pins: &[Pin], wins: &[Win], foreground: isize) -> Vec<App> {
    let mut apps: Vec<App> = pins
        .iter()
        .map(|pin| App {
            key: pin.launch.clone(),
            name: pin.name.clone(),
            pinned: true,
            windows: vec![],
            last_used: None,
            active: false,
            exe: pin.exe.clone(),
            launch: Some(pin.launch.clone()),
            aumid: pin.aumid.clone(),
        })
        .collect();
    let mut sorted: Vec<&Win> = wins.iter().collect();
    sorted.sort_by_key(|win| win.hwnd);
    for win in sorted {
        let own_id = own_id(win);
        let same_id = |pin: &Pin| win.aumid.is_some() && pin.aumid == win.aumid;
        let same_exe = |pin: &Pin| {
            own_id.is_none() && pin.exe.as_ref().is_some_and(|e| e.eq_ignore_ascii_case(&win.exe))
        };
        let key = own_id.cloned().unwrap_or_else(|| win.exe.to_lowercase());
        let at = pins
            .iter()
            .position(same_id)
            .or_else(|| pins.iter().position(same_exe))
            .or_else(|| apps.iter().position(|app| !app.pinned && app.key == key))
            .unwrap_or_else(|| {
                apps.push(App {
                    key,
                    name: if own_id.is_some() { win.title.clone() } else { stem(&win.exe) },
                    pinned: false,
                    windows: vec![],
                    last_used: None,
                    active: false,
                    exe: own_id.is_none().then(|| win.exe.clone()),
                    launch: None,
                    aumid: None,
                });
                apps.len() - 1
            });
        if apps[at].aumid.is_none() {
            apps[at].aumid = win.aumid.clone();
        }
        apps[at].windows.push(win.hwnd);
        apps[at].active |= win.hwnd == foreground;
    }
    for app in &mut apps {
        app.last_used = wins.iter().map(|win| win.hwnd).find(|hwnd| app.windows.contains(hwnd));
    }
    apps
}

pub fn decide(app: &App, foreground: isize) -> Action {
    match (app.windows.as_slice(), app.windows.iter().position(|&w| w == foreground)) {
        ([], _) if app.launch.is_some() => Action::Launch,
        ([], _) => Action::Nothing,
        ([only], Some(_)) => Action::Minimize(*only),
        (all, Some(at)) => Action::Focus(all[(at + 1) % all.len()]),
        // The last used window may have closed since the scan.
        (all, None) => Action::Focus(app.last_used.filter(|w| all.contains(w)).unwrap_or(all[0])),
    }
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow() }.0 as isize
}

fn handle(hwnd: isize) -> HWND {
    HWND(hwnd as *mut _)
}

/// The windows a person would call open, as in the Windows taskbar.
pub fn list_windows() -> Vec<Win> {
    unsafe extern "system" fn collect(hwnd: HWND, out: LPARAM) -> BOOL {
        unsafe { (*(out.0 as *mut Vec<HWND>)).push(hwnd) };
        true.into()
    }
    pins::init_com();
    let mut all: Vec<HWND> = vec![];
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut all as isize)) };
    all.into_iter().filter_map(describe).collect()
}

fn describe(hwnd: HWND) -> Option<Win> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || hwnd == GetShellWindow() {
            return None;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let has = |flag: u32| style & flag != 0;
        let owned = GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
        if !has(WS_EX_APPWINDOW.0) && (has(WS_EX_TOOLWINDOW.0) || has(WS_EX_NOACTIVATE.0) || owned) {
            return None;
        }
        // Suspended Store apps and other desktops' windows are cloaked.
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32);
        let mut text = [0u16; 256];
        let length = GetWindowTextW(hwnd, &mut text) as usize;
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if cloaked != 0 || length == 0 || pid == std::process::id() {
            return None;
        }

        let (exe, packaged_id) = program(hwnd)?;
        let aumid =
            SHGetPropertyStoreForWindow(hwnd).ok().and_then(|store| pins::app_id(&store)).or(packaged_id);
        Some(Win {
            hwnd: hwnd.0 as isize,
            title: String::from_utf16_lossy(&text[..length]),
            exe,
            aumid,
        })
    }
}

/// Whether any of these windows shows within `spot`. Minimized ones are far off screen.
pub fn any_under(windows: &[Win], spot: Rect) -> bool {
    windows.iter().any(|win| {
        let mut r = Default::default();
        let found = unsafe { GetWindowRect(handle(win.hwnd), &mut r) }.is_ok();
        let window = Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
        let shared = window.intersect(spot);
        found && shared.w > 0 && shared.h > 0
    })
}

/// Whether a game, video or slideshow fills `screen` right now.
pub fn full_screen(screen: Rect) -> bool {
    // The desktop, Start, Search and Task view also cover the screen.
    const SHELL: [&str; 4] = ["Progman", "WorkerW", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow"];
    let hwnd = handle(foreground());
    unsafe {
        let mut class = [0u16; 64];
        let length = GetClassNameW(hwnd, &mut class) as usize;
        let mut r = Default::default();
        if SHELL.contains(&String::from_utf16_lossy(&class[..length]).as_str())
            || GetWindowRect(hwnd, &mut r).is_err()
        {
            return false;
        }
        let framed = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0;
        let window = Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
        motion::fills(window, framed, screen)
    }
}

/// Bring a window to the front, also when it is minimized.
pub fn bring_back(hwnd: isize) {
    if unsafe { IsIconic(handle(hwnd)) }.as_bool() {
        let _ = unsafe { ShowWindowAsync(handle(hwnd), SW_RESTORE) };
    }
    focus(hwnd);
}

/// Whether a window belongs to the media player `source`. Players name themselves by
/// app id, by program file, or by the first part of an app id.
pub fn plays(win: &Win, source: &str) -> bool {
    let file = Path::new(&win.exe).file_name().unwrap_or_default().to_string_lossy();
    let is = |name: &str| !source.is_empty() && name.eq_ignore_ascii_case(source);
    win.aumid.as_deref().is_some_and(is) || is(&file) || is(&stem(&win.exe))
}

/// Bring a window to the front.
pub fn focus(hwnd: isize) {
    if !unsafe { SetForegroundWindow(handle(hwnd)) }.as_bool() {
        // Windows allows the switch right after a key press.
        const ALT: u16 = 0x12;
        crate::press(&[ALT]);
        let _ = unsafe { SetForegroundWindow(handle(hwnd)) };
    }
}

pub fn close(hwnd: isize) {
    let _ = unsafe { PostMessageW(Some(handle(hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

pub fn launch(target: &str) -> Result<(), String> {
    pins::init_com();
    let code = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(target), None, None, SW_SHOWNORMAL) };
    if code.0 as isize <= 32 { Err(format!("could not open {target}")) } else { Ok(()) }
}

/// A Windows panel that opens over a pill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Panel {
    /// Quick settings or the calendar, over the right pill. Neither fits when moved or
    /// shortened.
    Side,
    /// Start or Windows' own search, over the center pill.
    Start,
}

/// The panel in front, if any.
pub fn open_panel() -> Option<Panel> {
    let hwnd = handle(foreground());
    let mut class = [0u16; 64];
    let length = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
    panel(&String::from_utf16_lossy(&class[..length]), || program(hwnd).map(|(exe, _)| exe))
}

fn panel(class: &str, exe: impl FnOnce() -> Option<String>) -> Option<Panel> {
    match class {
        "ControlCenterWindow" => Some(Panel::Side),
        "Windows.UI.Core.CoreWindow" => match stem(&exe()?).to_ascii_lowercase().as_str() {
            "shellexperiencehost" => Some(Panel::Side),
            "searchhost" | "startmenuexperiencehost" => Some(Panel::Start),
            _ => None,
        },
        _ => None,
    }
}

/// A window's program, and its app id if it is a packaged app.
fn program(hwnd: HWND) -> Option<(String, Option<String>)> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = [0u16; 1024];
        let mut size = path.len() as u32;
        let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut size);
        let mut id = [0u16; 256];
        let mut id_size = id.len() as u32;
        let packaged = GetApplicationUserModelId(process, &mut id_size, Some(PWSTR(id.as_mut_ptr())));
        let _ = CloseHandle(process);
        named.ok()?;
        let id = (packaged == WIN32_ERROR(0))
            .then(|| String::from_utf16_lossy(&id[..id_size.saturating_sub(1) as usize]));
        Some((String::from_utf16_lossy(&path[..size as usize]), id))
    }
}

/// Do what a click on this app means right now.
pub fn click(app: &App) -> Result<(), String> {
    pins::init_com();
    let mut app = app.clone();
    // Windows may have closed since the last scan.
    app.windows.retain(|&w| unsafe { IsWindow(Some(handle(w))) }.as_bool());
    match decide(&app, foreground()) {
        Action::Nothing => {}
        Action::Minimize(w) => _ = unsafe { ShowWindowAsync(handle(w), SW_MINIMIZE) },
        Action::Focus(w) => {
            bring_back(w);
        }
        Action::Launch => return launch(&app.launch.unwrap_or_default()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = r"C:\Windows\System32\ApplicationFrameHost.exe";

    fn pin(name: &str, aumid: &str, exe: &str) -> Pin {
        Pin { name: name.into(), aumid: Some(aumid.into()), exe: Some(exe.into()), launch: format!("{name}.lnk") }
    }
    fn win(hwnd: isize, exe: &str, aumid: Option<&str>) -> Win {
        Win { hwnd, title: format!("window {hwnd}"), exe: exe.into(), aumid: aumid.map(Into::into) }
    }
    fn pins() -> Vec<Pin> {
        vec![
            pin("File Explorer", "Microsoft.Windows.Explorer", r"C:\Windows\explorer.exe"),
            pin("Google Chrome", "Chrome", r"C:\Chrome\chrome.exe"),
        ]
    }
    fn app(windows: &[isize], launch: Option<&str>) -> App {
        App {
            key: "k".into(), name: "n".into(), pinned: false, windows: windows.to_vec(), last_used: None,
            active: false, exe: None, launch: launch.map(Into::into), aumid: None,
        }
    }

    #[test]
    fn windows_panels_are_told_apart() {
        const CORE: &str = "Windows.UI.Core.CoreWindow";
        let seen = |class, exe: &str| panel(class, || Some(format!("C:\\Windows\\{exe}.exe")));
        assert_eq!(seen("ControlCenterWindow", "ShellHost"), Some(Panel::Side));
        assert_eq!(seen(CORE, "ShellExperienceHost"), Some(Panel::Side));
        // Start puts the keyboard in its search box, which is another program.
        assert_eq!(seen(CORE, "SearchHost"), Some(Panel::Start));
        assert_eq!(seen(CORE, "StartMenuExperienceHost"), Some(Panel::Start));
        assert_eq!(seen(CORE, "Calculator"), None);
        assert_eq!(seen("Chrome_WidgetWin_1", "SearchHost"), None);
    }

    #[test]
    fn pins_come_first_then_other_open_apps() {
        let wins = [
            win(5, r"C:\Code\Code.exe", None),
            win(2, r"C:\Chrome\chrome.exe", None),
            win(9, r"C:\Code\Code.exe", None),
        ];
        let apps = merge(&pins(), &wins, 0);
        let got: Vec<_> = apps.iter().map(|a| (a.pinned, a.windows.len())).collect();
        assert_eq!(got, [(true, 0), (true, 1), (false, 2)]);
        assert_eq!(apps[0].name, "File Explorer");
        assert_eq!(apps[1].name, "Google Chrome");
        assert_eq!(apps[2].name, "Code");
    }

    #[test]
    fn a_window_finds_its_pin_by_app_id_before_path() {
        let pins = [pin("Path", "Other", r"C:\x\same.exe"), pin("Id", "Right", r"C:\y\y.exe")];
        let apps = merge(&pins, &[win(1, r"C:\x\same.exe", Some("Right"))], 0);
        assert_eq!((apps[0].windows.len(), apps[1].windows.len()), (0, 1));
    }

    #[test]
    fn an_app_keeps_the_id_its_pin_or_window_gives() {
        let wins = [win(1, r"C:\Code\Code.exe", None), win(2, r"C:\Code\Code.exe", Some("VSCode"))];
        let ids: Vec<_> = merge(&pins(), &wins, 0).into_iter().map(|app| app.aumid.unwrap()).collect();
        assert_eq!(ids, ["Microsoft.Windows.Explorer", "Chrome", "VSCode"]);
    }

    #[test]
    fn paths_match_ignoring_case() {
        let apps = merge(&pins(), &[win(1, r"c:\CHROME\Chrome.EXE", None)], 0);
        assert_eq!((apps.len(), apps[1].windows.len()), (2, 1));
    }

    #[test]
    fn store_apps_sharing_a_host_stay_separate() {
        let apps = merge(&[], &[win(1, HOST, Some("Settings!App")), win(2, HOST, Some("Calc!App"))], 0);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].name, "window 1");
    }

    #[test]
    fn web_apps_stay_apart_from_their_browser() {
        let chrome = r"C:\Chrome\chrome.exe";
        let wins = [
            win(1, chrome, Some("Chrome._crx_abcdef")),
            win(2, chrome, Some("Chrome._crx_other")),
            win(3, chrome, Some("Chrome.UserData.Profile1")),
        ];
        let apps = merge(&pins(), &wins, 0);
        assert_eq!(apps[1].windows, [3]);
        assert_eq!(apps[2..].iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["window 1", "window 2"]);
        assert_eq!((apps[2].key.as_str(), &apps[2].exe), ("Chrome._crx_abcdef", &None));
    }

    #[test]
    fn a_click_returns_to_the_window_used_last() {
        // Windows lists the most recently used window first.
        let code = r"C:\Code\Code.exe";
        let mut app = merge(&[], &[win(9, code, None), win(2, code, None), win(5, code, None)], 0).remove(0);
        assert_eq!(app.windows, [2, 5, 9]);
        assert_eq!(decide(&app, 0), Action::Focus(9));
        app.windows.retain(|&w| w != 9); // closed since the scan
        assert_eq!(decide(&app, 0), Action::Focus(2));
    }

    #[test]
    fn the_player_is_found_by_whatever_name_windows_gives() {
        let chrome = win(1, r"C:\Chrome\chrome.exe", Some("Chrome.UserData.Profile1"));
        assert!(plays(&chrome, "Chrome") && plays(&chrome, "chrome.exe") && plays(&chrome, "Chrome.UserData.Profile1"));
        assert!(plays(&win(2, r"C:\x\AppleMusic.exe", Some("Apple_x!App")), "Apple_x!App"));
        assert!(!plays(&chrome, "Spotify.exe") && !plays(&chrome, ""));
    }

    #[test]
    fn only_the_app_in_front_is_active() {
        let wins = [win(1, r"C:\Chrome\chrome.exe", None), win(2, r"C:\a.exe", None)];
        let active = |f| merge(&pins(), &wins, f).iter().map(|a| a.active).collect::<Vec<_>>();
        assert_eq!(active(1), [false, true, false]);
        assert_eq!(active(77), [false, false, false]);
    }

    #[test]
    fn order_ignores_window_stacking() {
        let (a, b) = (win(1, r"C:\a.exe", None), win(2, r"C:\b.exe", None));
        assert_eq!(merge(&[], &[a.clone(), b.clone()], 0), merge(&[], &[b, a], 0));
    }

    #[test]
    fn clicks_launch_focus_minimize_and_cycle() {
        assert_eq!(decide(&app(&[], Some("x.lnk")), 0), Action::Launch);
        assert_eq!(decide(&app(&[], None), 0), Action::Nothing);
        assert_eq!(decide(&app(&[4], None), 0), Action::Focus(4));
        assert_eq!(decide(&app(&[4], None), 4), Action::Minimize(4));
        assert_eq!(decide(&app(&[1, 2, 3], None), 2), Action::Focus(3));
        assert_eq!(decide(&app(&[1, 2, 3], None), 3), Action::Focus(1));
    }

    #[test]
    #[ignore = "opens Character Map and moves focus"]
    fn a_real_window_is_listed_minimized_focused_and_gone_after_closing() {
        let wait = || std::thread::sleep(std::time::Duration::from_millis(700));
        let find = || {
            merge(&[], &list_windows(), foreground()).into_iter().find(|a| a.name.eq_ignore_ascii_case("charmap"))
        };
        let mut child = std::process::Command::new("charmap.exe").spawn().unwrap();
        wait();
        let mut seen = vec![];
        if let Some(app) = find() {
            let w = app.windows[0];
            click(&App { windows: vec![w], ..app.clone() }).unwrap();
            wait();
            if !unsafe { IsIconic(handle(w)) }.as_bool() {
                click(&app).unwrap(); // the first click only brought it forward
                wait();
            }
            seen.push(unsafe { IsIconic(handle(w)) }.as_bool());
            click(&app).unwrap();
            wait();
            seen.push(foreground() == w);
        }
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(seen, [true, true]);
        assert!(find().is_none());
    }

    #[test]
    #[ignore = "reads this PC"]
    fn prints_real_windows() {
        for w in list_windows() {
            println!("{w:?}");
        }
    }
}
