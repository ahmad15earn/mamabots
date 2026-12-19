#![windows_subsystem = "windows"]
mod ui;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;

const NO_WINDOW: u32 = 0x0800_0000;
const LISTENER: &str = include_str!("listen.ps1");
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "MamaBots";

/// Which character animation to play.
#[derive(Clone)]
pub enum Fx {
    Open(Vec<String>),
    Power,
    Listen,
}

#[derive(Serialize, Deserialize, Default)]
struct Config {
    consent: bool,
    #[serde(default)]
    apps: HashMap<String, String>,
    #[serde(default)]
    aliases: HashMap<String, String>,
}

fn data_dir() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    let d = PathBuf::from(base).join("MamaBots");
    let _ = fs::create_dir_all(&d);
    d
}

fn log(msg: &str) {
    // Keep logs small: rotate once the file passes 1 MB.
    let path = data_dir().join("log.txt");
    if fs::metadata(&path).map(|m| m.len() > 1_000_000).unwrap_or(false) {
        let _ = fs::rename(&path, data_dir().join("log.old.txt"));
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{msg}");
    }
}

fn ps(script: &str) -> String {
    Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn save(cfg: &Config, path: &Path) {
    if let Ok(s) = serde_json::to_string_pretty(cfg) {
        let _ = fs::write(path, s);
    }
}

/// Only one instance may run. A stale lock from a crash is ignored.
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

/// Lowercase, strip punctuation, collapse spaces.
fn norm(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn walk(dir: &Path, apps: &mut HashMap<String, String>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            walk(&p, apps);
            continue;
        }
        if p.extension().map_or(false, |x| x.eq_ignore_ascii_case("lnk")) {
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                let name = norm(stem);
                if !name.is_empty() && !name.contains("uninstall") {
                    apps.entry(name).or_insert_with(|| p.to_string_lossy().into_owned());
                }
            }
        }
    }
}

fn scan(cfg: &mut Config) {
    let env = |k: &str| std::env::var(k).map(PathBuf::from).ok();
    let mut roots = Vec::new();
    if let Some(p) = env("ProgramData") {
        roots.push(p.join("Microsoft/Windows/Start Menu/Programs"));
    }
    if let Some(p) = env("APPDATA") {
        roots.push(p.join("Microsoft/Windows/Start Menu/Programs"));
    }
    if let Some(p) = env("USERPROFILE") {
        roots.push(p.join("Desktop"));
    }
    if let Some(p) = env("PUBLIC") {
        roots.push(p.join("Desktop"));
    }
    cfg.apps.clear();
    for r in roots {
        walk(&r, &mut cfg.apps);
    }
    log(&format!("scanned {} apps", cfg.apps.len()));
}

/// Best match: exact > substring > most shared words. Your aliases win over scanned apps.
fn find(q: &str, cfg: &Config) -> Option<String> {
    let q = norm(q);
    if q.is_empty() {
        return None;
    }
    let qt: Vec<&str> = q.split(' ').collect();
    let mut best: Option<(i32, String)> = None;
    let entries = cfg
        .aliases
        .iter()
        .map(|(k, v)| (norm(k), v))
        .chain(cfg.apps.iter().map(|(k, v)| (norm(k), v)));
    for (k, v) in entries {
        if k.is_empty() {
            continue;
        }
        let kt: Vec<&str> = k.split(' ').collect();
        let hits = qt.iter().filter(|w| kt.contains(w)).count() as i32;
        let score = if k == q {
            100
        } else if k.len() >= 3 && (k.contains(q.as_str()) || q.contains(k.as_str())) {
            60 + k.len().min(q.len()) as i32
        } else if hits > 0 && hits * 2 >= qt.len() as i32 {
            30 + hits
        } else {
            0
        };
        let better = match &best {
            Some((s, _)) => score > *s,
            None => score > 0,
        };
        if better {
            best = Some((score, v.clone()));
        }
    }
    best.map(|(_, p)| p)
}

pub(crate) fn launch(path: &str) {
    let _ = Command::new("explorer").arg(path).creation_flags(NO_WINDOW).spawn();
}

fn run(cmd: &str, args: &[&str]) {
    let _ = Command::new(cmd).args(args).creation_flags(NO_WINDOW).spawn();
}

fn autostart(on: bool) {
    if on {
        let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
        let _ = Command::new("reg")
            .args(["add", RUN_KEY, "/v", RUN_NAME, "/t", "REG_SZ", "/d", format!("\"{exe}\"").as_str(), "/f"])
            .creation_flags(NO_WINDOW)
            .status();
    } else {
        let _ = Command::new("reg")
            .args(["delete", RUN_KEY, "/v", RUN_NAME, "/f"])
            .creation_flags(NO_WINDOW)
            .status();
    }
}

