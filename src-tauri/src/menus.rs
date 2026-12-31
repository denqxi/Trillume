//! What the right-click menus of Start and of an app contain, and what their items do.
use crate::{
    apps::{self, App},
    jumplist::{self, Item, TASKS},
    pins,
    search::Entry,
    startmenu::{self, Session},
};
use windows::{
    Win32::{
        System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance},
        UI::{
            Shell::{
                AO_NONE, ApplicationActivationManager, IApplicationActivationManager, ShellExecuteW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, w},
};

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Run { file: String, arguments: String, folder: String, admin: bool },
    /// A Store app, which takes its arguments through Windows.
    Activate { id: String, arguments: String },
    Close(Vec<isize>),
    Session(Session),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Heading(String),
    Item(String, Act),
    Separator,
    Submenu(String, Vec<Line>),
}

fn run(file: &str) -> Act {
    Act::Run { file: file.into(), arguments: String::new(), folder: String::new(), admin: false }
}

pub fn start() -> Vec<Line> {
    let (above, below) = startmenu::read();
    start_lines(&above, &below)
}

fn start_lines(above: &[Vec<startmenu::Entry>], below: &[startmenu::Entry]) -> Vec<Line> {
    let line = |entry: &startmenu::Entry| {
        let act = Act::Run {
            file: entry.file.clone(),
            arguments: String::new(),
            folder: String::new(),
            admin: entry.admin,
        };
        Line::Item(entry.name.clone(), act)
    };
    let mut lines = vec![];
    for group in above.iter().filter(|group| !group.is_empty()) {
        lines.extend(group.iter().map(line));
        lines.push(Line::Separator);
    }
    let power = startmenu::SESSION.map(|(name, what)| Line::Item(name.into(), Act::Session(what)));
    lines.push(Line::Submenu("Shut down or sign out".into(), power.into()));
    lines.extend(below.iter().map(line));
    lines
}

pub fn app(app: &App, installed: &[Entry]) -> Vec<Line> {
    let entry = entry(app, installed);
    let id = app.aumid.as_deref().or(entry.map(|e| e.id.as_str()));
    let lists = id.map(jumplist::read).unwrap_or_default();
    app_lines(app, entry, id, lists)
}

/// The app in Windows' list of installed apps.
fn entry<'a>(app: &App, installed: &'a [Entry]) -> Option<&'a Entry> {
    let same_id = |entry: &&Entry| app.aumid.as_ref().is_some_and(|id| id.eq_ignore_ascii_case(&entry.id));
    let same_exe = |entry: &&Entry| app.exe.as_ref().is_some_and(|exe| exe.eq_ignore_ascii_case(&entry.exe));
    installed.iter().find(same_id).or_else(|| installed.iter().find(same_exe))
}

fn app_lines(app: &App, entry: Option<&Entry>, id: Option<&str>, lists: Vec<(String, Vec<Item>)>) -> Vec<Line> {
    const MOST_LISTED: usize = 10; // about as many as the Windows taskbar shows
    let lists: Vec<_> = lists.into_iter().filter(|(_, items)| !items.is_empty()).collect();
    let named = lists.iter().filter(|(heading, _)| heading != TASKS).count().max(1);
    let mut lines = vec![];
    for (heading, items) in lists {
        let most = if heading == TASKS { usize::MAX } else { MOST_LISTED / named };
        lines.push(Line::Heading(heading));
        for item in items.into_iter().take(most) {
            let Item { name, file, arguments, folder } = item;
            let act = match id {
                Some(id) if file.is_empty() => Act::Activate { id: id.into(), arguments },
                _ => Act::Run { file, arguments, folder, admin: false },
            };
            lines.push(Line::Item(name, act));
        }
        lines.push(Line::Separator);
    }
    let another = app
        .launch
        .clone()
        .or_else(|| entry.map(|entry| format!(r"shell:AppsFolder\{}", entry.id)))
        .or_else(|| app.exe.clone());
    if let Some(another) = another {
        let name = entry.filter(|_| !app.pinned).map_or(&app.name, |entry| &entry.name);
        lines.push(Line::Item(name.clone(), run(&another)));
    }
    let close = if app.windows.len() > 1 { "Close all windows" } else { "Close window" };
    if !app.windows.is_empty() {
        lines.push(Line::Item(close.into(), Act::Close(app.windows.clone())));
    }
    lines
}

/// Menu text: Windows reads a single & as a shortcut key.
pub fn label(text: &str) -> String {
    const LONGEST: usize = 60;
    let mut short: String = text.chars().take(LONGEST).collect();
    if text.chars().count() > LONGEST {
        short.pop();
        short.push('\u{2026}');
    }
    short.replace('&', "&&")
}

