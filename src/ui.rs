// Tray icon + swarm animation. Raw Win32 calls, no extra crates.
use crate::Fx;
use std::cell::RefCell;
use std::f32::consts::TAU;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{copy_nonoverlapping, null, null_mut};
use std::sync::mpsc::Receiver;
use std::time::Instant;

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
const PINK: u32 = 0xFFFF_6FB5;
const YELLOW: u32 = 0xFFFF_D84A;
const GREEN: u32 = 0xFF3D_E04A;
const SZ: i32 = 40;
const N: usize = 6; // cursors per character
const TRAIL: i32 = 96; // window size, leaves room for motion-blur ghosts
const HIST: usize = 5; // past positions kept per cursor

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

/// A cursor: one small layered window that flies on its own.
struct P { hwnd: H, group: usize, x: f32, y: f32, vx: f32, vy: f32, phase: f32, age: f32, life: f32, alive: bool, hist: Vec<(f32, f32)>, dc: H, bits: *mut u32 }

pub struct Ui {
    rx: Receiver<String>,
    handler: Box<dyn FnMut(&str) -> (bool, Option<Fx>)>,
    main: H,
    sprites: [Vec<u32>; 3], // pink, yellow, green pixels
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

fn in_tri(px: f32, py: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let s = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| (p.0 - r.0) * (q.1 - r.1) - (q.0 - r.0) * (p.1 - r.1);
    let p = (px, py);
    let (d1, d2, d3) = (s(p, a, b), s(p, b, c), s(p, c, a));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

/// Smiley with a pointer arrow, drawn as 0xAARRGGBB pixels.
fn sprite(size: i32, col: u32) -> Vec<u32> {
    let mut v = vec![0u32; (size * size) as usize];
    let c = size as f32 / 2.0;
    let r = c * 0.66;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - c;
            let dy = y as f32 + 0.5 - c;
            let mut p = 0u32;
            if dx * dx + dy * dy <= r * r {
                p = col;
                let eye = |ex: f32| (dx - ex).powi(2) + (dy + r * 0.2).powi(2) < (r * 0.16).powi(2);
                if eye(-r * 0.35) || eye(r * 0.35) {
                    p = 0xFF20_2020;
                }
                let my = dy - (r * 0.45 - dx * dx / (r * 1.2));
                if dx.abs() < r * 0.55 && my.abs() < r * 0.12 {
                    p = 0xFF20_2020;
                }
            }
            if in_tri(dx, dy, (-r * 1.25, -r * 1.25), (-r * 0.2, -r * 1.05), (-r * 1.05, -r * 0.2)) {
                p = col;
            }
            v[(y * size + x) as usize] = p;
        }
    }
    v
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
    let color = make_dib(dc, 32, 32, &sprite(32, PINK));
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
unsafe fn tray_center(main: H) -> (f32, f32) {
    let id = NidIdent { size: size_of::<NidIdent>() as u32, hwnd: main, uid: 1, guid: Guid { a: 0, b: 0, c: 0, d: [0; 8]} };
    let mut rc = Rc::default();
    if Shell_NotifyIconGetRect(&id, &mut rc) == 0 {
        return (((rc.l + rc.r) / 2) as f32, ((rc.t + rc.b) / 2) as f32);
    }
    (GetSystemMetrics(0) as f32 - 30.0, GetSystemMetrics(1) as f32 - 20.0)
}

unsafe fn blank_dib(dc: H, cw: i32, ch: i32, bits: *mut *mut c_void) -> H {
    let info = BmpInfo {
        hdr: BmpHdr { size: 40, w: cw, h: -ch, planes: 1, bpp: 32, comp: 0, img: 0, xppm: 0, yppm: 0, used: 0, imp: 0 },
        colors: [0],
    };
    CreateDIBSection(dc, &info, 0, bits, null_mut(), 0)
}

/// Alpha-composite a sprite into the premultiplied BGRA window buffer.
fn stamp(buf: &mut [u32], sprite: &[u32], ox: i32, oy: i32, f: f32) {
    let a = (255.0 * f.clamp(0.0, 1.0)) as u32;
    if a == 0 {
        return;
    }
    let inv = 255 - a;
    for sy in 0..SZ {
        for sx in 0..SZ {
            let s = sprite[(sy * SZ + sx) as usize];
            if s >> 24 == 0 {
                continue;
            }
            let (x, y) = (ox + sx, oy + sy);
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

/// Draw the cursor plus fading ghosts behind it (motion blur), then push the window.
unsafe fn render(p: &mut P, sprite: &[u32], alpha: f32, blur: f32) {
    let buf = std::slice::from_raw_parts_mut(p.bits, (TRAIL * TRAIL) as usize);
    buf.fill(0);
    let half = TRAIL / 2 - SZ / 2;
    let n = p.hist.len() as f32;
    if blur > 0.0 {
        for (i, &(hx, hy)) in p.hist.iter().enumerate() {
            let f = blur * alpha * 0.5 * (i as f32 + 1.0) / (n + 1.0);
            stamp(buf, sprite, half + (hx - p.x) as i32, half + (hy - p.y) as i32, f);
        }
    }
    stamp(buf, sprite, half, half, alpha);

    let pos = Pt { x: p.x as i32 - TRAIL / 2, y: p.y as i32 - TRAIL / 2 };
    let sz = Sz { cx: TRAIL, cy: TRAIL };
    let src = Pt { x: 0, y: 0 };
    let b = Blend { op: 0, flags: 0, alpha: 255, fmt: 1 };
    UpdateLayeredWindow(p.hwnd, null_mut(), &pos, &sz, p.dc, &src, 0, &b, ULW_ALPHA);
}

unsafe fn show_menu(h: H) {
    let mut p = Pt { x: 0, y: 0 };
    GetCursorPos(&mut p);
    let m = CreatePopupMenu();
    let text = w("Exit MamaBots");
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
    /// Launch one character's swarm from the tray icon.
    fn spawn(&mut self, g: usize) {
        unsafe {
            self.origin = tray_center(self.main);
            let sw = GetSystemMetrics(0) as f32;
            let sh = GetSystemMetrics(1) as f32;
            self.center = (sw / 2.0, sh / 2.0);
            let mut i = 0usize;
            for p in self.parts.iter_mut().filter(|p| p.group == g) {
                let a = i as f32 / N as f32 * TAU;
                p.x = self.origin.0;
                p.y = self.origin.1;
                p.vx = a.cos() * 200.0;
                p.vy = a.sin() * 200.0;
                p.phase = a;
                p.age = 0.0;
                p.life = match g {
                    0 => 1.8,
                    1 => 1.6,
                    _ => 0.9,
                };
                p.alive = true;
                p.hist.clear();
                ShowWindow(p.hwnd, SW_SHOWNOACTIVATE);
                i += 1;
            }
        }
    }

    /// Called every 16 ms by the timer. Handles new commands and moves the swarm.
    fn tick(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.05);
        self.last = now;

        let mut keep = true;
        while let Ok(line) = self.rx.try_recv() {
            self.spawn(2); // green: every heard phrase
            let (k, fx) = (self.handler)(&line);
            if let Some(f) = fx {
                self.spawn(match f {
                    Fx::Open => 0,
                    Fx::Power => 1,
                    Fx::Listen => 2,
                });
            }
            if !k {
                keep = false;
            }
        }

        let (ox, oy) = self.origin;
        let (cx, cy) = self.center;
        let sprites = &self.sprites;
        for p in self.parts.iter_mut().filter(|p| p.alive) {
            p.age += dt;
            if p.age >= p.life {
                p.alive = false;
                unsafe { ShowWindow(p.hwnd, SW_HIDE) };
                continue;
            }
            // Pink: fly to screen center. Yellow: drop out of the taskbar. Green: orbit the tray.
            let (tx, ty) = match p.group {
                0 => (cx + 120.0 * p.phase.cos(), cy + 120.0 * p.phase.sin()),
                1 => (ox + p.phase.cos() * 140.0, oy + p.age * 260.0),
                _ => {
                    let a = p.phase + p.age * 7.0;
                    (ox + 70.0 * a.cos(), oy + 70.0 * a.sin())
                }
            };
            // critically-damped spring: smooth, no jitter
            let (stiff, damp) = (60.0f32, 12.0f32);
            p.hist.push((p.x, p.y));
            if p.hist.len() > HIST {
                p.hist.remove(0);
            }
            p.vx += (stiff * (tx - p.x) - damp * p.vx) * dt;
            p.vy += (stiff * (ty - p.y) - damp * p.vy) * dt;
            p.x += p.vx * dt;
            p.y += p.vy * dt;

            let f = p.age / p.life;
            let alpha = if f < 0.7 { 1.0 } else { (1.0 - (f - 0.7) / 0.3).max(0.0) };
            // Motion blur: the faster the cursor, the longer its ghost trail.
            let speed = (p.vx * p.vx + p.vy * p.vy).sqrt();
            let blur = ((speed - 80.0) / 400.0).clamp(0.0, 1.0);
            let g = p.group;
            unsafe { render(p, &sprites[g], alpha, blur) };
        }
        if !keep {
            unsafe { PostQuitMessage(0) };
        }
    }
}

/// Runs the tray icon and animation on this thread until exit.
pub fn run(rx: Receiver<String>, handler: Box<dyn FnMut(&str) -> (bool, Option<Fx>)>) {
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
        let sprites = [sprite(SZ, PINK), sprite(SZ, YELLOW), sprite(SZ, GREEN)];

        let mut parts = Vec::new();
        for g in 0..3usize {
            for _ in 0..N {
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
                    dc,
                    bits: bits as *mut u32,
                });
            }
        }
        ReleaseDC(null_mut(), sdc);

        let nid = make_nid(main, icon);
        Shell_NotifyIconW(NIM_ADD, &nid);

        UI.with(|u| {
            *u.borrow_mut() = Some(Ui {
                rx,
                handler,
                main,
                sprites,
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
