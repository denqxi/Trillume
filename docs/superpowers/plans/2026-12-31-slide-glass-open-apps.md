# Side Slides, Frosted Glass, and Open Apps Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Pills slide in from their own edges on real frosted glass, and the center pill shows pinned and open apps.

**Architecture:** Rust moves the three native windows each frame and clips each one to its pill shape and the work area. A background scan merges Windows taskbar pins with visible windows and emits the list to the center page, which draws it and sends back only an app key.

**Tech Stack:** Tauri 2.13, Rust 2024, plain HTML/CSS/JS, `windows` 0.62 (already in the lockfile), `png` 0.18, `base64` 0.23.

**Spec:** docs/superpowers/specs/2026-12-31-slide-glass-open-apps-design.md

## Global Constraints

- Touching the bottom edge shows all three pills together; moving away hides them.
- Left slides off the left edge, right off the right edge, center off the bottom.
- 250 ms in, 180 ms out; reversible from the current position; instant when Windows animations are off.
- A sliding pill is never visible outside the primary monitor's work area.
- Center order: Search, Task view, divider, pinned, divider, open but not pinned. A dot marks every open app.
- If reading pins fails, keep the last good list.
- The page may only launch or activate keys the backend listed.
- Custom icons in src/icons override real icons; real icons are grayscale.
- No git repository exists, so there are no commit steps. Do not run `git init`.
- Tests: `cargo test --manifest-path src-tauri/Cargo.toml` (called TEST below). Run: `npm run tauri dev` (called RUN).

## Review Focus

1. More apps than fit: the pill stops growing before the side pills and scrolls sideways (Task 5).
2. Mouse leaves and returns mid-slide: motion reverses with no jump (Task 2).
3. An app closes between the scan and the click: launch it if pinned, otherwise do nothing; never crash (Task 4).
4. A pin whose program was uninstalled, or an unreadable pin: skip it and keep the rest (Task 3).
5. An app with no readable icon: show the first letter of its name, never a broken image (Task 5).

## File Structure

- `src-tauri/src/glass.rs`: blur and pill-shaped clipping
- `src-tauri/src/motion.rs`: pure slide math
- `src-tauri/src/pins.rs`: read Windows pins
- `src-tauri/src/apps.rs`: list windows, merge with pins, activate/launch
- `src-tauri/src/icons.rs`: app icon to PNG data URL
- `src-tauri/src/lib.rs`: setup, frame loop, commands
- `src/index.html`, `src/main.js`, `src/styles.css`: center list rendering, glass tint

---

### Task 1: Frosted glass (riskiest, first)

**Files:** Create `src-tauri/src/glass.rs`; modify `src-tauri/Cargo.toml`, `src-tauri/src/lib.rs`, `src/styles.css`

**Interfaces:** Produces `glass::enable(hwnd: HWND) -> bool` and `glass::clip(hwnd: HWND, pill: Rect, bounds: Rect)`; `Rect { x: i32, y: i32, w: i32, h: i32 }` with `intersect(self, other: Rect) -> Rect`. `Rect` is defined in `glass.rs`, in physical screen pixels.

- [ ] **Step 1:** Add dependencies: `windows` 0.62 (Windows only, with the features each module needs), `png` 0.18, `base64` 0.23. Keep `windows-sys` for the existing key presses.
- [ ] **Step 2:** Write failing tests: `intersect` of `{0,0,100,60}` and `{50,0,100,60}` is `{50,0,50,60}`; of non-overlapping rects it has `w == 0`.
- [ ] **Step 3:** Run TEST; expect a compile failure for the missing `intersect`.
- [ ] **Step 4:** Implement `intersect`. Implement `enable` with `SetWindowCompositionAttribute` (loaded from user32) using acrylic blur, returning false if unavailable. Implement `clip` with a rounded region of radius `h / 2`, combined with `bounds` and applied by `SetWindowRgn`.
- [ ] **Step 5:** Make the pill fill its clipped area. Set the pill tint to `rgba(12, 18, 24, .28)` when blur is on; keep `.45` when `enable` returns false. Remove the outer pill shadow, which the clip would cut.
- [ ] **Step 6:** Run TEST; expect PASS. RUN, put a detailed window behind the pills, and take a screenshot. Pass: the background is blurred, there are no square corners, and the edge looks clean at the current display scale.
- [ ] **Step 7:** If the blur ignores the round shape or the edge is visibly jagged, STOP and show the user screenshots of the options before Task 2.

### Task 2: Slides

