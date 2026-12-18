use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{CornerRadius, Frame, Margin, RichText, Ui};
use gx_model::Bundle;

use crate::data::Loaded;
use crate::help;
use crate::jobs::{self, JobKind, Msg};
use crate::nav::Nav;
use crate::style;
use crate::theme;
use crate::ui::{side_panel, summary, topbar};
use crate::views::syscalls;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Syscalls,
}

impl Tab {
    const ALL: [(Tab, &'static str); 1] = [(Tab::Syscalls, "Syscalls")];
}

pub enum Startup {
    None,
    Demo,
    Open(PathBuf),
}

struct Running {
    rx: Receiver<Msg>,
    status: String,
}

pub struct ExplorerApp {
    top: topbar::TopBar,
    loaded: Option<Loaded>,
    nav: Nav,
    tab: Tab,
    syscalls: syscalls::SyscallsState,
    running: Option<Running>,
    error: Option<String>,
    next_id: u64,
    details_open: bool,
    window_title: String,
}

impl ExplorerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, startup: Startup) -> Self {
        Self::create(&cc.egui_ctx, startup)
    }

    fn create(ctx: &egui::Context, startup: Startup) -> Self {
        style::apply(ctx);
        let mut app = Self {
            top: topbar::TopBar::default(),
            loaded: None,
            nav: Nav::default(),
            tab: Tab::Syscalls,
            syscalls: syscalls::SyscallsState::default(),
            running: None,
            error: None,
            next_id: 1,
            details_open: true,
            window_title: String::new(),
        };
        let ctx = ctx.clone();
        match startup {
            Startup::None => {}
            Startup::Demo => app.start(&ctx, JobKind::Demo),
            Startup::Open(p) => app.start(&ctx, JobKind::Open(p)),
        }
        app
    }

    fn start(&mut self, ctx: &egui::Context, kind: JobKind) {
        self.error = None;
        self.running = Some(Running {
            rx: jobs::spawn(kind, ctx.clone()),
            status: "Starting…".into(),
        });
    }

    fn install(&mut self, bundle: Bundle) {
        let id = self.next_id;
        self.next_id += 1;
        self.nav = Nav::default();
        self.syscalls.reset();
        self.loaded = Some(Loaded::new(id, bundle));
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(run) = &mut self.running else { return };
        let mut done = None;
        loop {
            match run.rx.try_recv() {
                Ok(Msg::Status(s)) => run.status = s,
                Ok(Msg::Done(r)) => {
                    done = Some(r);
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    done = Some(Err("background loader exited unexpectedly".into()));
                    break;
                }
            }
        }
        if let Some(r) = done {
            self.running = None;
            match r {
                Ok(b) => self.install(*b),
                Err(e) => self.error = Some(e),
            }
            ctx.request_repaint();
        }
    }

    fn handle_drops(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(path) = dropped.into_iter().find_map(|f| f.path) {
            let dir = if path.is_file() {
                path.parent().map(PathBuf::from).unwrap_or(path)
            } else {
                path
            };
            self.start(ctx, JobKind::Open(dir));
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match &self.loaded {
            Some(l) => format!("gVisor Explorer — {}", l.bundle.name),
            None => "gVisor Explorer".to_string(),
        };
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    fn error_banner(&mut self, ui: &mut Ui) {
        let Some(err) = self.error.clone() else { return };
        Frame::new()
            .fill(theme::ERROR_BG)
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(RichText::new(err).color(theme::WARN)).wrap());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Dismiss").clicked() {
                            self.error = None;
                        }
                    });
                });
            });
        ui.add_space(4.0);
    }
}

impl eframe::App for ExplorerApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame_ui(ui);
    }
}

impl ExplorerApp {
    fn frame_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        self.handle_drops(&ctx);
        self.update_title(&ctx);

