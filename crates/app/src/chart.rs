use egui::{pos2, vec2, Align2, CornerRadius, FontId, Rect, Sense, Shape, Stroke, Ui};

use crate::theme;
use crate::timeline::nice_step;

pub fn compact(v: f64) -> String {
    let a = v.abs();
    let (d, suffix) = if a >= 1e9 {
        (1e9, "G")
    } else if a >= 1e6 {
        (1e6, "M")
    } else if a >= 1e4 {
        (1e3, "k")
    } else {
        (1.0, "")
    };
    let x = v / d;
    if x.fract() == 0.0 || x.abs() >= 100.0 {
        format!("{x:.0}{suffix}")
    } else if x.abs() >= 10.0 {
        format!("{x:.1}{suffix}")
    } else {
        format!("{x:.2}{suffix}")
    }
}

fn y_range(points: &[(f64, f64)]) -> (f64, f64) {
    let lo = points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min).min(0.0);
    let hi = points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    if !hi.is_finite() || hi <= lo {
        return (lo.min(0.0), lo.max(0.0) + 1.0);
    }
    let step = nice_step((hi - lo) / 4.0);
    (lo, (hi / step).ceil() * step)
}

fn nearest(points: &[(f64, f64)], t: f64) -> Option<(f64, f64)> {
    points
        .iter()
        .copied()
        .min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs()))
}

pub fn line(ui: &mut Ui, points: &[(f64, f64)], height: f32, color: egui::Color32) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(4), theme::TREEMAP_BG);
    if points.is_empty() {
        return;
    }
    let font = FontId::proportional(10.5);
    let plot = Rect::from_min_max(
        pos2(rect.min.x + 44.0, rect.min.y + 8.0),
        pos2(rect.max.x - 8.0, rect.max.y - 18.0),
    );
    let (y0, y1) = y_range(points);
    let t1 = points.last().map(|p| p.0).unwrap_or(0.0).max(points[0].0 + 1e-9);
    let t0 = points[0].0;
    let x_of = |t: f64| plot.min.x + ((t - t0) / (t1 - t0)) as f32 * plot.width();
    let y_of = |v: f64| plot.max.y - ((v - y0) / (y1 - y0)) as f32 * plot.height();

    let ystep = nice_step((y1 - y0) / 4.0);
    let mut v = (y0 / ystep).ceil() * ystep;
    while v <= y1 + ystep * 1e-6 {
        let y = y_of(v);
        painter.line_segment(
            [pos2(plot.min.x, y), pos2(plot.max.x, y)],
            Stroke::new(1.0, theme::STRIPE),
        );
        painter.text(
            pos2(plot.min.x - 4.0, y),
            Align2::RIGHT_CENTER,
            compact(v),
            font.clone(),
            theme::TEXT_FAINT,
        );
        v += ystep;
    }
    let tstep = nice_step((t1 - t0) / (plot.width() as f64 / 70.0).max(1.0));
    let mut t = (t0 / tstep).ceil() * tstep;
    while t <= t1 + tstep * 1e-6 {
        painter.text(
            pos2(x_of(t), plot.max.y + 3.0),
            Align2::CENTER_TOP,
            format!("{}s", compact(t)),
            font.clone(),
            theme::TEXT_FAINT,
        );
        t += tstep;
    }

    let pts: Vec<_> = points.iter().map(|&(t, v)| pos2(x_of(t), y_of(v))).collect();
    if pts.len() == 1 {
        painter.circle_filled(pts[0], 3.0, color);
    } else {
        painter.add(Shape::line(pts, Stroke::new(1.5, color)));
    }

    if let Some(p) = resp.hover_pos().filter(|p| plot.expand(4.0).contains(*p)) {
        let t = t0 + ((p.x - plot.min.x) / plot.width()) as f64 * (t1 - t0);
        if let Some((t, v)) = nearest(points, t) {
            let at = pos2(x_of(t), y_of(v));
            painter.line_segment(
                [pos2(at.x, plot.min.y), pos2(at.x, plot.max.y)],
                Stroke::new(1.0, theme::BORDER),
            );
            painter.circle_filled(at, 3.5, color);
            let label = format!("{}  at {:.1}s", compact(v), t);
            let align = if at.x > plot.center().x {
                Align2::RIGHT_TOP
            } else {
                Align2::LEFT_TOP
            };
            let dx = if at.x > plot.center().x { -6.0 } else { 6.0 };
            painter.text(
                pos2(at.x + dx, plot.min.y),
                align,
                label,
                FontId::proportional(11.5),
                theme::TEXT,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_numbers() {
        assert_eq!(compact(0.0), "0");
        assert_eq!(compact(7.25), "7.25");
        assert_eq!(compact(950.0), "950");
        assert_eq!(compact(12_500.0), "12.5k");
        assert_eq!(compact(3_000_000.0), "3M");
        assert_eq!(compact(-42.5), "-42.5");
    }

    #[test]
    fn y_range_starts_at_zero_and_rounds_up() {
        assert_eq!(y_range(&[(0.0, 3.0), (1.0, 97.0)]), (0.0, 100.0));
        assert_eq!(y_range(&[(0.0, 5.0), (1.0, 5.0)]).0, 0.0);
        assert_eq!(y_range(&[(0.0, 0.0)]), (0.0, 1.0));
        assert_eq!(y_range(&[(0.0, -4.0), (1.0, 2.0)]).0, -4.0);
    }

    #[test]
    fn nearest_point() {
        let p = [(0.0, 1.0), (1.0, 2.0), (3.0, 5.0)];
        assert_eq!(nearest(&p, 1.9), Some((1.0, 2.0)));
        assert_eq!(nearest(&p, 9.0), Some((3.0, 5.0)));
        assert_eq!(nearest(&[], 1.0), None);
    }
}
