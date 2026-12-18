use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui};
use gx_analysis::{family, Filter};
use gx_model::{SupportTable, SyscallEvent};

use crate::format::{format_ns, format_ns_f};
use crate::nav::{Nav, Selection};
use crate::theme;

const LABEL_W: f32 = 132.0;
const LANE_H: f32 = 18.0;
const LANE_GAP: f32 = 3.0;
const AXIS_H: f32 = 18.0;
const MIN_SPAN_NS: f64 = 2_000.0;
const HIT_PX: f32 = 3.0;
const WHEEL_ZOOM: f64 = 0.004;

struct Lane {
    tid: u32,
    label: String,
    idx: Vec<usize>,
    max_dur: f64,
}

#[derive(Default)]
pub struct TimelineState {
    key: Option<(u64, usize)>,
    lanes: Vec<Lane>,
    origin: u64,
    span: f64,
    view: (f64, f64),
}

impl TimelineState {
    fn rebuild(&mut self, key: (u64, usize), events: &[SyscallEvent]) {
        self.key = Some(key);
        self.lanes.clear();
        let Some((lo, hi)) = gx_analysis::time_span(events) else {
            self.span = 0.0;
            return;
        };
        self.origin = lo;
        self.span = ((hi - lo) as f64).max(MIN_SPAN_NS);
        self.view = (0.0, self.span);
        let mut by: std::collections::BTreeMap<u32, Lane> = Default::default();
        for (i, e) in events.iter().enumerate() {
            if e.start_ns.is_none() {
                continue;
            }
            let lane = by.entry(e.tid).or_insert_with(|| Lane {
                tid: e.tid,
                label: format!("{} {}", e.tid, e.comm),
                idx: Vec::new(),
                max_dur: 0.0,
            });
            lane.idx.push(i);
            lane.max_dur = lane.max_dur.max(e.duration_ns.unwrap_or(0) as f64);
        }
        for lane in by.values_mut() {
            lane.idx.sort_by_key(|&i| events[i].start_ns);
        }
        self.lanes = by.into_values().collect();
    }

    #[cfg(test)]
    pub fn view(&self) -> (f64, f64) {
        self.view
    }

    #[cfg(test)]
    pub fn span(&self) -> f64 {
        self.span
    }

    pub fn zoom_factor(&self) -> f64 {
        let w = self.view.1 - self.view.0;
        if w > 0.0 {
            self.span / w
        } else {
            1.0
        }
    }

    pub fn reset_zoom(&mut self) {
        self.view = (0.0, self.span);
    }

    fn zoom(&mut self, factor: f64, at: f64) {
        let (a, b) = self.view;
        let w = ((b - a) / factor).clamp(MIN_SPAN_NS, self.span);
        let t = ((at - a) / (b - a)).clamp(0.0, 1.0);
        let start = at - w * t;
        self.set_view(start, start + w);
    }

    fn pan(&mut self, dt: f64) {
        let (a, b) = self.view;
        self.set_view(a + dt, b + dt);
    }

    fn set_view(&mut self, a: f64, b: f64) {
        let w = (b - a).clamp(MIN_SPAN_NS.min(self.span), self.span);
        let a = a.clamp(0.0, (self.span - w).max(0.0));
        self.view = (a, a + w);
    }
}

pub fn nice_step(raw: f64) -> f64 {
    if raw <= 0.0 || !raw.is_finite() {
        return 1.0;
    }
    let p = 10f64.powf(raw.log10().floor());
    let m = raw / p;
    let n = if m <= 1.0 {
        1.0
    } else if m <= 2.0 {
        2.0
    } else if m <= 5.0 {
        5.0
    } else {
        10.0
    };
    n * p
}

fn start_of(e: &SyscallEvent, origin: u64) -> f64 {
    e.start_ns.unwrap_or(origin).saturating_sub(origin) as f64
}

fn end_of(e: &SyscallEvent, origin: u64) -> f64 {
    start_of(e, origin) + e.duration_ns.unwrap_or(0) as f64
}

