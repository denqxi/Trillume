mod apps;
mod battery;
mod glass;
mod icons;
mod jumplist;
mod media;
mod menus;
mod motion;
mod network;
mod pins;
mod search;
mod settings;
mod startmenu;
mod startup;
mod taskbar;
mod tray;
mod volume;
mod weather;

use apps::{App, Panel};
use glass::Rect;
use battery::Battery;
use network::Network;
use volume::Volume;
use weather::{City, Reading, Sky};
use media::Track;
use menus::{Act, Line};
use motion::{Glide, Island, Mood, Shape, Side, Slide};
use search::{Kind, Row};
use settings::Settings;
use startup::Startup;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
use tauri::{
    AppHandle, Emitter, Manager, State, WebviewWindow,
    menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    Wry,
};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Dwm::DwmFlush,
    UI::WindowsAndMessaging::{
        FindWindowW, GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOPMOST, SPI_GETCLIENTAREAANIMATION, SWP_NOACTIVATE, SetWindowPos, SystemParametersInfoW, WS_EX_TOPMOST,
    },
};

// Sizes before display scaling
const GAP: f64 = 14.0; // space between the pills and the screen edge
const HEIGHT: f64 = 60.0;
const LEFT_WIDTH: f64 = 136.0;
const LEFT_WIDTH_WEATHER: f64 = 176.0; // room for the temperature
const RIGHT_WIDTH: f64 = 256.0;

const SEARCH_WIDTH: f64 = 560.0;
const RESULTS_GAP: f64 = 8.0; // between the pill and the results above it
const RESULTS_RADIUS: f64 = 22.0;

const ISLAND_GAP: f64 = 8.0;
const ISLAND_DOT: (f64, f64) = (18.0, 18.0);
const ISLAND_LINE: (f64, f64) = (64.0, 5.0);
const ISLAND_SMALL: (f64, f64) = (240.0, 44.0);
const ISLAND_LARGE: (f64, f64) = (380.0, 170.0);
const ISLAND_RADIUS: f64 = 28.0;
const ISLAND_SHRINKS_AFTER: Duration = Duration::from_millis(300);

const HIDE_AFTER: Duration = Duration::from_millis(600);
const SCAN_EVERY: Duration = Duration::from_millis(500);
const PILLS: [(&str, Side); 3] =
    [("left", Side::Left), ("center", Side::Center), ("right", Side::Right)];

fn press(keys: &[u16]) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP};
    unsafe {
        for &k in keys {
            keybd_event(k as u8, 0, 0, 0);
        }
        for &k in keys.iter().rev() {
            keybd_event(k as u8, 0, KEYEVENTF_KEYUP, 0);
        }
    }
}

/// Only these fixed ids can be opened.
#[tauri::command(async)]
fn open(id: &str, x: f64, app: AppHandle) -> Result<(), String> {
    const WIN: u16 = 0x5B;
    const TAB: u16 = 0x09;
    match id {
        "start" => press(&[WIN]),
        "taskview" => press(&[WIN, TAB]),
        "widgets" => press(&[WIN, b'W' as u16]),
        "quick" => press(&[WIN, b'A' as u16]),
        "calendar" => press(&[WIN, b'N' as u16]),
        // Again brings the windows back.
        "desktop" => press(&[WIN, b'D' as u16]),
        "hidden" => return hidden_icons(&app, x).map_err(|e| e.to_string()),
        _ => return Err(format!("unknown id: {id}")),
    }
    Ok(())
}

