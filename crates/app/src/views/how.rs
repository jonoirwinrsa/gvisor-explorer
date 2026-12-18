use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke,
    StrokeKind, Ui,
};
use egui_extras::{Column, TableBuilder};
use gx_analysis::host::Comparison;
use gx_model::Runtime;

use crate::data::Loaded;
use crate::format::{format_count, format_ns};
use crate::help;
use crate::help::Tip;
use crate::nav::{Nav, Tab};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Component {
    App,
    Platform,
    Sentry,
    Netstack,
    Gofer,
    Host,
}

impl Component {
    fn title(self, flags: &Flags) -> String {
        match self {
            Component::App => "Your app".into(),
            Component::Platform => format!("Platform: {}", flags.platform),
            Component::Sentry => "Sentry (gVisor's kernel)".into(),
            Component::Netstack => "netstack".into(),
            Component::Gofer => {
                if flags.directfs {
                    "Gofer + directfs".into()
                } else {
                    "Gofer".into()
                }
            }
            Component::Host => "Host Linux kernel".into(),
        }
    }

    fn subtitle(self, flags: &Flags) -> &'static str {
        match self {
            Component::App => "a normal Linux program",
            Component::Platform => "catches every syscall",
            Component::Sentry => "implements Linux in Go, in user space",
            Component::Netstack => {
                if flags.host_network {
                    "bypassed: --network=host"
                } else {
                    "TCP/IP inside the Sentry"
                }
            }
            Component::Gofer => "opens host files for the Sentry",
            Component::Host => "only a small seccomp-allowed set",
        }
    }

    fn color(self) -> Color32 {
        match self {
            Component::App => theme::TEXT_DIM,
            Component::Platform => theme::MAGENTA,
            Component::Sentry => theme::ACCENT,
            Component::Netstack => theme::BRIGHT_CYAN,
            Component::Gofer => theme::YELLOW,
            Component::Host => theme::BRIGHT_YELLOW,
        }
    }

    fn text(self) -> &'static str {
        use help::how as h;
        match self {
            Component::App => h::APP,
            Component::Platform => h::PLATFORM,
            Component::Sentry => h::SENTRY,
            Component::Netstack => h::NETSTACK,
            Component::Gofer => h::GOFER,
            Component::Host => h::HOST,
        }
    }

    fn link(self) -> Option<(&'static str, Tab)> {
        match self {
            Component::App => Some(("See the syscalls it made", Tab::Syscalls)),
            Component::Platform => Some(("See platform time in the profile", Tab::Profile)),
            Component::Sentry => Some(("See where the Sentry spends CPU", Tab::Profile)),
            Component::Netstack => Some(("Compare network results", Tab::Performance)),
            Component::Gofer => Some(("Compare disk results", Tab::Performance)),
            Component::Host => None,
        }
    }
}

struct Flags {
    platform: String,
    host_network: bool,
    directfs: bool,
    runc: bool,
}

fn flags(loaded: &Loaded) -> Flags {
    let run = loaded.run();
    let get = |k: &str| run.and_then(|r| r.config.flags.get(k)).map(|s| s.as_str());
    Flags {
        platform: get("platform").unwrap_or("systrap").to_string(),
        host_network: get("network") == Some("host"),
        directfs: get("directfs") != Some("false"),
        runc: run.is_some_and(|r| r.config.runtime == Runtime::Runc),
    }
}

#[derive(Default)]
pub struct HowState {
    pub selected: Option<Component>,
    key: Option<(u64, usize)>,
    cmp: Comparison,
}

fn arrow(painter: &egui::Painter, from: Pos2, to: Pos2, color: Color32, dashed: bool) {
    let stroke = Stroke::new(1.6, color);
    if dashed {
        painter.extend(Shape::dashed_line(&[from, to], stroke, 6.0, 4.0));
    } else {
        painter.line_segment([from, to], stroke);
    }
    let dir = (to - from).normalized();
    let n = vec2(-dir.y, dir.x);
    let tip = to;
    let base = to - dir * 9.0;
    painter.add(Shape::convex_polygon(
        vec![tip, base + n * 4.5, base - n * 4.5],
        color,
        Stroke::NONE,
    ));
}

