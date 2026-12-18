use std::path::PathBuf;

use egui::{RichText, Ui};

use crate::data::Loaded;
use crate::help;
use crate::theme;

#[derive(Default)]
pub struct TopBar {
    pub show_help: bool,
}

pub enum Action {
    Open(PathBuf),
    Demo,
    SelectRun(usize),
}

pub fn show(ui: &mut Ui, bar: &mut TopBar, loaded: Option<&Loaded>, running: Option<&str>) -> Option<Action> {
    let mut action = None;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("gVisor Explorer")
                .strong()
                .size(16.0)
                .color(theme::ACCENT),
        );
        ui.add_space(12.0);
        let busy = running.is_some();
        let open = ui
            .add_enabled(!busy, egui::Button::new("Open bundle…"))
            .on_hover_text(help::topbar::OPEN);
        if open.clicked() {
            if let Some(p) = rfd::FileDialog::new()
                .set_title("Open capture bundle")
                .pick_folder()
            {
                action = Some(Action::Open(p));
            }
        }
        if ui
            .add_enabled(!busy, egui::Button::new("Demo"))
            .on_hover_text(help::topbar::DEMO)
            .clicked()
        {
            action = Some(Action::Demo);
        }
        if let Some(l) = loaded {
            ui.add_space(12.0);
            let run_label = |i: usize| {
                l.bundle
                    .runs
                    .get(i)
                    .map(|r| {
                        if r.config.label.is_empty() {
                            r.id.clone()
                        } else {
                            r.config.label.clone()
                        }
                    })
                    .unwrap_or_default()
            };
            let mut sel = l.run;
            egui::ComboBox::from_id_salt("run")
                .selected_text(run_label(sel))
                .width(220.0)
                .show_ui(ui, |ui| {
                    for i in 0..l.bundle.runs.len() {
                        ui.selectable_value(&mut sel, i, run_label(i));
                    }
                })
                .response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(help::topbar::RUN);
            if sel != l.run {
                action = Some(Action::SelectRun(sel));
            }
        }
        if let Some(status) = running {
            ui.spinner();
            ui.label(status);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.toggle_value(&mut bar.show_help, "? Help");
        });
    });
    action
}
