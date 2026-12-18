use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui};

use crate::theme;

const HEADER_H: f32 = 17.0;
const PAD: f32 = 2.0;
const MIN_CELL: f32 = 2.0;

pub struct Leaf {
    pub key: String,
    pub label: String,
    pub weight: f64,
    pub detail: String,
}

pub struct Group {
    pub label: String,
    pub color: Color32,
    pub detail: String,
    pub leaves: Vec<Leaf>,
}

fn to_egui(r: gx_treemap::Rect) -> Rect {
    Rect::from_min_size(pos2(r.x, r.y), vec2(r.w, r.h))
}

fn from_egui(r: Rect) -> gx_treemap::Rect {
    gx_treemap::Rect {
        x: r.min.x,
        y: r.min.y,
        w: r.width(),
        h: r.height(),
    }
}

fn label(painter: &egui::Painter, r: Rect, text: &str, color: Color32, bold: bool) {
    if r.width() < 24.0 || r.height() < 13.0 {
        return;
    }
    let font = FontId::proportional(if bold { 12.0 } else { 11.0 });
    let galley = painter.layout_no_wrap(text.to_string(), font, color);
    let clip = painter.with_clip_rect(r.shrink(1.0));
    clip.galley(pos2(r.min.x + 4.0, r.min.y + 2.0), galley, color);
}

pub fn show(ui: &mut Ui, groups: &[Group], selected: Option<&str>) -> Option<String> {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(4), theme::TREEMAP_BG);
    let weights: Vec<f64> = groups
        .iter()
        .map(|g| g.leaves.iter().map(|l| l.weight).sum())
        .collect();
    if weights.iter().all(|w| *w <= 0.0) {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No timed syscalls",
            FontId::proportional(13.0),
            theme::TEXT_FAINT,
        );
        return None;
    }
    let hover = resp.hover_pos();
    let mut hovered: Option<(&Group, Option<&Leaf>, Rect)> = None;
    let group_rects = gx_treemap::squarify(&weights, from_egui(rect.shrink(PAD)));
    for ((g, gr), w) in groups.iter().zip(group_rects).zip(&weights) {
        let gr = to_egui(gr);
        if *w <= 0.0 || gr.width() < MIN_CELL || gr.height() < MIN_CELL {
            continue;
        }
        painter.rect_filled(gr, CornerRadius::same(2), theme::DIR);
        let with_header = gr.height() > HEADER_H * 2.5 && gr.width() > 40.0;
        let inner = if with_header {
            label(
                &painter,
                gr,
                &g.label,
                theme::mix(g.color, theme::WHITE, 0.3),
                true,
            );
            Rect::from_min_max(pos2(gr.min.x + PAD, gr.min.y + HEADER_H), gr.max - vec2(PAD, PAD))
        } else {
            gr.shrink(PAD)
        };
        let lw: Vec<f64> = g.leaves.iter().map(|l| l.weight).collect();
        let leaf_rects = gx_treemap::squarify(&lw, from_egui(inner));
        for (l, lr) in g.leaves.iter().zip(leaf_rects) {
            let lr = to_egui(lr);
            if l.weight <= 0.0 || lr.width() < 1.0 || lr.height() < 1.0 {
                continue;
            }
            let is_sel = selected == Some(l.key.as_str());
            let is_hover = hover.is_some_and(|p| lr.contains(p));
            let fill = if is_hover {
                theme::mix(g.color, theme::WHITE, 0.15)
            } else if selected.is_some() && !is_sel {
                theme::mix(theme::BG, g.color, 0.35)
            } else {
                theme::mix(theme::BG, g.color, 0.7)
            };
            painter.rect_filled(lr.shrink(0.5), CornerRadius::same(2), fill);
            if is_sel {
                painter.rect_stroke(
                    lr,
                    CornerRadius::same(2),
                    Stroke::new(2.0, theme::WHITE),
                    StrokeKind::Inside,
                );
            }
            label(&painter, lr, &l.label, theme::BG, false);
            if is_hover {
                hovered = Some((g, Some(l), lr));
            }
        }
        if hovered.is_none() && hover.is_some_and(|p| gr.contains(p)) {
            hovered = Some((g, None, gr));
        }
    }
    let mut clicked = None;
    if let Some((g, leaf, _)) = hovered {
        let resp = resp.on_hover_ui_at_pointer(|ui| {
            ui.set_max_width(320.0);
            ui.strong(&g.label);
            ui.label(&g.detail);
            if let Some(l) = leaf {
                ui.separator();
                ui.strong(&l.label);
                ui.label(&l.detail);
            }
        });
        if let Some(l) = leaf {
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                clicked = Some(l.key.clone());
            }
        }
    }
    clicked
}
