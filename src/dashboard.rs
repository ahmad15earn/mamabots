// MamaBots app window (Rust + egui). Light, quiet, and alive: switches, the segmented control,
// and the color swatches animate, and the live preview shows the cursors as they will move.
use crate::settings::{self, Settings};
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Rounding, Sense, Stroke, Vec2};
use std::time::Duration;

const BG: Color32 = Color32::from_rgb(245, 245, 247);
const CARD: Color32 = Color32::WHITE;
const BORDER: Color32 = Color32::from_rgb(229, 229, 234);
const TRACK: Color32 = Color32::from_rgb(232, 232, 237);
const TEXT: Color32 = Color32::from_rgb(29, 29, 31);
const MUTED: Color32 = Color32::from_rgb(134, 134, 139);
const ACCENT: Color32 = Color32::from_rgb(255, 111, 181);
const GREEN: Color32 = Color32::from_rgb(52, 199, 89);

/// Colors offered for each cursor group. No emoji, only plain swatches.
const PALETTE: [[u8; 3]; 8] = [
    [255, 111, 181], // pink
    [255, 59, 48],   // red
    [255, 149, 0],   // orange
    [255, 216, 74],  // yellow
    [52, 199, 89],   // green
    [90, 200, 250],  // sky
    [0, 122, 255],   // blue
    [175, 82, 222],  // violet
];

pub fn run() {
    let icon = egui::IconData {
        rgba: include_bytes!("../assets/app_icon_64.rgba").to_vec(),
        width: 64,
        height: 64,
    };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([460.0, 760.0])
            .with_min_inner_size([420.0, 560.0])
            .with_title("MamaBots")
            .with_icon(icon),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "MamaBots",
        opts,
        Box::new(|cc| {
            let mut v = egui::Visuals::light();
            v.panel_fill = BG;
            v.window_fill = CARD;
            v.override_text_color = Some(TEXT);
            v.window_rounding = Rounding::same(14.0);
            v.selection.bg_fill = ACCENT;
            v.widgets.inactive.bg_fill = TRACK;
            v.widgets.inactive.rounding = Rounding::same(8.0);
            v.widgets.hovered.rounding = Rounding::same(8.0);
            v.widgets.active.rounding = Rounding::same(8.0);
            cc.egui_ctx.set_visuals(v);
            cc.egui_ctx.style_mut(|s| {
                s.spacing.item_spacing = Vec2::new(10.0, 10.0);
                s.spacing.slider_width = 200.0;
            });
            let s = settings::load();
            Box::new(App { saved: s.clone(), s, agent_on: false, last_check: -10.0 })
        }),
    );
}

struct App {
    s: Settings,
    saved: Settings,
    agent_on: bool,
    last_check: f64,
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// An iOS-style switch. The knob slides with an eased animation.
fn switch(ui: &mut egui::Ui, on: &mut bool) {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(44.0, 26.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    ui.painter().rect_filled(rect, 13.0, mix(TRACK, GREEN, t));
    let x = rect.left() + 13.0 + (rect.width() - 26.0) * t;
    ui.painter().circle_filled(Pos2::new(x, rect.center().y), 11.0, Color32::WHITE);
}

/// A label on the left, a control on the right, on one line.
fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
    });
}

