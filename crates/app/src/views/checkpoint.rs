use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Frame, Margin, Rect, RichText, Sense, Ui};
use gx_checkpoint::{median, Category, Report};

use crate::data::{CheckpointData, Loaded};
use crate::format::{format_bytes, format_ms};
use crate::help;
use crate::help::Tip;
use crate::theme;

const LABEL_W: f32 = 170.0;
const BAR_H: f32 = 26.0;
const BAR_GAP: f32 = 10.0;

pub struct Segment {
    pub label: &'static str,
    pub ms: f64,
    pub color: Color32,
}

pub struct Bar {
    pub label: &'static str,
    pub segments: Vec<Segment>,
}

impl Bar {
    pub fn total(&self) -> f64 {
        self.segments.iter().map(|s| s.ms).sum()
    }
}

pub fn bars(r: &Report) -> Vec<Bar> {
    let mut out = Vec::new();
    if let Some(c) = r.cold_median() {
        let rest = c.total_ms - c.start_ms - c.setup_ms;
        let segments = if c.start_ms >= 0.0 && c.setup_ms >= 0.0 && rest >= 0.0 {
            vec![
                Segment {
                    label: "Sandbox boot and interpreter start",
                    ms: c.start_ms,
                    color: theme::ACCENT,
                },
                Segment {
                    label: "App setup",
                    ms: c.setup_ms,
                    color: theme::BRIGHT_YELLOW,
                },
                Segment {
                    label: "First request",
                    ms: rest,
                    color: theme::TEXT_DIM,
                },
            ]
        } else {
            vec![Segment {
                label: "Cold start",
                ms: c.total_ms,
                color: theme::ACCENT,
            }]
        };
        out.push(Bar {
            label: "Cold start",
            segments,
        });
    }
    let mut restore = |label: &'static str, xs: &[f64], color: Color32| {
        if let Some(ms) = median(xs) {
            out.push(Bar {
                label,
                segments: vec![Segment {
                    label: "Restore and first request",
                    ms,
                    color,
                }],
            });
        }
    };
    restore("Restore", &r.restore_ms, theme::CYAN);
    restore(
        "Restore, all memory first",
        &r.restore_full_ms,
        theme::BRIGHT_CYAN,
    );
    if let Some(c) = &r.compressed {
        restore("Restore, compressed", &c.restore_ms, theme::MAGENTA);
    }
    out
}

pub fn speedup(r: &Report) -> Option<f64> {
    let cold = r.cold_median()?.total_ms;
    let restore = median(&r.restore_ms)?;
    (restore > 0.0).then(|| cold / restore)
}

fn category_color(c: Category) -> Color32 {
    match c {
        Category::AppMemory => theme::BRIGHT_YELLOW,
        Category::Stack => theme::MAGENTA,
        Category::Libraries => theme::ACCENT,
        Category::Program => theme::OK,
        Category::Files => theme::BRIGHT_CYAN,
        Category::Kernel => theme::TEXT_DIM,
    }
}

fn short_name(name: &str) -> &str {
    if name.starts_with('[') {
        name
    } else {
        name.rsplit('/').next().unwrap_or(name)
    }
}

pub fn category_totals(data: &CheckpointData) -> Vec<(Category, u64)> {
    let mut out: Vec<(Category, u64)> = Category::ALL
        .iter()
        .map(|&c| {
            let kb = data
                .mappings
                .iter()
                .filter(|m| m.category == c)
                .fold(0u64, |a, m| a.saturating_add(m.rss_kb));
            (c, kb)
        })
        .filter(|(_, kb)| *kb > 0)
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

pub fn share(part: u64, total: u64) -> String {
    if total == 0 {
        return String::new();
    }
    let pct = part as f64 / total as f64 * 100.0;
    if pct > 0.0 && pct < 0.1 {
        "<0.1%".to_string()
    } else {
        format!("{pct:.1}%")
    }
}

fn swatch(ui: &mut Ui, color: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(2), color);
}