**Files:** Create `src-tauri/src/motion.rs`; modify `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes `Rect`, `glass::clip`.
- Produces `enum Side { Left, Center, Right }`, `shown(side: Side, size: (i32, i32), area: Rect, gap: i32) -> (i32, i32)`, `hidden(side: Side, size: (i32, i32), area: Rect, gap: i32) -> (i32, i32)`, and `Slide { progress: f64 }` with `step(&mut self, want_shown: bool, dt_ms: f64, animate: bool)` and `position(&self, shown: (i32, i32), hidden: (i32, i32)) -> (i32, i32)`.

- [ ] **Step 1:** Write failing tests using area `{0,0,1920,1040}`, size `(200,60)`, gap 8:
  - Shown: left `(8,972)`, center `(860,972)`, right `(1712,972)`.
  - Hidden: left `(-200,972)`, center `(860,1040)`, right `(1920,972)`.
  - From 0, `step(true, 250.0, true)` gives progress 1; from 1, `step(false, 180.0, true)` gives 0.
  - After 100 ms in, `step(false, 1.0, true)` moves the position by no more than 5 px (reversal has no jump).
  - `step(true, 1.0, false)` gives progress 1.
- [ ] **Step 2:** Run TEST; expect a compile failure.
- [ ] **Step 3:** Implement. `progress` is linear time; `position` applies one smoothstep curve (`p * p * (3 - 2p)`) in both directions so reversal is continuous.
- [ ] **Step 4:** Rework `auto_hide`: poll at 100 ms while idle and about 8 ms while sliding. Show windows before the first frame, move and clip them every frame with the work area as bounds, and hide them only when progress reaches 0. Read the Windows animation setting with `SPI_GETCLIENTAREAANIMATION` when a slide starts. Keep the existing trigger zones and hide delay.
- [ ] **Step 5:** Run TEST; expect PASS. RUN and check each direction, reversal mid-slide, no overlap on the Windows taskbar, and nothing on a second monitor if one is connected.

### Task 3: Read pins

**Files:** Create `src-tauri/src/pins.rs`

**Interfaces:** Produces `Pin { name: String, aumid: Option<String>, exe: Option<String>, launch: String }`, `parse_order(blob: &[u8]) -> Vec<String>` (shortcut file names in order), and `read() -> Option<Vec<Pin>>` (`None` means the read failed).

- [ ] **Step 1:** Write failing tests for `parse_order`: a UTF-16 blob holding `File Explorer.lnk` then `Google Chrome.lnk`, surrounded by binary bytes, returns those two in order without duplicates, at both even and odd byte offsets; an empty or random blob returns an empty list.
- [ ] **Step 2:** Run TEST; expect a compile failure.
- [ ] **Step 3:** Implement `parse_order`, then `read`: order from `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband` value `Favorites`; shortcuts from `%APPDATA%\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar`. Resolve target and app ID through `IShellLinkW` and its property store. Shortcuts missing from the order go last. File Explorer has no target, so use `%WINDIR%\explorer.exe`. Skip pins that cannot be resolved or whose program is gone. For Store pins with only an app ID, set `launch` to `shell:AppsFolder\<aumid>`; otherwise use the shortcut path.
- [ ] **Step 4:** Add an `#[ignore]` test `prints_real_pins` and run it with `-- --ignored --nocapture`. Expected on this PC: File Explorer and Google Chrome only.

### Task 4: Open apps, merging, and clicks