/// Open or close the hidden tray icons, above the pill. `x` is the button's center on
/// screen, before display scaling.
fn hidden_icons(app: &AppHandle, x: f64) -> Result<(), Box<dyn std::error::Error>> {
    let was_open = tray::flyout().is_some();
    tray::toggle_hidden_icons()?;
    let Some(monitor) = app.primary_monitor()? else { return Ok(()) };
    if was_open {
        return Ok(());
    }
    let work = monitor.work_area();
    let scaled = |size: f64| (size * monitor.scale_factor()).round() as i32;
    let area = Rect {
        x: work.position.x,
        y: work.position.y,
        w: work.size.width as i32,
        h: work.size.height as i32,
    };
    let pill_top = area.y + area.h - scaled(GAP + HEIGHT);
    // Windows opens it beside its own taskbar, under the pill, and settles in steps.
    for _ in 0..30 {
        if let Some(now) = tray::flyout() {
            let to = motion::above((now.w, now.h), scaled(x), area, pill_top, scaled(8.0));
            if (now.x, now.y) != to {
                tray::move_flyout(to);
            }
        }
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// The menu choices, and what they keep running.
struct Choices {
    file: PathBuf,
    settings: Mutex<Settings>,
    /// Brings the Windows taskbar back when this app ends.
    guard: Mutex<Option<taskbar::Guard>>,
    menu_open: AtomicBool,
}

impl Choices {
    fn load(file: PathBuf) -> Self {
        let settings = Mutex::new(Settings::load(&file));
        Self { file, settings, guard: Mutex::default(), menu_open: AtomicBool::new(false) }
    }

    fn get(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    fn change(&self, edit: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings.lock().unwrap();
        edit(&mut settings);
        if let Err(e) = settings.save(&self.file) {
            eprintln!("could not save the settings: {e}");
        }
    }

    /// Hide the Windows taskbar, but only with a guard in place to bring it back.
    fn hide_taskbar(&self) {
        // After a crash the saved state is the real one; now it may still read as hidden.
        let before = self.get().taskbar_before.unwrap_or_else(taskbar::state);
        let mut guard = self.guard.lock().unwrap();
        match taskbar::Guard::start(before) {
            Ok(started) => {
                *guard = Some(started);
                self.change(|s| (s.hide_taskbar, s.taskbar_before) = (true, Some(before)));
                taskbar::keep_hidden();
            }
            Err(e) => eprintln!("left the Windows taskbar alone: {e}"),
        }
    }

    fn show_taskbar(&self) {
        let mut guard = self.guard.lock().unwrap();
        let before = self.get().taskbar_before.unwrap_or(0);
        self.change(|s| (s.hide_taskbar, s.taskbar_before) = (false, None));
        if let Some(running) = guard.take() {
            running.stop();
        }
        taskbar::restore(before);
    }
}

/// Only the installed app starts with Windows: a development build opens a console
/// window and is replaced all the time.
const CAN_START_WITH_WINDOWS: bool = !cfg!(debug_assertions);

fn this_program() -> String {
    std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned()
}

/// What the items of the open menu do, by their number.
#[derive(Default)]
struct Offered {
    acts: Mutex<Vec<Act>>,
    /// The chosen one opens something, which should come to the front.
    opening: AtomicBool,
}

type MenuItems = Vec<Box<dyn IsMenuItem<Wry>>>;

fn as_items(app: &AppHandle, lines: Vec<Line>, acts: &mut Vec<Act>) -> tauri::Result<MenuItems> {
    let mut items: MenuItems = vec![];
    for line in lines {
        items.push(match line {
            Line::Heading(text) => {
                Box::new(MenuItem::new(app, menus::label(&text), false, None::<&str>)?)
            }
            Line::Item(text, act) => {
                acts.push(act);
                let id = format!("act:{}", acts.len() - 1);
                Box::new(MenuItem::with_id(app, id, menus::label(&text), true, None::<&str>)?)
            }
            Line::Separator => Box::new(PredefinedMenuItem::separator(app)?),
            Line::Submenu(text, lines) => {
                let inner = as_items(app, lines, acts)?;
                Box::new(Submenu::with_items(app, menus::label(&text), true, &borrowed(&inner))?)
            }
        });
    }
    Ok(items)
}

fn borrowed(items: &MenuItems) -> Vec<&dyn IsMenuItem<Wry>> {
    items.iter().map(|item| item.as_ref()).collect()
}

/// Trillume's own choices.
fn options(app: &AppHandle, now: Settings) -> tauri::Result<MenuItems> {
    let check = |id, text, on| CheckMenuItem::with_id(app, id, text, true, on, None::<&str>);
    let start = if CAN_START_WITH_WINDOWS {
        check("startup", "Start with Windows", Startup::new().is_on(&this_program()))?
    } else {
        let text = "Start with Windows (installed app only)";
        CheckMenuItem::with_id(app, "startup", text, false, false, None::<&str>)?
    };
    Ok(vec![
        Box::new(check("auto_hide", "Auto-hide", !now.always_open)?),
        Box::new(check("always_open", "Always open", now.always_open)?),
        Box::new(PredefinedMenuItem::separator(app)?),
        Box::new(check("hide_taskbar", "Hide Windows taskbar", now.hide_taskbar)?),
        Box::new(start),
        Box::new(check("music_island", "Music island", now.music_island)?),
        Box::new(PredefinedMenuItem::separator(app)?),
        Box::new(MenuItem::with_id(app, "city", "Weather city\u{2026}", true, None::<&str>)?),
        Box::new(check("fahrenheit", "Fahrenheit", now.fahrenheit)?),
        Box::new(PredefinedMenuItem::separator(app)?),
        Box::new(MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?),
    ])
}

/// The right-click menu: Start's or an app's own with Trillume's options below, or just
/// those. Stays here until it closes.
#[tauri::command(async)]
fn menu(
    app: AppHandle,
    window: WebviewWindow,
    choices: State<Choices>,
    offered: State<Offered>,
    start: bool,
    key: Option<String>,
) -> Result<(), String> {
    if choices.menu_open.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let front = apps::foreground();
    offered.opening.store(false, Ordering::SeqCst);
    let popup = || -> tauri::Result<()> {
        let lines = match key.and_then(|key| listed(&app.state::<Apps>(), &key).ok()) {
            Some(clicked) => {
                let installed = app.state::<Finder>().installed.lock().unwrap().clone();
                menus::app(&clicked, &installed)
            }
            None if start => menus::start(),
            None => vec![],
        };
        let own = options(&app, choices.get())?;
        let mut acts = vec![];
        let mut items = as_items(&app, lines, &mut acts)?;
        *offered.acts.lock().unwrap() = acts;
        if items.is_empty() {
            items = own;
        } else {
            items.push(Box::new(PredefinedMenuItem::separator(&app)?));
            items.push(Box::new(Submenu::with_items(&app, "Trillume options", true, &borrowed(&own))?));
        }
        window.popup_menu(&Menu::with_items(&app, &borrowed(&items))?)
    };
    let result = popup().map_err(|e| e.to_string());
    // The choice arrives just after the menu closes. What it opens may only come to the
    // front while this program is still there, so the focus is not given back first.
    let closed = Instant::now();
    while !offered.opening.load(Ordering::SeqCst) && closed.elapsed() < Duration::from_millis(100) {
        thread::sleep(Duration::from_millis(5));
    }
    if !offered.opening.load(Ordering::SeqCst) {
        apps::focus(front);
    }
    choices.menu_open.store(false, Ordering::SeqCst);
    result
}

/// Does what the numbered item of Start's or an app's menu says.
fn perform(app: &AppHandle, number: usize) {
    let offered = app.state::<Offered>();
    let Some(act) = offered.acts.lock().unwrap().get(number).cloned() else { return };
    offered.opening.store(!matches!(act, Act::Close(_)), Ordering::SeqCst);
    // Off the main thread: a slow launch must not freeze the pills.
    thread::spawn(move || {
        if let Err(e) = menus::act(&act) {
            eprintln!("{e}");
        }
    });
}

fn chosen(app: &AppHandle, id: &str) {
    if let Some(number) = id.strip_prefix("act:").and_then(|n| n.parse().ok()) {
        return perform(app, number);
    }
    let choices = app.state::<Choices>();
    match id {
        "auto_hide" => choices.change(|s| s.always_open = false),
        "music_island" => choices.change(|s| s.music_island = !s.music_island),
        "always_open" => choices.change(|s| s.always_open = true),
        "fahrenheit" => {
            choices.change(|s| s.fahrenheit = !s.fahrenheit);
            let _ = app.emit_to("left", "weather", weather_shown(app));
        }
        "city" => {
            // The closing menu gives the focus back; the picker must take it after that.
            let app = app.clone();
            thread::spawn(move || {
                while app.state::<Choices>().menu_open.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(10));
                }
                let _ = app.emit_to("center", "pick_city", ());
            });
        }
        "hide_taskbar" if choices.get().hide_taskbar => choices.show_taskbar(),
        "hide_taskbar" => choices.hide_taskbar(),
        "startup" => {
            let (list, exe) = (Startup::new(), this_program());
            let done = if list.is_on(&exe) { list.turn_off() } else { list.turn_on(&exe) };
            if let Err(e) = done {
                eprintln!("could not change starting with Windows: {e}");
            }
        }
        // The guard puts the Windows taskbar back.
        "quit" => app.exit(0),
        _ => {}
    }
}

/// The blur behind each pill. Empty when Windows does not offer it.
#[derive(Default)]
struct Frosted(OnceLock<HashMap<String, glass::Pane>>);

/// The apps the page may show and click, as of the last scan.
#[derive(Default)]
struct Apps(Mutex<Vec<App>>);

#[derive(Default)]
struct Icons(Mutex<HashMap<String, Option<String>>>);

/// Search in the center pill.
#[derive(Default)]
struct Finder {
    open: AtomicBool,
    /// How tall the results panel should be, before display scaling.
    height: Mutex<f64>,
    installed: Mutex<Vec<search::Entry>>,
    /// The cities in the results panel.
    cities: Mutex<Vec<City>>,
    /// The window to go back to when search is cancelled.
    front: Mutex<isize>,
}

fn refresh_installed(app: AppHandle) {
    thread::spawn(move || {
        let found = search::installed();
        *app.state::<Finder>().installed.lock().unwrap() = found;
    });
}

#[tauri::command(async)]
fn open_search(app: AppHandle, window: WebviewWindow, finder: State<Finder>) -> Result<(), String> {
    *finder.front.lock().unwrap() = apps::foreground();
    refresh_installed(app.clone());
    // The pills never take the focus, except this one while it needs the keyboard.
    window.set_focusable(true).map_err(|e| e.to_string())?;
    apps::focus(window.hwnd().map_err(|e| e.to_string())?.0 as isize);
    finder.open.store(true, Ordering::SeqCst);
    window.set_focus().map_err(|e| e.to_string())
}

fn end_search(app: &AppHandle) {
    let finder = app.state::<Finder>();
    if !finder.open.swap(false, Ordering::SeqCst) {
        return;
    }
    *finder.height.lock().unwrap() = 0.0;
    if let Some(window) = app.get_webview_window("center") {
        let _ = window.set_focusable(false);
    }
    let _ = app.emit_to("center", "search_closed", ());
}

/// Esc or the close button: back to what was in front before.
#[tauri::command(async)]
fn close_search(app: AppHandle, finder: State<Finder>) {
    let front = *finder.front.lock().unwrap();
    end_search(&app);
    apps::focus(front);
}

#[tauri::command(async)]
fn find(query: &str, finder: State<Finder>) -> Vec<Row> {
    search::rows(query, &finder.installed.lock().unwrap())
}

#[tauri::command(async)]
fn find_city(query: &str, finder: State<Finder>, choices: State<Choices>) -> Vec<Row> {
    let query = query.trim();
    if query.is_empty() {
        return choices.get().city.map(|_| search::no_weather_row()).into_iter().collect();
    }
    // The service finds nothing for a single letter.
    if query.chars().count() < 2 {
        return vec![];
    }
    let found = weather::find(query);
    let rows = search::city_rows(found.as_deref());
    *finder.cities.lock().unwrap() = found.unwrap_or_default();
    rows
}

#[tauri::command(async)]
fn pick_city(kind: Kind, key: &str, name: &str, app: AppHandle, finder: State<Finder>) -> Result<(), String> {
    let city = match kind {
        Kind::City => {
            let cities = finder.cities.lock().unwrap();
            // A slower answer may have replaced the list the page shows.
            let same = |city: &&City| name.starts_with(&city.name);
            let city = key.parse::<usize>().ok().and_then(|i| cities.get(i)).filter(same).cloned();
            Some(city.ok_or_else(|| format!("unknown city: {name}"))?)
        }
        Kind::NoWeather => None,
        _ => return Ok(()),
    };
    app.state::<Choices>().change(|s| s.city = city);
    close_search(app.clone(), finder);
    Ok(())
}

#[tauri::command]
fn size_results(height: f64, finder: State<Finder>) {
    if height.is_finite() && finder.open.load(Ordering::SeqCst) {
        *finder.height.lock().unwrap() = height.clamp(0.0, 600.0);
    }
}

#[tauri::command(async)]
fn run_result(kind: Kind, key: &str, query: &str, app: AppHandle, finder: State<Finder>) -> Result<(), String> {
    let target = match kind {
        Kind::App if finder.installed.lock().unwrap().iter().any(|entry| entry.id == key) => {
            format!(r"shell:AppsFolder\{key}")
        }
        Kind::App => return Err(format!("unknown app: {key}")),
        Kind::Files => search::files_link(query),
        Kind::Web => search::web_link(query),
        _ => return Err("not something to open".into()),
    };
    let result = apps::launch(&target);
    end_search(&app);
    result
}

/// The last weather, and whose and when it was.
#[derive(Default)]
struct Weather(Mutex<Option<(City, Reading, SystemTime)>>);

/// What the weather button shows.
#[derive(Clone, serde::Serialize)]
struct WeatherShown {
    city: String,
    sky: Sky,
    night: bool,
    degrees: i32,
    unit: char,
    /// Milliseconds since 1970, as the page counts.
    read_at: u64,
}

fn weather_shown(app: &AppHandle) -> Option<WeatherShown> {
    let (city, reading, at) = app.state::<Weather>().0.lock().unwrap().clone()?;
    // Only now: the page can ask before the choices are loaded, but there is no weather yet.
    let fahrenheit = app.state::<Choices>().get().fahrenheit;
    Some(WeatherShown {
        city: city.name,
        sky: reading.sky,
        night: reading.night,
        degrees: weather::degrees(reading.celsius, fahrenheit),
        unit: if fahrenheit { 'F' } else { 'C' },
        read_at: at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
    })
}

#[tauri::command]
fn weather_now(app: AppHandle) -> Option<WeatherShown> {
    weather_shown(&app)
}

/// Keep the weather fresh. Goes by the clock, so it catches up at once after sleep.
fn watch_weather(app: AppHandle) {
    const EVERY: Duration = Duration::from_secs(30 * 60);
    const RETRY: Duration = Duration::from_secs(2 * 60);
    const KEEP: Duration = Duration::from_secs(2 * 60 * 60);
    let age = |at: SystemTime| at.elapsed().unwrap_or(Duration::MAX);
    // The city last asked about, when, and whether it worked.
    let mut asked: Option<(City, SystemTime, bool)> = None;
    loop {
        let city = app.state::<Choices>().get().city;
        let weather = app.state::<Weather>();
        let outdated = weather.0.lock().unwrap().as_ref().is_some_and(|(of, _, at)| Some(of) != city.as_ref() || age(*at) > KEEP);
        if outdated {
            *weather.0.lock().unwrap() = None;
            let _ = app.emit_to("left", "weather", weather_shown(&app));
        }
        if let Some(city) = city {
            let due = asked.as_ref().is_none_or(|(of, at, worked)| {
                *of != city || age(*at) > if *worked { EVERY } else { RETRY }
            });
            if due {
                let reading = weather::read(&city);
                asked = Some((city.clone(), SystemTime::now(), reading.is_some()));
                // The user may have picked another one meanwhile.
                if let Some(reading) = reading
                    && app.state::<Choices>().get().city.as_ref() == Some(&city)
                {
                    *weather.0.lock().unwrap() = Some((city, reading, SystemTime::now()));
                    let _ = app.emit_to("left", "weather", weather_shown(&app));
                }
            }
        } else {
            asked = None;
        }
        thread::sleep(SCAN_EVERY);
    }
}

/// What the music island shows.
#[derive(Default)]
struct Player {
    track: Mutex<Option<Track>>,
    cover: Mutex<Option<String>>,
    source: Mutex<String>,
    last_playing: Mutex<Option<Instant>>,
    /// Whether a window is under the island, such as a browser with its tabs.
    covering: AtomicBool,
}

/// Keep the track fresh, on its own thread because a stuck player can block it.
fn watch_music(app: AppHandle) {
    let mut watcher = loop {
        match media::Watcher::new() {
            Ok(watcher) => break watcher,
            Err(_) => thread::sleep(Duration::from_secs(5)),
        }
    };
    loop {
        let now = watcher.look();
        let player = app.state::<Player>();
        if now.as_ref().is_some_and(|track| track.playing) {
            *player.last_playing.lock().unwrap() = Some(Instant::now());
        }
        player.source.lock().unwrap().clone_from(&watcher.source);
        player.cover.lock().unwrap().clone_from(&watcher.cover);
        let changed = {
            let mut last = player.track.lock().unwrap();
            let changed = *last != now;
            last.clone_from(&now);
            changed
        };
        if changed {
            let _ = app.emit_to("island", "track", now);
        }
        thread::sleep(SCAN_EVERY);
    }
}

#[tauri::command]
fn now_playing(player: State<Player>) -> Option<Track> {
    player.track.lock().unwrap().clone()
}

#[tauri::command]
fn cover(player: State<Player>) -> Option<String> {
    player.cover.lock().unwrap().clone()
}

#[tauri::command]
fn control_music(action: String, player: State<Player>) {
    media::control(action, player.source.lock().unwrap().clone());
}

#[tauri::command(async)]
fn show_player(player: State<Player>) {
    let source = player.source.lock().unwrap().clone();
    if let Some(win) = apps::list_windows().iter().find(|win| apps::plays(win, &source)) {
        apps::bring_back(win.hwnd);
    }
}

/// What the icons in the right pill show.
#[derive(Clone, PartialEq, serde::Serialize)]
struct Status {
    battery: Option<Battery>,
    volume: Option<Volume>,
    network: Network,
}

impl Status {
    fn read() -> Self {
        Self { battery: battery::read(), volume: volume::read(), network: network::read() }
    }
}

#[tauri::command(async)]
fn status_now() -> Status {
    Status::read()
}

/// The width the center page asked for.
struct CenterWidth(Mutex<f64>);

/// Pages can ask while the app is still starting, so this waits for the answer.
#[tauri::command(async)]
fn frosted(state: State<Frosted>) -> bool {
    !state.0.wait().is_empty()
}

#[tauri::command]
fn list_apps(state: State<Apps>) -> Vec<App> {
    state.0.lock().unwrap().clone()
}

fn listed(state: &Apps, key: &str) -> Result<App, String> {
    let apps = state.0.lock().unwrap();
    apps.iter().find(|app| app.key == key).cloned().ok_or_else(|| format!("unknown app: {key}"))
}

// Off the main thread: a slow launch must not freeze the pills.
#[tauri::command(async)]
fn activate(key: &str, state: State<Apps>) -> Result<(), String> {
    apps::click(&listed(&state, key)?)
}

#[tauri::command(async)]
fn app_icon(
    key: &str,
    state: State<Apps>,
    finder: State<Finder>,
    icons: State<Icons>,
) -> Result<Option<String>, String> {
    let exe = match listed(&state, key) {
        Ok(app) => app.exe,
        Err(_) if finder.installed.lock().unwrap().iter().any(|entry| entry.id == key) => None,
        Err(e) => return Err(e),
    };
    let mut icons = icons.0.lock().unwrap();
    let load = || {
        let store = if key.starts_with("shell:") { key.into() } else { format!(r"shell:AppsFolder\{key}") };
        icons::data_url(&exe.unwrap_or(store))
    };
    Ok(icons.entry(key.into()).or_insert_with(load).clone())
}

#[tauri::command]
fn resize_center(width: f64, state: State<CenterWidth>) {
    if width.is_finite() {
        *state.0.lock().unwrap() = width.max(HEIGHT);
    }
}

/// Keep the list of pinned and open apps fresh.
fn scan(app: AppHandle) {
    let mut pins = vec![];
    let mut last_status = None;
    for round in (0..5).cycle() {
        if round == 0 {
            // A failed read keeps the last good pins.
            pins = pins::read().unwrap_or(pins);
        }
        let windows = apps::list_windows();
        let covering = island_spot(&app).is_some_and(|spot| apps::any_under(&windows, spot));
        app.state::<Player>().covering.store(covering, Ordering::Relaxed);
        let now = apps::merge(&pins, &windows, apps::foreground());
        let state = app.state::<Apps>();
        let mut last = state.0.lock().unwrap();
        if *last != now {
            last.clone_from(&now);
            drop(last);
            let _ = app.emit_to("center", "apps", now);
        } else {
            drop(last);
        }
        let status = Some(Status::read());
        if status != last_status {
            let _ = app.emit_to("right", "status", &status);
            last_status = status;
        }
        let choices = app.state::<Choices>();
        // Holding the guard keeps this from racing the menu's "show" choice.
        let guard = choices.guard.lock().unwrap();
        if guard.is_some() {
            taskbar::keep_hidden();
        }
        drop(guard);
        thread::sleep(SCAN_EVERY);
    }
}

/// Where the island's pill sits, in screen pixels.
fn island_spot(app: &AppHandle) -> Option<Rect> {
    let monitor = app.primary_monitor().ok()??;
    let (area, scale) = (monitor.work_area(), monitor.scale_factor());
    let scaled = |size: f64| (size * scale).round() as i32;
    let (w, h) = (scaled(ISLAND_SMALL.0), scaled(ISLAND_SMALL.1));
    let x = area.position.x + (area.size.width as i32 - w) / 2;
    Some(Rect { x, y: area.position.y + scaled(ISLAND_GAP), w, h })
}

/// Everything that moves, by pill in the order of `PILLS`.
struct Stage {
    slides: [Slide; 3],
    out: [bool; 3],
    left_width: Glide,
    center_width: Glide,
    results_height: Glide,
    island: Slide,
    island_out: bool,
    island_width: Glide,
    island_height: Glide,
    island_gap: Glide,
}

/// Put every pill where the stage says, cut so none shows on the next screen.
fn draw(app: &AppHandle, stage: &Stage) -> tauri::Result<()> {
    let Some(monitor) = app.primary_monitor()? else { return Ok(()) };
    let work = monitor.work_area();
    let area = Rect {
        x: work.position.x,
        y: work.position.y,
        w: work.size.width as i32,
        h: work.size.height as i32,
    };
    let full = |m: &tauri::Monitor| Rect {
        x: m.position().x,
        y: m.position().y,
        w: m.size().width as i32,
        h: m.size().height as i32,
    };
    let monitors: Vec<Rect> = app.available_monitors()?.iter().map(full).collect();
    let bounds = motion::open_sides(area, full(&monitor), &monitors);
    let scaled = |size: f64| (size * monitor.scale_factor()).round() as i32;
    let gap = scaled(GAP);
    let (left, right) = (scaled(stage.left_width.now()), scaled(RIGHT_WIDTH));
    let place = |label: &str, hwnd: HWND, pill: Rect, radius: i32, above: HWND, entering: bool| {
        let cut = || {
            glass::clip(hwnd, pill, bounds);
            if let Some(pane) = app.state::<Frosted>().0.get().and_then(|panes| panes.get(label)) {
                let _ = pane.clip(pill, bounds, radius as f32);
            }
        };
        // Cut first on the way out, so nothing pokes past the edge for a frame.
        if !entering {
            cut();
        }
        let _ = unsafe { SetWindowPos(hwnd, Some(above), pill.x, pill.y, pill.w, pill.h, SWP_NOACTIVATE) };
        if entering {
            cut();
        }
    };
    for (i, (label, side)) in PILLS.into_iter().enumerate() {
        let slide = &stage.slides[i];
        let Some(window) = app.get_webview_window(label) else { continue };
        let width = match side {
            Side::Left => left,
            Side::Right => right,
            Side::Center | Side::Top => {
                motion::fit_width(scaled(stage.center_width.now()), area.w, left, right, gap)
            }
        };
        let size = (width, scaled(HEIGHT));
        let (x, y) =
            slide.position(motion::shown(side, size, area, gap), motion::hidden(side, size, area, gap));
        let pill = Rect { x, y, w: size.0, h: size.1 };
        let sliding = slide.progress < 1.0;
        let above = if sliding && side == Side::Center { taskbar() } else { HWND_TOPMOST };
        place(label, window.hwnd()?, pill, pill.h / 2, above, stage.out[i]);
    }
    if let Some(window) = app.get_webview_window("results") {
        let width = motion::fit_width(scaled(SEARCH_WIDTH), area.w, left, right, gap);
        let height = scaled(stage.results_height.now()).max(1);
        let bottom = area.y + area.h - gap - scaled(HEIGHT) - scaled(RESULTS_GAP);
        let panel = Rect { x: area.x + (area.w - width) / 2, y: bottom - height, w: width, h: height };
        let radius = scaled(RESULTS_RADIUS).min(height / 2);
        place("results", window.hwnd()?, panel, radius, HWND_TOPMOST, true);
    }
    if let Some(window) = app.get_webview_window("island") {
        let size = (scaled(stage.island_width.now()), scaled(stage.island_height.now()));
        let gap = scaled(stage.island_gap.now());
        let (x, y) = stage.island.position(
            motion::shown(Side::Top, size, area, gap),
            motion::hidden(Side::Top, size, area, gap),
        );
        let pill = Rect { x, y, w: size.0, h: size.1 };
        let radius = scaled(ISLAND_RADIUS).min(size.1 / 2);
        place("island", window.hwnd()?, pill, radius, HWND_TOPMOST, stage.island_out);
    }
    Ok(())
}

/// The Windows taskbar, which the center pill slides behind. While a full-screen app
/// covers it, the pill goes on top of everything instead.
fn taskbar() -> HWND {
    unsafe {
        FindWindowW(windows::core::w!("Shell_TrayWnd"), None)
            .ok()
            .filter(|&bar| GetWindowLongPtrW(bar, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0)
            .unwrap_or(HWND_TOPMOST)
    }
}

fn animations_on() -> bool {
    let mut on = windows::core::BOOL(1);
    let _ = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), Default::default())
    };
    on.as_bool()
}

