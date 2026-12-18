use egui::{RichText, Sense, Ui};
use egui_extras::{Column, TableBuilder};
use gx_analysis::{Filter, SyscallStat, ThreadStat};

use crate::data::Loaded;
use crate::format::{format_count, format_ns};
use crate::help;
use crate::help::Tip;
use crate::nav::{Nav, Selection};
use crate::theme;
use crate::timeline::{self, TimelineState};
use crate::treemap::{self, Group, Leaf};

type Key = (u64, usize);

#[derive(Default)]
pub struct SyscallsState {
    pub filter: Filter,
    pub search: String,
    key: Option<Key>,
    pub all: Vec<SyscallStat>,
    pub threads: Vec<ThreadStat>,
    pub errnos: Vec<(String, u64)>,
    filtered_key: Option<(Key, Filter)>,
    filtered: Vec<SyscallStat>,
    pub timeline: TimelineState,
}

impl SyscallsState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn refresh(&mut self, loaded: &Loaded) {
        let key = (loaded.id, loaded.run);
        if self.key != Some(key) {
            let events = loaded.events();
            let table = &loaded.bundle.support;
            self.all = gx_analysis::syscall_stats(events, &Filter::default(), table);
            self.threads = gx_analysis::thread_stats(events);
            self.errnos = gx_analysis::errno_counts(events);
            self.filter = Filter::default();
            self.key = Some(key);
        }
        let fk = (key, self.filter.clone());
        if self.filtered_key.as_ref() != Some(&fk) {
            self.filtered = if self.filter.is_active() {
                gx_analysis::syscall_stats(loaded.events(), &self.filter, &loaded.bundle.support)
            } else {
                self.all.clone()
            };
            self.filtered_key = Some(fk);
        }
    }

    pub fn thread(&self, tid: u32) -> Option<&ThreadStat> {
        self.threads.iter().find(|t| t.tid == tid)
    }
}

pub fn show(ui: &mut Ui, loaded: &Loaded, state: &mut SyscallsState, nav: &mut Nav) {
    if let Some(tid) = nav.filter_thread.take() {
        state.filter.tid = Some(tid);
    }
    state.refresh(loaded);
    if loaded.events().is_empty() {
        let body = match loaded.run() {
            Some(r) if r.config.runtime == gx_model::Runtime::Runc => {
                "This run used plain runc, which has no syscall trace. Pick a runsc run at the top."
            }
            _ => "This run has no strace.log. Capture with runsc --strace to see the app's syscalls.",
        };
        super::empty_state(ui, "No syscall trace", body);
        return;
    }
    filter_bar(ui, state);
    ui.add_space(4.0);

    let h = ui.available_height();
    egui::Panel::bottom("sys-bottom")
        .resizable(true)
        .default_size((h * 0.48).max(160.0))
        .min_size(120.0)
        .show(ui, |ui| {
            ui.add_space(6.0);
            let w = ui.available_width();
            egui::Panel::right("sys-treemap")
                .resizable(true)
                .default_size(w * 0.36)
                .min_size(180.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        help::heading(ui, "Where the time went", help::syscalls::TREEMAP);
                        if !state.filtered.iter().any(|s| s.total_ns > 0) {
                            ui.weak(help::syscalls::UNTIMED);
                        }
                    });
                    let groups = groups(&state.filtered);
                    let sel = match &nav.selected {
                        Some(Selection::Syscall(s)) => Some(s.as_str()),
                        _ => None,
                    };
                    if let Some(k) = treemap::show(ui, &groups, sel) {
                        nav.selected = Some(Selection::Syscall(k));
                    }
                });
            ui.horizontal(|ui| {
                help::heading(ui, "Timeline", help::syscalls::TIMELINE);
                let z = state.timeline.zoom_factor();
                let zoomed = z > 1.001;
                let b = ui
                    .add_enabled(zoomed, egui::Button::new("Reset zoom").small())
                    .on_disabled_hover_text(help::syscalls::ZOOM_HINT);
                if b.clicked() {
                    state.timeline.reset_zoom();
                }
                ui.label(
                    RichText::new(if zoomed {
                        format!("{z:.1}x")
                    } else {
                        help::syscalls::ZOOM_HINT.to_string()
                    })
                    .color(theme::TEXT_FAINT),
                );
            });
            timeline::show(
                ui,
                loaded.id,
                loaded.run,
                loaded.events(),
                &state.filter,
                &loaded.bundle.support,
                &mut state.timeline,
                nav,
            );
        });

    table(ui, state, nav);
}