fn card(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    ui.label(egui::RichText::new(title).size(12.0).color(MUTED));
    egui::Frame::none()
        .fill(CARD)
        .rounding(12.0)
        .stroke(Stroke::new(1.0, BORDER))
        .inner_margin(14.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
    ui.add_space(8.0);
}

/// Color swatches. The selected one grows a ring that animates in.
fn swatches(ui: &mut egui::Ui, rgb: &mut [u8; 3]) {
    ui.horizontal(|ui| {
        for c in PALETTE {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            if resp.clicked() {
                *rgb = c;
            }
            let selected = *rgb == c;
            let t = ui.ctx().animate_bool(resp.id, selected);
            let center = rect.center();
            let col = Color32::from_rgb(c[0], c[1], c[2]);
            ui.painter().circle_filled(center, 9.0, col);
            if t > 0.0 {
                ui.painter().circle_stroke(center, 11.0 + t, Stroke::new(1.5, TEXT.linear_multiply(t)));
            }
        }
    });
}

/// Two-option control with a white thumb that slides under the chosen label.
fn segmented(ui: &mut egui::Ui, value: &mut String, a: (&str, &str), b: (&str, &str)) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
    let half = rect.width() / 2.0;
    let id = ui.id().with("segmented");
    let target = if *value == b.0 { 1.0 } else { 0.0 };
    let t = ui.ctx().animate_value_with_time(id, target, 0.22);
    let painter = ui.painter();
    painter.rect_filled(rect, 9.0, TRACK);
    let thumb = Rect::from_min_size(Pos2::new(rect.left() + 2.0 + t * half, rect.top() + 2.0),
                                    Vec2::new(half - 4.0, rect.height() - 4.0));
    painter.rect_filled(thumb, 7.0, Color32::WHITE);
    for (i, (val, label)) in [a, b].iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(rect.left() + i as f32 * half, rect.top()), Vec2::new(half, rect.height()));
        let resp = ui.interact(r, id.with(i), Sense::click());
        if resp.clicked() {
            *value = val.to_string();
        }
        let selected = *value == *val;
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, label, FontId::proportional(13.0),
                          if selected { TEXT } else { MUTED });
    }
}

/// Live preview: the three cursors fly their real paths, in the chosen colors and sizes.
fn preview(ui: &mut egui::Ui, s: &Settings) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 160.0), Sense::hover());
    ui.painter().rect_filled(rect, 12.0, BG);
    let t = ui.ctx().input(|i| i.time) as f32;
    let scale = s.cursor_scale;

    let draw = |p: Pos2, rgb: [u8; 3], alpha: f32| {
        let col = Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], (255.0 * alpha) as u8);
        let k = 9.0 * scale;
        let tip = p;
        let body = Pos2::new(p.x + k * 0.9, p.y + k * 0.9);
        ui.painter().add(egui::Shape::convex_polygon(
            vec![tip, Pos2::new(p.x + k * 0.5, p.y + k * 0.25), Pos2::new(p.x + k * 0.25, p.y + k * 0.5)],
            col, Stroke::NONE));
        ui.painter().circle_filled(body, k, col);
    };

    // pink: an arc from the bottom-left to the centre, then back
    let ph = (t * 0.4).rem_euclid(2.0);
    let ph = if ph > 1.0 { 2.0 - ph } else { ph };
    let e = ph * ph * (3.0 - 2.0 * ph);
    let start = Pos2::new(rect.left() + 40.0, rect.bottom() - 26.0);
    let end = Pos2::new(rect.center().x - 10.0, rect.center().y - 6.0);
    let pink = Pos2::new(
        start.x + (end.x - start.x) * e,
        start.y + (end.y - start.y) * e - (e * std::f32::consts::PI).sin() * 50.0,
    );
    if s.motion_blur {
        for k in 1..=3 {
            let back = ((ph - k as f32 * 0.04).max(0.0)) * 0.0 + ph - k as f32 * 0.04;
            let e2 = back.max(0.0).min(1.0);
            let e2 = e2 * e2 * (3.0 - 2.0 * e2);
            let g = Pos2::new(start.x + (end.x - start.x) * e2,
                              start.y + (end.y - start.y) * e2 - (e2 * std::f32::consts::PI).sin() * 50.0);
            draw(g, s.pink_rgb, 0.18 / k as f32 * s.blur_strength);
        }
    }
    draw(pink, s.pink_rgb, 1.0);

    // yellow: drops from the top-right and fades at the bottom
    let fall = (t * 48.0) % (rect.height() + 20.0);
    let y = rect.top() + fall - 10.0;
    let alpha = (1.0 - (fall / (rect.height() + 20.0))).clamp(0.0, 1.0);
    draw(Pos2::new(rect.right() - 70.0 + (t * 1.3).sin() * 8.0, y), s.yellow_rgb, alpha);

    // green: a small pulse
    let g = Pos2::new(rect.left() + 110.0, rect.top() + 36.0);
    let pulse = 1.0 + 0.2 * (t * 4.0).sin();
    draw(Pos2::new(g.x + 6.0 * (t * 2.0).cos() * pulse, g.y + 6.0 * (t * 2.0).sin() * pulse), s.green_rgb, 1.0);
}

