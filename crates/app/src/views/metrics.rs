use egui::{RichText, Sense, Ui};
use egui_extras::{Column, TableBuilder};
use gx_bench::Metric;

use crate::data::Loaded;
use crate::help;
use crate::help::Tip;
use crate::nav::{Nav, Selection};
use crate::theme;

#[derive(Default)]
pub struct MetricsState {
    pub query: String,
    pub explained_only: bool,
}

pub fn format_value(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        crate::format::format_count(v.abs() as u64).to_string() + if v < 0.0 { " (neg)" } else { "" }
    } else {
        format!("{v:.3}")
    }
}

fn metrics_for(loaded: &Loaded) -> (usize, &[Metric]) {
    if let Some(x) = loaded.extras().filter(|x| !x.metrics.is_empty()) {
        return (loaded.run, &x.metrics);
    }
    for (i, x) in loaded.extras.iter().enumerate() {
        if !x.metrics.is_empty() {
            return (i, &x.metrics);
        }
    }
    (loaded.run, &[])
}

pub fn show(ui: &mut Ui, loaded: &Loaded, state: &mut MetricsState, nav: &mut Nav) {
    use help::metrics as h;
    let (run, metrics) = metrics_for(loaded);
    if metrics.is_empty() {
        super::empty_state(ui, "No metrics", "This bundle has no metrics.txt for any run.");
        return;
    }
    if run != loaded.run {
        ui.label(
            RichText::new(format!(
                "Showing metrics from {} (the selected run has none).",
                loaded.run_label(run)
            ))
            .color(theme::TEXT_FAINT),
        );
    }
    ui.horizontal(|ui| {
        ui.add_sized(
            [260.0, ui.spacing().interact_size.y],
            egui::TextEdit::singleline(&mut state.query)
                .hint_text("search names and labels")
                .vertical_align(egui::Align::Center),
        );
        help::clickable(ui.checkbox(&mut state.explained_only, "Only explained metrics"));
    });
    let q = state.query.trim().to_ascii_lowercase();
    let rows: Vec<&Metric> = metrics
        .iter()
        .filter(|m| !state.explained_only || gx_bench::help::metric_help(&m.name).is_some())
        .filter(|m| {
            q.is_empty()
                || m.name.to_ascii_lowercase().contains(&q)
                || m.samples.iter().any(|s| {
                    s.labels
                        .iter()
                        .any(|(k, v)| k.contains(&q) || v.to_ascii_lowercase().contains(&q))
                })
        })
        .collect();
    ui.weak(format!("{} of {} metrics", rows.len(), metrics.len()));
    let selected = match &nav.selected {
        Some(Selection::Metric(n)) => Some(n.clone()),
        _ => None,
    };
    let mut clicked = None;
    ui.style_mut().interaction.selectable_labels = false;
    let avail = ui.available_height();
    TableBuilder::new(ui)
        .id_salt("metrics-table")
        .striped(true)
        .sense(Sense::click())
        .max_scroll_height(avail)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::initial(380.0).at_least(200.0).clip(true))
        .column(Column::exact(90.0))
        .column(Column::exact(70.0))
        .column(Column::exact(130.0))
        .column(Column::remainder().at_least(100.0).clip(true))
        .header(22.0, |mut hd| {
            hd.col(|ui| super::col_header(ui, "Metric", h::NAME));
            hd.col(|ui| super::col_header(ui, "Kind", h::KIND));
            hd.col(|ui| super::col_header_right(ui, "Series", h::SERIES));
            hd.col(|ui| super::col_header_right(ui, "Value", h::VALUE));
            hd.col(|ui| {
                ui.strong("Description");
            });
        })
        .body(|body| {
            body.rows(22.0, rows.len(), |mut row| {
                let m = rows[row.index()];
                row.set_selected(selected.as_deref() == Some(m.name.as_str()));
                let explained = gx_bench::help::metric_help(&m.name);
                row.col(|ui| {
                    let t = RichText::new(&m.name).monospace();
                    ui.label(if explained.is_some() {
                        t.color(theme::ACCENT)
                    } else {
                        t
                    });
                });
                row.col(|ui| {
                    ui.label(RichText::new(&m.kind).color(theme::TEXT_DIM));
                });
                row.col(|ui| super::right(ui, m.latest().len().to_string()));
                row.col(|ui| super::right(ui, format_value(m.total())));
                row.col(|ui| {
                    let d = explained.unwrap_or(m.help.as_str());
                    ui.label(RichText::new(d).color(theme::TEXT_DIM));
                });
                let resp = help::clickable(row.response());
                let resp = match explained {
                    Some(t) => resp.tip(t),
                    None => resp,
                };
                if resp.clicked() {
                    clicked = Some(m.name.clone());
                }
            });
        });
    if let Some(n) = clicked {
        nav.selected = Some(Selection::Metric(n));
    }
}

pub fn details(ui: &mut Ui, loaded: &Loaded, name: &str) {
    let (_, metrics) = metrics_for(loaded);
    let Some(m) = metrics.iter().find(|m| m.name == name) else {
        ui.weak("Metric not in this run.");
        return;
    };
    ui.label(RichText::new(&m.name).size(16.0).strong().monospace());
    ui.label(RichText::new(&m.kind).color(theme::TEXT_DIM));
    if let Some(t) = gx_bench::help::metric_help(&m.name) {
        ui.add(egui::Label::new(t).wrap());
    }
    if !m.help.is_empty() {
        ui.label(RichText::new(format!("gVisor: {}", m.help)).color(theme::TEXT_DIM));
    }
    ui.separator();
    let series = m.series();
    if series.len() >= 2 {
        let span = series.last().map(|p| p.0).unwrap_or(0.0);
        help::heading(
            ui,
            &format!("Over the run ({span:.0} s, {} snapshots)", series.len()),
            help::metrics::GRAPH,
        );
        if m.kind == "counter" {
            ui.label(RichText::new("Per second").color(theme::TEXT_DIM));
            crate::chart::line(ui, &gx_bench::rate(&series), 120.0, theme::BRIGHT_CYAN);
            ui.add_space(6.0);
            ui.label(RichText::new("Running total").color(theme::TEXT_DIM));
        }
        crate::chart::line(ui, &series, 120.0, theme::ACCENT);
    } else {
        ui.label(RichText::new(help::metrics::NO_GRAPH).color(theme::TEXT_FAINT));
    }
    ui.separator();
    for s in m.latest().into_iter().take(300) {
        let labels: Vec<String> = s.labels.iter().map(|(k, v)| format!("{k}={v}")).collect();
        ui.label(RichText::new(format_value(s.value)).strong());
        ui.add(egui::Label::new(RichText::new(labels.join("\n")).size(11.0).color(theme::TEXT_DIM)).wrap());
        ui.add_space(4.0);
    }
}
