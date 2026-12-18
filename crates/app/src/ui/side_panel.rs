use crate::help::Tip;
use egui::{Frame, Margin, RichText, Ui};

use crate::data::Loaded;
use crate::nav::Nav;
use crate::theme;
use crate::views::blocked::BlockedState;
use crate::views::details;
use crate::views::syscalls::SyscallsState;

const TOGGLE_ID: &str = "details-toggle";

pub fn toggle_shortcut(ctx: &egui::Context, open: &mut bool) {
    if !ctx.egui_wants_keyboard_input()
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::I))
    {
        *open = !*open;
    }
}

fn toggle_button(ui: &mut Ui, open: bool) -> bool {
    let (glyph, hint) = if open {
        ("›", "Hide details (⌘I)")
    } else {
        ("‹", "Show details (⌘I)")
    };
    ui.push_id(TOGGLE_ID, |ui| {
        ui.add(egui::Button::new(RichText::new(glyph).size(15.0).strong()).small())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .tip(hint)
            .clicked()
    })
    .inner
}

pub fn side_panel(
    ui: &mut Ui,
    open: &mut bool,
    loaded: &Loaded,
    sys: &SyscallsState,
    blocked: &BlockedState,
    nav: &mut Nav,
) {
    if !*open {
        egui::Panel::right("details-strip")
            .exact_size(22.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(theme::PANEL)
                    .inner_margin(Margin::symmetric(2, 6)),
            )
            .show(ui, |ui| {
                if toggle_button(ui, false) {
                    *open = true;
                }
            });
        return;
    }
    egui::Panel::right("details")
        .default_size(360.0)
        .min_size(280.0)
        .resizable(true)
        .show(ui, |ui| {
            if toggle_button(ui, true) {
                *open = false;
            }
            details::show(ui, loaded, sys, blocked, nav);
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style;
    use egui_kittest::kittest::Queryable;

    const HINT: &str =
        "Click a syscall, blocked call, flame graph frame, benchmark or metric to see its details here.";

    struct S {
        open: bool,
        loaded: Loaded,
        sys: SyscallsState,
        blocked: BlockedState,
        nav: Nav,
    }

    fn harness() -> egui_kittest::Harness<'static, S> {
        let loaded = Loaded::new(1, crate::demo::bundle().unwrap());
        let mut sys = SyscallsState::default();
        sys.refresh(&loaded);
        let s = S {
            open: true,
            loaded,
            sys,
            blocked: BlockedState::default(),
            nav: Nav::default(),
        };
        egui_kittest::Harness::new_ui_state(
            |ui, s: &mut S| {
                style::apply(ui.ctx());
                toggle_shortcut(&ui.ctx().clone(), &mut s.open);
                side_panel(ui, &mut s.open, &s.loaded, &s.sys, &s.blocked, &mut s.nav);
            },
            s,
        )
    }

    #[test]
    fn details_panel_collapses_and_reopens() {
        let mut h = harness();
        h.run();
        h.get_by_label(HINT);
        h.get_by_label("›").click();
        h.run();
        assert!(h.query_by_label(HINT).is_none());
        assert!(!h.state().open);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::I);
        h.run();
        assert!(h.state().open);
        h.get_by_label(HINT);
    }

    #[test]
    fn selected_syscall_shows_support_and_note() {
        let mut h = harness();
        h.state_mut().nav.selected = Some(crate::nav::Selection::Syscall("perf_event_open".into()));
        h.run();
        h.get_by_label("Unsupported");
        assert!(h.query_all_by_label_contains("perf counters").count() >= 1);
        assert!(h.query_all_by_label_contains("ENODEV").count() >= 1);
    }
}