pub fn act(what: &Act) -> Result<(), String> {
    match what {
        Act::Run { file, arguments, folder, admin } => {
            pins::init_com();
            let verb = if *admin { w!("runas") } else { w!("open") };
            let (target, arguments, folder) =
                (HSTRING::from(file), HSTRING::from(arguments), HSTRING::from(folder));
            let code = unsafe { ShellExecuteW(None, verb, &target, &arguments, &folder, SW_SHOWNORMAL) };
            if code.0 as isize <= 32 { Err(format!("could not open {file}")) } else { Ok(()) }
        }
        Act::Activate { id, arguments } => {
            pins::init_com();
            unsafe {
                CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
                    .and_then(|manager: IApplicationActivationManager| {
                        manager.ActivateApplication(&HSTRING::from(id), &HSTRING::from(arguments), AO_NONE)
                    })
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            }
        }
        Act::Close(windows) => {
            windows.iter().for_each(|&window| apps::close(window));
            Ok(())
        }
        Act::Session(what) => startmenu::end_session(*what),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with(windows: &[isize], exe: Option<&str>, launch: Option<&str>, aumid: Option<&str>) -> App {
        App {
            key: "key".into(), name: "Code".into(), pinned: launch.is_some(), windows: windows.to_vec(),
            last_used: None, active: false, exe: exe.map(Into::into), launch: launch.map(Into::into),
            aumid: aumid.map(Into::into),
        }
    }
    fn code() -> Entry {
        Entry { name: "Visual Studio Code".into(), id: "VSCode".into(), exe: r"C:\Code\Code.exe".into() }
    }
    fn items(count: usize) -> Vec<Item> {
        (0..count)
            .map(|n| Item { name: format!("i{n}"), file: "f.exe".into(), arguments: "-a".into(), folder: "C:\\".into() })
            .collect()
    }
    fn texts(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|line| match line {
                Line::Heading(text) => format!("# {text}"),
                Line::Item(text, _) => text.clone(),
                Line::Separator => "-".into(),
                Line::Submenu(text, _) => format!("{text} >"),
            })
            .collect()
    }

    #[test]
    fn start_lists_groups_then_power_then_desktop() {
        let made = |name: &str| startmenu::Entry { name: name.into(), file: format!("{name}.lnk"), admin: name == "T" };
        let lines = start_lines(&[vec![made("A"), made("T")], vec![], vec![made("B")]], &[made("Desktop")]);
        assert_eq!(texts(&lines), ["A", "T", "-", "B", "-", "Shut down or sign out >", "Desktop"]);
        let Line::Item(_, Act::Run { file, admin, .. }) = &lines[1] else { panic!("{lines:?}") };
        assert_eq!((file.as_str(), *admin), ("T.lnk", true));
        let Line::Submenu(_, power) = &lines[5] else { panic!() };
        assert_eq!(texts(power), ["Sign out", "Sleep", "Shut down", "Restart"]);
    }

    #[test]
    fn an_app_shows_its_lists_then_itself_then_close() {
        let app = app_with(&[7], Some(r"c:\code\code.exe"), None, None);
        let known = [code()];
        let lists = vec![("Recent".into(), items(2)), (TASKS.into(), items(1)), ("Empty".into(), vec![])];
        let lines = app_lines(&app, entry(&app, &known), Some("VSCode"), lists);
        assert_eq!(
            texts(&lines),
            ["# Recent", "i0", "i1", "-", "# Tasks", "i0", "-", "Visual Studio Code", "Close window"]
        );
        assert_eq!(lines[7], Line::Item("Visual Studio Code".into(), run(r"shell:AppsFolder\VSCode")));
        assert_eq!(lines[8], Line::Item("Close window".into(), Act::Close(vec![7])));
    }

    #[test]
    fn close_depends_on_the_open_windows() {
        let last = |windows: &[isize]| {
            texts(&app_lines(&app_with(windows, None, Some("a.lnk"), None), None, None, vec![])).join(",")
        };
        assert_eq!(last(&[]), "Code");
        assert_eq!(last(&[1, 2]), "Code,Close all windows");
    }

    #[test]
    fn opening_another_uses_the_pin_then_the_app_list_then_the_program() {
        let another = |app: &App| {
            let known = [code()];
            let lines = app_lines(app, entry(app, &known), None, vec![]);
            let Some(Line::Item(_, Act::Run { file, .. })) = lines.first().cloned() else { return None };
            Some(file)
        };
        let exe = Some(r"C:\Code\Code.exe");
        assert_eq!(another(&app_with(&[1], exe, Some("Code.lnk"), None)).unwrap(), "Code.lnk");
        assert_eq!(another(&app_with(&[1], None, None, Some("VSCode"))).unwrap(), r"shell:AppsFolder\VSCode");
        assert_eq!(another(&app_with(&[1], Some(r"C:\x\x.exe"), None, None)).unwrap(), r"C:\x\x.exe");
        // Nothing to open it with: no dead item.
        assert_eq!(another(&app_with(&[1], None, None, None)), None);
    }

    #[test]
    fn a_store_apps_tasks_go_through_windows() {
        let mut task = items(1);
        task[0].file.clear();
        let lines = app_lines(&app_with(&[], None, Some("x"), None), None, Some("Store!App"), vec![(TASKS.into(), task)]);
        assert_eq!(lines[1], Line::Item("i0".into(), Act::Activate { id: "Store!App".into(), arguments: "-a".into() }));
    }

    #[test]
    fn several_lists_share_the_room() {
        let count = |lists| {
            let lines = app_lines(&app_with(&[], None, None, None), None, None, lists);
            lines.iter().filter(|line| matches!(line, Line::Item(..))).count()
        };
        assert_eq!(count(vec![("A".into(), items(10))]), 10);
        assert_eq!(count(vec![("A".into(), items(10)), ("B".into(), items(10)), (TASKS.into(), items(7))]), 17);
    }

    #[test]
    fn labels_keep_ampersands_and_stay_short() {
        assert_eq!(label("Q&A"), "Q&&A");
        let long = label(&"é".repeat(90));
        assert_eq!(long.chars().count(), 60);
        assert!(long.ends_with('\u{2026}'));
    }

    #[test]
    #[ignore = "reads this PC"]
    fn prints_the_menus() {
        println!("{:?}", texts(&start()));
        let known = crate::search::installed();
        for app in apps::merge(&pins::read().unwrap_or_default(), &apps::list_windows(), 0) {
            let lines = super::app(&app, &known);
            println!("== {} {:?}", app.name, app.aumid);
            // Counts only for lists: they hold private names.
            let own: Vec<_> = lines.iter().rev().take_while(|l| !matches!(l, Line::Separator)).collect();
            println!("  {} lines, last: {own:?}", lines.len());
        }
    }
}
