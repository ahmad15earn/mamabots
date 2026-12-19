"""MamaBots brain. Silent: always listening, understands, acts. Never talks back.

microphone -> voice segments -> faster-whisper (offline, includes Bangla) -> command grammar -> action.
Animations go to the Rust overlay over localhost. Settings come from settings.json (set in the dashboard).
"""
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

HERE = Path(__file__).resolve().parent
DATA = Path(os.environ.get("APPDATA", str(HERE))) / "MamaBots"
DATA.mkdir(parents=True, exist_ok=True)
CFG_PATH = DATA / "config.json"          # apps and tags
SETTINGS_PATH = DATA / "settings.json"   # written by the dashboard
LOG_PATH = DATA / "log.txt"
PORT = 47831
NO_WINDOW = 0x08000000
SAMPLE, BLOCK = 16000, 480               # 30 ms blocks

WAKE_RE = re.compile(r"^\s*(hey\s+)?(mama\s*bot|mamabot|mama|মামাবট|মামা|হে মামা)[\s,.!?:-]*", re.IGNORECASE)
OPEN_WORDS = {"open", "launch", "start", "run", "খোলো", "খোল", "খুলো", "খুল", "চালাও", "চালু",
              "khulo", "kholo", "khul", "chalu"}
FILLERS = {"করো", "কর", "koro", "kor", "দাও", "dao", "please", "plz", "pls", "can", "you", "could",
           "would", "ok", "okay", "hey", "একটু", "একটা", "now", "এখন", "the", "to", "my"}
FIXES = {  # common mis-hearings and Bangla/Banglish names
    "crome": "chrome", "krom": "chrome", "kroom": "chrome", "ক্রোম": "chrome", "গুগল ক্রোম": "chrome",
    "yt": "youtube", "you tube": "youtube", "utube": "youtube", "ইউটিউব": "youtube",
    "ফায়ারফক্স": "firefox", "fire fox": "firefox",
    "vs code": "visual studio code", "vscode": "visual studio code", "ভিএস কোড": "visual studio code",
    "নোটপ্যাড": "notepad", "ক্যালকুলেটর": "calculator", "calc": "calculator",
    "গুগল": "google", "জিমেইল": "gmail", "ফেসবুক": "facebook",
}
WEB = {"youtube": "https://www.youtube.com", "google": "https://www.google.com",
       "gmail": "https://mail.google.com", "facebook": "https://www.facebook.com"}
POWER = [  # order matters: "cancel shutdown" before "shutdown"
    ("cancel", ["cancel shutdown", "abort shutdown", "শাটডাউন বাতিল"]),
    ("shutdown", ["shut down", "shutdown", "power off", "কম্পিউটার বন্ধ"]),
    ("restart", ["restart", "reboot", "রিস্টার্ট"]),
    ("sleep", ["go to sleep", "sleep mode", "ঘুমাও"]),
    ("lock", ["lock my computer", "lock computer", "লক করো"]),
]
QUIT_PHRASES = ["stop listening", "quit mamabots", "exit mamabots", "mama stop"]
HALLUCINATIONS = {"thank you", "thanks for watching", "you", "bye", "subscribe", "okay", "ok", "thanks"}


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


def real_click(x, y):
    u = ctypes.windll.user32
    u.SetCursorPos(int(x), int(y))
    time.sleep(0.05)
    u.mouse_event(0x0002, 0, 0, 0, 0)  # left down
    time.sleep(0.05)
    u.mouse_event(0x0004, 0, 0, 0, 0)  # left up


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


def is_open_command(t):
    """'open chrome', 'chrome open koro', 'please open youtube' count. 'I was reading about open source' does not."""
    core = core_words(t)
    return 1 <= len(core) <= 12 and (core[0] in OPEN_WORDS or core[-1] in OPEN_WORDS)


def open_steps(text, cfg):
    steps = []
    for part in re.split(r",|;|\band\b|এবং", text.lower()):
        name = " ".join(w for w in norm(part).split() if w not in OPEN_WORDS and w not in FILLERS)
        name = FIXES.get(name, name)
        if not name:
            continue
        web = WEB.get(name) or cfg.get("aliases", {}).get(name, "")
        if isinstance(web, str) and web.startswith("http"):
            steps.append(("web", web, None))
            continue
        button = find_taskbar_button(name)
        if button is not None:
            r = button.BoundingRectangle
            steps.append(("button", button, ((r.left + r.right) // 2, (r.top + r.bottom) // 2)))
            continue
        path = resolve(name, cfg)
        if path:
            steps.append(("path", path, None))
        else:
            log(f"not found: {name}")
    return steps


def run_steps(steps, overlay):
    """One swarm per app, one after another: fly to the icon, real click, ripple, next."""
    for kind, obj, point in steps:
        if point:
            overlay.send(f"open {point[0]} {point[1]}")
            time.sleep(1.0)
            real_click(*point)
            log("clicked taskbar button")
        else:
            overlay.send("open -1 -1")
            time.sleep(0.9)
            launch(kind, obj)
        time.sleep(0.4)


def handle(text, cfg, overlay):
    """Returns False when the user asked to stop."""
    t = norm(text)
    if not t:
        return True
    if any(p in t for p in QUIT_PHRASES):
        return False
    if len(core_words(t)) <= 6:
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
    if is_open_command(t):
        steps = open_steps(text, cfg)
        if steps:
            threading.Thread(target=run_steps, args=(steps, overlay), daemon=True).start()
        return True
    log(f"unknown: {t}")
    return True


def strip_wake(raw, wake_required):
    """Returns (command text, accepted?)."""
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
        with sd.InputStream(samplerate=SAMPLE, channels=1, dtype="float32", blocksize=BLOCK, callback=self._callback):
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
                if silence >= 0.6 or length >= 12.0:
                    speaking = False
                    if length >= 0.4:
                        yield np.concatenate(buf)
                    buf = []


def transcribe(model, audio, language):
    segments, _ = model.transcribe(audio, language=language, beam_size=3, vad_filter=True,
                                   condition_on_previous_text=False)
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
    ans = ctypes.windll.user32.MessageBoxW(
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
    live = {"wake": st.get("wake_word", False), "lang": st.get("language", "auto"), "model": st.get("model", "small")}
    stamp = settings_mtime()
    model = WhisperModel(live["model"], device="cpu", compute_type="int8")
    log(f"ready: model={live['model']}")
    ears = Ears()
    try:
        for audio in ears.utterances():
            now_stamp = settings_mtime()
            if now_stamp != stamp:  # dashboard changed something: apply it without a restart
                stamp = now_stamp
                st = read_settings()
                live["wake"] = st.get("wake_word", False)
                live["lang"] = st.get("language", "auto")
                if st.get("model", "small") != live["model"]:
                    live["model"] = st.get("model", "small")
                    model = WhisperModel(live["model"], device="cpu", compute_type="int8")
                    log(f"model changed: {live['model']}")
            language = None if live["lang"] in (None, "", "auto") else live["lang"]
            try:
                raw = transcribe(model, audio, language)
            except Exception as e:
                log(f"transcribe error: {e}")
                continue
            if not raw or norm(raw) in HALLUCINATIONS:
                continue
            log(f"heard: {raw}")
            overlay.send("listen")
            text, accepted = strip_wake(raw, live["wake"])
            if not accepted:
                continue
            if handle(text, cfg, overlay) is False:
                break
    finally:
        overlay.send("quit")


if __name__ == "__main__":
    main()