/// Whether the mouse is within `zone` (before display scaling) of the bottom edge.
fn mouse_near(app: &AppHandle, zone: f64) -> Option<bool> {
    let cursor = app.cursor_position().ok()?;
    let monitor = app.primary_monitor().ok()??;
    let area = monitor.work_area();
    let bottom = (area.position.y + area.size.height as i32) as f64;
    let left = area.position.x as f64;
    let inside_x = cursor.x >= left && cursor.x < left + area.size.width as f64;
    let zone = zone * monitor.scale_factor();
    Some(inside_x && cursor.y >= bottom - zone && cursor.y <= bottom)
}

/// Whether the mouse is over the music island or right above it, given its measures before display scaling.
fn mouse_on_island(app: &AppHandle, width: f64, bottom: f64) -> bool {
    let (Ok(cursor), Ok(Some(monitor))) = (app.cursor_position(), app.primary_monitor()) else {
        return false;
    };
    let (area, scale) = (monitor.work_area(), monitor.scale_factor());
    let x = (cursor.x - area.position.x as f64 - area.size.width as f64 / 2.0).abs() / scale;
    let y = (cursor.y - area.position.y as f64) / scale;
    x <= width / 2.0 && (0.0..=bottom).contains(&y)
}

fn app_fills_screen(app: &AppHandle) -> bool {
    app.primary_monitor().ok().flatten().is_some_and(|m| {
        let (at, size) = (m.position(), m.size());
        apps::full_screen(Rect { x: at.x, y: at.y, w: size.width as i32, h: size.height as i32 })
    })
}