        help::glossary_window(&ctx, &mut self.top.show_help);

        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(6.0);
            let status = self.running.as_ref().map(|r| r.status.as_str());
            match topbar::show(ui, &mut self.top, self.loaded.as_ref(), status) {
                Some(topbar::Action::Open(p)) => self.start(&ctx, JobKind::Open(p)),
                Some(topbar::Action::Demo) => self.start(&ctx, JobKind::Demo),
                Some(topbar::Action::SelectRun(i)) => {
                    if let Some(l) = &mut self.loaded {
                        l.run = i;
                        self.nav = Nav::default();
                    }
                }
                None => {}
            }
            ui.add_space(6.0);
        });

        let Some(loaded) = self.loaded.take() else {
            egui::CentralPanel::default().show(ui, |ui| {
                self.error_banner(ui);
                ui.add_space(80.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("See how gVisor runs a container").size(26.0).strong());
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(
                            "Open a capture bundle made by capture/capture.sh, drop one onto the window, or open the demo.",
                        )
                        .color(theme::TEXT_DIM),
                    );
                    ui.add_space(12.0);
                    if self.running.is_none() && help::clickable(ui.button("Open the demo capture")).clicked() {
                        self.start(&ctx, JobKind::Demo);
                    }
                });
            });
            return;
        };

        egui::Panel::top("summary").show(ui, |ui| {
            ui.add_space(6.0);
            summary::show(ui, &loaded);
            ui.add_space(6.0);
        });

        self.syscalls.refresh(&loaded);
        side_panel::toggle_shortcut(&ctx, &mut self.details_open);
        side_panel::side_panel(ui, &mut self.details_open, &loaded, &self.syscalls, &mut self.nav);

        egui::CentralPanel::default().show(ui, |ui| {
            self.error_banner(ui);
            ui.horizontal(|ui| {
                let mut intro = "";
                for (t, name) in Tab::ALL {
                    ui.selectable_value(&mut self.tab, t, name);
                    if t == self.tab {
                        intro = help::intro_text(name);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    help::info_sized(ui, intro, 460.0);
                });
            });
            ui.separator();
            match self.tab {
                Tab::Syscalls => syscalls::show(ui, &loaded, &mut self.syscalls, &mut self.nav),
            }
        });
        self.loaded = Some(loaded);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    fn demo_app(ctx: &egui::Context) -> ExplorerApp {
        let mut app = ExplorerApp::create(ctx, Startup::None);
        app.install(crate::demo::bundle().unwrap());
        app
    }

    fn harness(size: egui::Vec2) -> Harness<'static, Option<ExplorerApp>> {
        Harness::builder().with_size(size).build_ui_state(
            |ui, app: &mut Option<ExplorerApp>| {
                let ctx = ui.ctx().clone();
                app.get_or_insert_with(|| demo_app(&ctx)).frame_ui(ui);
            },
            None,
        )
    }

    #[test]
    fn demo_shows_syscalls_and_selecting_a_row_fills_details() {
        let mut h = harness(egui::vec2(1400.0, 900.0));
        h.run();
        h.get_by_label("Syscalls");
        h.state_mut().as_mut().unwrap().syscalls.search = "perf".into();
        h.run();
        h.get_all_by_label("perf_event_open").next().unwrap().hover();
        h.run();
        h.get_all_by_label("perf_event_open").next().unwrap().click();
        h.run();
        let app = h.state().as_ref().unwrap();
        assert_eq!(
            app.nav.selected,
            Some(crate::nav::Selection::Syscall("perf_event_open".into()))
        );
        assert!(h
            .query_by_label("Compatibility reference on gvisor.dev")
            .is_some());
    }

    #[test]
    #[ignore = "writes PNGs; run with GX_SHOT_DIR=<dir> cargo test -p gvisor-explorer -- --ignored screenshots"]
    fn screenshots() {
        let dir = std::path::PathBuf::from(std::env::var("GX_SHOT_DIR").expect("set GX_SHOT_DIR"));
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .with_pixels_per_point(2.0)
            .wgpu()
            .build_ui_state(
                |ui, app: &mut Option<ExplorerApp>| {
                    let ctx = ui.ctx().clone();
                    app.get_or_insert_with(|| demo_app(&ctx)).frame_ui(ui);
                },
                None,
            );
        h.run();
        h.render().unwrap().save(dir.join("syscalls.png")).unwrap();
        h.state_mut().as_mut().unwrap().nav.selected = Some(crate::nav::Selection::Syscall("openat".into()));
        h.run();
        h.render()
            .unwrap()
            .save(dir.join("syscalls-selected.png"))
            .unwrap();
    }
}
