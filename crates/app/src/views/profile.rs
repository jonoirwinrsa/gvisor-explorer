use egui::{pos2, vec2, Align2, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui};
use gx_pprof::{Frame, Profile};

use crate::data::Loaded;
use crate::format::format_ns;
use crate::help;
use crate::nav::{Nav, Selection};
use crate::theme;

const ROW_H: f32 = 19.0;
const MAX_DEPTH: usize = 64;

#[derive(Default)]
pub struct ProfileState {
    pub zoom: Vec<String>,
    key: Option<(u64, usize)>,
}

pub fn find<'a>(root: &'a Frame, path: &[String]) -> Option<&'a Frame> {
    let mut cur = root;
    for name in path {
        cur = cur.children.iter().find(|c| &c.name == name)?;
    }
    Some(cur)
}

pub fn strace_share(root: &Frame) -> i64 {
    fn walk(f: &Frame, out: &mut i64) {
        if f.package.ends_with("sentry/strace") {
            *out = out.saturating_add(f.total);
            return;
        }
        for c in &f.children {
            walk(c, out);
        }
    }
    let mut n = 0;
    walk(root, &mut n);
    n
}

pub fn pct(part: i64, total: i64) -> f64 {
    if total <= 0 {
        0.0
    } else {
        100.0 * part as f64 / total as f64
    }
}

pub fn short_name(name: &str) -> &str {
    let tail = name.rsplit('/').next().unwrap_or(name);
    tail
}

fn value_text(p: &Profile, v: i64) -> String {
    if p.unit == "nanoseconds" {
        format_ns(v.max(0) as u64)
    } else {
        format!("{v} {}", p.unit)
    }
}

fn find_profile(loaded: &Loaded) -> (usize, Option<&Result<Profile, String>>) {
    if let Some(p) = loaded.extras().and_then(|x| x.profile.as_ref()) {
        return (loaded.run, Some(p));
    }
    for (i, x) in loaded.extras.iter().enumerate() {
        if let Some(p) = &x.profile {
            return (i, Some(p));
        }
    }
    (loaded.run, None)
}

pub fn show(ui: &mut Ui, loaded: &Loaded, state: &mut ProfileState, nav: &mut Nav) {
    let (run, prof) = find_profile(loaded);
    if state.key != Some((loaded.id, run)) {
        state.zoom.clear();
        state.key = Some((loaded.id, run));
    }
    let p = match prof {
        None => {
            super::empty_state(
                ui,
                "No CPU profile",
                "This bundle has no cpu.pprof. capture.sh records one for the traced runsc run.",
            );
            return;
        }
        Some(Err(e)) => {
            super::empty_state(ui, "The CPU profile could not be read", e);
            return;
        }
        Some(Ok(p)) => p,
    };
    if run != loaded.run {
        ui.label(
            RichText::new(format!(
                "Showing the profile from {} (the selected run has none).",
                loaded.run_label(run)
            ))
            .color(theme::TEXT_FAINT),
        );
    }
    let traced = pct(strace_share(&p.root), p.total);
    if traced >= 5.0 {
        ui.label(
            RichText::new(format!(
                "{traced:.0}% of these samples are the Sentry writing the --strace log (strace.*, log.*, fmt.*). The profile was taken during the traced run; without --strace that work disappears."
            ))
            .color(theme::BRIGHT_YELLOW),
        );
    }
    ui.horizontal(|ui| {
        ui.label(format!(
            "{} of CPU samples over {}",
            value_text(p, p.total),
            format_ns(p.duration_ns.max(0) as u64)
        ));
        if !state.zoom.is_empty() && help::clickable(ui.small_button("Reset zoom")).clicked() {
            state.zoom.clear();
        }
        if !state.zoom.is_empty() {
            ui.label(
                RichText::new(
                    state
                        .zoom
                        .iter()
                        .map(|s| short_name(s))
                        .collect::<Vec<_>>()
                        .join(" > "),
                )
                .color(theme::TEXT_DIM),
            );
        }
    });

    let h = ui.available_height();
    egui::Panel::right("profile-side")
        .resizable(true)
        .default_size(340.0)
        .min_size(240.0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| side(ui, p, nav));
        });
    let _ = h;
    flame(ui, p, state, nav);
}

