// Shared settings: the dashboard writes settings.json, the overlay and the Python brain read it.
use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::SystemTime;

const NO_WINDOW: u32 = 0x0800_0000;
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub pink_count: u32,   // cursors that fly to open apps
    pub yellow_count: u32, // cursors that drop on shutdown/sleep/lock
    pub green_count: u32,  // cursors that pulse when a phrase is heard
    pub cursor_scale: f32, // 0.5 .. 2.0
    pub speed: f32,        // animation speed, 0.25 .. 3.0
    pub motion_blur: bool,
    pub blur_strength: f32,
    pub ripple: bool,
    pub pink_rgb: [u8; 3],
    pub yellow_rgb: [u8; 3],
    pub green_rgb: [u8; 3],
    pub wake_word: bool,  // false = always listening, no wake word needed
    pub language: String, // "auto" | "en" | "bn"
    pub model: String,    // "tiny" | "base" | "small"
    pub start_with_windows: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            pink_count: 6,
            yellow_count: 6,
            green_count: 4,
            cursor_scale: 1.0,
            speed: 1.0,
            motion_blur: true,
            blur_strength: 1.0,
            ripple: true,
            pink_rgb: [255, 111, 181],
            yellow_rgb: [255, 216, 74],
            green_rgb: [61, 224, 74],
            wake_word: false,
            language: "auto".into(),
            model: "small".into(),
            start_with_windows: false,
        }
    }
}

pub fn dir() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    let d = PathBuf::from(base).join("MamaBots");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn path() -> PathBuf {
    dir().join("settings.json")
}

pub fn load() -> Settings {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(s: &Settings) {
    if let Ok(t) = serde_json::to_string_pretty(s) {
        let _ = std::fs::write(path(), t);
    }
}

pub fn mtime() -> Option<SystemTime> {
    std::fs::metadata(path()).and_then(|m| m.modified()).ok()
}

pub fn set_autostart(on: bool) {
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    if on {
        let _ = Command::new("reg")
            .args(["add", RUN_KEY, "/v", "MamaBots", "/t", "REG_SZ", "/d", format!("\"{exe}\"").as_str(), "/f"])
            .creation_flags(NO_WINDOW)
            .status();
    } else {
        let _ = Command::new("reg")
            .args(["delete", RUN_KEY, "/v", "MamaBots", "/f"])
            .creation_flags(NO_WINDOW)
            .status();
    }
}
