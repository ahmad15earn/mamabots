// Tray icon + swarm animation. Raw Win32 calls, no extra crates.
/// Events the Python brain sends over localhost.
#[derive(Clone, Copy)]
pub enum Fx {
    Open(f32, f32), // screen point to click; negative = screen center
    Power,
    Listen,
    Quit,
}
use std::cell::RefCell;
use std::f32::consts::{PI, TAU};
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{copy_nonoverlapping, null, null_mut};
use std::sync::mpsc::Receiver;
use std::time::Instant;
use crate::settings::{self, Settings};

type H = *mut c_void;

const WM_TIMER: u32 = 0x0113;
const WM_COMMAND: u32 = 0x0111;
const WM_DESTROY: u32 = 0x0002;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_TRAY: u32 = 0x8001;
const ID_EXIT: usize = 1001;
const NIM_ADD: u32 = 0;
const NIM_DELETE: u32 = 2;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_FLAGS: u32 = 0x0008_0000 | 0x8 | 0x80 | 0x0800_0000 | 0x20; // layered|topmost|toolwindow|noactivate|transparent
const SW_HIDE: i32 = 0;
const SW_SHOWNOACTIVATE: i32 = 4;
const ULW_ALPHA: u32 = 2;
const SPR: i32 = 16; // cursor size in pixels, about a normal mouse pointer
const N: usize = 12; // max cursors per character; the dashboard sets the real count
const ID_DASH: usize = 1002;
const TRAIL: i32 = 48; // window size, leaves room for motion-blur ghosts
const HIST: usize = 5; // past positions kept per cursor
const RIPPLE: i32 = 96; // click ripple window size
const HOVER: f32 = 0.12; // pause on target before the click

#[repr(C)] #[derive(Clone, Copy)] struct Pt { x: i32, y: i32 }
#[repr(C)] #[derive(Clone, Copy)] struct Sz { cx: i32, cy: i32 }
#[repr(C)] #[derive(Clone, Copy, Default)] struct Rc { l: i32, t: i32, r: i32, b: i32 }
#[repr(C)] struct Msg { hwnd: H, message: u32, wparam: usize, lparam: isize, time: u32, pt: Pt }
#[repr(C)] struct WndClass { style: u32, proc_: extern "system" fn(H, u32, usize, isize) -> isize, cls_extra: i32, wnd_extra: i32, inst: H, icon: H, cursor: H, bg: H, menu: *const u16, name: *const u16 }
#[repr(C)] struct Blend { op: u8, flags: u8, alpha: u8, fmt: u8 }
#[repr(C)] struct BmpHdr { size: u32, w: i32, h: i32, planes: u16, bpp: u16, comp: u32, img: u32, xppm: i32, yppm: i32, used: u32, imp: u32 }
#[repr(C)] struct BmpInfo { hdr: BmpHdr, colors: [u32; 1] }
#[repr(C)] struct IconInfo { icon: i32, xh: u32, yh: u32, mask: H, color: H }
#[repr(C)] #[derive(Clone, Copy)] struct Guid { a: u32, b: u16, c: u16, d: [u8; 8] }
#[repr(C)] struct NidIdent { size: u32, hwnd: H, uid: u32, guid: Guid }
#[repr(C)] struct Nid { size: u32, hwnd: H, uid: u32, flags: u32, cb_msg: u32, icon: H, tip: [u16; 128], state: u32, state_mask: u32, info: [u16; 256], timeout: u32, info_title: [u16; 64], info_flags: u32, guid: Guid, balloon: H }

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(wc: *const WndClass) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: H, menu: H, inst: H, param: *mut c_void) -> H;
    fn DefWindowProcW(h: H, m: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(m: *mut Msg, h: H, min: u32, max: u32) -> i32;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn PostMessageW(h: H, m: u32, w: usize, l: isize) -> i32;
    fn SetTimer(h: H, id: usize, ms: u32, f: *const c_void) -> usize;
    fn GetDC(h: H) -> H;
    fn ReleaseDC(h: H, dc: H) -> i32;
    fn GetSystemMetrics(i: i32) -> i32;
    fn UpdateLayeredWindow(h: H, dst: H, pdst: *const Pt, size: *const Sz, src: H, psrc: *const Pt, key: u32, blend: *const Blend, flags: u32) -> i32;
    fn ShowWindow(h: H, cmd: i32) -> i32;
    fn CreatePopupMenu() -> H;
    fn AppendMenuW(m: H, flags: u32, id: usize, text: *const u16) -> i32;
    fn DestroyMenu(m: H) -> i32;
    fn GetCursorPos(p: *mut Pt) -> i32;
    fn SetForegroundWindow(h: H) -> i32;
    fn TrackPopupMenu(m: H, flags: u32, x: i32, y: i32, r: i32, h: H, rc: *const c_void) -> i32;
    fn CreateIconIndirect(info: *const IconInfo) -> H;
    fn DestroyIcon(i: H) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(dc: H) -> H;
    fn CreateDIBSection(dc: H, bmi: *const BmpInfo, usage: u32, bits: *mut *mut c_void, sec: H, off: u32) -> H;
    fn CreateBitmap(w: i32, h: i32, planes: u32, bpp: u32, bits: *const c_void) -> H;
    fn SelectObject(dc: H, o: H) -> H;
    fn DeleteObject(o: H) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(msg: u32, d: *const Nid) -> i32;
    fn Shell_NotifyIconGetRect(id: *const NidIdent, rc: *mut Rc) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> H;
}
#[link(name = "user32")]
extern "system" {
    fn SetProcessDpiAwarenessContext(ctx: isize) -> i32;
}