#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut Ui,
    load_id: u64,
    run: usize,
    events: &[SyscallEvent],
    filter: &Filter,
    table: &SupportTable,
    state: &mut TimelineState,
    nav: &mut Nav,
) {
    if state.key != Some((load_id, run)) {
        state.rebuild((load_id, run), events);
    }
    if state.lanes.is_empty() {
        ui.weak("No timestamps in this trace.");
        return;
    }
    let selected = match &nav.selected {
        Some(Selection::Syscall(s)) => Some(s.as_str()),
        _ => None,
    };

    let total_h = AXIS_H + state.lanes.len() as f32 * (LANE_H + LANE_GAP);
    let avail = ui.available_size();
    let mut clicked: Option<Selection> = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .max_height(avail.y)
        .show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(
                vec2(ui.available_width(), total_h.max(avail.y - 4.0)),
                Sense::click_and_drag(),
            );
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, CornerRadius::same(4), theme::TREEMAP_BG);
            let plot = Rect::from_min_max(pos2(rect.min.x + LABEL_W, rect.min.y), rect.max);
            let (v0, v1) = state.view;
            let px_per_ns = plot.width() as f64 / (v1 - v0);
            let x_of = |t: f64| plot.min.x + ((t - v0) * px_per_ns) as f32;
            let t_of = |x: f32| v0 + (x - plot.min.x) as f64 / px_per_ns;

            if resp.hovered() {
                if let Some(p) = resp.hover_pos().filter(|p| p.x >= plot.min.x) {
                    let (zoom, scroll) = ui.input_mut(|i| {
                        let s = i.smooth_scroll_delta();
                        i.smooth_scroll_delta = egui::Vec2::ZERO;
                        (i.zoom_delta(), s)
                    });
                    let zoom = zoom as f64 * (scroll.y as f64 * WHEEL_ZOOM).exp();
                    if zoom != 1.0 {
                        state.zoom(zoom, t_of(p.x));
                    }
                    if scroll.x != 0.0 {
                        state.pan(-scroll.x as f64 / px_per_ns);
                    }
                }
            }
            if resp.dragged() {
                state.pan(-resp.drag_delta().x as f64 / px_per_ns);
            }
            if resp.double_clicked() {
                state.reset_zoom();
            }

            let step = nice_step((v1 - v0) / (plot.width() as f64 / 110.0).max(1.0));
            let mut t = (v0 / step).ceil() * step;
            while t <= v1 {
                let x = x_of(t);
                painter.line_segment(
                    [pos2(x, rect.min.y + AXIS_H - 4.0), pos2(x, rect.max.y)],
                    Stroke::new(1.0, theme::STRIPE),
                );
                painter.text(
                    pos2(x + 3.0, rect.min.y + 2.0),
                    Align2::LEFT_TOP,
                    format_ns_f(t),
                    FontId::proportional(10.5),
                    theme::TEXT_FAINT,
                );
                t += step;
            }

            let hover = resp.hover_pos();
            let mut hit: Option<usize> = None;
            let mut hit_lane: Option<usize> = None;
            let mut label_hit: Option<u32> = None;
            for (li, lane) in state.lanes.iter().enumerate() {
                let y = rect.min.y + AXIS_H + li as f32 * (LANE_H + LANE_GAP);
                let lane_rect = Rect::from_min_max(pos2(plot.min.x, y), pos2(plot.max.x, y + LANE_H));
                if li % 2 == 0 {
                    painter.rect_filled(lane_rect, CornerRadius::ZERO, theme::STRIPE);
                }
                let dim_lane = filter.tid.is_some_and(|t| t != lane.tid);
                let label_color = if dim_lane {
                    theme::TEXT_FAINT
                } else {
                    theme::TEXT_DIM
                };
                let clip = painter.with_clip_rect(Rect::from_min_max(
                    pos2(rect.min.x, y),
                    pos2(plot.min.x - 4.0, y + LANE_H),
                ));
                clip.text(
                    pos2(rect.min.x + 6.0, y + LANE_H / 2.0),
                    Align2::LEFT_CENTER,
                    &lane.label,
                    FontId::proportional(11.5),
                    label_color,
                );
                let in_lane = hover.filter(|p| p.y >= y && p.y < y + LANE_H);
                if in_lane.is_some_and(|p| p.x < plot.min.x) {
                    label_hit = Some(lane.tid);
                }
                let lane_hover = in_lane.filter(|p| p.x >= plot.min.x);
                if lane_hover.is_some() {
                    hit_lane = Some(li);
                }

                let first = lane
                    .idx
                    .partition_point(|&i| start_of(&events[i], state.origin) + lane.max_dur < v0);
                let mut pending: Option<(f32, f32, Color32)> = None;
                let flush = |p: Option<(f32, f32, Color32)>| {
                    if let Some((x0, x1, c)) = p {
                        painter.rect_filled(
                            Rect::from_min_max(pos2(x0, y + 2.0), pos2(x1.max(x0 + 1.0), y + LANE_H - 2.0)),
                            CornerRadius::ZERO,
                            c,
                        );
                    }
                };
                for &i in &lane.idx[first..] {
                    let e = &events[i];
                    let s = start_of(e, state.origin);
                    if s > v1 {
                        break;
                    }
                    let end = end_of(e, state.origin);
                    if end < v0 {
                        continue;
                    }
                    let x0 = x_of(s).max(plot.min.x);
                    let x1 = x_of(end).min(plot.max.x);
                    let matched = !dim_lane && gx_analysis::matches(e, filter, table);
                    let base = theme::family_color(family(&e.name));
                    let color = if selected == Some(e.name.as_str()) {
                        theme::WHITE
                    } else if !matched || selected.is_some() {
                        theme::mix(theme::BG, base, 0.3)
                    } else if e.errno.is_some() {
                        theme::WARN
                    } else {
                        base
                    };
                    if let Some(p) = lane_hover {
                        if p.x >= x0 - HIT_PX && p.x <= x1 + HIT_PX {
                            let better = hit.is_none_or(|h| {
                                (x_of(start_of(&events[h], state.origin)) - p.x).abs() > (x0 - p.x).abs()
                            });
                            if better {
                                hit = Some(i);
                            }
                        }
                    }
                    match &mut pending {
                        Some((_, px1, pc)) if x0 <= *px1 + 1.0 && *pc == color => *px1 = px1.max(x1),
                        _ => {
                            flush(pending.take());
                            pending = Some((x0, x1, color));
                        }
                    }
                }
                flush(pending);
            }

            if let Some(tid) = label_hit {
                let resp = resp
                    .clone()
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Show this thread's details");
                if resp.clicked() {
                    clicked = Some(Selection::Thread(tid));
                }
            }
            if let Some(i) = hit {
                let e = &events[i];
                let li = hit_lane.unwrap_or(0);
                let y = rect.min.y + AXIS_H + li as f32 * (LANE_H + LANE_GAP);
                let x0 = x_of(start_of(e, state.origin));
                let x1 = x_of(end_of(e, state.origin)).max(x0 + 2.0);
                painter.rect_stroke(
                    Rect::from_min_max(pos2(x0, y + 1.0), pos2(x1, y + LANE_H - 1.0)),
                    CornerRadius::ZERO,
                    Stroke::new(1.0, theme::WHITE),
                    StrokeKind::Outside,
                );
                let resp = resp.on_hover_ui_at_pointer(|ui| {
                    ui.set_max_width(420.0);
                    ui.strong(&e.name);
                    ui.label(format!(
                        "thread {} ({}), at +{}",
                        e.tid,
                        e.comm,
                        format_ns_f(start_of(e, state.origin))
                    ));
                    match e.duration_ns {
                        Some(d) => ui.label(format!("took {}", format_ns(d))),
                        None => ui.label("no exit logged"),
                    };
                    match (&e.errno, e.ret) {
                        (Some(err), _) => {
                            ui.colored_label(theme::WARN, format!("failed: {} ({})", err.name, err.code))
                        }
                        (None, Some(r)) => ui.label(format!("returned {r}")),
                        _ => ui.label(""),
                    };
                    if !e.args.is_empty() {
                        ui.add(egui::Label::new(egui::RichText::new(&e.args).monospace().size(11.0)).wrap());
                    }
                });
                if resp.clicked() {
                    clicked = Some(Selection::Syscall(e.name.clone()));
                }
            }
        });
    if clicked.is_some() {
        nav.selected = clicked;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_steps() {
        assert_eq!(nice_step(0.7), 1.0);
        assert_eq!(nice_step(1.5), 2.0);
        assert_eq!(nice_step(3.0), 5.0);
        assert_eq!(nice_step(7000.0), 10000.0);
        assert_eq!(nice_step(0.0), 1.0);
        assert_eq!(nice_step(f64::NAN), 1.0);
    }

    #[test]
    fn zoom_and_pan_stay_in_bounds() {
        let mut s = TimelineState {
            span: 1_000_000.0,
            view: (0.0, 1_000_000.0),
            ..Default::default()
        };
        s.zoom(10.0, 500_000.0);
        let (a, b) = s.view;
        assert!((b - a - 100_000.0).abs() < 1.0);
        assert!(a < 500_000.0 && b > 500_000.0);
        s.pan(10_000_000.0);
        assert_eq!(s.view.1, 1_000_000.0);
        s.pan(-10_000_000.0);
        assert_eq!(s.view.0, 0.0);
        s.zoom(1e12, 0.0);
        assert!(s.view.1 - s.view.0 >= MIN_SPAN_NS - 1e-6);
        s.zoom(1e-12, 0.0);
        assert_eq!(s.view, (0.0, 1_000_000.0));
    }
}
