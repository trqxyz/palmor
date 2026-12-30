//! `compare-egui counter|todo|table|anim`

use eframe::egui::{self, Color32, RichText, Sense, Vec2};
use egui_extras::{Column, TableBuilder};

const GREEN: Color32 = Color32::from_rgb(0, 0xc8, 0x53);

/// The green button over the whole width
fn top_button(ui: &mut egui::Ui, text: &str) -> bool {
    let button = egui::Button::new(RichText::new(text).size(18.0).color(Color32::WHITE))
        .fill(GREEN)
        .corner_radius(0.0);
    ui.add_sized([ui.available_width(), 60.0], button).clicked()
}

#[derive(Default)]
struct Counter(u32);

impl eframe::App for Counter {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        panel(ctx, |ui| {
            if top_button(ui, "+1") {
                self.0 += 1;
            }
            ui.add_space(200.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(self.0.to_string()).size(48.0)));
        });
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Filter {
    All,
    Active,
    Completed,
}

struct Todos {
    items: Vec<(String, bool)>,
    new: String,
    filter: Filter,
}

impl eframe::App for Todos {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        panel(ctx, |ui| {
            if top_button(ui, "Toggle all") {
                let done = self.items.iter().any(|t| !t.1);
                self.items.iter_mut().for_each(|t| t.1 = done);
            }
            let edit = egui::TextEdit::singleline(&mut self.new)
                .hint_text("What needs to be done?")
                .margin(Vec2::new(16.0, 10.0))
                .desired_width(f32::INFINITY);
            let entered = ui.add(edit).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if entered && !self.new.trim().is_empty() {
                self.items.push((std::mem::take(&mut self.new).trim().into(), false));
            }
            let mut remove = None;
            egui::ScrollArea::vertical().max_height(ui.available_height() - 40.0).show(ui, |ui| {
                for (i, (title, done)) in self.items.iter_mut().enumerate() {
                    if self.filter != Filter::All && *done != (self.filter == Filter::Completed) {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        ui.checkbox(done, "");
                        let text = RichText::new(title.as_str()).size(16.0);
                        ui.label(if *done { text.strikethrough().weak() } else { text });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(16.0);
                            if ui.button("\u{d7}").clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                    ui.separator();
                }
            });
            if let Some(i) = remove {
                self.items.remove(i);
            }
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                ui.label(format!("{} items left", self.items.iter().filter(|t| !t.1).count()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Clear completed").clicked() {
                        self.items.retain(|t| !t.1);
                    }
                    ui.selectable_value(&mut self.filter, Filter::Completed, "Completed");
                    ui.selectable_value(&mut self.filter, Filter::Active, "Active");
                    ui.selectable_value(&mut self.filter, Filter::All, "All");
                });
            });
        });
    }
}

struct Row {
    cells: [String; 4],
    changed: bool,
}

struct Table {
    rows: Vec<Row>,
    n: usize,
}

impl eframe::App for Table {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        panel(ctx, |ui| {
            if top_button(ui, "Update every 10th row") {
                self.n += 1;
                for i in (self.n % 10..self.rows.len()).step_by(10) {
                    self.rows[i].cells[2] = (((i * 37 + self.n) % 1000) as f64 / 10.0).to_string();
                    self.rows[i].changed ^= true;
                }
            }
            TableBuilder::new(ui).columns(Column::remainder(), 4).body(|body| {
                body.rows(28.0, self.rows.len(), |mut table_row| {
                    let row = &self.rows[table_row.index()];
                    table_row.set_selected(row.changed);
                    for cell in &row.cells {
                        table_row.col(|ui| {
                            ui.label(cell);
                        });
                    }
                });
            });
        });
    }
}

struct Anim;

impl eframe::App for Anim {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        panel(ctx, |ui| {
            let time = ui.input(|i| i.time);
            let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::hover());
            for i in 0..500 {
                // 2 s there, 2 s back, with `ease-in-out`
                let phase = (time + i as f64 * 0.037).rem_euclid(4.0) / 2.0;
                let t = if phase > 1.0 { 2.0 - phase } else { phase } as f32;
                let t = t * t * (3.0 - 2.0 * t);
                let corner = Vec2::new((i % 25) as f32 * 30.0, (i / 25) as f32 * 28.0);
                let center = response.rect.min + corner + Vec2::new(8.0 + 60.0 * t, 8.0 + 40.0 * t);
                painter.circle_filled(center, 8.0, GREEN.gamma_multiply(1.0 - 0.6 * t));
            }
            ctx.request_repaint();
        });
    }
}

fn panel(ctx: &egui::Context, add: impl FnOnce(&mut egui::Ui)) {
    let frame = egui::Frame::NONE.fill(Color32::WHITE);
    egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        add(ui);
    });
}

fn main() -> eframe::Result {
    let name = std::env::args().nth(1).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([800.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native("compare-egui", options, Box::new(move |cc| {
        cc.egui_ctx.set_theme(egui::Theme::Light);
        cc.egui_ctx.style_mut_of(egui::Theme::Light, |style| {
            style.visuals.selection.bg_fill = Color32::from_rgb(0xc8, 0xe6, 0xc9);
        });
        Ok(match name.as_str() {
            "todo" => Box::new(Todos {
                items: (0..12).map(|i| (format!("Task {i}"), false)).collect(),
                new: String::new(),
                filter: Filter::All,
            }),
            "table" => Box::new(Table {
                rows: (0..10_000usize)
                    .map(|i| Row {
                        cells: [
                            i.to_string(),
                            format!("Item {i}"),
                            ((i * 37 % 1000) as f64 / 10.0).to_string(),
                            if i % 3 == 0 { "waiting" } else { "ready" }.into(),
                        ],
                        changed: false,
                    })
                    .collect(),
                n: 0,
            }),
            "anim" => Box::new(Anim),
            _ => Box::new(Counter::default()),
        })
    }))
}
