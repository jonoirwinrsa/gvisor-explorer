use egui::{CornerRadius, Frame, Margin, RichText, Ui};
use gx_model::Runtime;

use crate::data::Loaded;
use crate::format::format_count;
use crate::help;
use crate::theme;

pub fn show(ui: &mut Ui, loaded: &Loaded) {
    use help::summary as s;
    let b = &loaded.bundle;
    let events = loaded.events();
    let mut items: Vec<(&str, String, &str)> = Vec::new();
    if let Some(run) = loaded.run() {
        let runtime = match run.config.runtime {
            Runtime::Runc => "runc",
            Runtime::Runsc => "runsc",
        };
        items.push(("Runtime", runtime.to_string(), s::RUNTIME));
        if run.config.runtime == Runtime::Runsc {
            let flag = |k: &str, d: &str| run.config.flags.get(k).cloned().unwrap_or_else(|| d.to_string());
            items.push(("Platform", flag("platform", "systrap"), s::PLATFORM));
            items.push(("Network", flag("network", "sandbox"), s::NETWORK));
        }
    }
    if !b.manifest.runsc_version.is_empty() {
        items.push(("runsc", b.manifest.runsc_version.clone(), s::RUNSC));
    }
    if !b.manifest.host.kernel.is_empty() {
        items.push((
            "Host kernel",
            format!("{} {}", b.manifest.host.kernel, b.manifest.host.arch),
            s::KERNEL,
        ));
    }
    if !events.is_empty() {
        let mut names = std::collections::HashSet::new();
        let mut tids = std::collections::HashSet::new();
        let mut errors = 0u64;
        for e in events {
            names.insert(e.name.as_str());
            tids.insert(e.tid);
            errors += e.errno.is_some() as u64;
        }
        let problems = names
            .iter()
            .filter(|n| gx_analysis::is_problem(b.support.support_of(n)))
            .count() as u64;
        items.push(("Syscalls made", format_count(events.len() as u64), s::EVENTS));
        items.push(("Distinct", format_count(names.len() as u64), s::DISTINCT));
        items.push(("Errors", format_count(errors), s::ERRORS));
        items.push(("Threads", format_count(tids.len() as u64), s::THREADS));
        items.push((
            "Partial / unimpl.",
            format!(
                "{} of {}",
                format_count(problems),
                format_count(names.len() as u64)
            ),
            s::PROBLEMS,
        ));
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
        if b.manifest.synthetic {
            let card = Frame::new()
                .fill(theme::ERROR_BG)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("SYNTHETIC SAMPLE")
                            .strong()
                            .color(theme::BRIGHT_YELLOW),
                    );
                });
            help::explain(card.response, s::SYNTHETIC);
        }
        for (k, v, text) in items {
            let card = Frame::new()
                .fill(theme::CARD)
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        let key = ui.add(
                            egui::Label::new(RichText::new(k).size(11.0).color(theme::TEXT_DIM))
                                .selectable(false),
                        );
                        help::dotted_underline(ui, key.rect, false);
                        ui.label(RichText::new(v).size(14.0).strong());
                    });
                });
            help::explain(card.response, text);
        }
    });
}
