use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, RichText, Sense, Ui};
use egui_extras::{Column, TableBuilder};
use gx_bench::Workload;
use gx_model::{RunConfig, Runtime};

use crate::data::Loaded;
use crate::help;
use crate::help::Tip;
use crate::nav::{Nav, Selection};
use crate::theme;

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub workload: Workload,
    pub name: String,
    pub unit: String,
    pub higher_is_better: bool,
    pub values: Vec<Option<f64>>,
}

impl Row {
    pub fn overhead(&self, baseline: Option<usize>, run: usize) -> Option<f64> {
        let b = self.values.get(baseline?).copied().flatten()?;
        let v = self.values.get(run).copied().flatten()?;
        gx_bench::overhead_pct(b, v, self.higher_is_better)
    }
}

pub fn rows(loaded: &Loaded) -> Vec<Row> {
    let n = loaded.extras.len();
    let mut out: Vec<Row> = Vec::new();
    for (i, x) in loaded.extras.iter().enumerate() {
        for m in &x.measures {
            let idx = match out
                .iter()
                .position(|r| r.workload == m.workload && r.name == m.name)
            {
                Some(p) => p,
                None => {
                    out.push(Row {
                        workload: m.workload,
                        name: m.name.clone(),
                        unit: m.unit.clone(),
                        higher_is_better: m.higher_is_better,
                        values: vec![None; n],
                    });
                    out.len() - 1
                }
            };
            out[idx].values[i] = Some(m.value);
        }
    }
    out.sort_by(|a, b| a.workload.cmp(&b.workload).then_with(|| a.name.cmp(&b.name)));
    out
}

pub fn overhead_color(pct: f64) -> Color32 {
    if pct <= 10.0 {
        theme::OK
    } else if pct <= 100.0 {
        theme::BRIGHT_YELLOW
    } else {
        theme::WARN
    }
}

pub fn format_value(v: f64, unit: &str) -> String {
    if v.abs() >= 10_000.0 && v.is_finite() {
        let n = crate::format::format_count(v.abs().round() as u64);
        return format!("{}{n} {unit}", if v < 0.0 { "-" } else { "" });
    }
    let digits = if v.abs() >= 100.0 {
        0
    } else if v.abs() >= 10.0 {
        1
    } else {
        2
    };
    format!("{v:.digits$} {unit}")
}

pub fn format_pct(p: f64) -> String {
    let r = 1.0 + p / 100.0;
    if r >= 10.0 {
        format!("{r:.0}x")
    } else if r >= 2.0 {
        format!("{r:.1}x")
    } else if r > 0.0 && r <= 0.1 {
        format!("{:.0}x better", 1.0 / r)
    } else if r > 0.0 && r <= 0.5 {
        format!("{:.1}x better", 1.0 / r)
    } else {
        format!("{p:+.0}%")
    }
}

pub fn why(workload: Workload, cfg: &RunConfig) -> &'static str {
    let flag = |k: &str| cfg.flags.get(k).map(|s| s.as_str());
    if cfg.runtime == Runtime::Runc {
        return "The baseline: no sandbox, so every syscall goes straight to the host kernel.";
    }
    match workload {
        Workload::Syscall => match flag("platform") {
            Some("kvm") => "With KVM the app runs in a lightweight VM; a syscall becomes a switch into the Sentry without going through the host kernel's seccomp path, which is cheaper than systrap. The Sentry still has to implement the call.",
            _ => "Every syscall is trapped by seccomp (systrap) and handed to the Sentry, which implements it in Go.\n\nEven a trivial call like getpid pays for the trap and the switch, so cheap syscalls show the largest relative overhead.",
        },
        Workload::Network | Workload::Latency => match flag("network") {
            Some("host") => "With --network=host the Sentry uses host sockets instead of netstack, so most of the network gap disappears; what remains is the syscall trap per send/receive.",
            _ => "Packets go through gVisor's netstack inside the Sentry and then out through the container's virtual interface, instead of the host kernel's TCP stack.\n\nEach send and receive is also a trapped syscall. Throughput drops and round trips get slower.",
        },
        Workload::Disk => match (flag("directfs"), flag("overlay2")) {
            (Some("false"), _) => "directfs is off: the Sentry asks the Gofer process for every file operation over an RPC, which adds a round trip to metadata-heavy and small I/O.",
            (_, Some(o)) if o.starts_with("none") => "The rootfs overlay is off, so writes go through to the host filesystem via the Gofer/directfs instead of staying in the sandbox.",
            _ => "The default rootfs overlay keeps the container's writes inside the sandbox (in memory, backed by a host file), not on the host filesystem.\n\nWrites and fsync therefore never wait for the host disk, which is why fsync-heavy work can look much faster than runc: it is not durable in the same way.\n\nReads of the image's files go through directfs.\n\nCompare the --overlay2=none column, where writes go to the host and fsync costs the same as runc.",
        },
        Workload::Metadata => match flag("directfs") {
            Some("false") => "Without directfs every open, stat and unlink is an RPC to the Gofer process, which is why metadata-heavy work suffers most here.",
            _ => "Creating, stat-ing and deleting files are all syscalls into the Sentry, which keeps its own dentry cache and talks to the host through donated fds or the overlay.",
        },
        Workload::Startup => "Starting a sandbox means starting the Sentry and Gofer processes, setting up the platform and the filesystem, then booting the container: a fixed cost on top of what runc does.",
    }
}

