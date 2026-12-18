use std::path::PathBuf;

use egui::{RichText, Ui};

use crate::data::Loaded;
use crate::help;
use crate::help::Tip;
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
            .tip(help::topbar::OPEN);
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
            .tip(help::topbar::DEMO)
            .clicked()
        {
            action = Some(Action::Demo);
        }
        if let Some(status) = running {
            ui.spinner();
            ui.label(status);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.toggle_value(&mut bar.show_help, "? Help");
        });
    });
    if let Some(l) = loaded {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Configuration").color(theme::TEXT_DIM))
                .tip(help::topbar::RUN);
            ui.add_space(4.0);
            let mut order: Vec<usize> = (0..l.bundle.runs.len()).collect();
            order.sort_by_key(|&i| l.bundle.runs[i].config.skipped.is_some());
            for i in order {
                let r = &l.bundle.runs[i];
                let label = if r.config.label.is_empty() {
                    r.id.as_str()
                } else {
                    r.config.label.as_str()
                };
                let skipped = r.config.skipped.is_some();
                let text = if skipped {
                    RichText::new(format!("{label} (skipped)")).color(theme::TEXT_FAINT)
                } else {
                    RichText::new(label)
                };
                let resp =
                    help::clickable(ui.add(egui::Button::new(text).selected(i == l.run))).tip(&run_tip(r));
                if resp.clicked() && i != l.run {
                    action = Some(Action::SelectRun(i));
                }
            }
        });
    }
    action
}

pub fn run_tip(r: &gx_model::Run) -> String {
    let mut out = r.config.description.clone();
    if let Some(why) = &r.config.skipped {
        out.push_str(&format!("\n\nNot run: {why}"));
        return out;
    }
    let mut has = Vec::new();
    if r.strace.as_ref().is_some_and(|t| !t.events.is_empty()) {
        has.push("syscall trace");
    }
    if r.pprof.is_some() {
        has.push("CPU profile");
    }
    if r.metrics.is_some() || r.metrics_series.is_some() {
        has.push("metrics");
    }
    if !r.bench.is_empty() {
        has.push("benchmarks");
    }
    if r.probe.is_some() {
        has.push("compatibility probe");
    }
    if !has.is_empty() {
        out.push_str(&format!("\n\nData: {}.", has.join(", ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_tips_say_what_data_each_run_has() {
        let b = crate::demo::bundle().unwrap();
        let tip = |id: &str| run_tip(b.runs.iter().find(|r| r.id == id).unwrap());
        assert!(tip("runsc-default").contains("Data: syscall trace, CPU profile, metrics, benchmarks"));
        assert!(tip("runc").contains("Data: benchmarks, compatibility probe."));
        assert!(tip("runsc-kvm").contains("Not run: No /dev/kvm"));
    }
}
