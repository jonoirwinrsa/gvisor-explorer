use crate::theme;
use egui::{Response, RichText, Sense, Ui};

pub fn info_sized(ui: &mut Ui, text: &str, width: f32) {
    let size = egui::vec2(15.0, 15.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let color = if resp.hovered() || open {
        theme::WHITE
    } else {
        theme::TEXT_FAINT
    };
    let painter = ui.painter();
    let c = rect.center();
    painter.circle_stroke(c, 6.5, egui::Stroke::new(1.2, color));
    painter.circle_filled(c + egui::vec2(0.0, -3.0), 0.9, color);
    painter.line_segment(
        [c + egui::vec2(0.0, -0.8), c + egui::vec2(0.0, 3.2)],
        egui::Stroke::new(1.4, color),
    );
    let resp = if open {
        resp
    } else {
        resp.on_hover_ui(|ui| {
            ui.set_max_width(width);
            ui.label(text);
        })
    };
    egui::Popup::from_toggle_button_response(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_max_width(width);
            ui.add(egui::Label::new(text).wrap());
        });
}

pub fn clickable(resp: Response) -> Response {
    if resp.enabled() {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
}

pub fn explain(resp: Response, text: &str) -> Response {
    resp.on_hover_cursor(egui::CursorIcon::Help).on_hover_ui(|ui| {
        ui.set_max_width(360.0);
        ui.label(text);
    })
}

pub fn dotted_underline(ui: &Ui, rect: egui::Rect, hovered: bool) {
    let color = if hovered { theme::TEXT } else { theme::TEXT_FAINT };
    let y = rect.bottom() - 3.0;
    let mut x = rect.left();
    let painter = ui.painter();
    while x < rect.right() {
        painter.circle_filled(egui::pos2(x, y), 0.8, color);
        x += 3.0;
    }
}

pub fn explained_label(ui: &mut Ui, text: impl Into<RichText>, hint: &str) -> Response {
    let resp = ui.add(
        egui::Label::new(text.into())
            .wrap_mode(egui::TextWrapMode::Extend)
            .selectable(false)
            .sense(Sense::hover()),
    );
    dotted_underline(ui, resp.rect, resp.hovered());
    explain(resp, hint)
}

pub fn heading(ui: &mut Ui, title: &str, text: &str) {
    explained_label(ui, RichText::new(title).strong(), text);
}

pub fn intro_text(tab_name: &str) -> &'static str {
    match tab_name {
        "Syscalls" => syscalls::INTRO,
        _ => "",
    }
}

pub fn syscall_doc_url(arch: &str, name: &str) -> String {
    format!("https://gvisor.dev/docs/user_guide/compatibility/linux/{arch}/#{name}")
}

pub mod topbar {
    pub const OPEN: &str = "Open a capture bundle: the folder made by capture/capture.sh on a Linux host, containing manifest.json. You can also drag the folder onto the window.";
    pub const DEMO: &str = "Open the sample capture that ships with the app: a real gVisor run of a small Python probe on an arm64 Linux VM.";
    pub const RUN: &str = "Which run of the capture to show. Each run is one container started with one runtime configuration (plain runc, or runsc with a set of flags). Only runsc runs have a syscall trace.";
}