/// Slide in when the mouse touches the bottom edge, out when it moves away, or stay
/// out in always-open mode.
fn auto_hide(app: AppHandle) {
    let mut stage = Stage {
        slides: [0.0; 3].map(|progress| Slide { progress }),
        out: [false; 3],
        left_width: Glide::at(LEFT_WIDTH),
        center_width: Glide::at(0.0),
        results_height: Glide::at(0.0),
        island: Slide { progress: 0.0 },
        island_out: false,
        island_width: Glide::at(ISLAND_DOT.0),
        island_height: Glide::at(ISLAND_DOT.1),
        island_gap: Glide::at(ISLAND_GAP),
    };
    let mut want = false;
    let mut last_near = Instant::now();
    // While something moves: the time of the last frame, and whether to animate.
    let mut moving: Option<(Instant, bool)> = None;
    let mut drawn = None;
    let mut results_out = false;
    let mut search_seen = Searching::No;
    let mut last_on_island: Option<Instant> = None;
    let mut on_island_since: Option<Instant> = None;
    let mut island_shape = Shape::Dot;
    // The song on show, and when it was new.
    let mut news = (String::new(), Instant::now());
    loop {
        let progress = stage.slides[0].progress.max(stage.slides[1].progress);
        let Some(near) = mouse_near(&app, motion::trigger_zone(want, progress)) else {
            thread::sleep(Duration::from_millis(100));
            continue;
        };
        if near {
            last_near = Instant::now();
        }
        let searching = search_seen.update(&app);
        let choices = app.state::<Choices>();
        let settings = choices.get();
        let full_screen = app_fills_screen(&app);
        want = Mood {
            always_open: settings.always_open,
            near: near || (want && last_near.elapsed() < HIDE_AFTER),
            menu_open: searching || choices.menu_open.load(Ordering::SeqCst),
            full_screen,
        }
        .want_shown();
        let panel = apps::open_panel();
        stage.out = [want, want && panel != Some(Panel::Start), want && panel != Some(Panel::Side)];

        let island_bottom = stage.island_gap.now() + stage.island_height.now();
        if stage.island.progress > 0.0 && mouse_on_island(&app, stage.island_width.now(), island_bottom) {
            on_island_since.get_or_insert_with(Instant::now);
        } else {
            on_island_since = None;
        }
        if motion::island_hovered(island_shape, on_island_since.map(|at| at.elapsed().as_secs_f64())) {
            last_on_island = Some(Instant::now());
        }
        let hovered = last_on_island.is_some_and(|at| at.elapsed() < ISLAND_SHRINKS_AFTER);
        let player = app.state::<Player>();
        let island_wanted = Island {
            enabled: settings.music_island,
            full_screen,
            playing: player.track.lock().unwrap().as_ref().map(|track| track.playing),
            quiet_for: player.last_playing.lock().unwrap().map(|at| at.elapsed().as_secs_f64()),
            hovered,
        }
        .want_shown();
        let is_dot = stage.island_width.now() == ISLAND_DOT.0;
        let (down, open) = motion::island_moves(island_wanted, stage.island.progress, is_dot);
        stage.island_out = down;
        let song = player.track.lock().unwrap().as_ref().map(|track| track.title.clone()).unwrap_or_default();
        if !open || song != news.0 {
            news = (song, Instant::now());
        }
        let covering = player.covering.load(Ordering::Relaxed);
        island_shape = motion::island_shape(open, hovered, covering, news.1.elapsed().as_secs_f64());
        let ((width, height), gap) = match island_shape {
            Shape::Dot => (ISLAND_DOT, ISLAND_GAP),
            Shape::Line => (ISLAND_LINE, 0.0),
            Shape::Pill => (ISLAND_SMALL, ISLAND_GAP),
            Shape::Card => (ISLAND_LARGE, ISLAND_GAP),
        };
        stage.island_gap.aim(gap);
        stage.island_width.aim(width);
        stage.island_height.aim(height);

        let asked = *app.state::<CenterWidth>().0.lock().unwrap();
        stage.center_width.aim(if searching { SEARCH_WIDTH } else { asked });
        stage.results_height.aim(*app.state::<Finder>().height.lock().unwrap());
        let has_weather = app.state::<Weather>().0.lock().unwrap().is_some();
        stage.left_width.aim(if has_weather { LEFT_WIDTH_WEATHER } else { LEFT_WIDTH });
        if stage.slides[0].progress == 0.0 {
            stage.left_width.step(0.0, false);
        }
        if stage.slides[1].progress == 0.0 {
            // Nobody sees the pill, so it can take its size at once.
            stage.center_width.step(0.0, false);
        }

        // The space the Windows taskbar leaves can change at any time.
        let layout = app.primary_monitor().ok().flatten().map(|m| (m.work_area().position, m.work_area().size));
        let arrived = stage.slides.iter().zip(stage.out).all(|(s, out)| s.progress == f64::from(u8::from(out)));
        let island_arrived = stage.island.progress == f64::from(u8::from(stage.island_out));
        let sized = [&stage.left_width, &stage.center_width, &stage.results_height, &stage.island_width, &stage.island_height, &stage.island_gap]
            .iter()
            .all(|size| size.done());
        let out = want || stage.island_out;
        if arrived && island_arrived && sized && (!out || layout == drawn) {
            moving = None;
            thread::sleep(Duration::from_millis(if out { 30 } else { 100 }));
            continue;
        }

        let (last_frame, animate) = *moving.get_or_insert_with(|| (Instant::now(), animations_on()));
        let starting: Vec<usize> =
            (0..3).filter(|&i| stage.out[i] && stage.slides[i].progress == 0.0).collect();
        let open_results = !results_out && !stage.results_height.done();
        let island_starts = stage.island_out && stage.island.progress == 0.0;
        if !starting.is_empty() || open_results || island_starts {
            // In place before they become visible.
            let _ = draw(&app, &stage);
            starting.iter().for_each(|&i| show(&app, PILLS[i].0, true));
            if island_starts {
                show(&app, "island", true);
            }
            if open_results {
                show(&app, "results", true);
                results_out = true;
            }
        }
        // Wait for the screen's next frame.
        if unsafe { DwmFlush() }.is_err() {
            thread::sleep(Duration::from_millis(8));
        }
        let passed = last_frame.elapsed().as_secs_f64() * 1000.0;
        moving = Some((Instant::now(), animate));
        let before = stage.slides.each_ref().map(|slide| slide.progress);
        for (slide, out) in stage.slides.iter_mut().zip(stage.out) {
            slide.step(out, passed, animate);
        }
        stage.left_width.step(passed, animate);
        stage.center_width.step(passed, animate);
        stage.results_height.step(passed, animate);
        let island_before = stage.island.progress;
        stage.island.step(stage.island_out, passed, animate);
        stage.island_width.step(passed, animate);
        stage.island_height.step(passed, animate);
        stage.island_gap.step(passed, animate);
        drawn = layout;
        let _ = draw(&app, &stage);
        for (i, (label, _)) in PILLS.into_iter().enumerate() {
            if before[i] > 0.0 && stage.slides[i].progress == 0.0 {
                show(&app, label, false);
            }
        }
        if island_before > 0.0 && stage.island.progress == 0.0 {
            show(&app, "island", false);
        }
        if results_out && stage.results_height.done() && stage.results_height.now() == 0.0 {
            show(&app, "results", false);
            results_out = false;
        }
    }
}