fn memory(ui: &mut Ui, data: &CheckpointData) {
    let totals = category_totals(data);
    let total = totals.iter().fold(0u64, |a, t| a.saturating_add(t.1));
    if total == 0 {
        ui.weak("No smaps.txt in this bundle.");
        return;
    }
    ui.label(
        RichText::new(format!(
            "{} resident in the app's mappings",
            format_bytes(total.saturating_mul(1024))
        ))
        .color(theme::TEXT_DIM),
    );
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let mut x = rect.min.x;
    for (i, (c, kb)) in totals.iter().enumerate() {
        let w = (*kb as f64 / total as f64) as f32 * rect.width();
        let r = Rect::from_min_max(
            pos2(x, rect.min.y),
            pos2((x + w).max(x + 2.0).min(rect.max.x), rect.max.y),
        );
        ui.painter()
            .rect_filled(r, CornerRadius::same(2), category_color(*c));
        ui.interact(r, ui.id().with(("ck-cat", i)), Sense::hover())
            .tip(&format!(
                "{}: {} ({})\n\n{}",
                c.label(),
                format_bytes(kb.saturating_mul(1024)),
                share(*kb, total),
                c.help()
            ));
        x += w;
    }
    ui.add_space(8.0);
    egui::Grid::new("ck-cats")
        .num_columns(3)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            for (c, kb) in &totals {
                ui.horizontal(|ui| {
                    swatch(ui, category_color(*c));
                    ui.label(c.label()).tip(c.help());
                });
                ui.label(format_bytes(kb.saturating_mul(1024)));
                ui.label(RichText::new(share(*kb, total)).color(theme::TEXT_DIM));
                ui.end_row();
            }
        });
    ui.add_space(10.0);
    help::heading(ui, "Largest mappings", help::checkpoint::LARGEST);
    egui::Grid::new("ck-maps")
        .num_columns(3)
        .spacing([18.0, 4.0])
        .show(ui, |ui| {
            for m in data.mappings.iter().filter(|m| m.rss_kb > 0).take(10) {
                ui.label(
                    RichText::new(short_name(&m.name))
                        .monospace()
                        .color(category_color(m.category)),
                )
                .tip(&m.name);
                ui.label(format_bytes(m.rss_kb.saturating_mul(1024)));
                ui.label(RichText::new(m.category.label()).color(theme::TEXT_DIM));
                ui.end_row();
            }
        });
}

fn card(ui: &mut Ui, title: &str, value: String, tip: &str, color: Color32) {
    Frame::new()
        .fill(theme::CARD)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                help::explained_label(ui, RichText::new(title).color(theme::TEXT_DIM).size(12.0), tip);
                ui.label(RichText::new(value).size(20.0).color(color));
            });
        });
}

fn race(ui: &mut Ui, bars: &[Bar]) {
    let max = bars.iter().map(Bar::total).fold(0.0, f64::max);
    if max <= 0.0 {
        return;
    }
    let h = bars.len() as f32 * (BAR_H + BAR_GAP) + 20.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    let painter = ui.painter_at(rect);
    let plot_w = (rect.width() - LABEL_W - 90.0).max(50.0);
    let x_of = |ms: f64| rect.min.x + LABEL_W + (ms / max) as f32 * plot_w;
    let font = FontId::proportional(10.5);
    let step = crate::timeline::nice_step(max / 6.0);
    let mut t = 0.0;
    while t <= max * 1.0001 {
        let x = x_of(t);
        painter.line_segment(
            [pos2(x, rect.min.y), pos2(x, rect.max.y - 16.0)],
            egui::Stroke::new(1.0, theme::STRIPE),
        );
        painter.text(
            pos2(x, rect.max.y - 14.0),
            Align2::CENTER_TOP,
            format_ms(t),
            font.clone(),
            theme::TEXT_FAINT,
        );
        t += step;
    }
    for (i, bar) in bars.iter().enumerate() {
        let y = rect.min.y + i as f32 * (BAR_H + BAR_GAP);
        painter.text(
            pos2(rect.min.x, y + BAR_H / 2.0),
            Align2::LEFT_CENTER,
            bar.label,
            FontId::proportional(13.0),
            theme::TEXT,
        );
        let mut at = 0.0;
        for (j, s) in bar.segments.iter().enumerate() {
            let r = Rect::from_min_max(
                pos2(x_of(at), y),
                pos2(x_of(at + s.ms).max(x_of(at) + 1.0), y + BAR_H),
            );
            painter.rect_filled(r, CornerRadius::same(3), s.color.gamma_multiply(0.85));
            let id = ui.id().with(("race", i, j));
            ui.interact(r, id, Sense::hover())
                .tip(&format!("{}: {}", s.label, format_ms(s.ms)));
            at += s.ms;
        }
        painter.text(
            pos2(x_of(at) + 8.0, y + BAR_H / 2.0),
            Align2::LEFT_CENTER,
            format_ms(at),
            FontId::proportional(13.0),
            theme::TEXT,
        );
    }
}

fn legend(ui: &mut Ui, bars: &[Bar]) {
    ui.horizontal_wrapped(|ui| {
        let mut seen: Vec<&str> = Vec::new();
        for s in bars.iter().flat_map(|b| &b.segments) {
            if seen.contains(&s.label) {
                continue;
            }
            seen.push(s.label);
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(2), s.color);
            ui.label(RichText::new(s.label).color(theme::TEXT_DIM).size(12.0));
            ui.add_space(10.0);
        }
    });
}

fn image(ui: &mut Ui, r: &Report) {
    help::heading(ui, "The checkpoint image", help::checkpoint::FILES);
    let total = r.image_bytes();
    egui::Grid::new("ck-files")
        .num_columns(3)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            for f in &r.files {
                ui.label(RichText::new(&f.name).monospace());
                ui.label(format_bytes(f.bytes));
                ui.label(RichText::new(share(f.bytes, total)).color(theme::TEXT_DIM));
                ui.end_row();
            }
            ui.label(RichText::new("Total").strong());
            ui.label(RichText::new(format_bytes(total)).strong());
            ui.end_row();
        });
    if let Some(c) = &r.compressed {
        let cb = c.image_bytes();
        ui.add_space(6.0);
        let mut line = format!("Compressed (flate-best-speed): {}", format_bytes(cb));
        if cb > 0 && total > 0 {
            line.push_str(&format!(", {:.1}x smaller", total as f64 / cb as f64));
        }
        if let Some(ms) = median(&c.checkpoint_ms) {
            line.push_str(&format!(". Taking it: {}", format_ms(ms)));
        }
        ui.label(line);
    }
}