pub mod summary {
    pub const RUNTIME: &str = "The OCI runtime used for this run. runc runs the container directly on the host kernel; runsc is gVisor, which runs it on gVisor's own kernel (the Sentry) in user space.";
    pub const PLATFORM: &str = "How gVisor catches the app's system calls. systrap (the default) uses seccomp to make every syscall trap into the Sentry; kvm runs the app in a lightweight virtual machine instead and is usually faster when nested virtualisation is available.";
    pub const NETWORK: &str = "sandbox: gVisor's own TCP/IP stack (netstack) runs inside the Sentry, so the app never touches the host network stack. host: the Sentry passes socket calls to the host kernel, faster but a larger attack surface.";
    pub const RUNSC: &str = "The gVisor release that made this capture.";
    pub const KERNEL: &str = "The host's Linux kernel version. gVisor does not use it to run the app's syscalls, but the Sentry itself runs on it.";
    pub const EVENTS: &str = "System calls the app made inside the sandbox, as gVisor's --strace logged them. Each one was handled by the Sentry, not the host kernel.";
    pub const DISTINCT: &str = "How many different syscalls the app used.";
    pub const ERRORS: &str = "Calls that returned an error (errno). Most are normal (a missing file, a would-block socket); some come from features gVisor does not implement.";
    pub const THREADS: &str = "Threads that made syscalls. In the log they appear as [thread group : thread id], numbered inside the sandbox.";
    pub const PROBLEMS: &str = "Calls to syscalls that gVisor lists as partly supported or unimplemented in its own support table (runsc help syscalls).";
    pub const SYNTHETIC: &str = "This bundle was generated, not captured from a real gVisor run. Numbers show what the views look like, not how gVisor behaves.";
}

pub mod support {
    pub const FULL: &str = "gVisor implements this syscall fully.";
    pub const PARTIAL: &str = "gVisor implements this syscall, but not every flag, argument or mode. Unsupported variants usually fail with EINVAL, EOPNOTSUPP or ENOSYS.";
    pub const UNSUPPORTED: &str = "gVisor does not implement this syscall. Calls fail (usually with ENOSYS) and gVisor logs \"Unsupported syscall\". Often by design: it would widen the attack surface (bpf, perf_event_open) or make no sense in a sandbox.";
    pub const UNKNOWN: &str = "Not in gVisor's support table for this architecture (for example a syscall number that does not exist).";

    pub fn text(s: gx_model::Support) -> &'static str {
        match s {
            gx_model::Support::Full => FULL,
            gx_model::Support::Partial => PARTIAL,
            gx_model::Support::Unsupported => UNSUPPORTED,
            gx_model::Support::Unknown => UNKNOWN,
        }
    }
}

pub mod syscalls {
    pub const INTRO: &str = "Every system call the app made inside the sandbox, from gVisor's --strace log. In a gVisor sandbox these calls never reach the host kernel: the platform (systrap or KVM) traps each one and hands it to the Sentry, gVisor's kernel written in Go, which implements it. The table groups calls by syscall and colours them by gVisor's own support level. Below, the timeline shows when each thread was inside a syscall, and the treemap shows where the time went.";
    pub const NAME: &str = "The syscall's name. The colour is gVisor's support level for it: white full, yellow partial, red unimplemented, grey not listed.";
    pub const FAMILY: &str = "A rough grouping by what the syscall is for (files, network, memory ...), used for colours in the timeline and treemap.";
    pub const SUPPORT: &str = "gVisor's own support level, from runsc help syscalls. Partial means some flags or modes are missing; unimplemented means the call always fails.";
    pub const CALLS: &str = "How many times the app made this call.";
    pub const ERRORS: &str = "How many calls returned an error.";
    pub const CODES: &str = "The error codes returned, most common first. Hover a row for counts.";
    pub const TOTAL: &str = "Time spent in this syscall summed over all calls, as measured by the Sentry (from entry to exit, including any time blocked waiting).";
    pub const MEAN: &str = "Total time divided by the number of timed calls.";
    pub const MAX: &str = "The slowest single call. Very long ones are usually blocking waits (futex, poll, read on a pipe), not slow work.";
    pub const THREADS: &str = "How many threads made this call.";
    pub const THREAD_FILTER: &str = "Show only the calls made by one thread.";
    pub const ERRNO_FILTER: &str = "Show only calls that failed with this error code.";
    pub const PROBLEMS: &str = "Show only syscalls gVisor lists as partly supported or unimplemented: the places where the app may behave differently than on Linux.";
    pub const SEARCH: &str = "Filter rows by syscall name.";
    pub const TIMELINE: &str = "One lane per thread; each bar is one syscall, from entry to exit, coloured by family. Scroll or pinch to zoom around the pointer, drag to pan, double-click to reset. Click a bar to select its syscall.";
    pub const TREEMAP: &str = "Time spent in syscalls, grouped by family. The area of each box is its total time, so the biggest costs stand out. Long blocking calls (futex, epoll_pwait) dominate in most programs: that time is waiting, not overhead.";
    pub const UNTIMED: &str = "No timings in this trace, so the treemap uses call counts instead of time.";
}