fn edge(a: Rect, b: Rect) -> (Pos2, Pos2) {
    let (lo, hi) = (a.min.x.max(b.min.x), a.max.x.min(b.max.x));
    if hi - lo > 20.0 && (a.max.y < b.min.y || b.max.y < a.min.y) {
        let x = (lo + hi) / 2.0;
        let (ya, yb) = if a.max.y < b.min.y {
            (a.max.y + 3.0, b.min.y - 3.0)
        } else {
            (a.min.y - 3.0, b.max.y + 3.0)
        };
        return (pos2(x, ya), pos2(x, yb));
    }
    let ca = a.center();
    let cb = b.center();
    let clip = |r: Rect, from: Pos2, to: Pos2| {
        let d = to - from;
        let tx = if d.x.abs() > 1e-3 {
            (r.width() / 2.0) / d.x.abs()
        } else {
            f32::INFINITY
        };
        let ty = if d.y.abs() > 1e-3 {
            (r.height() / 2.0) / d.y.abs()
        } else {
            f32::INFINITY
        };
        from + d * tx.min(ty)
    };
    (
        clip(a, ca, cb) + (cb - ca).normalized() * 3.0,
        clip(b, cb, ca) - (cb - ca).normalized() * 3.0,
    )
}

fn layout(rect: Rect) -> ([(Component, Rect); 6], Rect, f32) {
    let w = rect.width();
    let bw = (w - 60.0) / 3.0;
    let col = |i: f32| rect.min.x + 20.0 + i * (bw + 10.0);
    let r = |x: f32, y: f32, ww: f32, hh: f32| Rect::from_min_size(pos2(x, rect.min.y + y), vec2(ww, hh));
    let sandbox = Rect::from_min_max(
        pos2(rect.min.x + 10.0, rect.min.y + 92.0),
        pos2(rect.max.x - 50.0, rect.min.y + 348.0),
    );
    let inner = sandbox.max.x - 10.0 - col(0.0);
    let boxes = [
        (Component::App, r(col(1.0), 18.0, bw, 52.0)),
        (Component::Platform, r(col(1.0), 104.0, bw, 52.0)),
        (Component::Sentry, r(col(0.0), 190.0, inner, 62.0)),
        (Component::Netstack, r(col(0.0), 286.0, bw, 52.0)),
        (Component::Gofer, r(col(1.0), 286.0, bw, 52.0)),
        (Component::Host, r(col(0.0), 366.0, w - 40.0, 48.0)),
    ];
    (boxes, sandbox, bw)
}

