use egui::{RichText, Sense, Ui};
use egui_extras::{Column, TableBuilder};
use gx_analysis::blocked::BlockedItem;

use crate::data::Loaded;
use crate::help;
use crate::nav::{Nav, Selection};
use crate::theme;

#[derive(Default)]
pub struct BlockedState {
    key: Option<(u64, usize)>,
    pub items: Vec<BlockedItem>,
    only_gvisor: bool,
}

impl BlockedState {
    pub fn refresh(&mut self, loaded: &Loaded) {
        let key = (loaded.id, loaded.run);
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        let run = loaded.run();
        let extras = loaded.extras();
        let baseline = loaded
            .baseline_extras()
            .map(|b| b.probe.as_slice())
            .unwrap_or(&[]);
        self.items = gx_analysis::blocked::blocked_items(
            loaded.events(),
            run.map(|r| r.unsupported.as_slice()).unwrap_or(&[]),
            &loaded.bundle.support,
            extras.map(|e| e.probe.as_slice()).unwrap_or(&[]),
            baseline,
        );
    }

    pub fn item(&self, name: &str) -> Option<&BlockedItem> {
        self.items.iter().find(|i| i.name == name)
    }
}

pub fn display_name(loaded: &Loaded, name: &str) -> String {
    match loaded.bundle.support.get(name) {
        Some(e) if e.name != name => format!("{name} ({})", e.name),
        _ => name.to_string(),
    }
}

pub fn real_name<'a>(loaded: &'a Loaded, name: &'a str) -> &'a str {
    loaded
        .bundle
        .support
        .get(name)
        .map(|e| e.name.as_str())
        .unwrap_or(name)
}

pub fn runc_text(item: &BlockedItem) -> (&'static str, egui::Color32) {
    match item.differs_from_baseline() {
        Some(true) => ("works", theme::OK),
        Some(false) => ("fails too", theme::TEXT_DIM),
        None => ("", theme::TEXT_FAINT),
    }
}

pub fn show(ui: &mut Ui, loaded: &Loaded, state: &mut BlockedState, nav: &mut Nav) {
    use help::blocked as h;
    state.refresh(loaded);
    if state.items.is_empty() {
        super::empty_state(
            ui,
            "Nothing blocked in this run",
            "No unsupported syscalls, telling errors or failed probes. Pick a runsc run at the top.",
        );
        return;
    }
    ui.horizontal(|ui| {
        help::clickable(ui.checkbox(&mut state.only_gvisor, "Only what runc allows"))
            .on_hover_text(h::ONLY_GVISOR);
        let n = state.items.len();
        ui.weak(format!("{n} items"));
    });
    let rows: Vec<&BlockedItem> = state
        .items
        .iter()
        .filter(|i| !state.only_gvisor || i.differs_from_baseline() != Some(false))
        .collect();
    let selected = match &nav.selected {
        Some(Selection::Blocked(n)) => Some(n.clone()),
        _ => None,
    };
    let mut clicked = None;
    ui.style_mut().interaction.selectable_labels = false;
    let avail = ui.available_height();
    TableBuilder::new(ui)
        .id_salt("blocked-table")
        .striped(true)
        .sense(Sense::click())
        .max_scroll_height(avail)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::initial(200.0).at_least(140.0).clip(true))
        .column(Column::exact(80.0))
        .column(Column::exact(100.0))
        .column(Column::exact(180.0))
        .column(Column::exact(150.0))
        .column(Column::exact(70.0))
        .column(Column::exact(80.0))
        .column(Column::remainder().at_least(120.0).clip(true))
        .header(22.0, |mut hd| {
            hd.col(|ui| super::col_header(ui, "Name", h::NAME));
            hd.col(|ui| super::col_header(ui, "Kind", h::CATEGORY));
            hd.col(|ui| super::col_header(ui, "Support", h::SUPPORT));
            hd.col(|ui| super::col_header(ui, "Seen in", h::SOURCES));
            hd.col(|ui| super::col_header(ui, "Error", h::ERRNO));
            hd.col(|ui| super::col_header_right(ui, "Calls", h::CALLS));
            hd.col(|ui| super::col_header(ui, "runc", h::RUNC));
            hd.col(|ui| super::col_header(ui, "Why", "gVisor's reason, where known."));
        })
        .body(|body| {
            body.rows(22.0, rows.len(), |mut row| {
                let it = rows[row.index()];
                row.set_selected(selected.as_deref() == Some(it.name.as_str()));
                let color = theme::support_color(it.support);
                row.col(|ui| {
                    ui.label(
                        RichText::new(&it.name)
                            .monospace()
                            .color(if it.category == "syscall" {
                                color
                            } else {
                                theme::TEXT
                            }),
                    );
                });
                row.col(|ui| {
                    ui.label(RichText::new(&it.category).color(theme::TEXT_DIM));
                });
                row.col(|ui| {
                    if it.category == "syscall" {
                        ui.label(RichText::new(it.support.label()).color(color));
                    }
                });
                row.col(|ui| {
                    let s: Vec<&str> = it.sources.iter().map(|s| s.label()).collect();
                    ui.label(s.join(", "));
                });
                row.col(|ui| {
                    ui.label(RichText::new(it.errnos.join(", ")).color(theme::WARN));
                });
                row.col(|ui| {
                    if it.count > 0 {
                        super::right(ui, crate::format::format_count(it.count));
                    }
                });
                row.col(|ui| {
                    let (t, c) = runc_text(it);
                    ui.label(RichText::new(t).color(c));
                });
                row.col(|ui| {
                    let reason = help::known_blocked(real_name(loaded, &it.name))
                        .map(|k| k.reason)
                        .unwrap_or("");
                    ui.label(RichText::new(reason).color(theme::TEXT_DIM));
                });
                if help::clickable(row.response()).clicked() {
                    clicked = Some(it.name.clone());
                }
            });
        });
    if let Some(n) = clicked {
        nav.selected = Some(Selection::Blocked(n));
    }
}