fn metadata(ui: &mut Ui, r: &Report) {
    help::heading(ui, "Recorded in the image", help::checkpoint::METADATA);
    egui::Grid::new("ck-meta")
        .num_columns(2)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            for (k, v) in &r.metadata {
                let resp = ui.label(RichText::new(k).monospace().color(theme::TEXT_DIM));
                if let Some(t) = help::checkpoint::metadata(k) {
                    resp.tip(t);
                }
                ui.add(egui::Label::new(v.as_str()).wrap());
                ui.end_row();
            }
        });
}

pub fn show(ui: &mut Ui, loaded: &Loaded) {
    use help::checkpoint as h;
    let data = match &loaded.checkpoint {
        None => {
            super::empty_state(ui, "No checkpoint measurements", h::NONE);
            return;
        }
        Some(Err(e)) => {
            super::empty_state(ui, "Could not read checkpoint.json", e);
            return;
        }
        Some(Ok(d)) => d,
    };
    let r = &data.report;
    let bars = bars(r);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if let Some(c) = r.cold_median() {
                    card(ui, "Cold start", format_ms(c.total_ms), h::COLD, theme::TEXT);
                }
                if let Some(ms) = median(&r.restore_ms) {
                    card(ui, "Restore", format_ms(ms), h::RESTORE, theme::CYAN);
                }
                if let Some(x) = speedup(r) {
                    card(ui, "Faster by", format!("{x:.1}x"), h::SPEEDUP, theme::OK);
                }
                if let Some(ms) = median(&r.checkpoint_ms) {
                    card(ui, "Taking the checkpoint", format_ms(ms), h::TAKE, theme::TEXT);
                }
                if r.image_bytes() > 0 {
                    card(
                        ui,
                        "Image size",
                        format_bytes(r.image_bytes()),
                        h::IMAGE,
                        theme::TEXT,
                    );
                }
            });
            ui.add_space(12.0);
            help::heading(ui, "Cold start against restore", h::RACE);
            if !r.workload.is_empty() {
                ui.label(RichText::new(&r.workload).color(theme::TEXT_DIM));
            }
            ui.add_space(6.0);
            race(ui, &bars);
            legend(ui, &bars);
            ui.label(
                RichText::new(if r.cache_dropped {
                    h::CACHE
                } else {
                    h::NO_CACHE_DROP
                })
                .color(theme::TEXT_FAINT)
                .size(12.0),
            );
            ui.add_space(14.0);
            ui.separator();
            ui.columns(2, |cols| {
                image(&mut cols[0], r);
                cols[0].add_space(14.0);
                metadata(&mut cols[0], r);
                help::heading(&mut cols[1], "What fills pages.img", h::MEMORY);
                memory(&mut cols[1], data);
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        gx_checkpoint::parse_report(include_bytes!("../../../../fixtures/checkpoint.json")).unwrap()
    }

    #[test]
    fn cold_bar_splits_into_phases_that_add_up() {
        let r = report();
        let b = bars(&r);
        assert_eq!(b[0].label, "Cold start");
        assert_eq!(b[0].segments.len(), 3);
        let total = r.cold_median().unwrap().total_ms;
        assert!((b[0].total() - total).abs() < 1e-6);
        assert!(b.iter().any(|b| b.label == "Restore"));
        assert!(speedup(&r).unwrap() > 1.0);
    }

    #[test]
    fn impossible_phases_fall_back_to_one_segment() {
        let r = gx_checkpoint::parse_report(
            br#"{"tool":"gx-checkpoint","cold":[{"start_ms":900,"setup_ms":900,"total_ms":1000}]}"#,
        )
        .unwrap();
        let b = bars(&r);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].segments.len(), 1);
        assert_eq!(b[0].total(), 1000.0);
        assert!(speedup(&r).is_none());
    }

    #[test]
    fn memory_totals_from_real_smaps() {
        let data = CheckpointData {
            report: report(),
            mappings: gx_checkpoint::parse_smaps(include_str!("../../../../fixtures/smaps.txt")),
        };
        let t = category_totals(&data);
        assert_eq!(t[0].0, Category::AppMemory);
        assert!(t.windows(2).all(|w| w[0].1 >= w[1].1));
        assert!(t.iter().any(|(c, _)| *c == Category::Libraries));
        assert_eq!(share(1, 10_000), "<0.1%");
        assert_eq!(share(0, 10), "0.0%");
        assert_eq!(share(1, 4), "25.0%");
        assert_eq!(share(1, 0), "");
    }
}