#[derive(Default)]
pub struct PerfState {
    key: Option<u64>,
    pub rows: Vec<Row>,
}

impl PerfState {
    pub fn refresh(&mut self, loaded: &Loaded) {
        if self.key != Some(loaded.id) {
            self.rows = rows(loaded);
            self.key = Some(loaded.id);
        }
    }
}

pub fn show(ui: &mut Ui, loaded: &Loaded, state: &mut PerfState, nav: &mut Nav) {
    state.refresh(loaded);
    if state.rows.is_empty() {
        super::empty_state(
            ui,
            "No benchmark results",
            "This bundle has no bench/ files. Capture with capture/capture.sh to compare runc and runsc.",
        );
        return;
    }
    let baseline = loaded.baseline();
    let runs = &loaded.bundle.runs;
    let sel = match &nav.selected {
        Some(Selection::Bench { run, workload, name }) => Some((*run, workload.clone(), name.clone())),
        _ => None,
    };
    let h = ui.available_height();
    egui::Panel::bottom("perf-bars")
        .resizable(true)
        .default_size((h * 0.42).max(200.0))
        .min_size(140.0)
        .show(ui, |ui| {
            ui.add_space(6.0);
            let row = sel
                .as_ref()
                .and_then(|(_, w, n)| {
                    state
                        .rows
                        .iter()
                        .find(|r| r.workload.label() == w && &r.name == n)
                })
                .or_else(|| state.rows.first());
            if let Some(r) = row {
                bars(ui, loaded, r, baseline, sel.as_ref().map(|s| s.0), nav);
            }
        });

    help::heading(ui, "Overhead against runc", help::perf::MATRIX);
    let mut clicked = None;
    ui.style_mut().interaction.selectable_labels = false;
    let avail = ui.available_height();
    let mut tb = TableBuilder::new(ui)
        .id_salt("perf-matrix")
        .striped(true)
        .max_scroll_height(avail)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::exact(96.0))
        .column(Column::initial(210.0).at_least(140.0).clip(true));
    for _ in runs {
        tb = tb.column(Column::initial(132.0).at_least(90.0).clip(true));
    }
    tb.header(40.0, |mut hd| {
        hd.col(|ui| {
            ui.strong("Workload");
        });
        hd.col(|ui| {
            ui.strong("Measurement");
        });
        for (i, r) in runs.iter().enumerate() {
            hd.col(|ui| {
                let label = loaded.run_label(i);
                let text = match &r.config.skipped {
                    Some(why) => format!("{}\n\nSkipped: {why}", r.config.description),
                    None => r.config.description.clone(),
                };
                let hint = if text.is_empty() {
                    help::perf::OVERHEAD
                } else {
                    &text
                };
                let resp = ui.add(
                    egui::Label::new(RichText::new(label.replace(" --", "\n--")).strong())
                        .wrap()
                        .selectable(false)
                        .sense(Sense::click()),
                );
                help::dotted_underline(ui, resp.rect, resp.hovered());
                let hint = format!("{hint}\n\nClick to show this run in the other views.");
                let resp = help::explain(resp, &hint);
                if help::clickable(resp).clicked() {
                    nav.goto_run = Some(i);
                }
            });
        }
    })
    .body(|body| {
        body.rows(38.0, state.rows.len(), |mut row| {
            let r = &state.rows[row.index()];
            row.col(|ui| {
                ui.label(RichText::new(r.workload.label()).color(theme::TEXT_DIM));
            });
            row.col(|ui| {
                ui.label(&r.name);
            });
            for (i, run) in runs.iter().enumerate() {
                row.col(|ui| {
                    let is_sel = sel
                        .as_ref()
                        .is_some_and(|(sr, w, n)| *sr == i && w == r.workload.label() && n == &r.name);
                    let rect = ui.max_rect();
                    let resp = ui.interact(rect, ui.id().with(("cell", i)), Sense::click());
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add_space(3.0);
                        match (r.values[i], r.overhead(baseline, i)) {
                            (Some(v), Some(p)) if Some(i) != baseline => {
                                ui.painter().rect_filled(
                                    rect.shrink(2.0),
                                    CornerRadius::same(3),
                                    theme::mix(theme::BG, overhead_color(p), 0.22),
                                );
                                ui.label(RichText::new(format_pct(p)).strong().color(overhead_color(p)));
                                ui.label(
                                    RichText::new(format_value(v, &r.unit))
                                        .size(10.5)
                                        .color(theme::TEXT_DIM),
                                );
                            }
                            (Some(v), _) => {
                                ui.label(RichText::new("baseline").size(10.5).color(theme::TEXT_FAINT));
                                ui.label(RichText::new(format_value(v, &r.unit)).color(theme::TEXT));
                            }
                            (None, _) => {
                                let t = if run.config.skipped.is_some() {
                                    "skipped"
                                } else {
                                    ""
                                };
                                ui.label(RichText::new(t).color(theme::TEXT_FAINT));
                            }
                        }
                    });
                    if is_sel {
                        ui.painter().rect_stroke(
                            rect.shrink(1.0),
                            CornerRadius::same(3),
                            egui::Stroke::new(1.5, theme::WHITE),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let hint = if run.config.skipped.is_some() {
                        help::perf::SKIPPED
                    } else if Some(i) != baseline
                        && r.values[i].is_some()
                        && r.overhead(baseline, i).is_none()
                    {
                        help::perf::NO_BASELINE
                    } else {
                        help::perf::OVERHEAD
                    };
                    let resp = help::clickable(resp).tip(hint);
                    if resp.clicked() {
                        clicked = Some((i, r.workload.label().to_string(), r.name.clone()));
                    }
                });
            }
        });
    });
    if let Some((run, workload, name)) = clicked {
        nav.selected = Some(Selection::Bench { run, workload, name });
    }
}

