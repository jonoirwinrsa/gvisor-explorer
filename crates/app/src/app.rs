use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};

use egui::{CornerRadius, Frame, Margin, RichText, Ui};
use gx_model::Bundle;

use crate::data::Loaded;
use crate::data::RunExtras;
use crate::help;
use crate::jobs::{self, JobKind, Msg};
use crate::nav::{Nav, Tab};
use crate::style;
use crate::theme;
use crate::ui::{side_panel, summary, topbar};
use crate::views::{blocked, checkpoint, how, metrics, perf, profile, syscalls};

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
    how: how::HowState,
    blocked: blocked::BlockedState,
    perf: perf::PerfState,
    profile: profile::ProfileState,
    metrics: metrics::MetricsState,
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
            tab: Tab::HowItWorks,
            syscalls: syscalls::SyscallsState::default(),
            how: how::HowState::default(),
            blocked: blocked::BlockedState::default(),
            perf: perf::PerfState::default(),
            profile: profile::ProfileState::default(),
            metrics: metrics::MetricsState::default(),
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

    fn install(&mut self, bundle: Bundle, extras: Vec<RunExtras>) {
        let id = self.next_id;
        self.next_id += 1;
        self.nav = Nav::default();
        self.syscalls.reset();
        self.how = how::HowState::default();
        self.blocked = blocked::BlockedState::default();
        self.perf = perf::PerfState::default();
        self.profile = profile::ProfileState::default();
        self.loaded = Some(Loaded::with_extras(id, bundle, extras));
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
                Ok(b) => {
                    let (bundle, extras) = *b;
                    self.install(bundle, extras)
                }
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
        self.blocked.refresh(&loaded);
        side_panel::toggle_shortcut(&ctx, &mut self.details_open);
        side_panel::side_panel(
            ui,
            &mut self.details_open,
            &loaded,
            &self.syscalls,
            &self.blocked,
            &mut self.nav,
        );

        egui::CentralPanel::default().show(ui, |ui| {
            self.error_banner(ui);
            ui.horizontal(|ui| {
                for t in Tab::ALL {
                    ui.selectable_value(&mut self.tab, t, t.label());
                }
                let intro = help::intro_text(self.tab);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    help::info_sized(ui, intro, 460.0);
                });
            });
            ui.separator();
            match self.tab {
                Tab::HowItWorks => how::show(ui, &loaded, &mut self.how, &mut self.nav),
                Tab::Syscalls => syscalls::show(ui, &loaded, &mut self.syscalls, &mut self.nav),
                Tab::Blocked => blocked::show(ui, &loaded, &mut self.blocked, &mut self.nav),
                Tab::Profile => profile::show(ui, &loaded, &mut self.profile, &mut self.nav),
                Tab::Performance => perf::show(ui, &loaded, &mut self.perf, &mut self.nav),
                Tab::Metrics => metrics::show(ui, &loaded, &mut self.metrics, &mut self.nav),
                Tab::Checkpoint => checkpoint::show(ui, &loaded),
            }
        });
        let mut loaded = loaded;
        if let Some(t) = self.nav.goto.take() {
            self.tab = t;
        }
        if let Some(r) = self.nav.goto_run.take() {
            if r < loaded.bundle.runs.len() {
                loaded.run = r;
            }
        }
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
        let b = crate::demo::bundle().unwrap();
        let (extras, _) = crate::data::build_extras(&b);
        app.install(b, extras);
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
        h.state_mut().as_mut().unwrap().tab = Tab::Syscalls;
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
        let shots: Vec<(Tab, Option<crate::nav::Selection>, &str)> = vec![
            (Tab::HowItWorks, None, "how"),
            (
                Tab::Syscalls,
                Some(crate::nav::Selection::Syscall("openat".into())),
                "syscalls",
            ),
            (
                Tab::Blocked,
                Some(crate::nav::Selection::Blocked("perf_event_open".into())),
                "blocked",
            ),
            (Tab::Profile, None, "profile"),
            (Tab::Performance, None, "performance"),
            (
                Tab::Metrics,
                Some(crate::nav::Selection::Metric("runsc_fs_opens".into())),
                "metrics",
            ),
            (Tab::Checkpoint, None, "checkpoint"),
        ];
        for (tab, sel, name) in shots {
            let app = h.state_mut().as_mut().unwrap();
            app.tab = tab;
            app.nav.selected = sel;
            if tab == Tab::HowItWorks {
                app.how.selected = Some(how::Component::Platform);
            }
            h.run();
            h.run();
            h.render().unwrap().save(dir.join(format!("{name}.png"))).unwrap();
        }
    }
}

