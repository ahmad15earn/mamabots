// The dashboard window (Rust + egui). Runs as its own process: mamabots.exe --dashboard
use crate::settings::{self, Settings};
use eframe::egui;

const ACCENT: egui::Color32 = egui::Color32::from_rgb(255, 111, 181);
const MUTED: egui::Color32 = egui::Color32::from_rgb(150, 150, 160);

pub fn run() {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([440.0, 660.0])
            .with_min_inner_size([400.0, 520.0])
            .with_title("MamaBots"),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "MamaBots",
        opts,
        Box::new(|cc| {
            let mut v = egui::Visuals::dark();
            v.window_rounding = egui::Rounding::same(12.0);
            v.widgets.inactive.rounding = egui::Rounding::same(8.0);
            v.widgets.hovered.rounding = egui::Rounding::same(8.0);
            v.widgets.active.rounding = egui::Rounding::same(8.0);
            v.selection.bg_fill = ACCENT.linear_multiply(0.45);
            cc.egui_ctx.set_visuals(v);
            cc.egui_ctx.style_mut(|s| s.spacing.item_spacing = egui::vec2(10.0, 10.0));
            let s = settings::load();
            Box::new(App { saved: s.clone(), s })
        }),
    );
}

struct App {
    s: Settings,
    saved: Settings,
}

/// One titled group of controls, with a soft card background.
fn card(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    ui.label(egui::RichText::new(title).strong().size(13.0).color(ACCENT));
    egui::Frame::group(ui.style())
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
    ui.add_space(6.0);
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("MamaBots").size(24.0).strong());
            ui.label(
                egui::RichText::new("Always listening. Say \"open Chrome\" or \"close this\".")
                    .color(MUTED),
            );
            ui.add_space(8.0);

            egui::ScrollArea::vertical().show(ui, |ui| {
                card(ui, "Cursors", |ui| {
                    ui.add(egui::Slider::new(&mut self.s.pink_count, 1..=12).text("Pink, opens apps"));
                    ui.add(egui::Slider::new(&mut self.s.yellow_count, 1..=12).text("Yellow, power actions"));
                    ui.add(egui::Slider::new(&mut self.s.green_count, 1..=12).text("Green, heard"));
                    ui.add(egui::Slider::new(&mut self.s.cursor_scale, 0.5..=2.0).text("Size"));
                    ui.add(egui::Slider::new(&mut self.s.speed, 0.25..=3.0).text("Speed"));
                });

                card(ui, "Colors", |ui| {
                    ui.horizontal(|ui| {
                        ui.color_edit_button_srgb(&mut self.s.pink_rgb);
                        ui.label("Pink");
                        ui.add_space(12.0);
                        ui.color_edit_button_srgb(&mut self.s.yellow_rgb);
                        ui.label("Yellow");
                        ui.add_space(12.0);
                        ui.color_edit_button_srgb(&mut self.s.green_rgb);
                        ui.label("Green");
                    });
                });

                card(ui, "Effects", |ui| {
                    ui.checkbox(&mut self.s.motion_blur, "Motion blur");
                    ui.add_enabled(
                        self.s.motion_blur,
                        egui::Slider::new(&mut self.s.blur_strength, 0.0..=1.0).text("Blur strength"),
                    );
                    ui.checkbox(&mut self.s.ripple, "Click ripple");
                });

                card(ui, "Listening", |ui| {
                    ui.checkbox(&mut self.s.wake_word, "Require \"Mama\" before each command");
                    egui::ComboBox::from_label("Speech model")
                        .selected_text(self.s.model.clone())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.s.model, "tiny.en".to_string(), "tiny.en, fastest");
                            ui.selectable_value(&mut self.s.model, "base.en".to_string(), "base.en, more accurate");
                        });
                    ui.label(egui::RichText::new("English only. The model downloads once.").small().color(MUTED));
                });

                card(ui, "General", |ui| {
                    ui.checkbox(&mut self.s.start_with_windows, "Start with Windows");
                });

                ui.add_space(4.0);
                if ui.add(egui::Button::new("Reset to defaults")).clicked() {
                    self.s = Settings::default();
                }
                ui.add_space(8.0);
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