/// Follows an open search, and ends it once the user clicks elsewhere.
enum Searching {
    No,
    /// Waiting for the keyboard focus to arrive.
    Opening(Instant),
    Focused,
}

impl Searching {
    fn update(&mut self, app: &AppHandle) -> bool {
        const PATIENCE: Duration = Duration::from_secs(1);
        if !app.state::<Finder>().open.load(Ordering::SeqCst) {
            *self = Self::No;
            return false;
        }
        // Pressing the mouse on a result brings the results panel to the front. Closing
        // then would pull the row away before the button comes up.
        let front = apps::foreground();
        let in_front = ["center", "results"].into_iter().any(|label| {
            let hwnd = app.get_webview_window(label).and_then(|w| w.hwnd().ok());
            hwnd.is_some_and(|hwnd| hwnd.0 as isize == front)
        });
        match self {
            _ if in_front => *self = Self::Focused,
            Self::No => *self = Self::Opening(Instant::now()),
            Self::Opening(since) if since.elapsed() < PATIENCE => {}
            _ => {
                end_search(app);
                *self = Self::No;
                return false;
            }
        }
        true
    }
}

fn show(app: &AppHandle, label: &str, visible: bool) {
    if let Some(window) = app.get_webview_window(label) {
        let _ = if visible { window.show() } else { window.hide() };
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    if taskbar::ran_as_guard() {
        return;
    }
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            open, menu, frosted, list_apps, activate, app_icon, resize_center,
            open_search, close_search, find, size_results, run_result,
            now_playing, cover, control_music, show_player, status_now,
            find_city, pick_city, weather_now
        ])
        // Pages can call in before setup runs, so their state comes first.
        .manage(Frosted::default())
        .manage(Apps::default())
        .manage(Offered::default())
        .manage(Icons::default())
        .manage(Finder::default())
        .manage(Player::default())
        .manage(Weather::default())
        .manage(CenterWidth(Mutex::new(300.0)))
        .on_menu_event(|app, event| chosen(app, event.id().as_ref()))
        .setup(|app| {
            let choices = Choices::load(app.path().app_config_dir()?.join("settings.json"));
            if choices.get().hide_taskbar {
                choices.hide_taskbar();
            }
            app.manage(choices);
            // Without glass the page falls back to a darker tint.
            let mut panes = HashMap::new();
            if let Ok(glass) = glass::Glass::new() {
                for (label, window) in app.webview_windows() {
                    match glass.pane(window.hwnd()?) {
                        Ok(pane) => _ = panes.insert(label, pane),
                        Err(e) => eprintln!("no glass for {label}: {e}"),
                    }
                }
                app.manage(glass);
            }
            let _ = app.state::<Frosted>().0.set(panes);
            refresh_installed(app.handle().clone());
            let handle = app.handle().clone();
            thread::spawn(move || scan(handle));
            let handle = app.handle().clone();
            thread::spawn(move || watch_music(handle));
            let handle = app.handle().clone();
            thread::spawn(move || watch_weather(handle));
            let handle = app.handle().clone();
            thread::spawn(move || auto_hide(handle));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the taskbar");
}
