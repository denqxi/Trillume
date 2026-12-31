# Trillume: project notes

Goal: minimalist Windows 11 taskbar replacement, Tauri 2 + plain HTML/CSS/JS.

## Design decisions
- Three floating pills: left (Start, widgets), center (search, task view, pinned and open apps), right (tray, quick settings, clock, show desktop).
- Frosted glass: Windows blur behind a milky slate tint with a light sheen (a near-black tint looks flat over dark wallpapers), bright gradient hairline border, fully rounded.
- One-color white icons; custom icons in src/icons override them. Only the music cover is in color.
- Auto-hide, triggered at the bottom edge; all three appear together. Left slides off the left side, right off the right side, center off the bottom.
- Right-click on Start or an app: a copy of what Windows shows there, drawn by Trillume because Windows lets no program extend its own menus, with "Trillume options" as a submenu. No pin or unpin: Windows blocks that. Anywhere else on the pills, just the options.
- Trillume options: auto-hide (default) or always open, hide the Windows taskbar (off by default), start with Windows (off by default, greyed out in development builds), quit. In always-open mode the pills float over windows and give way to full-screen apps.
- Search expands the center pill into a field; results (installed apps, then hand-offs to File Explorer and Google) sit in a panel above. Only this pill ever takes keyboard focus, and only while searching.
- The right pill slides aside while Windows' quick settings or calendar is open: those panels cannot be moved or shortened without cutting them off. The center pill does the same for Start and Windows' own search.
- Music island at the top center: drops in as a dot, opens into a small pill while something plays, a card with controls under the mouse, and closes back into a dot to leave. Over a window it tucks into a thin line at the top edge 3 s after a song starts, so tabs stay usable; the mouse must rest on the line to open the card. Leaves 10 s after a pause, or with the player; hidden in full screen. A paused player keeps it until another one plays, so its play button never starts a different app.
- The Wi-Fi, volume and battery icons are live: signal arcs (or a cable, a slash, a "!" without internet), sound waves or a cross, charge and a bolt while plugged in.
- Weather: Open-Meteo, only for a city the user picks (the search field doubles as the picker). Nothing is sent before that. Every 30 min; a reading older than 2 h gives way to the plain cloud. Its license asks for the credit in the tooltip.
- Pins come from the Windows taskbar. A dot marks open apps, a wider dash the one in front.
- Spatial click sound panned by icon position.

## Layout
- src/: one page shared by five windows (window label picks the pill, the results panel or the island)
- src-tauri/src/lib.rs: slide loop, app scan, commands (the page can only open fixed ids and listed apps)
- src-tauri/src/motion.rs: slide and size math, no window calls
- src-tauri/src/glass.rs: blur and clipping. The blur is a compositor backdrop because the acrylic window attribute ignores round shapes.
- src-tauri/src/pins.rs: Windows taskbar pins (undocumented registry data)
- src-tauri/src/apps.rs: open windows, merging with pins, click behavior
- src-tauri/src/search.rs: installed apps, ranking, search links
- src-tauri/src/settings.rs: menu choices, saved as settings.json in the app config folder
- src-tauri/src/startup.rs: the per-user Run entry; also respects Task Manager's switch
- src-tauri/src/taskbar.rs: hides the Windows taskbar. A guard process owned by Explorer restores it however this app ends; an ordinary child dies with the dev tools.
- src-tauri/src/media.rs: what is playing and its controls. Needs multithreaded COM; on a thread set up for shell calls it hangs forever.
- src-tauri/src/{battery,volume,network}.rs: what the right pill's icons show
- src-tauri/src/weather.rs: city lookup and current weather
- src-tauri/src/menus.rs: what those two menus contain and what their items do
- src-tauri/src/startmenu.rs: Start's entries (Windows' WinX folder) and signing out, sleep, shutting down
- src-tauri/src/jumplist.rs: an app's tasks and recent items (undocumented files)
- src-tauri/src/icons.rs: app icons as PNG
- src-tauri/src/tray.rs: opens Windows' hidden tray icons by pressing the taskbar's own arrow through UI Automation
- src-tauri/tauri.conf.json: starting window sizes (lib.rs sets the real ones). The identifier keeps the project's old name, floating-taskbar, because the saved settings live under it.

## Checks
- `cargo test --lib` in src-tauri; add `-- --ignored --nocapture` for checks that read this PC
- For an on-screen test copy beside the installed app, build with TAURI_CONFIG setting another identifier: it then has its own settings
- On-screen tests must click only after checking the app is under the mouse
- On-screen tests must never send keys unless the app has the focus, and never Esc: it interrupts Claude Code in VS Code

## Not done yet
- Pinning and unpinning from the pill itself (use the Windows taskbar)

