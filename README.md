# MamaBots

Background voice control for Windows, in Rust. A tray icon sits in the notification area (near the clock). Voice commands make little cursor characters fly out of it.

## Animations
- Pink pointers move like a real mouse, from the bottom of the screen to a click point, press in, and the pointer hovers on the target, a pink ripple marks the click, and the app opens.
- Yellow cursors drop out of the taskbar on shutdown, restart, sleep, or lock.
- Green cursors orbit the tray icon every time a phrase is heard.

## Motion blur
Fast-moving cursors leave fading ghost trails, so quick launches look smooth instead of jumpy.

## Voice commands
- "shut down my computer", "restart my computer", "cancel shutdown"
- "lock my computer", "go to sleep"
- "open Chrome", "open Chrome and Firefox", "open Chrome, open Firefox"
- "tag CapCut as cut" (then "open cut" works)
- "scan apps", "start with windows", "don't start with windows"
- "stop listening" (or tray right-click > Exit)

## Download (ready-made builds)
Go to the GitHub repo's **Releases** page and download:
- `MamaBots-Setup.exe`: installer (Start Menu entry, uninstaller, optional autostart)
- `MamaBots-portable.zip`: no install, just run `mamabots.exe`

Every push to `main` also creates a build under the **Actions** tab (artifact `MamaBots-windows`).
Windows SmartScreen may warn about an unsigned app: click "More info" > "Run anyway".

## Build
1. Install Rust from https://rustup.rs
2. `cargo build --release`
3. Run `target\release\mamabots.exe` and allow app scanning.
4. Turn on Windows speech recognition (Settings > Time & language > Speech).
5. If the icon is hidden, open the taskbar "^" overflow and drag MamaBots out so it stays visible.

## Files (%APPDATA%\MamaBots)
- `config.json`: scanned apps and your tags. Editable.
- `log.txt`: what was heard and done.
- `mamabots.lock`: stops duplicate copies.

## Limits
- A fully asleep PC cannot hear the microphone, so software cannot wake it by voice. Press a key or move the mouse first.
- Uses Windows' offline speech engine. Private and free, but less accurate than cloud speech.
- Animations use GPU-composited layered windows (handled by Windows and your Intel Arc driver). The per-frame CPU cost is tiny.