/// Returns (keep running, which animation to play).
fn handle(line: &str, cfg: &mut Config, cfg_path: &Path) -> (bool, Option<Fx>) {
    let lower = line.to_lowercase();
    let t = lower.trim().trim_end_matches('.').trim();
    if t.is_empty() {
        return (true, None);
    }
    let mut fx = None;

    if t.contains("stop listening") || t.contains("exit voice") || t.contains("quit mamabots") {
        log("stop by voice");
        return (false, None);
    } else if t.contains("cancel shutdown") || t.contains("abort shutdown") {
        run("shutdown", &["/a"]);
        fx = Some(Fx::Power);
    } else if t.contains("shut down") || t.contains("shutdown") || t.contains("power off") {
        run("shutdown", &["/s", "/t", "3"]);
        fx = Some(Fx::Power);
    } else if t.contains("restart") {
        run("shutdown", &["/r", "/t", "3"]);
        fx = Some(Fx::Power);
    } else if t.contains("lock my computer") || t.contains("lock computer") || t == "lock" {
        run("rundll32", &["user32.dll,LockWorkStation"]);
        fx = Some(Fx::Power);
    } else if t.contains("go to sleep") || t.contains("sleep mode") || t == "sleep" {
        run("rundll32", &["powrprof.dll,SetSuspendState", "0,1,0"]);
        fx = Some(Fx::Power);
    } else if t.contains("wake up") || t == "wake" {
        // A sleeping PC cannot hear the microphone. Only works while awake.
        log("wake requested while awake");
    } else if t.contains("don't start with windows") || t.contains("do not start with windows") || t.contains("remove from startup") {
        autostart(false);
    } else if t.contains("start with windows") || t.contains("start on startup") {
        autostart(true);
    } else if t.contains("scan apps") || t.contains("rescan") {
        scan(cfg);
        save(cfg, cfg_path);
    } else if let Some(rest) = t.strip_prefix("tag ") {
        // "tag CapCut as cut"
        match rest.split_once(" as ") {
            Some((target, alias)) => match find(target, cfg) {
                Some(p) => {
                    cfg.aliases.insert(norm(alias), p);
                    save(cfg, cfg_path);
                    log(&format!("tagged {target} as {alias}"));
                }
                None => log(&format!("tag target not found: {target}")),
            },
            None => log(&format!("bad tag command: {t}")),
        }
    } else if let Some((_, rest)) = t.split_once("open ") {
        // "open chrome and firefox", "open chrome, open firefox"
        let mut paths: Vec<String> = Vec::new();
        for part in rest.split(',').flat_map(|s| s.split(" and ")) {
            let name = part.trim().trim_start_matches("open ").trim();
            if name.is_empty() {
                continue;
            }
            match find(name, cfg) {
                Some(p) => {
                    log(&format!("open {name}"));
                    paths.push(p);
                }
                None => log(&format!("not found: {name}")),
            }
        }
        if !paths.is_empty() {
            fx = Some(Fx::Open(paths));
        }
    } else {
        log(&format!("unknown: {t}"));
    }
    (true, fx)
}

fn main() {
    let dir = data_dir();
    if !claim_lock(&dir) {
        return;
    }
    let cfg_path = dir.join("config.json");
    let mut cfg: Config = fs::read_to_string(&cfg_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    if !cfg.consent {
        let ans = ps("Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.MessageBox]::Show('MamaBots wants to scan your Start Menu and Desktop shortcuts so you can say: open app name. Allow?','MamaBots','YesNo','Question')");
        if ans != "Yes" {
            let _ = fs::remove_file(dir.join("mamabots.lock"));
            return;
        }
        cfg.consent = true;
        scan(&mut cfg);
        save(&cfg, &cfg_path);
    }

    let ps1 = dir.join("listen.ps1");
    let _ = fs::write(&ps1, LISTENER);
    let mut child = match Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"])
        .arg(&ps1)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .spawn()
    {
        Ok(c) => c,
        Err(_) => {
            let _ = fs::remove_file(dir.join("mamabots.lock"));
            return;
        }
    };

    // Reader thread: speech lines go into a channel that the UI thread drains.
    let (tx, rx) = mpsc::channel::<String>();
    if let Some(out) = child.stdout.take() {
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
    }

    log("MamaBots running");
    let cfg_path2 = cfg_path.clone();
    let handler = Box::new(move |line: &str| {
        log(&format!("heard: {line}"));
        handle(line, &mut cfg, &cfg_path2)
    });
    ui::run(rx, handler); // blocks until "stop listening" or Exit from tray menu

    let _ = child.kill();
    let _ = fs::remove_file(dir.join("mamabots.lock"));
    log("MamaBots stopped");
}