**Files:** Create `src-tauri/src/apps.rs`; modify `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes `Pin`, `pins::read`.
- Produces `Win { hwnd: isize, title: String, exe: String, aumid: Option<String> }`; `App { key: String, name: String, pinned: bool, windows: Vec<isize>, active: bool, exe: Option<String>, launch: Option<String> }`; `merge(pins: &[Pin], wins: &[Win], foreground: isize) -> Vec<App>`; `enum Action { Launch, Focus(isize), Minimize(isize), Nothing }`; `decide(app: &App, foreground: isize) -> Action`; Tauri command `activate(key: String) -> Result<(), String>`.

- [ ] **Step 1:** Write failing `merge` tests:
  - Pins Explorer and Chrome with windows Chrome, Code, Code give keys in the order Explorer (pinned, 0 windows), Chrome (pinned, 1), Code (unpinned, 2).
  - A window matches a pin by equal app ID first, then by exe path ignoring case.
  - Two Store windows sharing `ApplicationFrameHost.exe` but with different app IDs give two apps.
  - Only the app that owns the `foreground` window has `active == true`; with an unrelated handle, none does.
  - Unpinned apps keep their previous relative order when window stacking changes: sort windows by handle before grouping.
- [ ] **Step 2:** Write failing `decide` tests: no windows and a launch target gives `Launch`; no windows and no target gives `Nothing`; one window not in front gives `Focus`; one window in front gives `Minimize`; windows `[1,2,3]` with 2 in front gives `Focus(3)`, with 3 in front gives `Focus(1)`.
- [ ] **Step 3:** Run TEST; expect a compile failure, then implement both functions.
- [ ] **Step 4:** Implement `list_windows() -> Vec<Win>` with `EnumWindows`. Keep windows that are visible, not cloaked (`DWMWA_CLOAKED`), titled, and not from our own process. Drop tool windows, no-activate windows, and owned windows unless they are marked as app windows. Read the app ID from the window's property store and the exe through a limited-information process handle.
- [ ] **Step 5:** Scan once a second on its own thread and keep the last good pins when `read` returns `None`. Store the list in Tauri state and emit `apps` to the center window only when it changes, including when only `active` changes. Add command `list_apps() -> Vec<App>` for the first draw.
- [ ] **Step 6:** Implement `activate`: look the key up in the stored list, drop windows that no longer exist (`IsWindow`), call `decide`, then act. An unknown key returns an error. Focus restores a minimized window first, and sends a harmless Alt tap if Windows refuses the foreground change. Launch uses `ShellExecuteW`.
- [ ] **Step 7:** Remove the ids `files`, `chrome`, `brave`, `vscode`, `music`, `claude` and the now unused `start` helper from `open`.
- [ ] **Step 8:** Run TEST; expect PASS. Add an `#[ignore]` test `prints_real_windows`; run it and check that the NVIDIA overlay and TextInputHost are absent and VS Code is present.

### Task 5: Draw the center pill

**Files:** Create `src-tauri/src/icons.rs`; modify `src/index.html`, `src/main.js`, `src/styles.css`, `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes the `apps` event, `list_apps`, `activate`.
- Produces `icons::data_url(source: &str) -> Option<String>`, commands `app_icon(key: String) -> Option<String>` and `resize_center(width: f64)` (logical pixels), and `motion::fit_width(want: i32, area_w: i32, left_w: i32, right_w: i32, gap: i32) -> i32`.

- [ ] **Step 1:** Write failing `fit_width` tests. The center pill is centered, so the limit is `area_w - 2 * (max(left_w, right_w) + 2 * gap)`. With `(400,1920,142,252,8)` it returns 400; with `(3000,1920,142,252,8)` it returns 1384.
- [ ] **Step 2:** Run TEST; expect a compile failure, then implement `fit_width`.
- [ ] **Step 3:** Implement `data_url` with `IShellItemImageFactory` at 48 px, encoded as PNG. Cache results by key. `app_icon` accepts only listed keys.
- [ ] **Step 4:** In `index.html`, replace the six app buttons with an empty container after Search, Task view and a divider. In `main.js`, draw pinned apps, a divider only when unpinned apps exist, then the unpinned ones. Update existing buttons in place so icons do not flicker. Set names with `textContent`, `title` and `aria-label`, never as HTML.
- [ ] **Step 5:** Icon order: `icons/<id>.svg` if present, the real icon, then the first letter of the name. Map exe names to the existing ids: explorer is `files`, chrome is `chrome`, brave is `brave`, code is `vscode`, applemusic is `music`, claude is `claude`.
- [ ] **Step 6:** Style a 4 px white dot under open apps, with a wider dash for the app in front. Add "open" to the accessible name of open apps. Let the list scroll sideways without a visible scrollbar, and map the mouse wheel to sideways scrolling.
- [ ] **Step 7:** Call `resize_center` with the content width after each draw; the backend applies `fit_width`, then moves and clips the window for the current slide progress.
- [ ] **Step 8:** Run TEST; expect PASS. RUN and check: opening Notepad adds it and closing removes it; Chrome shows a dot only while open; clicking launches, focuses, minimizes and cycles; the pill stays centered as it resizes.

### Task 6: Final check and docs

**Files:** Modify `CLAUDE.md`, `README.md`

- [ ] **Step 1:** RUN, switch between two open apps, and check that the wider dash follows the app in front within about a second.
- [ ] **Step 2:** Update `CLAUDE.md` (layout, auto-hide directions, and remove finished items from "Not done yet") and `README.md` (pins come from Windows; `brave.svg`, `music.svg` and similar icons apply whenever that app is shown).
- [ ] **Step 3:** Run TEST and `cargo clippy --manifest-path src-tauri/Cargo.toml`; expect no failures or new warnings. RUN for a final pass over every item in Global Constraints and Review Focus.