fn side(ui: &mut Ui, p: &Profile, nav: &mut Nav) {
    help::heading(ui, "By subsystem", help::profile::SUBSYSTEMS);
    let totals = gx_pprof::subsystem_totals(p);
    let max = totals.iter().map(|t| t.1).max().unwrap_or(1).max(1);
    for (s, v) in &totals {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(120.0, 16.0), Sense::hover());
            let w = r.width() * (*v as f32 / max as f32);
            ui.painter().rect_filled(
                Rect::from_min_size(r.min, vec2(w.max(1.0), r.height())),
                CornerRadius::same(2),
                theme::subsystem_color(*s),
            );
            ui.label(s.label());
            ui.label(RichText::new(format!("{:.1}%", pct(*v, p.total))).color(theme::TEXT_DIM));
        });
    }
    ui.add_space(8.0);
    help::heading(ui, "Top functions (self time)", help::profile::TOP);
    for (name, s, self_v, _cum) in gx_pprof::top_functions(p, 15) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
            ui.painter()
                .circle_filled(r.center(), 4.0, theme::subsystem_color(s));
            let resp =
                ui.add(egui::Label::new(RichText::new(short_name(&name)).monospace().size(11.0)).truncate());
            resp.on_hover_text(&name);
        });
        ui.label(
            RichText::new(format!("    {:.1}%", pct(self_v, p.total)))
                .size(11.0)
                .color(theme::TEXT_DIM),
        );
    }
    if let Some(Selection::Frame(path)) = nav.selected.clone() {
        if let Some(f) = find(&p.root, &path) {
            ui.separator();
            frame_details(ui, p, f, &path, nav);
        }
    }
}

pub fn frame_details(ui: &mut Ui, p: &Profile, f: &Frame, path: &[String], nav: &mut Nav) {
    ui.label(RichText::new(short_name(&f.name)).strong().monospace());
    ui.label(RichText::new(&f.name).size(10.5).color(theme::TEXT_FAINT));
    ui.label(RichText::new(f.subsystem.label()).color(theme::subsystem_color(f.subsystem)));
    egui::Grid::new("frame-grid").num_columns(2).show(ui, |ui| {
        help::explained_label(ui, "Total", help::profile::TOTAL);
        ui.label(format!(
            "{} ({:.1}%)",
            value_text(p, f.total),
            pct(f.total, p.total)
        ));
        ui.end_row();
        help::explained_label(ui, "Self", help::profile::SELF);
        ui.label(format!(
            "{} ({:.1}%)",
            value_text(p, f.self_value),
            pct(f.self_value, p.total)
        ));
        ui.end_row();
    });
    if !f.children.is_empty() {
        ui.strong("Calls");
        for c in f.children.iter().take(15) {
            let label = format!("{}  {:.1}%", short_name(&c.name), pct(c.total, p.total));
            if help::clickable(ui.link(RichText::new(label).size(11.0))).clicked() {
                let mut np = path.to_vec();
                np.push(c.name.clone());
                nav.selected = Some(Selection::Frame(np));
            }
        }
    }
}