#[cfg(test)]
mod tab_tests {
    use super::*;
    use egui_kittest::Harness;

    #[test]
    fn every_tab_renders_the_demo_without_panicking() {
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .build_ui_state(
                |ui, app: &mut Option<ExplorerApp>| {
                    let ctx = ui.ctx().clone();
                    app.get_or_insert_with(|| {
                        let mut a = ExplorerApp::create(&ctx, Startup::None);
                        let b = crate::demo::bundle().unwrap();
                        let (x, _) = crate::data::build_extras(&b);
                        a.install(b, x);
                        a
                    })
                    .frame_ui(ui);
                },
                None,
            );
        for t in Tab::ALL {
            h.state_mut().as_mut().unwrap().tab = t;
            h.run();
        }
        for r in 0..h
            .state()
            .as_ref()
            .unwrap()
            .loaded
            .as_ref()
            .unwrap()
            .bundle
            .runs
            .len()
        {
            h.state_mut().as_mut().unwrap().loaded.as_mut().unwrap().run = r;
            for t in Tab::ALL {
                h.state_mut().as_mut().unwrap().tab = t;
                h.run();
            }
        }
    }
}

#[cfg(test)]
mod timeline_tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    #[test]
    fn configuration_buttons_switch_run() {
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .build_ui_state(
                |ui, app: &mut Option<ExplorerApp>| {
                    let ctx = ui.ctx().clone();
                    app.get_or_insert_with(|| {
                        let mut a = ExplorerApp::create(&ctx, Startup::None);
                        let b = crate::demo::bundle().unwrap();
                        let (x, _) = crate::data::build_extras(&b);
                        a.install(b, x);
                        a
                    })
                    .frame_ui(ui);
                },
                None,
            );
        h.run();
        h.get_by_label("runc").click();
        h.run();
        let l = h.state().as_ref().unwrap().loaded.as_ref().unwrap();
        assert_eq!(l.bundle.runs[l.run].id, "runc");
        h.get_by_label("runsc --platform=kvm (skipped)");
    }

    #[test]
    fn reset_zoom_button_restores_full_span() {
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .build_ui_state(
                |ui, app: &mut Option<ExplorerApp>| {
                    let ctx = ui.ctx().clone();
                    app.get_or_insert_with(|| {
                        let mut a = ExplorerApp::create(&ctx, Startup::None);
                        let b = crate::demo::bundle().unwrap();
                        let (x, _) = crate::data::build_extras(&b);
                        a.install(b, x);
                        a.tab = Tab::Syscalls;
                        a
                    })
                    .frame_ui(ui);
                },
                None,
            );
        h.run();
        let r = h.get_by_label("Reset zoom").rect();
        h.hover_at(egui::pos2(r.center().x + 300.0, r.max.y + 60.0));
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, 400.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
        for _ in 0..30 {
            h.step();
        }
        let tl = |h: &Harness<'static, Option<ExplorerApp>>| {
            let t = &h.state().as_ref().unwrap().syscalls.timeline;
            (t.view(), t.span())
        };
        let (view, span) = tl(&h);
        assert!(
            view.1 - view.0 < span * 0.5,
            "zoom did not apply: {view:?} of {span}"
        );
        h.get_by_label("Reset zoom").click();
        h.run();
        let (view, span) = tl(&h);
        assert_eq!(view, (0.0, span));
    }
}

