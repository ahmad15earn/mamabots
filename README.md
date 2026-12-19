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

## Install and pin
1. Run the installer, or unzip the portable version and run `mamabots.exe`.
2. The MamaBots window opens with its icon. Right-click the icon on the taskbar and choose "Pin to taskbar".
3. Closing the window keeps MamaBots listening in the background (tray icon). "Quit" in the window stops it.

## How opening works
MamaBots finds the real button with Windows UI Automation: first the taskbar, then the desktop, then the Start menu. The swarm flies to that exact spot and a real mouse click happens there. If an app is not found anywhere, MamaBots saves a screenshot in %APPDATA%\MamaBots\screens and does not click at random.

## How to use
English only. Commands: "open Chrome", "open YouTube and Chrome", "close this", "close Chrome", "open this" (double-clicks what is under the mouse), "shut down", "go to sleep", "lock computer", "stop listening".
Just talk. Say "Mama, open chrome", "mama open youtube and chrome", "mama shut down".
MamaBots is always listening and never talks back. No Ctrl tricks needed.
Open the dashboard from the tray icon (right-click > Open dashboard) to change colors, size, speed, counts, and listening options.
The first start downloads the speech model (about 500 MB for small, once). Settings live in %APPDATA%\MamaBots\settings.json.

## Python brain (source version)
The voice logic runs in `brain/mamabots_brain.py`. It needs Python 3.10 or newer from python.org.
Tick "Add python.exe to PATH" during install. No extra packages are needed.
The Rust app starts it automatically and stops it when you exit.

Voice examples: "open chrome", "open chrome and youtube", "chrome khulo", "tag CapCut as cut",
"what time is it", "scan apps", "start with windows", "shut down my computer", "stop listening".
Logs: `%APPDATA%\MamaBots\log.txt` shows what was heard, what was matched, and what was opened.

Optional, for clicking the real taskbar icon: `py -m pip install uiautomation`.
Without it, MamaBots still opens apps, just without moving to the taskbar icon.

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