pub mod details {
    pub const NOTE: &str = "gVisor's note for this syscall, from its support table.";
    pub const DOCS: &str = "Open this syscall's entry in gVisor's compatibility reference.";
    pub const THREADS: &str = "Threads that made this call. Click one to filter the table to it.";
    pub const ARGS: &str = "An example call as gVisor logged it. gVisor decodes arguments: file descriptors show what they point to, and path pointers show the path.";
}

pub fn errno_text(name: &str) -> Option<&'static str> {
    Some(match name {
        "ENOENT" => "No such file or directory. Usually normal: programs probe for optional files (ld.so.preload, config files, locale data).",
        "ENOSYS" => "Function not implemented. The syscall does not exist here: gVisor does not implement it, or the number is unknown. Programs normally fall back to an older call.",
        "EPERM" => "Operation not permitted. Often a seccomp filter (Docker's default profile) or a missing capability.",
        "EACCES" => "Permission denied by file permissions.",
        "EAGAIN" => "Try again: a non-blocking call had nothing ready. Normal for event loops.",
        "EINVAL" => "Invalid argument. With gVisor this can mean a flag or mode the Sentry does not support.",
        "ENOTTY" => "Inappropriate ioctl for device. Programs probe whether a file is a terminal; normal when output is a pipe.",
        "ENODEV" => "No such device. gVisor returns this for perf_event_open since it has no perf counters.",
        "EOPNOTSUPP" => "Operation not supported on this kind of file or socket.",
        "ECONNREFUSED" => "Nothing was listening on that address.",
        "EINPROGRESS" => "A non-blocking connect has started; the program waits for it to finish. Normal.",
        "ECHILD" => "No child processes to wait for. Normal at the end of a wait loop.",
        "EEXIST" => "File exists. Normal when creating something that may already be there.",
        "ESRCH" => "No such process or thread.",
        "ENOTDIR" => "A path component is not a directory.",
        "EBADF" => "Bad file descriptor. Often a harmless close() of an fd that was never opened.",
        "ERESTARTSYS" | "ERESTARTNOHAND" | "ERESTARTNOINTR" | "ERESTART_RESTARTBLOCK" => "A signal interrupted the call; the kernel restarts it. Internal, never seen by the program.",
        "ETIMEDOUT" => "The wait timed out. Normal for futex and poll calls with a timeout.",
        _ => return None,
    })
}

pub const GLOSSARY: &[(&str, &str)] = &[
    ("gVisor", "An application kernel: it runs containers on its own implementation of Linux, written in Go, so a bug in the app or in a syscall cannot directly reach the host kernel."),
    ("runsc", "gVisor's OCI runtime, a drop-in replacement for runc. Docker or containerd start containers with it."),
    ("Sentry", "gVisor's kernel. It runs as an ordinary, heavily restricted process on the host and implements the Linux syscalls the app makes: files, memory, signals, networking."),
    ("Gofer", "A helper process that opens files on the host for the Sentry. With directfs (the default) the Sentry opens most files itself through file descriptors the Gofer hands it."),
    ("Platform", "How syscalls get from the app to the Sentry. systrap uses seccomp traps (works everywhere); kvm uses hardware virtualisation (faster, needs /dev/kvm)."),
    ("netstack", "gVisor's own TCP/IP stack, inside the Sentry. With --network=host the Sentry uses the host's network stack instead."),
    ("Host syscalls", "The Sentry still makes syscalls to the host kernel (futex, mmap, reads through donated fds ...), but only a small set allowed by its own seccomp filter."),
    ("strace", "runsc --strace logs every syscall the app makes as the Sentry sees it: an E line on entry and an X line on exit with the result and duration."),
];