#[cfg(test)]
mod metric_graph_tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    #[test]
    fn clicking_a_counter_shows_rate_and_total_graphs() {
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .build_ui_state(
                |ui, app: &mut Option<ExplorerApp>| {
                    let ctx = ui.ctx().clone();
                    app.get_or_insert_with(|| {
                        let mut a = ExplorerApp::create(&ctx, Startup::None);
                        let b = crate::demo::bundle().unwrap();
                        let (x, _) = crate::data::build_extras(&b);
                        a.install(b, x);
                        a.tab = Tab::Metrics;
                        a
                    })
                    .frame_ui(ui);
                },
                None,
            );
        h.run();
        h.get_by_label("runsc_fs_opens").click();
        h.run();
        h.run();
        assert!(matches!(
            &h.state().as_ref().unwrap().nav.selected,
            Some(crate::nav::Selection::Metric(n)) if n == "runsc_fs_opens"
        ));
        h.get_by_label("Per second");
        h.get_by_label("Running total");
    }
}

#[cfg(test)]
mod fixture_tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures")
                .join(name),
        )
        .unwrap()
    }

    fn bundle() -> Bundle {
        let mut src = gx_bundle::MemSource::default();
        let mut put = |k: &str, v: Vec<u8>| {
            src.files.insert(k.to_string(), v);
        };
        put(
            "manifest.json",
            br#"{"version":1,"runs":["runc","runsc"]}"#.to_vec(),
        );
        put("syscalls.json", fixture("runsc-syscalls.json"));
        put(
            "runs/runc/config.json",
            br#"{"runtime":"runc","label":"runc"}"#.to_vec(),
        );
        put(
            "runs/runsc/config.json",
            br#"{"runtime":"runsc","label":"runsc","flags":{"platform":"systrap"}}"#.to_vec(),
        );
        for f in [
            "fio-randread.json",
            "fio-seqwrite.json",
            "iperf3-host.json",
            "syscall.json",
            "netlat.json",
        ] {
            put(&format!("runs/runc/bench/{f}"), fixture(&format!("bench/{f}")));
            put(&format!("runs/runsc/bench/{f}"), fixture(&format!("bench/{f}")));
        }
        put("runs/runsc/probe.json", fixture("bench/probe.json"));
        put("runs/runsc/cpu.pprof", fixture("cpu-runsc.pprof"));
        put("runs/runsc/metrics.txt", fixture("metrics.txt"));
        put("runs/runsc/strace.log", fixture("runsc-strace.log"));
        gx_bundle::load(&src, "fixtures").unwrap()
    }

    #[test]
    fn profile_performance_and_metrics_render_from_fixtures() {
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .build_ui_state(
                |ui, app: &mut Option<ExplorerApp>| {
                    let ctx = ui.ctx().clone();
                    app.get_or_insert_with(|| {
                        let mut a = ExplorerApp::create(&ctx, Startup::None);
                        let b = bundle();
                        let (x, w) = crate::data::build_extras(&b);
                        assert!(w.is_empty(), "{w:?}");
                        a.install(b, x);
                        a
                    })
                    .frame_ui(ui);
                },
                None,
            );
        h.run();
        let app = h.state().as_ref().unwrap();
        let loaded = app.loaded.as_ref().unwrap();
        assert!(matches!(loaded.extras[1].profile, Some(Ok(_))));
        assert!(!loaded.extras[1].metrics.is_empty());
        assert!(!loaded.extras[0].measures.is_empty());
        h.state_mut().as_mut().unwrap().tab = Tab::Performance;
        h.run();
        assert!(h.query_by_label_contains("Overhead against runc").is_some());
        h.state_mut().as_mut().unwrap().tab = Tab::Profile;
        h.run();
        assert!(h.query_by_label_contains("By subsystem").is_some());
        h.state_mut().as_mut().unwrap().tab = Tab::Metrics;
        h.run();
        assert!(h.query_all_by_label_contains("runsc_fs_opens").count() >= 1);
        h.state_mut().as_mut().unwrap().tab = Tab::Blocked;
        h.run();
    }
}