fn diagram(ui: &mut Ui, f: &Flags, state: &mut HowState) {
    let w = ui.available_width().min(760.0);
    let h = 430.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(6), theme::TREEMAP_BG);
    let (boxes, sandbox, bw) = layout(rect);
    let col = |i: f32| rect.min.x + 20.0 + i * (bw + 10.0);
    let get = |c: Component| boxes.iter().find(|b| b.0 == c).map(|b| b.1).unwrap_or(rect);
    let fade = |c: Component, base: Color32| {
        let off = f.runc && c != Component::App && c != Component::Host
            || (c == Component::Netstack && f.host_network);
        if off {
            theme::mix(theme::BG, base, 0.35)
        } else {
            base
        }
    };

    let arrows: Vec<(Component, Component, Option<Rect>)> = vec![
        (Component::App, Component::Platform, None),
        (Component::Platform, Component::Sentry, None),
        (Component::Sentry, Component::Netstack, None),
        (Component::Sentry, Component::Gofer, None),
    ];
    for (a, b, _) in &arrows {
        let (p, q) = edge(get(*a), get(*b));
        arrow(&painter, p, q, fade(*b, theme::TEXT_DIM), false);
    }
    let sentry = get(Component::Sentry);
    let host = get(Component::Host);
    let direct = pos2(col(2.0) + bw / 2.0, sentry.max.y + 3.0);
    arrow(
        &painter,
        direct,
        pos2(direct.x, host.min.y - 3.0),
        fade(Component::Sentry, theme::TEXT_DIM),
        false,
    );
    for c in [Component::Netstack, Component::Gofer] {
        let b = get(c);
        arrow(
            &painter,
            pos2(b.center().x, b.max.y + 3.0),
            pos2(b.center().x, host.min.y - 3.0),
            fade(c, theme::TEXT_DIM),
            false,
        );
    }
    let app = get(Component::App);
    let runc_from = pos2(app.max.x + 3.0, app.center().y);
    let runc_to = pos2(rect.max.x - 34.0, host.min.y - 3.0);
    let corner = pos2(runc_to.x, runc_from.y);
    let runc_col = if f.runc {
        theme::BRIGHT_YELLOW
    } else {
        theme::TEXT_FAINT
    };
    painter.extend(Shape::dashed_line(
        &[runc_from, corner],
        Stroke::new(1.4, runc_col),
        6.0,
        4.0,
    ));
    arrow(&painter, corner, runc_to, runc_col, true);
    painter.text(
        corner + vec2(-6.0, 14.0),
        Align2::RIGHT_TOP,
        "runc: straight to the host",
        FontId::proportional(11.0),
        runc_col,
    );
    painter.text(
        pos2(
            app.center().x + 8.0,
            (app.max.y + get(Component::Platform).min.y) / 2.0,
        ),
        Align2::LEFT_CENTER,
        "syscall",
        FontId::proportional(11.0),
        theme::TEXT_FAINT,
    );
    painter.text(
        pos2(direct.x + 8.0, (sentry.max.y + host.min.y) / 2.0),
        Align2::LEFT_CENTER,
        "a few host syscalls",
        FontId::proportional(11.0),
        theme::TEXT_FAINT,
    );
    painter.rect_stroke(
        sandbox,
        CornerRadius::same(8),
        Stroke::new(1.0, fade(Component::Sentry, theme::BORDER)),
        StrokeKind::Outside,
    );
    painter.text(
        pos2(sandbox.min.x + 8.0, sandbox.min.y + 4.0),
        Align2::LEFT_TOP,
        "gVisor sandbox (runsc)",
        FontId::proportional(11.0),
        fade(Component::Sentry, theme::TEXT_FAINT),
    );

    for (c, b) in boxes {
        let id = ui.id().with(("how-box", c as u8));
        let resp = ui.interact(b, id, Sense::click());
        let resp = help::clickable(resp).tip(c.text());
        if resp.clicked() {
            state.selected = Some(c);
        }
        let base = fade(c, c.color());
        let selected = state.selected == Some(c);
        let fill = if resp.hovered() || selected {
            theme::mix(theme::CARD, base, 0.25)
        } else {
            theme::CARD
        };
        painter.rect_filled(b, CornerRadius::same(6), fill);
        painter.rect_stroke(
            b,
            CornerRadius::same(6),
            Stroke::new(if selected { 2.0 } else { 1.2 }, base),
            StrokeKind::Inside,
        );
        painter.text(
            pos2(b.center().x, b.center().y - 8.0),
            Align2::CENTER_CENTER,
            c.title(f),
            FontId::proportional(14.0),
            base,
        );
        painter.text(
            pos2(b.center().x, b.center().y + 11.0),
            Align2::CENTER_CENTER,
            c.subtitle(f),
            FontId::proportional(11.0),
            theme::TEXT_DIM,
        );
    }
}

fn rate(r: Option<f64>) -> String {
    r.map(|v| format!("{} per second", format_count(v.round() as u64)))
        .unwrap_or_else(|| "no timing".into())
}

pub fn show(ui: &mut Ui, loaded: &Loaded, state: &mut HowState, nav: &mut Nav) {
    let key = (loaded.id, loaded.run);
    if state.key != Some(key) {
        let host = loaded
            .run()
            .and_then(|r| r.host_strace.as_ref())
            .map(|t| t.events.as_slice())
            .unwrap_or(&[]);
        state.cmp = gx_analysis::host::compare(loaded.events(), host);
        state.key = Some(key);
    }
    let f = flags(loaded);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    diagram(ui, &f, state);
                });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width().min(460.0));
                    match state.selected {
                        None => {
                            ui.label(RichText::new("How a syscall travels").size(18.0).strong());
                            help::rich(ui, help::how::OVERVIEW);
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Click a box to learn what it does.").color(theme::TEXT_FAINT),
                            );
                        }
                        Some(c) => {
                            ui.label(RichText::new(c.title(&f)).size(18.0).strong().color(c.color()));
                            help::rich(ui, c.text());
                            if let Some((label, tab)) = c.link() {
                                ui.add_space(6.0);
                                if help::clickable(ui.link(label)).clicked() {
                                    nav.goto = Some(tab);
                                }
                            }
                            if c == Component::Host {
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("The comparison below is the data for this box.")
                                        .color(theme::TEXT_FAINT),
                                );
                            }
                        }
                    }
                    if f.runc {
                        ui.add_space(8.0);
                        ui.colored_label(theme::BRIGHT_YELLOW, help::how::RUNC);
                    }
                });
            });
            ui.add_space(12.0);
            headline(ui, &state.cmp, nav);
        });
}