pub fn glossary_window(ctx: &egui::Context, open: &mut bool) {
    egui::Window::new("What am I looking at?")
        .open(open)
        .collapsible(false)
        .resizable(true)
        .default_width(560.0)
        .show(ctx, |ui| {
            ui.label("gVisor Explorer shows real captures of containers running under gVisor: what the app asked the kernel for, what gVisor handled, what it refused, and what it cost.");
            ui.add_space(8.0);
            egui::Grid::new("glossary").num_columns(2).spacing([12.0, 8.0]).striped(true).show(ui, |ui| {
                for (term, def) in GLOSSARY {
                    ui.strong(*term);
                    ui.add(egui::Label::new(*def).wrap());
                    ui.end_row();
                }
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Hover any label with a dotted underline, or click the (i) next to the tabs, for an explanation of that item.").color(theme::TEXT_DIM));
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    const TEXT: &str = "Popup body text";

    fn harness() -> Harness<'static> {
        Harness::new_ui(|ui| {
            ui.horizontal(|ui| {
                ui.label("Title");
                info_sized(ui, TEXT, 380.0);
            });
        })
    }

    fn icon_pos() -> egui::Pos2 {
        egui::pos2(48.0, 17.0)
    }

    #[test]
    fn click_opens_popup_and_escape_closes() {
        let mut h = harness();
        h.run();
        assert!(h.query_by_label_contains(TEXT).is_none());
        h.hover_at(icon_pos());
        h.run();
        h.event(egui::Event::PointerButton {
            pos: icon_pos(),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        });
        h.event(egui::Event::PointerButton {
            pos: icon_pos(),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        });
        h.run();
        assert!(h.query_by_label_contains(TEXT).is_some());
        h.key_press(egui::Key::Escape);
        h.run();
        assert!(h.query_by_label_contains(TEXT).is_none());
    }

    #[test]
    fn click_outside_closes() {
        let mut h = harness();
        h.run();
        h.hover_at(icon_pos());
        h.run();
        h.event(egui::Event::PointerButton {
            pos: icon_pos(),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        });
        h.event(egui::Event::PointerButton {
            pos: icon_pos(),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        });
        h.run();
        assert!(h.query_by_label_contains(TEXT).is_some());
        let away = egui::pos2(250.0, 60.0);
        h.hover_at(away);
        h.run();
        h.event(egui::Event::PointerButton {
            pos: away,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        });
        h.event(egui::Event::PointerButton {
            pos: away,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        });
        h.run();
        assert!(h.query_by_label_contains(TEXT).is_none());
    }

    #[test]
    fn hover_shows_tooltip() {
        let mut h = harness();
        h.run();
        h.hover_at(icon_pos());
        for _ in 0..30 {
            h.step();
        }
        assert!(h.query_by_label_contains(TEXT).is_some());
    }

    #[test]
    fn hovering_an_explained_label_shows_tooltip_and_help_cursor() {
        let mut h = Harness::new_ui(|ui| {
            explained_label(ui, "Column", TEXT);
        });
        h.run();
        assert!(h.query_by_label_contains(TEXT).is_none());
        h.hover_at(egui::pos2(15.0, 10.0));
        for _ in 0..30 {
            h.step();
        }
        assert!(h.query_by_label_contains(TEXT).is_some());
        assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::Help);
    }

    #[test]
    fn hovering_a_button_shows_pointing_hand() {
        let mut h = Harness::new_ui(|ui| {
            crate::style::apply(ui.ctx());
            let _ = ui.button("Go");
        });
        h.run();
        h.hover_at(egui::pos2(20.0, 12.0));
        h.run();
        h.run();
        assert_eq!(
            h.output().platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
    }
}
