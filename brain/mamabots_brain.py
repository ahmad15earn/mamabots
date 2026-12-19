"""MamaBots brain. Silent: always listening, understands English, acts. Never talks back.

microphone -> voice segments -> faster-whisper (English model) -> command grammar -> action.
Animations go to the Rust overlay over localhost. Settings come from settings.json (dashboard).
"""
import contextlib
import ctypes
import difflib
import json
import os
import queue
import re
import socket
import subprocess
import sys
import threading
import time
import webbrowser
from pathlib import Path

import numpy as np

try:
    ctypes.windll.user32.SetProcessDPIAware()  # physical pixels, so clicks land exactly
except Exception:
    pass

user32 = ctypes.windll.user32
HERE = Path(__file__).resolve().parent
DATA = Path(os.environ.get("APPDATA", str(HERE))) / "MamaBots"
DATA.mkdir(parents=True, exist_ok=True)
CFG_PATH = DATA / "config.json"          # consent, apps, tags
SETTINGS_PATH = DATA / "settings.json"   # written by the dashboard
LOG_PATH = DATA / "log.txt"
PORT = 47831
NO_WINDOW = 0x08000000
SAMPLE, BLOCK = 16000, 480               # 30 ms blocks
WM_CLOSE = 0x0010

WAKE_RE = re.compile(r"^\s*(hey\s+)?mama(\s*bot)?[\s,.!?:-]*", re.IGNORECASE)
OPEN_WORDS = {"open", "launch", "start", "run"}
CLOSE_WORDS = {"close", "shut"}
PRONOUNS = {"this", "that", "it", "these", "those"}
FILLERS = {"please", "plz", "pls", "can", "you", "could", "would", "ok", "okay", "hey", "now",
           "the", "my", "a", "an", "up", "for", "me"}
FIXES = {"crome": "chrome", "krom": "chrome", "kroom": "chrome", "yt": "youtube", "you tube": "youtube",
         "utube": "youtube", "fire fox": "firefox", "vs code": "visual studio code", "vscode": "visual studio code",
         "calc": "calculator", "g mail": "gmail", "face book": "facebook"}
WEB = {"youtube": "https://www.youtube.com", "google": "https://www.google.com",
       "gmail": "https://mail.google.com", "facebook": "https://www.facebook.com"}
POWER = [  # order matters: "cancel shutdown" before "shutdown"
    ("cancel", ["cancel shutdown", "abort shutdown"]),
    ("shutdown", ["shut down", "shutdown", "power off", "turn off my computer"]),
    ("restart", ["restart", "reboot"]),
    ("sleep", ["go to sleep", "sleep mode"]),
    ("lock", ["lock my computer", "lock computer", "lock the computer"]),
]
QUIT_PHRASES = ["stop listening", "quit mamabots", "exit mamabots", "mama stop"]
HALLUCINATIONS = {"thank you", "thanks for watching", "you", "bye", "subscribe", "okay", "ok", "thanks", "so"}


def log(msg):
    if LOG_PATH.exists() and LOG_PATH.stat().st_size > 1_000_000:
        LOG_PATH.replace(DATA / "log.old.txt")
    with LOG_PATH.open("a", encoding="utf-8") as f:
        f.write(f"{time.strftime('%H:%M:%S')} {msg}\n")


def norm(s):
    return " ".join(re.sub(r"[,.!?;:\"'()\[\]]", " ", s.lower()).split())


def load_cfg():
    cfg = {"consent": False, "apps": {}, "aliases": {}}
    try:
        cfg.update(json.loads(CFG_PATH.read_text(encoding="utf-8")))
    except (OSError, ValueError):
        pass
    return cfg


def save_cfg(cfg):
    CFG_PATH.write_text(json.dumps(cfg, ensure_ascii=False, indent=2), encoding="utf-8")


