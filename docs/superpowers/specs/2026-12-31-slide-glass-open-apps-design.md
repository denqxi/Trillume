# Side slides, frosted glass, and open apps

Status: approved in conversation, 2026-12-31.

## Intent
Make the pills usable as a day-to-day taskbar replacement: they move naturally, look like frosted glass, and show what is pinned and open.

## Behavior
- **Trigger:** touching the bottom edge shows all three pills together; moving away hides them (unchanged).
- **Direction:** left pill slides off the left edge, right pill off the right edge, center pill off the bottom.
- **Motion:** about 250 ms in, slightly faster out. Reversible midway from the current position. Instant when Windows animations are off.
- **Second monitor:** a sliding pill is never visible on a neighboring screen.
- **Center pill:** Search, Task view, divider, pinned apps, divider, apps that are open but not pinned. A dot marks every open app. The pill resizes and stays centered as apps change.
- **Pins:** read from the user's Windows taskbar pins, in their order where available. If a read fails, keep the last good list.
- **Open:** an app counts as open only with a real, visible, user-facing window. Background processes, overlays, cloaked/suspended Store windows and our own pills do not count.
- **Icons:** real app icon in grayscale; a custom icon in src/icons overrides it.
- **Click:** not open: launch. Open: switch to it. Already active: minimize. Several windows: cycle.
- **Glass:** real Windows blur, lighter tint, existing bright hairline border.

## Constraints
- Windows has no official API for reading pins; the source is undocumented and may change.
- CSS cannot blur the desktop, so the blur must come from the window itself.
- The page may only launch or activate items the backend itself listed; no arbitrary paths from the page.

## Approaches
1. **Move the native windows and use native blur (chosen).** The frosted backing moves with the pill. Costs more Windows-specific code.
2. **Animate only the page.** Simpler, but the native blur would stay behind while the pill moves.
3. **Keep a fixed pinned list.** Reliable, but does not match the real taskbar. Rejected after checking that pins can be read on this PC.

## Risk, tested first
Blur clipped to a fully round pill. If Windows cannot do it cleanly, show the user the options before settling.

## Non-goals
Pin editing inside the pill, live tray/weather/battery state, window previews, multi-monitor pills.

## Left to the builder
Polling versus events, module layout, exact easing and tint values.