fn status(ui: &mut egui::Ui, on: bool) {
    let t = ui.ctx().input(|i| i.time) as f32;
    let pulse = if on { 0.55 + 0.45 * (t * 3.0).sin().abs() } else { 0.0 };
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
        let dot = if on { GREEN.linear_multiply(0.45 + pulse * 0.55) } else { MUTED };
        ui.painter().circle_filled(rect.center(), 4.5, dot);
        ui.label(egui::RichText::new(if on { "Listening" } else { "Stopped" }).color(MUTED));
    });
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(16));

        let now = ctx.input(|i| i.time);
        if now - self.last_check > 2.0 {
            self.last_check = now;
            self.agent_on = settings::agent_pid().is_some();
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("MamaBots").size(26.0).strong());
                    status(ui, self.agent_on);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let quit = egui::Button::new(egui::RichText::new("Quit").color(TEXT))
                        .fill(TRACK)
                        .rounding(10.0);
                    if ui.add(quit).clicked() {
                        settings::stop_agent();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
            ui.add_space(10.0);

            egui::ScrollArea::vertical().show(ui, |ui| {
                card(ui, "PREVIEW", |ui| preview(ui, &self.s));

                card(ui, "CURSORS", |ui| {
                    ui.add(egui::Slider::new(&mut self.s.pink_count, 1..=12).text("Opening apps"));
                    ui.add(egui::Slider::new(&mut self.s.yellow_count, 1..=12).text("Power actions"));
                    ui.add(egui::Slider::new(&mut self.s.green_count, 1..=12).text("Heard"));
                    ui.add(egui::Slider::new(&mut self.s.cursor_scale, 0.5..=2.0).text("Size"));
                    ui.add(egui::Slider::new(&mut self.s.speed, 0.25..=3.0).text("Speed"));
                });

                card(ui, "COLOR", |ui| {
                    ui.label("Opening apps");
                    swatches(ui, &mut self.s.pink_rgb);
                    ui.add_space(4.0);
                    ui.label("Power actions");
                    swatches(ui, &mut self.s.yellow_rgb);
                    ui.add_space(4.0);
                    ui.label("Heard");
                    swatches(ui, &mut self.s.green_rgb);
                });

                card(ui, "EFFECTS", |ui| {
                    row(ui, "Motion blur", |ui| switch(ui, &mut self.s.motion_blur));
                    ui.add_enabled(self.s.motion_blur,
                        egui::Slider::new(&mut self.s.blur_strength, 0.0..=1.0).text("Strength"));
                    row(ui, "Click ripple", |ui| switch(ui, &mut self.s.ripple));
                });

                card(ui, "LISTENING", |ui| {
                    row(ui, "Require \"Mama\" first", |ui| switch(ui, &mut self.s.wake_word));
                    ui.add_space(4.0);
                    segmented(ui, &mut self.s.model, ("tiny.en", "Fast"), ("base.en", "Accurate"));
                    ui.label(egui::RichText::new("English only. The model downloads once.").size(12.0).color(MUTED));
                });

                card(ui, "GENERAL", |ui| {
                    row(ui, "Start with Windows", |ui| switch(ui, &mut self.s.start_with_windows));
                });

                ui.vertical_centered(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Reset to defaults").color(MUTED))
                        .frame(false)).clicked() {
                        self.s = Settings::default();
                    }
                });
                ui.add_space(12.0);
            });
        });

        if self.s != self.saved {
            settings::save(&self.s);
            if self.s.start_with_windows != self.saved.start_with_windows {
                settings::set_autostart(self.s.start_with_windows);
            }
            self.saved = self.s.clone();
        }
    }
}