def read_settings():
    try:
        return json.loads(SETTINGS_PATH.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def settings_mtime():
    try:
        return SETTINGS_PATH.stat().st_mtime
    except OSError:
        return None


def scan_apps():
    roots = [
        Path(os.environ.get("ProgramData", "C:/ProgramData")) / "Microsoft/Windows/Start Menu/Programs",
        Path(os.environ.get("APPDATA", "")) / "Microsoft/Windows/Start Menu/Programs",
        Path(os.environ.get("USERPROFILE", "")) / "Desktop",
        Path(os.environ.get("PUBLIC", "C:/Users/Public")) / "Desktop",
    ]
    apps = {}
    for root in roots:
        if root.exists():
            for lnk in root.rglob("*.lnk"):
                name = norm(lnk.stem)
                if name and "uninstall" not in name:
                    apps.setdefault(name, str(lnk))
    return apps


def resolve(name, cfg):
    """Whole-word matches first, fuzzy matching last. 'chrome' gives 'google chrome', not 'chrome remote desktop'."""
    q = norm(name)
    aliases = cfg.get("aliases", {})
    if q in aliases:
        return aliases[q]
    if q in WEB:
        return WEB[q]
    apps = cfg.get("apps", {})
    if q in apps:
        return apps[q]
    words = q.split()
    hits = [k for k in apps if words and all(w in k.split() for w in words)]
    if hits:
        return apps[min(hits, key=len)]
    close = difflib.get_close_matches(q, list(apps), n=1, cutoff=0.8)
    return apps[close[0]] if close else None


def find_taskbar_button(name):
    """The app's real taskbar button, through UI Automation (pip install uiautomation)."""
    try:
        import uiautomation as auto
    except ImportError:
        return None
    words = norm(name).split()
    if not words:
        return None
    tray = auto.WindowControl(searchDepth=1, ClassName="Shell_TrayWnd")
    if not tray.Exists(0, 0):
        return None
    queue_ = [(tray, 0)]
    while queue_:
        ctrl, depth = queue_.pop(0)
        if depth > 8:
            continue
        for child in ctrl.GetChildren():
            if child.ControlTypeName in ("ButtonControl", "ListItemControl") and \
                    all(w in norm(child.Name or "").split() for w in words):
                r = child.BoundingRectangle
                if r.right > r.left and r.bottom > r.top:
                    return child
            queue_.append((child, depth + 1))
    return None


class POINT(ctypes.Structure):
    _fields_ = [("x", ctypes.c_long), ("y", ctypes.c_long)]


def cursor_point():
    p = POINT()
    user32.GetCursorPos(ctypes.byref(p))
    return p.x, p.y


def real_click(x, y, double=False):
    user32.SetCursorPos(int(x), int(y))
    for _ in range(2 if double else 1):
        time.sleep(0.05)
        user32.mouse_event(0x0002, 0, 0, 0, 0)  # left down
        time.sleep(0.05)
        user32.mouse_event(0x0004, 0, 0, 0, 0)  # left up
        time.sleep(0.08)


def window_titles():
    found = []
    enum_proc = ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)

    def visit(hwnd, _):
        if user32.IsWindowVisible(hwnd):
            n = user32.GetWindowTextLengthW(hwnd)
            if n:
                buf = ctypes.create_unicode_buffer(n + 1)
                user32.GetWindowTextW(hwnd, buf, n + 1)
                found.append((hwnd, buf.value))
        return True

    user32.EnumWindows(enum_proc(visit), 0)
    return found


def close_by_name(name):
    words = norm(name).split()
    hits = [h for h, title in window_titles() if words and all(w in norm(title).split() for w in words)]
    for h in hits:
        user32.PostMessageW(h, WM_CLOSE, 0, 0)
    log(f"close {name}: {len(hits)} window(s)")
    return len(hits)


def close_foreground():
    hwnd = user32.GetForegroundWindow()
    if hwnd:
        user32.PostMessageW(hwnd, WM_CLOSE, 0, 0)
        log("close foreground window")


def launch(kind, obj):
    try:
        if kind == "web":
            webbrowser.open(obj)
        else:
            os.startfile(obj)
        log(f"opened: {obj}")
    except OSError as e:
        log(f"could not open {obj}: {e}")