fn bars(
    ui: &mut Ui,
    loaded: &Loaded,
    r: &Row,
    baseline: Option<usize>,
    sel_run: Option<usize>,
    nav: &mut Nav,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{}: {}", r.workload.label(), r.name))
                .size(15.0)
                .strong(),
        );
        ui.label(
            RichText::new(if r.higher_is_better {
                "(higher is better)"
            } else {
                "(lower is better)"
            })
            .color(theme::TEXT_FAINT),
        );
    });
    let max = r.values.iter().flatten().cloned().fold(0.0f64, f64::max);
    if max <= 0.0 {
        return;
    }
    let label_w = 190.0;
    let row_h = 22.0;
    let n = loaded.bundle.runs.len();
    let width = ui.available_width().min(900.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, row_h * n as f32 + 4.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let bar_w = width - label_w - 170.0;
    let mut worst: Option<(usize, f64)> = None;
    for i in 0..n {
        let y = rect.min.y + i as f32 * row_h;
        let resp = ui.interact(
            Rect::from_min_size(pos2(rect.min.x, y), vec2(width, row_h)),
            ui.id().with(("bar", i)),
            Sense::click(),
        );
        if help::clickable(resp).clicked() {
            nav.selected = Some(Selection::Bench {
                run: i,
                workload: r.workload.label().to_string(),
                name: r.name.clone(),
            });
        }
        let c = if Some(i) == baseline {
            theme::TEXT_DIM
        } else {
            r.overhead(baseline, i)
                .map(overhead_color)
                .unwrap_or(theme::ACCENT)
        };
        let txt = if sel_run == Some(i) {
            theme::WHITE
        } else {
            theme::TEXT
        };
        painter.text(
            pos2(rect.min.x, y + row_h / 2.0),
            Align2::LEFT_CENTER,
            loaded.run_label(i),
            FontId::proportional(12.0),
            txt,
        );
        let Some(v) = r.values[i] else {
            painter.text(
                pos2(rect.min.x + label_w, y + row_h / 2.0),
                Align2::LEFT_CENTER,
                if loaded.bundle.runs[i].config.skipped.is_some() {
                    "skipped"
                } else {
                    "no result"
                },
                FontId::proportional(11.0),
                theme::TEXT_FAINT,
            );
            continue;
        };
        let w = (v / max) as f32 * bar_w;
        let bar = Rect::from_min_size(pos2(rect.min.x + label_w, y + 3.0), vec2(w.max(1.0), row_h - 6.0));
        painter.rect_filled(bar, CornerRadius::same(2), theme::mix(theme::BG, c, 0.75));
        let p = r.overhead(baseline, i).filter(|_| Some(i) != baseline);
        let label = match p {
            Some(p) => format!("{}  {}", format_value(v, &r.unit), format_pct(p)),
            None => format_value(v, &r.unit),
        };
        painter.text(
            pos2(bar.max.x + 6.0, bar.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(11.5),
            c,
        );
        if let Some(p) = p {
            if worst.is_none_or(|(_, wp)| p > wp) {
                worst = Some((i, p));
            }
        }
    }
    let explain = sel_run.filter(|&i| Some(i) != baseline).or(worst.map(|w| w.0));
    if let Some(i) = explain {
        let cfg = &loaded.bundle.runs[i].config;
        ui.add_space(6.0);
        ui.label(RichText::new(format!("Why ({})", loaded.run_label(i))).strong());
        help::rich(ui, why(r.workload, cfg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting() {
        assert_eq!(format_pct(12.4), "+12%");
        assert_eq!(format_pct(-3.0), "-3%");
        assert_eq!(format_pct(2400.0), "25x");
        assert_eq!(format_pct(150.0), "2.5x");
        assert_eq!(format_pct(-75.0), "4.0x better");
        assert_eq!(format_pct(-99.3), "143x better");
        assert_eq!(format_value(1234.6, "MiB/s"), "1235 MiB/s");
        assert_eq!(format_value(255576.0, "IOPS"), "255,576 IOPS");
        assert_eq!(format_value(4.567, "µs"), "4.57 µs");
        assert_eq!(overhead_color(5.0), theme::OK);
        assert_eq!(overhead_color(50.0), theme::BRIGHT_YELLOW);
        assert_eq!(overhead_color(500.0), theme::WARN);
    }

    #[test]
    fn overhead_uses_baseline_column() {
        let r = Row {
            workload: Workload::Syscall,
            name: "getpid".into(),
            unit: "ns".into(),
            higher_is_better: false,
            values: vec![Some(100.0), Some(300.0), None],
        };
        assert_eq!(r.overhead(Some(0), 1), Some(200.0));
        assert_eq!(r.overhead(Some(0), 2), None);
        assert_eq!(r.overhead(None, 1), None);
    }
}

#[cfg(test)]
mod dump {
    #[test]
    #[ignore = "prints the demo's performance matrix"]
    fn dump_matrix() {
        let b = crate::demo::bundle().unwrap();
        let (x, _) = crate::data::build_extras(&b);
        let l = crate::data::Loaded::with_extras(1, b, x);
        for r in super::rows(&l) {
            let cells: Vec<String> = r
                .values
                .iter()
                .enumerate()
                .map(|(i, v)| match v {
                    Some(v) => format!(
                        "{} [{}]",
                        super::format_value(*v, &r.unit),
                        r.overhead(l.baseline(), i)
                            .map(super::format_pct)
                            .unwrap_or_default()
                    ),
                    None => "-".into(),
                })
                .collect();
            println!("{:?} | {} | {}", r.workload, r.name, cells.join(" | "));
        }
    }
}
