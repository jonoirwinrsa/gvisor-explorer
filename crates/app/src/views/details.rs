use egui::{RichText, Ui};

use crate::data::Loaded;
use crate::format::{format_count, format_ns};
use crate::help;
use crate::nav::{Nav, Selection};
use crate::theme;
use crate::views::syscalls::SyscallsState;

fn calls(n: u64) -> String {
    if n == 1 {
        "1 call".into()
    } else {
        format!("{} calls", format_count(n))
    }
}

fn kv(ui: &mut Ui, k: &str, v: impl Into<RichText>) {
    ui.label(RichText::new(k).color(theme::TEXT_DIM));
    ui.label(v.into());
    ui.end_row();
}

pub fn show(ui: &mut Ui, loaded: &Loaded, sys: &SyscallsState, nav: &mut Nav) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| match nav.selected.clone() {
            Some(Selection::Syscall(name)) => syscall(ui, loaded, sys, nav, &name),
            Some(Selection::Thread(tid)) => thread(ui, loaded, sys, nav, tid),
            None => run(ui, loaded),
        });
}

fn syscall(ui: &mut Ui, loaded: &Loaded, sys: &SyscallsState, nav: &mut Nav, name: &str) {
    let entry = loaded.bundle.support.get(name);
    let support = loaded.bundle.support.support_of(name);
    ui.label(RichText::new(name).size(18.0).strong().monospace());
    ui.horizontal(|ui| {
        let resp = ui.label(
            RichText::new(support.label())
                .color(theme::support_color(support))
                .strong(),
        );
        help::explain(resp, help::support::text(support));
        if let Some(n) = entry.and_then(|e| e.number) {
            ui.label(RichText::new(format!("#{n} on {}", loaded.arch())).color(theme::TEXT_FAINT));
        }
    });
    ui.label(RichText::new(help::support::text(support)).color(theme::TEXT_DIM));
    if let Some(e) = entry {
        if !e.note.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                help::heading(ui, "gVisor note", help::details::NOTE);
                ui.label(&e.note);
            });
        }
        for u in &e.urls {
            let url = if u.starts_with("http") {
                u.clone()
            } else {
                format!("https://{u}")
            };
            ui.hyperlink_to(u, url);
        }
    }
    ui.hyperlink_to(
        "Compatibility reference on gvisor.dev",
        help::syscall_doc_url(loaded.arch(), name),
    )
    .on_hover_text(help::details::DOCS);
    ui.separator();

    let Some(s) = sys.all.iter().find(|s| s.name == name) else {
        ui.weak("Not called in this run.");
        return;
    };
    egui::Grid::new("sys-stats")
        .num_columns(2)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            kv(ui, "Family", s.family.label());
            kv(ui, "Calls", format_count(s.count));
            kv(ui, "Errors", format_count(s.errors));
            kv(ui, "Total time", format_ns(s.total_ns));
            kv(ui, "Mean", format_ns(s.mean_ns()));
            kv(ui, "Slowest", format_ns(s.max_ns));
        });
    if !s.errnos.is_empty() {
        ui.add_space(6.0);
        ui.strong("Errors returned");
        for (n, c) in &s.errnos {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{n} x{}", format_count(*c))).color(theme::WARN));
                if let Some(t) = help::errno_text(n) {
                    ui.label(RichText::new(t).color(theme::TEXT_DIM));
                }
            });
        }
    }

    let events = loaded.events();
    let mut by_tid: Vec<(u32, u64)> = Vec::new();
    for e in events.iter().filter(|e| e.name == name) {
        match by_tid.iter_mut().find(|x| x.0 == e.tid) {
            Some(x) => x.1 += 1,
            None => by_tid.push((e.tid, 1)),
        }
    }
    by_tid.sort_by(|a, b| b.1.cmp(&a.1));
    ui.add_space(6.0);
    help::heading(ui, "Threads", help::details::THREADS);
    for (tid, n) in by_tid.iter().take(20) {
        let comm = sys.thread(*tid).map(|t| t.comm.as_str()).unwrap_or("");
        if help::clickable(ui.link(format!("{tid} {comm}: {}", calls(*n)))).clicked() {
            nav.filter_thread = Some(*tid);
        }
    }

    let example = events
        .iter()
        .find(|e| e.name == name && e.complete && e.errno.is_none());
    let failing = events.iter().find(|e| e.name == name && e.errno.is_some());
    for (title, ev) in [("Example call", example), ("Example failure", failing)] {
        if let Some(e) = ev {
            ui.add_space(6.0);
            help::heading(ui, title, help::details::ARGS);
            let result = match (&e.errno, e.ret) {
                (Some(err), _) => format!(" = {} ({})", err.name, err.code),
                (None, Some(r)) => format!(" = {r}"),
                _ => String::new(),
            };
            ui.add(
                egui::Label::new(
                    RichText::new(format!("{}({}){result}", e.name, e.args))
                        .monospace()
                        .size(11.0),
                )
                .wrap(),
            );
        }
    }
}