/// A human-like pointer path: start, two bezier controls, end, timing.
#[derive(Clone, Copy, Default)]
struct Path { sx: f32, sy: f32, c1x: f32, c1y: f32, c2x: f32, c2y: f32, ex: f32, ey: f32, delay: f32, dur: f32 }

/// A cursor: one small layered window that flies on its own.
struct P { hwnd: H, group: usize, x: f32, y: f32, vx: f32, vy: f32, phase: f32, age: f32, life: f32, alive: bool, hist: Vec<(f32, f32)>, side: f32, shown: bool, path: Path, dc: H, bits: *mut u32 }

pub struct Ui {
    rx: Receiver<Fx>,
    main: H,
    sprites: [Vec<u32>; 3], // pink, yellow, green pixels
    tray_ok: bool, // true when the real tray icon position is known
    screen: (f32, f32),
    target: Option<(f32, f32)>,
    settings: Settings,
    settings_mtime: Option<std::time::SystemTime>,
    last_check: f32,
    ripple: H,
    ripple_dc: H,
    ripple_bits: *mut u32,
    ripple_wait: f32,
    ripple_t: f32,
    ripple_pos: (f32, f32),
    parts: Vec<P>,
    origin: (f32, f32), // tray icon center
    center: (f32, f32), // screen center
    last: Instant,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = RefCell::new(None);
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Load baked BGRA pixels (asset files written from the reference image).
fn load(bytes: &[u8]) -> Vec<u32> {
    bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn bez(t: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
    let u = 1.0 - t;
    u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
}

fn recolor(px: &[u32], rgb: [u8; 3]) -> Vec<u32> {
    px.iter()
        .map(|&p| {
            if p >> 24 == 0 {
                return 0;
            }
            let (r, g, b) = ((p >> 16) & 255, (p >> 8) & 255, p & 255);
            if (r + g + b) / 3 < 60 {
                return p; // dark eyes and smile stay dark
            }
            0xFF00_0000 | (rgb[0] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[2] as u32
        })
        .collect()
}

fn make_sprites(s: &Settings) -> [Vec<u32>; 3] {
    [
        recolor(&load(include_bytes!("../assets/pink_16.bin")), s.pink_rgb),
        recolor(&load(include_bytes!("../assets/yellow_16.bin")), s.yellow_rgb),
        recolor(&load(include_bytes!("../assets/green_16.bin")), s.green_rgb),
    ]
}

unsafe fn make_dib(dc: H, cw: i32, ch: i32, px: &[u32]) -> H {
    let info = BmpInfo {
        hdr: BmpHdr { size: 40, w: cw, h: -ch, planes: 1, bpp: 32, comp: 0, img: 0, xppm: 0, yppm: 0, used: 0, imp: 0 },
        colors: [0],
    };
    let mut bits: *mut c_void = null_mut();
    let bmp = CreateDIBSection(dc, &info, 0, &mut bits, null_mut(), 0);
    copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
    bmp
}

unsafe fn make_icon(dc: H) -> H {
    let color = make_dib(dc, 32, 32, &load(include_bytes!("../assets/icon_32.bin")));
    let mask_bits = [0u8; 128];
    let mask = CreateBitmap(32, 32, 1, 1, mask_bits.as_ptr() as *const c_void);
    let info = IconInfo { icon: 1, xh: 0, yh: 0, mask, color };
    let icon = CreateIconIndirect(&info);
    DeleteObject(color);
    DeleteObject(mask);
    icon
}

fn make_nid(hwnd: H, icon: H) -> Nid {
    let mut tip = [0u16; 128];
    for (i, c) in "MamaBots".encode_utf16().enumerate() {
        tip[i] = c;
    }
    Nid {
        size: size_of::<Nid>() as u32,
        hwnd,
        uid: 1,
        flags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        cb_msg: WM_TRAY,
        icon,
        tip,
        state: 0,
        state_mask: 0,
        info: [0; 256],
        timeout: 0,
        info_title: [0; 64],
        info_flags: 0,
        guid: Guid { a: 0, b: 0, c: 0, d: [0; 8] },
        balloon: null_mut(),
    }
}

/// Where the tray icon sits on screen (falls back to bottom-right corner).
unsafe fn tray_center(main: H) -> (f32, f32, bool) {
    let id = NidIdent { size: size_of::<NidIdent>() as u32, hwnd: main, uid: 1, guid: Guid { a: 0, b: 0, c: 0, d: [0; 8]} };
    let mut rc = Rc::default();
    if Shell_NotifyIconGetRect(&id, &mut rc) == 0 {
        return (((rc.l + rc.r) / 2) as f32, ((rc.t + rc.b) / 2) as f32, true);
    }
    (GetSystemMetrics(0) as f32 - 30.0, GetSystemMetrics(1) as f32 - 20.0, false)
}

unsafe fn blank_dib(dc: H, cw: i32, ch: i32, bits: *mut *mut c_void) -> H {
    let info = BmpInfo {
        hdr: BmpHdr { size: 40, w: cw, h: -ch, planes: 1, bpp: 32, comp: 0, img: 0, xppm: 0, yppm: 0, used: 0, imp: 0 },
        colors: [0],
    };
    CreateDIBSection(dc, &info, 0, bits, null_mut(), 0)
}

/// Alpha-composite a sprite into the premultiplied BGRA window buffer, scaled about its top-left (the tip).
fn stamp(buf: &mut [u32], sprite: &[u32], ox: i32, oy: i32, scale: f32, f: f32) {
    let a = (255.0 * f.clamp(0.0, 1.0)) as u32;
    if a == 0 {
        return;
    }
    let inv = 255 - a;
    let size = (SPR as f32 * scale).round().max(1.0) as i32;
    for dy in 0..size {
        for dx in 0..size {
            let sx = (((dx as f32 + 0.5) / scale) as i32).min(SPR - 1);
            let sy = (((dy as f32 + 0.5) / scale) as i32).min(SPR - 1);
            let s = sprite[(sy * SPR + sx) as usize];
            if s >> 24 == 0 {
                continue;
            }
            let (x, y) = (ox + dx, oy + dy);
            if x < 0 || y < 0 || x >= TRAIL || y >= TRAIL {
                continue;
            }
            let idx = (y * TRAIL + x) as usize;
            let d = buf[idx];
            let mut out = 0u32;
            for sh in [0u32, 8, 16] {
                let src = ((s >> sh) & 255) * a / 255;
                let dst = (d >> sh) & 255;
                out |= (src + dst * inv / 255).min(255) << sh;
            }
            let oa = (a + (d >> 24) * inv / 255).min(255);
            buf[idx] = out | (oa << 24);
        }
    }
}

/// Draw the cursor (tip at the window center) plus fading ghosts, then push the window.
unsafe fn render(p: &mut P, sprite: &[u32], alpha: f32, blur: f32, scale: f32) {
    let buf = std::slice::from_raw_parts_mut(p.bits, (TRAIL * TRAIL) as usize);
    buf.fill(0);
    let base = TRAIL / 2;
    let n = p.hist.len() as f32;
    if blur > 0.0 {
        for (i, &(hx, hy)) in p.hist.iter().enumerate() {
            let f = blur * alpha * 0.5 * (i as f32 + 1.0) / (n + 1.0);
            stamp(buf, sprite, base + (hx - p.x) as i32, base + (hy - p.y) as i32, scale, f);
        }
    }
    stamp(buf, sprite, base, base, scale, alpha);

    let pos = Pt { x: p.x as i32 - TRAIL / 2, y: p.y as i32 - TRAIL / 2 };
    let sz = Sz { cx: TRAIL, cy: TRAIL };
    let src = Pt { x: 0, y: 0 };
    let b = Blend { op: 0, flags: 0, alpha: 255, fmt: 1 };
    UpdateLayeredWindow(p.hwnd, null_mut(), &pos, &sz, p.dc, &src, 0, &b, ULW_ALPHA);
}

fn open_dashboard() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg("--dashboard").spawn();
    }
}

unsafe fn show_menu(h: H) {
    let mut p = Pt { x: 0, y: 0 };
    GetCursorPos(&mut p);
    let m = CreatePopupMenu();
    let text = w("Exit MamaBots");
    let dash = w("Open dashboard");
    AppendMenuW(m, 0, ID_DASH, dash.as_ptr());
    AppendMenuW(m, 0, ID_EXIT, text.as_ptr());
    SetForegroundWindow(h);
    TrackPopupMenu(m, 2, p.x, p.y, 0, h, null());
    PostMessageW(h, 0, 0, 0);
    DestroyMenu(m);
}

extern "system" fn wndproc(h: H, m: u32, wp: usize, lp: isize) -> isize {
    unsafe {
        match m {
            WM_TIMER => {
                UI.with(|u| {
                    if let Some(ui) = u.borrow_mut().as_mut() {
                        ui.tick();
                    }
                });
                0
            }
            WM_TRAY => {
                if (lp as u32 & 0xFFFF) == WM_RBUTTONUP {
                    show_menu(h);
                }
                0
            }
            WM_COMMAND => {
                if (wp & 0xFFFF) == ID_EXIT {
                    PostQuitMessage(0);
                } else if (wp & 0xFFFF) == ID_DASH {
                    open_dashboard();
                }
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

impl Ui {
    /// Expanding pink ring at the click point: the visual "click" that the real pointer makes.
    fn draw_ripple(&self, t: f32) {
        unsafe {
            let buf = std::slice::from_raw_parts_mut(self.ripple_bits, (RIPPLE * RIPPLE) as usize);
            buf.fill(0);
            let c = RIPPLE as f32 / 2.0;
            let r = 6.0 + 30.0 * t;
            let fade = (1.0 - t).max(0.0);
            let [rr, gg, bb] = self.settings.pink_rgb.map(|v| v as u32);
            for y in 0..RIPPLE {
                for x in 0..RIPPLE {
                    let dx = x as f32 + 0.5 - c;
                    let dy = y as f32 + 0.5 - c;
                    let d = (dx * dx + dy * dy).sqrt();
                    let k = (1.0 - (d - r).abs() / 1.6).max(0.0) * fade;
                    if k > 0.0 {
                        let a = (255.0 * k) as u32;
                        // premultiplied pink (255, 111, 181)
                        buf[(y * RIPPLE + x) as usize] = (a << 24) | (rr * a / 255) << 16 | (gg * a / 255) << 8 | (bb * a / 255);
                    }
                }
            }
            let pos = Pt { x: self.ripple_pos.0 as i32 - RIPPLE / 2, y: self.ripple_pos.1 as i32 - RIPPLE / 2 };
            let sz = Sz { cx: RIPPLE, cy: RIPPLE };
            let b = Blend { op: 0, flags: 0, alpha: 255, fmt: 1 };
            UpdateLayeredWindow(self.ripple, null_mut(), &pos, &sz, self.ripple_dc, &Pt { x: 0, y: 0 }, 0, &b, ULW_ALPHA);
        }
    }

    /// Start one character's swarm. Pink pointers travel like a real mouse from the bottom of the
    /// screen to a click point. Yellow and green start at the tray icon.
    /// Returns when the lead pink pointer clicks (0 for other groups).
    fn spawn(&mut self, g: usize) -> f32 {
        unsafe {
            let (tx0, ty0, ok) = tray_center(self.main);
            self.origin = (tx0, ty0);
            self.tray_ok = ok;
            let sw = GetSystemMetrics(0) as f32;
            let sh = GetSystemMetrics(1) as f32;
            self.center = (sw / 2.0, sh / 2.0);
            self.screen = (sw, sh);
        }
        let (gx, gy) = self.target.unwrap_or(self.center);
        let mut lead_click = 0.0f32;
        let cnt = match g {
            0 => self.settings.pink_count,
            1 => self.settings.yellow_count,
            _ => self.settings.green_count,
        }
        .clamp(1, N as u32) as usize;
        let mut i = 0usize;
        for p in self.parts.iter_mut().filter(|p| p.group == g) {
            if i >= cnt {
                p.alive = false;
                unsafe { ShowWindow(p.hwnd, SW_HIDE) };
                i += 1;
                continue;
            }
            let a = i as f32 / cnt as f32 * TAU;
            p.phase = a;
            p.hist.clear();
            p.alive = true;
            p.age = 0.0;
            p.shown = true;
            unsafe { ShowWindow(p.hwnd, SW_SHOWNOACTIVATE) };
            if g == 0 {
                let (sx, sy) = (self.screen.0 / 2.0 + p.side, self.screen.1 - 2.0);
                let ex = gx + (i as f32 - 2.5) * 6.0;
                let ey = gy + (i as f32 * 0.7).sin() * 4.0;
                let (dx, dy) = (ex - sx, ey - sy);
                let d = (dx * dx + dy * dy).sqrt().max(1.0);
                // Fitts-style timing: longer trips take longer, but stay in a calm range
                let dur = (0.22 + 0.12 * (d / 60.0 + 1.0).log2()).clamp(0.35, 1.0);
                // Perpendicular bulge gives the path a natural hand-drawn arc
                let (px, py) = (-dy / d, dx / d);
                let bulge = if i % 2 == 0 { 0.18 } else { -0.18 } * d;
                p.path = Path {
                    sx,
                    sy,
                    c1x: sx + dx * 0.3 + px * bulge,
                    c1y: sy + dy * 0.3 + py * bulge,
                    c2x: sx + dx * 0.75 + px * bulge * 0.4,
                    c2y: sy + dy * 0.75 + py * bulge * 0.4,
                    ex,
                    ey,
                    delay: i as f32 * 0.05,
                    dur,
                };
                p.life = p.path.delay + dur + HOVER + 0.9;
                p.x = sx;
                p.y = sy;
                p.vx = 0.0;
                p.vy = 0.0;
                if i == 0 {
                    lead_click = dur + HOVER + 0.05;
                }
            } else {
                let a2 = a;
                p.life = if g == 1 { 1.6 } else { 0.9 };
                if g == 1 && !self.tray_ok {
                    p.x = self.screen.0 / 2.0;
                    p.y = self.screen.1 - 30.0;
                } else {
                    p.x = self.origin.0;
                    p.y = self.origin.1;
                }
                p.vx = a2.cos() * 200.0;
                p.vy = a2.sin() * 200.0;
            }
            i += 1;
        }
        lead_click
    }

    /// Called every 16 ms by the timer. Handles new commands and moves the swarm.
    /// Re-read settings.json about once a second; rebuild sprites only when colors change.
    fn reload_settings(&mut self, real_dt: f32) {
        self.last_check += real_dt;
        if self.last_check < 1.0 {
            return;
        }
        self.last_check = 0.0;
        let m = settings::mtime();
        if m != self.settings_mtime {
            self.settings_mtime = m;
            let s = settings::load();
            if s.pink_rgb != self.settings.pink_rgb
                || s.yellow_rgb != self.settings.yellow_rgb
                || s.green_rgb != self.settings.green_rgb
            {
                self.sprites = make_sprites(&s);
            }
            self.settings = s;
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let real_dt = (now - self.last).as_secs_f32();
        let dt = real_dt.min(0.05);
        self.last = now;
        self.reload_settings(real_dt);
        let dt = dt * self.settings.speed.clamp(0.25, 3.0);

        let mut keep = true;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Fx::Open(x, y) => {
                    // the pink swarm flies to the click point; Python presses the button or launches the app
                    self.target = if x >= 0.0 { Some((x, y)) } else { None };
                    let click_at = self.spawn(0);
                    self.ripple_wait = if self.settings.ripple { click_at } else { 0.0 };
                    self.ripple_pos = self.target.unwrap_or(self.center);
                }
                Fx::Power => {
                    self.spawn(1);
                }
                Fx::Listen => {
                    if self.tray_ok {
                        self.spawn(2);
                    }
                }
                Fx::Quit => keep = false,
            }
        }

        if self.ripple_wait > 0.0 {
            self.ripple_wait -= dt;
            if self.ripple_wait <= 0.0 {
                self.ripple_t = 0.0;
                unsafe { ShowWindow(self.ripple, SW_SHOWNOACTIVATE) };
            }
        } else if self.ripple_t >= 0.0 {
            self.ripple_t += dt / 0.55;
            if self.ripple_t >= 1.0 {
                self.ripple_t = -1.0;
                unsafe { ShowWindow(self.ripple, SW_HIDE) };
            } else {
                self.draw_ripple(self.ripple_t);
            }
        }

        let (ox, oy) = if self.tray_ok { self.origin } else { (self.screen.0 / 2.0, self.screen.1 - 30.0) };
        let (cx, cy) = self.center;
        let sprites = &self.sprites;
        for p in self.parts.iter_mut().filter(|p| p.alive) {
            p.age += dt;
            if p.age >= p.life {
                p.alive = false;
                unsafe { ShowWindow(p.hwnd, SW_HIDE) };
                continue;
            }
            p.hist.push((p.x, p.y));
            if p.hist.len() > HIST {
                p.hist.remove(0);
            }
            let g = p.group;
            let mut alpha = 1.0f32;
            let mut scale = 1.0f32;
            if g == 0 {
                // Pink: moves like a real pointer, then presses (click) and fades.
                let pa = p.path;
                let t = ((p.age - pa.delay) / pa.dur).clamp(0.0, 1.0);
                let e = t * t * t * (t * (6.0 * t - 15.0) + 10.0); // minimum-jerk easing
                let nx = bez(e, pa.sx, pa.c1x, pa.c2x, pa.ex);
                let ny = bez(e, pa.sy, pa.c1y, pa.c2y, pa.ey);
                p.vx = (nx - p.x) / dt.max(1e-4);
                p.vy = (ny - p.y) / dt.max(1e-4);
                p.x = nx;
                p.y = ny;
                let since_click = p.age - (pa.delay + pa.dur + HOVER);
                alpha = if p.age < pa.delay {
                    0.0
                } else if since_click < 0.0 {
                    1.0
                } else {
                    (1.0 - (since_click - 0.35) / 0.4).clamp(0.0, 1.0)
                };
                if (0.0..0.2).contains(&since_click) {
                    scale = 1.0 - 0.2 * (PI * since_click / 0.2).sin(); // press in, spring back
                }
            } else {
                // Yellow: drop from the taskbar. Green: orbit the tray. Both use a spring.
                let (tx, ty) = if g == 1 {
                    (ox + p.phase.cos() * 140.0, oy + p.age * 260.0)
                } else {
                    (ox + 4.0 * (p.age * 12.0).sin(), oy - 10.0 * p.age)
                };
                let (stiff, damp) = (60.0f32, 12.0f32);
                p.vx += (stiff * (tx - p.x) - damp * p.vx) * dt;
                p.vy += (stiff * (ty - p.y) - damp * p.vy) * dt;
                p.x += p.vx * dt;
                p.y += p.vy * dt;
                let f = p.age / p.life;
                alpha = if f < 0.7 { 1.0 } else { (1.0 - (f - 0.7) / 0.3).max(0.0) };
            }
            // Motion blur: the faster the cursor, the longer its ghost trail.
            let speed = (p.vx * p.vx + p.vy * p.vy).sqrt();
            let blur = if self.settings.motion_blur {
                (((speed - 80.0) / 400.0).clamp(0.0, 1.0) * self.settings.blur_strength).clamp(0.0, 1.0)
            } else {
                0.0
            };
            unsafe { render(p, &sprites[g], alpha, blur, scale * self.settings.cursor_scale) };
        }
        let _ = (cx, cy);
        if !keep {
            unsafe { PostQuitMessage(0) };
        }
    }
}

/// Runs the tray icon and animation on this thread until exit.
pub fn run(rx: Receiver<Fx>) {
    unsafe {
        // Per-monitor DPI aware (-4): sharp icon and correct swarm positions on scaled screens.
        SetProcessDpiAwarenessContext(-4);
        let inst = GetModuleHandleW(null());
        let cls = w("MamaBotsWnd");
        let wc = WndClass { style: 0, proc_: wndproc, cls_extra: 0, wnd_extra: 0, inst, icon: null_mut(), cursor: null_mut(), bg: null_mut(), menu: null(), name: cls.as_ptr() };
        RegisterClassW(&wc);
        let main = CreateWindowExW(0, cls.as_ptr(), null(), 0, 0, 0, 0, 0, null_mut(), null_mut(), inst, null_mut());

        let sdc = GetDC(null_mut());
        let icon = make_icon(sdc);
        let start = settings::load();
        let sprites = make_sprites(&start);

        let mut parts = Vec::new();
        for g in 0..3usize {
            for k in 0..N {
                let hwnd = CreateWindowExW(WS_EX_FLAGS, cls.as_ptr(), null(), WS_POPUP, 0, 0, TRAIL, TRAIL, null_mut(), null_mut(), inst, null_mut());
                let dc = CreateCompatibleDC(sdc);
                let mut bits: *mut c_void = null_mut();
                let bmp = blank_dib(sdc, TRAIL, TRAIL, &mut bits);
                SelectObject(dc, bmp);
                parts.push(P {
                    hwnd,
                    group: g,
                    x: 0.0,
                    y: 0.0,
                    vx: 0.0,
                    vy: 0.0,
                    phase: 0.0,
                    age: 0.0,
                    life: 0.0,
                    alive: false,
                    hist: Vec::new(),
                    side: (k as f32 - 2.5) * 18.0,
                    shown: false,
                    path: Path::default(),
                    dc,
                    bits: bits as *mut u32,
                });
            }
        }
        let ripple = CreateWindowExW(WS_EX_FLAGS, cls.as_ptr(), null(), WS_POPUP, 0, 0, RIPPLE, RIPPLE, null_mut(), null_mut(), inst, null_mut());
        let ripple_dc = CreateCompatibleDC(sdc);
        let mut rbits: *mut c_void = null_mut();
        let rbmp = blank_dib(sdc, RIPPLE, RIPPLE, &mut rbits);
        SelectObject(ripple_dc, rbmp);
        ReleaseDC(null_mut(), sdc);

        let nid = make_nid(main, icon);
        Shell_NotifyIconW(NIM_ADD, &nid);

        UI.with(|u| {
            *u.borrow_mut() = Some(Ui {
                rx,
                main,
                sprites,
                tray_ok: false,
                screen: (0.0, 0.0),
                target: None,
                settings: start,
                settings_mtime: settings::mtime(),
                last_check: 0.0,
                ripple,
                ripple_dc,
                ripple_bits: rbits as *mut u32,
                ripple_wait: 0.0,
                ripple_t: -1.0,
                ripple_pos: (0.0, 0.0),
                parts,
                origin: (0.0, 0.0),
                center: (0.0, 0.0),
                last: Instant::now(),
            })
        });
        SetTimer(main, 1, 16, null());

        let mut m: Msg = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }

        Shell_NotifyIconW(NIM_DELETE, &nid);
        DestroyIcon(icon);
        UI.with(|u| *u.borrow_mut() = None);
    }
}