fn flame(ui: &mut Ui, p: &Profile, state: &mut ProfileState, nav: &mut Nav) {
    let base = find(&p.root, &state.zoom).unwrap_or(&p.root);
    if find(&p.root, &state.zoom).is_none() {
        state.zoom.clear();
    }
    let avail = ui.available_size();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let depth = depth_of(base, 0).min(MAX_DEPTH);
            let height = ((depth + 1) as f32 * ROW_H).max(avail.y - 8.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(avail.x, height), Sense::click());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, CornerRadius::same(4), theme::TREEMAP_BG);
            let hover = resp.hover_pos();
            let selected = match &nav.selected {
                Some(Selection::Frame(path)) => Some(path.clone()),
                _ => None,
            };
            let mut hit: Option<(Vec<String>, &Frame)> = None;
            let mut stack: Vec<(&Frame, f32, f32, usize, Vec<String>)> =
                vec![(base, rect.min.x, rect.width(), 0, state.zoom.clone())];
            while let Some((f, x, w, d, path)) = stack.pop() {
                if w < 0.5 || d > MAX_DEPTH {
                    continue;
                }
                let r = Rect::from_min_size(pos2(x, rect.min.y + d as f32 * ROW_H), vec2(w, ROW_H - 1.0));
                let c = if d == 0 && state.zoom.is_empty() {
                    theme::TEXT_FAINT
                } else {
                    theme::subsystem_color(f.subsystem)
                };
                let is_hover = hover.is_some_and(|h| r.contains(h));
                let fill = if is_hover {
                    theme::mix(c, theme::WHITE, 0.25)
                } else {
                    theme::mix(theme::BG, c, 0.72)
                };
                painter.rect_filled(r.shrink2(vec2(0.5, 0.0)), CornerRadius::same(2), fill);
                if selected.as_ref() == Some(&path) {
                    painter.rect_stroke(
                        r,
                        CornerRadius::same(2),
                        Stroke::new(1.5, theme::WHITE),
                        StrokeKind::Inside,
                    );
                }
                if w > 30.0 {
                    let label = if d == 0 && state.zoom.is_empty() {
                        "all"
                    } else {
                        short_name(&f.name)
                    };
                    let clip = painter.with_clip_rect(r.shrink(1.0).intersect(rect));
                    clip.text(
                        pos2(r.min.x + 4.0, r.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(11.0),
                        theme::BG,
                    );
                }
                if is_hover {
                    hit = Some((path.clone(), f));
                }
                let total = f.total.max(1) as f32;
                let mut cx = x;
                for ch in &f.children {
                    let cw = w * (ch.total.max(0) as f32 / total);
                    let mut cp = path.clone();
                    cp.push(ch.name.clone());
                    stack.push((ch, cx, cw, d + 1, cp));
                    cx += cw;
                }
            }
            if let Some((path, f)) = hit {
                let resp = help::clickable(resp).on_hover_ui_at_pointer(|ui| {
                    ui.set_max_width(420.0);
                    ui.label(RichText::new(&f.name).monospace().size(11.0));
                    ui.label(RichText::new(f.subsystem.label()).color(theme::subsystem_color(f.subsystem)));
                    ui.label(format!(
                        "{:.1}% total, {:.1}% self",
                        pct(f.total, p.total),
                        pct(f.self_value, p.total)
                    ));
                });
                if resp.clicked() {
                    if path == state.zoom {
                        state.zoom.pop();
                    } else {
                        state.zoom = path.clone();
                    }
                    nav.selected = Some(Selection::Frame(path));
                }
            }
        });
}

fn depth_of(f: &Frame, d: usize) -> usize {
    if d >= MAX_DEPTH {
        return d;
    }
    f.children.iter().map(|c| depth_of(c, d + 1)).max().unwrap_or(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strace_share_counts_outermost_strace_frames() {
        let leaf = |name: &str, package: &str, total: i64, children: Vec<Frame>| Frame {
            name: name.into(),
            package: package.into(),
            subsystem: gx_pprof::Subsystem::Other,
            self_value: 0,
            total,
            children,
        };
        let inner = leaf("x", "gvisor.dev/gvisor/pkg/sentry/strace", 5, vec![]);
        let s = leaf("s", "gvisor.dev/gvisor/pkg/sentry/strace", 30, vec![inner]);
        let root = leaf(
            "all",
            "",
            100,
            vec![leaf("k", "gvisor.dev/gvisor/pkg/sentry/kernel", 60, vec![s])],
        );
        assert_eq!(strace_share(&root), 30);
    }

    #[test]
    fn helpers() {
        assert_eq!(pct(1, 4), 25.0);
        assert_eq!(pct(1, 0), 0.0);
        assert_eq!(
            short_name("gvisor.dev/gvisor/pkg/sentry/kernel.(*Task).run"),
            "kernel.(*Task).run"
        );
    }
}
