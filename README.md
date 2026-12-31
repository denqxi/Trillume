<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="112" alt="Trillume icon: three white pills on black">

# Trillume

A minimalist, frosted-glass taskbar for Windows 11.

[Download](https://github.com/denqxi/Trillume/releases/latest) · [Report a problem](https://github.com/denqxi/Trillume/issues)

</div>

Trillume puts three floating pills at the bottom of your screen. They slide away when you don't need them and come back when your mouse touches the bottom edge.

![Three glass pills along the bottom of the screen: Start and the temperature on the left, search and apps in the center, system icons and the clock on the right](docs/images/pills.png)

## What it does

- **Apps:** shows the apps pinned to your Windows taskbar, then any others that are open. Click to open, switch or minimize.
- **Search:** the center pill opens into a search box for your installed apps, with shortcuts to search your files or Google.
- **Music island:** a small pill at the top of the screen shows what's playing, with controls when you point at it. Over a window it tucks into a thin line, so your browser tabs stay visible.
- **Live icons:** Wi-Fi, volume and battery show their real state. Point at them for details.
- **Show desktop:** click the thin line at the far right to see the desktop, and again to bring your windows back.
- **Weather:** shows the temperature for a city you choose, in Celsius or Fahrenheit.
- **Right-click menus:** close to the ones Windows shows for Start and for each app, with Trillume's options at the bottom.

<p align="center">
  <img src="docs/images/search.png" width="600" alt="The center pill as a search box with calc typed in, and Calculator as the first result above it">
</p>

<p align="center">
  <img src="docs/images/island.png" width="600" alt="The music island opened into a card at the top of the screen: album cover, song title, progress bar, and previous, pause and next buttons">
</p>

## Install

1. Download the setup file from the [latest release](https://github.com/denqxi/Trillume/releases/latest) and run it. You need Windows 11.
2. Move your mouse to the bottom edge of the screen to bring up the pills.
3. Right-click an empty part of a pill to see the options.

The installer isn't signed, so Windows may say it protected your PC. If you trust the download, choose **More info**, then **Run anyway**. You can also [build it yourself](#build-it-yourself).

### Use it as your main taskbar

In the options, choose **Hide Windows taskbar** and **Start with Windows**. Leave Windows' own "Automatically hide the taskbar" setting off, or its taskbar will pop up over the pills.

The Windows taskbar comes back when you quit Trillume. If it ever stays hidden, press Ctrl+Shift+Esc, right-click **Windows Explorer** and choose **Restart**.

Before uninstalling, turn off **Start with Windows**.

## Good to know

- Pin and unpin apps in Windows. Trillume follows your pins but can't change them.
- Some features rely on parts of Windows that Microsoft doesn't document, such as reading your pins and opening the hidden tray icons. A Windows update could break them.
- It has only been tested on one Windows 11 PC with a single monitor. Reports from other setups are welcome.

## Privacy

Trillume has no account, ads or tracking. It goes online by itself only for the weather, and only after you open the city picker: the city name you type, then that city's coordinates, go to [Open-Meteo](https://open-meteo.com). Choosing the Google row in search opens your browser with what you typed.

Your settings stay in a file on your PC.

## Build it yourself

You need:

- [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with "Desktop development with C++"
- [Rust](https://rustup.rs) with the `stable-msvc` toolchain
- [Node.js LTS](https://nodejs.org)

```
npm install
npm run tauri dev      # run it
npm run tauri build    # make an installer
```

The first build takes several minutes. Quit the installed app before running the development copy, or you'll see two sets of pills.

To run the tests, use `cargo test --lib` in `src-tauri`.

### Custom icons

Put SVG files in `src/icons/`, named after the button or app: `start.svg`, `chrome.svg`, `vscode.svg`, `files.svg` and so on. They're shown in grayscale, so white artwork works best.

## Credits

Built with [Tauri](https://tauri.app). Weather data by [Open-Meteo](https://open-meteo.com) (CC BY 4.0).

Trillume isn't affiliated with Microsoft.

## License

[MIT](LICENSE)
