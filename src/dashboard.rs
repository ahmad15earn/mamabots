// The dashboard window (Rust + egui). Runs as its own process: mamabots.exe --dashboard
use crate::settings::{self, Settings};
use eframe::egui;

pub fn run() {
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([520.0, 780.0])
            .with_title("MamaBots"),
        ..Default::default()
    };
    let _ = eframe::run_native(
        "MamaBots",
        opts,
        Box::new(|_cc| {
            let s = settings::load();
            Box::new(App { saved: s.clone(), s })
        }),
    );
}

struct App {
    s: Settings,
    saved: Settings,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("MamaBots");
                ui.label("Changes save and apply within a second.");
                ui.separator();

                ui.label("Cursors");
                ui.add(egui::Slider::new(&mut self.s.pink_count, 1..=12).text("Pink (open apps)"));
                ui.add(egui::Slider::new(&mut self.s.yellow_count, 1..=12).text("Yellow (power)"));
                ui.add(egui::Slider::new(&mut self.s.green_count, 1..=12).text("Green (heard)"));
                ui.add(egui::Slider::new(&mut self.s.cursor_scale, 0.5..=2.0).text("Size"));
                ui.add(egui::Slider::new(&mut self.s.speed, 0.25..=3.0).text("Speed"));
                ui.separator();

                ui.label("Colors");
                ui.horizontal(|ui| {
                    ui.label("Pink");
                    ui.color_edit_button_srgb(&mut self.s.pink_rgb);
                    ui.label("Yellow");
                    ui.color_edit_button_srgb(&mut self.s.yellow_rgb);
                    ui.label("Green");
                    ui.color_edit_button_srgb(&mut self.s.green_rgb);
                });
                ui.separator();

                ui.label("Effects");
                ui.checkbox(&mut self.s.motion_blur, "Motion blur");
                ui.add(egui::Slider::new(&mut self.s.blur_strength, 0.0..=1.0).text("Blur strength"));
                ui.checkbox(&mut self.s.ripple, "Click ripple");
                ui.separator();

                ui.label("Listening");
                ui.checkbox(&mut self.s.wake_word, "Require \"Mama\" before commands (off = always listening)");
                egui::ComboBox::from_label("Language")
                    .selected_text(self.s.language.clone())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.s.language, "auto".to_string(), "Auto");
                        ui.selectable_value(&mut self.s.language, "en".to_string(), "English");
                        ui.selectable_value(&mut self.s.language, "bn".to_string(), "Bangla");
                    });
                egui::ComboBox::from_label("Speech model (bigger = more accurate, slower)")
                    .selected_text(self.s.model.clone())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.s.model, "tiny".to_string(), "tiny");
                        ui.selectable_value(&mut self.s.model, "base".to_string(), "base");
                        ui.selectable_value(&mut self.s.model, "small".to_string(), "small");
                    });
                ui.checkbox(&mut self.s.start_with_windows, "Start with Windows");
                ui.separator();

                if ui.button("Reset to defaults").clicked() {
                    self.s = Settings::default();
                }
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