fn headline(ui: &mut Ui, c: &Comparison, nav: &mut Nav) {
    use help::how as h;
    if c.app_calls == 0 && c.host_calls == 0 {
        ui.weak(
            "This run has no syscall traces. Pick the traced runsc run at the top to see the comparison.",
        );
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("The app made").size(16.0));
        ui.label(
            RichText::new(format_count(c.app_calls))
                .size(16.0)
                .strong()
                .color(theme::ACCENT),
        );
        ui.label(RichText::new("syscalls").size(16.0));
        ui.label(RichText::new(format!("({})", rate(c.app_rate()))).color(theme::TEXT_DIM));
        ui.label(RichText::new("; the Sentry made").size(16.0));
        ui.label(
            RichText::new(format_count(c.host_calls))
                .size(16.0)
                .strong()
                .color(theme::BRIGHT_YELLOW),
        );
        ui.label(RichText::new("host syscalls").size(16.0));
        ui.label(RichText::new(format!("({})", rate(c.host_rate()))).color(theme::TEXT_DIM));
        help::info_sized(ui, h::HEADLINE, 420.0);
    });
    ui.label(
        RichText::new(format!(
            "App trace covers {}, host trace covers {}.",
            format_ns(c.app_span_ns),
            format_ns(c.host_span_ns)
        ))
        .color(theme::TEXT_FAINT),
    );
    ui.add_space(6.0);
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(520.0);
            help::heading(ui, "By family", h::FAMILIES);
            TableBuilder::new(ui)
                .id_salt("how-families")
                .striped(true)
                .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                .vscroll(false)
                .column(Column::exact(170.0))
                .column(Column::exact(110.0))
                .column(Column::exact(120.0))
                .column(Column::remainder())
                .header(22.0, |mut hd| {
                    hd.col(|ui| super::col_header(ui, "Family", help::syscalls::FAMILY));
                    hd.col(|ui| super::col_header_right(ui, "App calls", h::APP_CALLS));
                    hd.col(|ui| super::col_header_right(ui, "Host calls", h::HOST_CALLS));
                    hd.col(|ui| {
                        ui.label("");
                    });
                })
                .body(|mut body| {
                    for fam in &c.families {
                        body.row(20.0, |mut row| {
                            row.col(|ui| {
                                let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                                ui.painter()
                                    .circle_filled(r.center(), 4.0, theme::family_color(fam.family));
                                ui.label(fam.family.label());
                            });
                            row.col(|ui| super::right(ui, format_count(fam.app)));
                            row.col(|ui| super::right(ui, format_count(fam.host)));
                            row.col(|_| {});
                        });
                    }
                });
        });
        ui.add_space(16.0);
        ui.vertical(|ui| {
            help::heading(ui, "Top host syscalls", h::HOST_TOP);
            for (name, n) in c.host_top.iter().take(12) {
                ui.horizontal(|ui| {
                    ui.monospace(name);
                    ui.label(RichText::new(format_count(*n)).color(theme::TEXT_DIM));
                });
            }
            if c.host_top.is_empty() {
                ui.weak("No host strace in this run.");
            }
            ui.add_space(6.0);
            if help::clickable(ui.link("See the app's syscalls")).clicked() {
                nav.goto = Some(Tab::Syscalls);
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stacked_boxes_get_straight_arrows() {
        let top = Rect::from_min_size(pos2(100.0, 0.0), vec2(200.0, 50.0));
        let wide = Rect::from_min_size(pos2(0.0, 100.0), vec2(600.0, 50.0));
        let (p, q) = edge(top, wide);
        assert_eq!((p.x, q.x), (200.0, 200.0));
        assert_eq!((p.y, q.y), (53.0, 97.0));
        let (p, q) = edge(wide, top);
        assert_eq!((p.x, p.y, q.y), (200.0, 97.0, 53.0));
        let side = Rect::from_min_size(pos2(700.0, 100.0), vec2(100.0, 50.0));
        let (p, q) = edge(top, side);
        assert!(p.x != q.x);
    }

    #[test]
    fn sandboxed_boxes_sit_inside_the_sandbox() {
        for w in [500.0, 760.0] {
            let rect = Rect::from_min_size(pos2(5.0, 7.0), vec2(w, 430.0));
            let (boxes, sandbox, _) = layout(rect);
            for (c, b) in boxes {
                let inside = sandbox.contains_rect(b);
                match c {
                    Component::Platform | Component::Sentry | Component::Netstack | Component::Gofer => {
                        assert!(inside, "{c:?} {b:?} outside {sandbox:?}")
                    }
                    Component::App | Component::Host => assert!(!inside, "{c:?} inside sandbox"),
                }
                assert!(rect.contains_rect(b));
            }
        }
    }
}
