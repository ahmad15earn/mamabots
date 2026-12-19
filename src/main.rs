#![windows_subsystem = "windows"]
mod ui;
mod settings;
mod dashboard;

use std::ffi::c_void;
use std::fs;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc;
use std::thread;

use ui::Fx;

const NO_WINDOW: u32 = 0x0800_0000;
const PORT: u16 = 47831;

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(h: *mut c_void, text: *const u16, caption: *const u16, flags: u32) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn data_dir() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    let d = PathBuf::from(base).join("MamaBots");
    let _ = fs::create_dir_all(&d);
    d
}

/// Only one copy may run. A stale lock from a crash is ignored.
fn claim_lock(dir: &Path) -> bool {
    let lock = dir.join("mamabots.lock");
    if let Ok(pid) = fs::read_to_string(&lock) {
        let pid = pid.trim().to_string();
        if !pid.is_empty() {
            let filter = format!("PID eq {pid}");
            let out = Command::new("tasklist")
                .args(["/FI", filter.as_str(), "/NH"])
                .creation_flags(NO_WINDOW)
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            if out.contains(pid.as_str()) {
                return false;
            }
        }
    }
    fs::write(&lock, std::process::id().to_string()).is_ok()
}

/// Start the Python brain (pythonw first, then the py launcher).
fn start_brain(brain: &Path, exe: &Path) -> Option<Child> {
    let bundled = exe.parent().unwrap_or(Path::new(".")).join("mamabots_brain.exe");
    if bundled.exists() {
        if let Ok(child) = Command::new(&bundled).env("MAMABOTS_EXE", exe).creation_flags(NO_WINDOW).spawn() {
            return Some(child);
        }
    }
    let attempts: Vec<(&str, Vec<&str>)> = vec![("pythonw", vec![]), ("py", vec!["-3", "-w"])];
    for (prog, pre) in attempts {
        let mut cmd = Command::new(prog);
        cmd.args(pre)
            .arg(brain)
            .env("MAMABOTS_EXE", exe)
            .creation_flags(NO_WINDOW);
        if let Ok(child) = cmd.spawn() {
            return Some(child);
        }
    }
    None
}

fn num(p: Option<&&str>) -> f32 {
    p.and_then(|s| s.parse().ok()).unwrap_or(-1.0)
}

fn main() {
    if std::env::args().any(|a| a == "--dashboard") {
        dashboard::run();
        return;
    }
    let dir = data_dir();
    if !claim_lock(&dir) {
        return;
    }

    // Localhost server: the Python brain connects here and sends one event per line.
    let listener = match TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(l) => l,
        Err(_) => {
            let _ = fs::remove_file(dir.join("mamabots.lock"));
            return;
        }
    };
    let (tx, rx) = mpsc::channel::<Fx>();
    thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                let parts: Vec<&str> = line.split_whitespace().collect();
                let ev = match parts.first().copied() {
                    Some("open") => Fx::Open(num(parts.get(1)), num(parts.get(2))),
                    Some("power") => Fx::Power,
                    Some("listen") => Fx::Listen,
                    Some("quit") => Fx::Quit,
                    _ => continue,
                };
                if tx.send(ev).is_err() {
                    return;
                }
            }
        }
        let _ = tx.send(Fx::Quit); // brain closed the connection
    });

    let exe = std::env::current_exe().unwrap_or_default();
    let brain = exe
        .parent()
        .unwrap_or(Path::new("."))
        .join("brain")
        .join("mamabots_brain.py");
    let mut child = start_brain(&brain, &exe);
    if child.is_none() {
        let msg = wide("MamaBots needs Python 3. Install it from python.org, tick 'Add python.exe to PATH', then start MamaBots again.");
        let cap = wide("MamaBots");
        unsafe {
            MessageBoxW(std::ptr::null_mut(), msg.as_ptr(), cap.as_ptr(), 0x10);
        }
    }

    ui::run(rx); // blocks: animations + tray icon until Quit

    if let Some(c) = child.as_mut() {
        let _ = c.kill();
    }
    let _ = fs::remove_file(dir.join("mamabots.lock"));
}