def run_power(cmd):
    if cmd == "cancel":
        subprocess.run(["shutdown", "/a"], creationflags=NO_WINDOW)
    elif cmd == "shutdown":
        subprocess.Popen(["shutdown", "/s", "/t", "3"], creationflags=NO_WINDOW)
    elif cmd == "restart":
        subprocess.Popen(["shutdown", "/r", "/t", "3"], creationflags=NO_WINDOW)
    elif cmd == "sleep":
        subprocess.Popen(["rundll32", "powrprof.dll,SetSuspendState", "0,1,0"], creationflags=NO_WINDOW)
    elif cmd == "lock":
        subprocess.Popen(["rundll32", "user32.dll,LockWorkStation"], creationflags=NO_WINDOW)


def set_autostart(on):
    import winreg
    key = winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run", 0,
                         winreg.KEY_SET_VALUE)
    try:
        if on:
            winreg.SetValueEx(key, "MamaBots", 0, winreg.REG_SZ, f'"{os.environ.get("MAMABOTS_EXE", "")}"')
        else:
            winreg.DeleteValue(key, "MamaBots")
    except FileNotFoundError:
        pass
    finally:
        winreg.CloseKey(key)


class Overlay:
    """Client of the Rust overlay. When Rust exits, the connection closes and so do we."""

    def __init__(self):
        self.sock = None
        for _ in range(50):
            try:
                self.sock = socket.create_connection(("127.0.0.1", PORT), timeout=2)
                break
            except OSError:
                time.sleep(0.2)
        if self.sock is None:
            sys.exit(1)
        self.sock.settimeout(None)
        threading.Thread(target=self._watch, daemon=True).start()

    def _watch(self):
        try:
            while self.sock.recv(1024):
                pass
        except OSError:
            pass
        os._exit(0)

    def send(self, event):
        try:
            self.sock.sendall((event + "\n").encode())
        except OSError:
            os._exit(0)


def core_words(t):
    return [w for w in t.split() if w not in FILLERS]


def split_targets(text):
    parts = re.split(r",|;|\band\b", text.lower())
    out = []
    for part in parts:
        name = " ".join(w for w in norm(part).split() if w not in FILLERS and w not in OPEN_WORDS
                        and w not in CLOSE_WORDS)
        name = FIXES.get(name, name)
        if name:
            out.append(name)
    return out


def uia_roots(classes):
    import uiautomation as auto
    roots = []
    for cls in classes:
        w = auto.WindowControl(searchDepth=1, ClassName=cls)
        if w.Exists(0, 0):
            roots.append(w)
    return roots


def uia_find(roots, words=None, exact=None, kinds=("ButtonControl", "ListItemControl"), max_depth=9):
    """Breadth-first search of the accessibility tree. Returns a control with a real on-screen rectangle."""
    queue_ = [(r, 0) for r in roots]
    while queue_:
        ctrl, depth = queue_.pop(0)
        if depth > max_depth:
            continue
        for child in ctrl.GetChildren():
            if child.ControlTypeName in kinds:
                name = norm(child.Name or "")
                if exact is not None:
                    ok = name == exact
                else:
                    ok = bool(words) and all(w in name.split() for w in words)
                if ok:
                    r = child.BoundingRectangle
                    if r.right > r.left and r.bottom > r.top:
                        return child
            queue_.append((child, depth + 1))
    return None