fn thread(ui: &mut Ui, loaded: &Loaded, sys: &SyscallsState, nav: &mut Nav, tid: u32) {
    let Some(t) = sys.thread(tid) else {
        ui.weak("Thread not in this run.");
        return;
    };
    ui.label(
        RichText::new(format!("Thread {} ({})", t.tid, t.comm))
            .size(18.0)
            .strong(),
    );
    egui::Grid::new("thread-stats")
        .num_columns(2)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            kv(ui, "Thread group", t.pid.to_string());
            kv(ui, "Calls", format_count(t.count));
            kv(ui, "Time in syscalls", format_ns(t.total_ns));
        });
    if help::clickable(ui.button("Filter the table to this thread")).clicked() {
        nav.filter_thread = Some(tid);
    }
    let filter = gx_analysis::Filter {
        tid: Some(tid),
        ..Default::default()
    };
    let stats = gx_analysis::syscall_stats(loaded.events(), &filter, &loaded.bundle.support);
    ui.add_space(6.0);
    ui.strong("Top syscalls");
    for s in stats.iter().take(12) {
        if help::clickable(ui.link(format!(
            "{}: {} calls, {}",
            s.name,
            format_count(s.count),
            format_ns(s.total_ns)
        )))
        .clicked()
        {
            nav.selected = Some(Selection::Syscall(s.name.clone()));
        }
    }
}

fn run(ui: &mut Ui, loaded: &Loaded) {
    let b = &loaded.bundle;
    let Some(r) = loaded.run() else {
        ui.weak("This bundle has no runs.");
        return;
    };
    ui.label(
        RichText::new(if r.config.label.is_empty() {
            &r.id
        } else {
            &r.config.label
        })
        .size(18.0)
        .strong(),
    );
    if !r.config.description.is_empty() {
        ui.label(RichText::new(&r.config.description).color(theme::TEXT_DIM));
    }
    if let Some(why) = &r.config.skipped {
        ui.colored_label(theme::BRIGHT_YELLOW, format!("Skipped: {why}"));
    }
    if !r.config.flags.is_empty() {
        ui.add_space(6.0);
        ui.strong("runsc flags");
        egui::Grid::new("flags")
            .num_columns(2)
            .spacing([12.0, 4.0])
            .show(ui, |ui| {
                for (k, v) in &r.config.flags {
                    ui.monospace(format!("--{k}"));
                    ui.monospace(v);
                    ui.end_row();
                }
            });
    }
    ui.add_space(10.0);
    ui.label(
        RichText::new("Select a syscall in the table, timeline or treemap to see its details.")
            .color(theme::TEXT_FAINT),
    );
    ui.separator();
    ui.strong("Capture");
    egui::Grid::new("capture")
        .num_columns(2)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            kv(ui, "Bundle", b.name.as_str());
            kv(ui, "Created", b.manifest.created.as_str());
            kv(ui, "runsc", b.manifest.runsc_version.as_str());
            kv(ui, "Docker", b.manifest.docker_version.as_str());
            kv(
                ui,
                "CPU",
                format!("{} ({} CPUs)", b.manifest.host.cpu, b.manifest.host.cpus),
            );
            kv(
                ui,
                "KVM",
                if b.manifest.host.kvm {
                    "available"
                } else {
                    "not available"
                },
            );
        });
    for n in &b.manifest.notes {
        ui.label(RichText::new(n).color(theme::TEXT_DIM));
    }
    if !b.warnings.is_empty() {
        ui.add_space(6.0);
        ui.colored_label(
            theme::BRIGHT_YELLOW,
            format!("{} warnings while loading", b.warnings.len()),
        );
        for w in &b.warnings {
            ui.label(RichText::new(w).color(theme::TEXT_DIM).size(11.0));
        }
    }
}
