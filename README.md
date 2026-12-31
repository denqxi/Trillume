# Trillume

Three frosted-glass pills at the bottom of the screen: Start and widgets, pinned and open apps, system icons. Built with Tauri 2 for Windows 11.

## One-time setup

1. **Microsoft C++ Build Tools**: install from https://visualstudio.microsoft.com/visual-cpp-build-tools/ and tick "Desktop development with C++".
2. **Rust**: install from https://rustup.rs (if `rustc -V` already works, skip). Then run `rustup default stable-msvc`.
3. **Node.js LTS**: from https://nodejs.org (if `node -v` already works, skip).
4. **WebView2**: already included in Windows 11.
5. VS Code extensions: **rust-analyzer** and **Tauri** (VS Code will suggest them).

## Run

    npm install
    npm run tauri dev

The first build takes several minutes. Then move the mouse to the bottom edge of the screen, just above the Windows taskbar.

- The center pill shows the apps pinned to your Windows taskbar, then any others that are open. Pin or unpin in Windows to change it.
- Click an app to open it, switch to it, or minimize it. With several windows, each click moves to the next.
- Click Search to find installed apps. Up, Down and Enter pick a result, Esc closes. The last two rows search your files or Google.
- While music plays, a small island shows it at the top of the screen. Over a window it tucks into a thin line at the top edge so it does not hide your tabs. Point at it for the controls; click the cover to open the player. Turn it off with "Music island" in the right-click menu.
- The Wi-Fi, volume and battery icons follow the signal, the sound level and the charge. Point at them for the details.
- For live weather, right-click a pill, choose "Weather city..." and pick your city. Until then nothing is sent. The city name you type and then its coordinates go to [Open-Meteo](https://open-meteo.com), which provides the data (CC BY 4.0).
- Right-click Start or an app for the menu Windows shows there (without pinning), with "Trillume options" at the bottom. Right-click anywhere else on a pill for just those options.
- Trillume options let you choose auto-hide or always open, hide the Windows taskbar, start with Windows (installed app only), or quit (Ctrl+C in the terminal also quits).
- The Windows taskbar comes back when this app closes. If it ever stays hidden, open Task Manager (Ctrl+Shift+Esc), right-click "Windows Explorer" and choose Restart.
- To replace the Windows taskbar, use "Hide Windows taskbar" in that menu. Windows' own auto-hide setting would pop its taskbar up over the pills.

## Build an installer

    npm run tauri build

## Custom icons

Put SVG files in `src/icons/`, named `start.svg`, `chrome.svg`, `brave.svg`, `vscode.svg`, `files.svg`, `music.svg`, `claude.svg`, and so on. They replace the usual icon whenever that button or app is shown, and appear in grayscale. Use white artwork for the best contrast.