fn groups(stats: &[SyscallStat]) -> Vec<Group> {
    let timed = stats.iter().any(|s| s.total_ns > 0);
    gx_analysis::family_totals(stats)
        .into_iter()
        .map(|f| {
            let leaves = f
                .syscalls
                .iter()
                .filter_map(|(name, ns)| stats.iter().find(|s| &s.name == name).map(|s| (s, *ns)))
                .map(|(s, ns)| Leaf {
                    key: s.name.clone(),
                    label: s.name.clone(),
                    weight: if timed { ns as f64 } else { s.count as f64 },
                    detail: format!(
                        "{} calls, {} total, {} mean",
                        format_count(s.count),
                        format_ns(s.total_ns),
                        format_ns(s.mean_ns())
                    ),
                })
                .collect();
            Group {
                label: f.family.label().to_string(),
                color: theme::family_color(f.family),
                detail: format!("{} calls, {} total", format_count(f.count), format_ns(f.total_ns)),
                leaves,
            }
        })
        .collect()
}

fn filter_bar(ui: &mut Ui, state: &mut SyscallsState) {
    use help::syscalls as h;
    ui.horizontal(|ui| {
        let thread_label = |t: Option<u32>| match t {
            None => "All threads".to_string(),
            Some(tid) => match state.threads.iter().find(|x| x.tid == tid) {
                Some(x) => format!("{} {} ({})", x.tid, x.comm, format_count(x.count)),
                None => format!("thread {tid}"),
            },
        };
        let mut tid = state.filter.tid;
        egui::ComboBox::from_id_salt("thread-filter")
            .selected_text(thread_label(tid))
            .width(180.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut tid, None, "All threads");
                for t in &state.threads {
                    ui.selectable_value(&mut tid, Some(t.tid), thread_label(Some(t.tid)));
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .tip(h::THREAD_FILTER);
        state.filter.tid = tid;

        let mut errno = state.filter.errno.clone();
        egui::ComboBox::from_id_salt("errno-filter")
            .selected_text(errno.clone().unwrap_or_else(|| "Any result".into()))
            .width(150.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut errno, None, "Any result");
                for (name, n) in &state.errnos {
                    let resp = ui.selectable_value(
                        &mut errno,
                        Some(name.clone()),
                        format!("{name} ({})", format_count(*n)),
                    );
                    if let Some(t) = help::errno_text(name) {
                        resp.tip(t);
                    }
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .tip(h::ERRNO_FILTER);
        state.filter.errno = errno;

        help::clickable(ui.checkbox(&mut state.filter.problems_only, "Partial / unimplemented only"))
            .tip(h::PROBLEMS);

        ui.add_space(8.0);
        ui.add_sized(
            [180.0, ui.spacing().interact_size.y],
            egui::TextEdit::singleline(&mut state.search)
                .hint_text("filter by name")
                .vertical_align(egui::Align::Center),
        )
        .tip(h::SEARCH);
        if (state.filter.is_active() || !state.search.is_empty())
            && help::clickable(ui.button("Clear")).clicked()
        {
            state.filter = Filter::default();
            state.search.clear();
        }
    });
}

fn table(ui: &mut Ui, state: &SyscallsState, nav: &mut Nav) {
    use help::syscalls as h;
    let q = state.search.trim().to_ascii_lowercase();
    let rows: Vec<&SyscallStat> = state
        .filtered
        .iter()
        .filter(|s| q.is_empty() || s.name.contains(&q))
        .collect();
    let shown: u64 = rows.iter().map(|s| s.count).sum();
    ui.weak(format!(
        "{} syscalls, {} calls shown",
        format_count(rows.len() as u64),
        format_count(shown)
    ));
    let selected = match &nav.selected {
        Some(Selection::Syscall(s)) => Some(s.clone()),
        _ => None,
    };
    let mut clicked = None;
    let avail_h = ui.available_height();
    ui.style_mut().interaction.selectable_labels = false;
    TableBuilder::new(ui)
        .id_salt("syscalls-table")
        .striped(true)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .sense(Sense::click())
        .max_scroll_height(avail_h)
        .column(Column::initial(170.0).at_least(120.0).clip(true))
        .column(Column::exact(96.0))
        .column(Column::exact(124.0))
        .column(Column::exact(62.0))
        .column(Column::exact(64.0))
        .column(Column::initial(110.0).at_least(80.0).clip(true))
        .column(Column::exact(84.0))
        .column(Column::exact(76.0))
        .column(Column::exact(76.0))
        .column(Column::remainder().at_least(60.0))
        .header(22.0, |mut hd| {
            hd.col(|ui| super::col_header(ui, "Syscall", h::NAME));
            hd.col(|ui| super::col_header(ui, "Support", h::SUPPORT));
            hd.col(|ui| super::col_header(ui, "Family", h::FAMILY));
            hd.col(|ui| super::col_header_right(ui, "Calls", h::CALLS));
            hd.col(|ui| super::col_header_right(ui, "Errors", h::ERRORS));
            hd.col(|ui| super::col_header(ui, "Error codes", h::CODES));
            hd.col(|ui| super::col_header_right(ui, "Total", h::TOTAL));
            hd.col(|ui| super::col_header_right(ui, "Mean", h::MEAN));
            hd.col(|ui| super::col_header_right(ui, "Max", h::MAX));
            hd.col(|ui| super::col_header_right(ui, "Threads", h::THREADS));
        })
        .body(|body| {
            body.rows(22.0, rows.len(), |mut row| {
                let s = rows[row.index()];
                row.set_selected(selected.as_deref() == Some(s.name.as_str()));
                let color = theme::support_color(s.support);
                row.col(|ui| {
                    ui.label(RichText::new(&s.name).color(color).monospace());
                });
                row.col(|ui| {
                    let resp = ui.label(RichText::new(s.support.label()).color(color));
                    resp.tip(help::support::text(s.support));
                });
                row.col(|ui| {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                    ui.painter()
                        .circle_filled(r.center(), 4.0, theme::family_color(s.family));
                    ui.label(RichText::new(s.family.label()).color(theme::TEXT_DIM));
                });
                row.col(|ui| super::right(ui, format_count(s.count)));
                row.col(|ui| {
                    let t = RichText::new(format_count(s.errors));
                    super::right(
                        ui,
                        if s.errors > 0 {
                            t.color(theme::WARN)
                        } else {
                            t.color(theme::TEXT_FAINT)
                        },
                    );
                });
                row.col(|ui| {
                    let codes: Vec<&str> = s.errnos.iter().map(|(n, _)| n.as_str()).collect();
                    ui.label(RichText::new(codes.join(", ")).color(theme::TEXT_DIM));
                });
                row.col(|ui| super::right(ui, format_ns(s.total_ns)));
                row.col(|ui| super::right(ui, format_ns(s.mean_ns())));
                row.col(|ui| super::right(ui, format_ns(s.max_ns)));
                row.col(|ui| super::right(ui, format_count(s.threads)));
                let resp = row.response().on_hover_cursor(egui::CursorIcon::PointingHand);
                let resp = if s.errnos.is_empty() {
                    resp
                } else {
                    resp.on_hover_ui(|ui| {
                        for (n, c) in &s.errnos {
                            ui.label(format!("{n}: {}", format_count(*c)));
                        }
                    })
                };
                if resp.clicked() {
                    clicked = Some(s.name.clone());
                }
            });
        });
    if let Some(name) = clicked {
        nav.selected = Some(Selection::Syscall(name));
    }
}