def center(ctrl):
    r = ctrl.BoundingRectangle
    return ((r.left + r.right) // 2, (r.top + r.bottom) // 2)


def plan_open(name, cfg):
    """Find where the app really is on screen. Returns a plan, or None if nothing was found."""
    words = norm(name).split()
    url = WEB.get(name) or cfg.get("aliases", {}).get(name, "")
    is_web = isinstance(url, str) and url.startswith("http")
    path = None if is_web else resolve(name, cfg)
    try:
        import uiautomation  # noqa: F401
    except ImportError:
        return {"kind": "path", "name": name, "path": path, "point": None, "obj": url} if (path or is_web) else None

    tray = uia_roots(["Shell_TrayWnd"])
    if is_web:
        for browser in ("chrome", "edge", "firefox"):  # the browser you already have open
            b = uia_find(tray, words=[browser])
            if b:
                return {"kind": "web", "name": name, "point": center(b), "obj": url}
        return {"kind": "web", "name": name, "point": None, "obj": url}

    b = uia_find(tray, words=words)                       # pinned or running: taskbar button
    if b:
        return {"kind": "click", "name": name, "point": center(b), "double": False, "path": path}
    d = uia_find(uia_roots(["Progman", "WorkerW"]), words=words,
                 kinds=("ListItemControl", "ButtonControl", "TextControl"))  # desktop icon
    if d:
        return {"kind": "click", "name": name, "point": center(d), "double": True, "path": path}
    s = uia_find(tray, exact="start", kinds=("ButtonControl",))  # Start button: search and launch
    if s and path:
        return {"kind": "search", "name": name, "point": center(s), "path": path}
    if path:
        return {"kind": "path", "name": name, "point": None, "path": path}
    return None


def window_seen(name):
    words = norm(name).split()
    return any(all(w in norm(title).split() for w in words) for _, title in window_titles())


def save_screenshot(tag):
    """Keeps a screenshot of what MamaBots saw when it could not find an app. Helps to diagnose."""
    try:
        from PIL import ImageGrab
        folder = DATA / "screens"
        folder.mkdir(exist_ok=True)
        out = folder / f"{time.strftime('%H%M%S')}_{norm(tag).replace(' ', '_')}.png"
        ImageGrab.grab().save(out)
        log(f"screenshot saved: {out}")
    except Exception as e:
        log(f"screenshot failed: {e}")


def run_plan(plan, overlay):
    kind, name, path, point = plan["kind"], plan["name"], plan.get("path"), plan.get("point")
    if kind == "path":
        launch("path", path)
        return
    if kind == "web":
        if point:
            overlay.send(f"open {point[0]} {point[1]}")
            time.sleep(1.0)
            real_click(*point)
        webbrowser.open(plan["obj"])
        log(f"opened web: {plan['obj']}")
        return
    overlay.send(f"open {point[0]} {point[1]}")  # swarm flies to the real target
    time.sleep(1.0)
    if kind == "search":
        real_click(*point)                       # really click Start
        time.sleep(0.9)
        import uiautomation as auto
        auto.SendKeys(name + "{Enter}", interval=0.03)
    else:
        real_click(*point, double=plan.get("double", False))
    time.sleep(3.0)
    if not window_seen(name):
        if path:
            log(f"not confirmed, starting by path: {name}")
            launch("path", path)
        else:
            log(f"not confirmed: {name}")
            save_screenshot(name)


def run_plans(names, cfg, overlay):
    try:
        import uiautomation as auto
        init = auto.UIAutomationInitializerInThread()
    except ImportError:
        init = contextlib.nullcontext()
    with init:
        for name in names:
            plan = plan_open(name, cfg)
            if plan is None:
                log(f"not found: {name}")
                save_screenshot(name)
                continue
            run_plan(plan, overlay)
            time.sleep(0.3)


def handle(text, cfg, overlay):
    """Returns False when the user asked to stop."""
    t = norm(text)
    if not t:
        return True
    if any(p in t for p in QUIT_PHRASES):
        return False

    core = core_words(t)
    if len(core) <= 6:
        for cmd, phrases in POWER:
            if any(p in t for p in phrases):
                run_power(cmd)
                overlay.send("power")
                return True

    if "scan apps" in t or "rescan" in t:
        cfg["apps"] = scan_apps()
        save_cfg(cfg)
        return True

    m = re.match(r"^tag (.+?) as (.+)$", t)
    if m:
        target = resolve(m.group(1), cfg)
        if target:
            cfg.setdefault("aliases", {})[norm(m.group(2))] = target
            save_cfg(cfg)
        return True

    if "start with windows" in t or "start on startup" in t:
        set_autostart(True)
        return True
    if "dont start with windows" in t or "do not start with windows" in t:
        set_autostart(False)
        return True

    # "open X" / "X open" / "close X" / "X close", with the verb at either edge of a short phrase
    verb = None
    if core and len(core) <= 12:
        if core[0] in OPEN_WORDS | CLOSE_WORDS:
            verb = core[0]
        elif core[-1] in OPEN_WORDS | CLOSE_WORDS:
            verb = core[-1]
    if verb is None:
        log(f"unknown: {t}")
        return True

    rest = " ".join(w for w in core if w != verb)
    pointer_target = rest in PRONOUNS or rest == ""
    if verb in CLOSE_WORDS:
        if pointer_target:
            close_foreground()
        else:
            for name in split_targets(rest):
                close_by_name(name)
        return True

    # open
    if pointer_target:  # "open this": double-click whatever is under the mouse
        x, y = cursor_point()
        overlay.send(f"open {x} {y}")
        time.sleep(1.0)
        real_click(x, y, double=True)
        return True
    names = split_targets(rest)
    if names:
        threading.Thread(target=run_plans, args=(names, cfg, overlay), daemon=True).start()
    return True


def strip_wake(raw, wake_required):
    m = WAKE_RE.match(raw)
    if m:
        return raw[m.end():], True
    return raw, not wake_required


class Ears:
    """Voice-activity detection: yields one audio array per spoken phrase."""

    def __init__(self):
        self.q = queue.Queue()
        self.noise = 0.005

    def _callback(self, indata, frames, t, status):
        self.q.put(indata[:, 0].copy())

    def utterances(self):
        import sounddevice as sd
        buf, speaking, silence = [], False, 0.0
        with sd.InputStream(samplerate=SAMPLE, channels=1, dtype="float32", blocksize=BLOCK,
                            callback=self._callback):
            while True:
                block = self.q.get()
                rms = float(np.sqrt(np.mean(block ** 2)) + 1e-9)
                thr = max(0.012, self.noise * 3.0)
                if not speaking:
                    if rms < thr:
                        self.noise = 0.95 * self.noise + 0.05 * rms
                    else:
                        speaking, buf, silence = True, [block], 0.0
                    continue
                buf.append(block)
                silence = silence + BLOCK / SAMPLE if rms < thr else 0.0
                length = len(buf) * BLOCK / SAMPLE
                if silence >= 0.45 or length >= 10.0:  # short pause ends a phrase: faster response
                    speaking = False
                    if length >= 0.3:
                        yield np.concatenate(buf)
                    buf = []


def transcribe(model, audio):
    segments, _ = model.transcribe(audio, language="en", beam_size=1, vad_filter=True,
                                   condition_on_previous_text=False, without_timestamps=True)
    parts, scores = [], []
    for seg in segments:
        parts.append(seg.text)
        scores.append(seg.avg_logprob)
    if not parts or (sum(scores) / len(scores)) < -1.0:  # low confidence = noise, drop it
        return ""
    return " ".join(parts).strip()


def consent(cfg):
    if cfg.get("consent"):
        return True
    ans = user32.MessageBoxW(
        0, "MamaBots wants to scan your Start Menu and Desktop shortcuts so it can open your apps. Allow?",
        "MamaBots", 0x04 | 0x20)
    if ans != 6:  # IDYES
        return False
    cfg["consent"] = True
    cfg["apps"] = scan_apps()
    save_cfg(cfg)
    return True


def main():
    cfg = load_cfg()
    if not consent(cfg):
        return
    overlay = Overlay()
    from faster_whisper import WhisperModel

    st = read_settings()
    live = {"wake": st.get("wake_word", False), "model": st.get("model", "tiny.en")}
    stamp = settings_mtime()
    model = WhisperModel(live["model"], device="cpu", compute_type="int8")
    log(f"ready: model={live['model']}")
    try:
        for audio in Ears().utterances():
            now_stamp = settings_mtime()
            if now_stamp != stamp:  # dashboard changed something: apply it without a restart
                stamp = now_stamp
                st = read_settings()
                live["wake"] = st.get("wake_word", False)
                if st.get("model", "tiny.en") != live["model"]:
                    live["model"] = st.get("model", "tiny.en")
                    model = WhisperModel(live["model"], device="cpu", compute_type="int8")
                    log(f"model changed: {live['model']}")
            try:
                raw = transcribe(model, audio)
            except Exception as e:
                log(f"transcribe error: {e}")
                continue
            if not raw or norm(raw) in HALLUCINATIONS:
                continue
            log(f"heard: {raw}")
            overlay.send("listen")
            text, accepted = strip_wake(raw, live["wake"])
            if accepted and handle(text, cfg, overlay) is False:
                break
    finally:
        overlay.send("quit")


if __name__ == "__main__":
    main()
