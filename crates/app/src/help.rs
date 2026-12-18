use crate::theme;
use egui::text::{LayoutJob, TextFormat};
use egui::{Response, RichText, Sense, Ui};

fn line_job(ui: &Ui, line: &str, bullet: bool) -> LayoutJob {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let plain = TextFormat::simple(font.clone(), theme::TEXT);
    let strong = TextFormat::simple(font, theme::WHITE);
    let mut job = LayoutJob::default();
    job.wrap.max_width = ui.available_width();
    if bullet {
        job.append(
            "\u{2022}  ",
            0.0,
            TextFormat::simple(plain.font_id.clone(), theme::ACCENT),
        );
    }
    match line.split_once(": ") {
        Some((term, rest)) if term.len() <= 32 && !term.contains(['.', ',']) => {
            job.append(term, 0.0, strong);
            job.append(": ", 0.0, plain.clone());
            job.append(rest, 0.0, plain);
        }
        _ => job.append(line, 0.0, plain),
    }
    job
}

pub fn rich(ui: &mut Ui, text: &str) {
    ui.spacing_mut().item_spacing.y = 3.0;
    for (i, para) in text.split("\n\n").enumerate() {
        if i > 0 {
            ui.add_space(5.0);
        }
        for line in para.lines() {
            let (body, bullet) = match line.strip_prefix("- ") {
                Some(b) => (b, true),
                None => (line, false),
            };
            let job = line_job(ui, body, bullet);
            ui.add(egui::Label::new(job).wrap());
        }
    }
}

pub trait Tip {
    fn tip(self, text: &str) -> Self;
}

impl Tip for Response {
    fn tip(self, text: &str) -> Self {
        self.on_hover_ui(|ui| {
            ui.set_max_width(380.0);
            rich(ui, text);
        })
    }
}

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
            rich(ui, text);
        })
    };
    egui::Popup::from_toggle_button_response(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_max_width(width);
            rich(ui, text);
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
    resp.on_hover_cursor(egui::CursorIcon::Help).tip(text)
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

pub fn intro_text(tab: crate::nav::Tab) -> &'static str {
    use crate::nav::Tab;
    match tab {
        Tab::HowItWorks => how::INTRO,
        Tab::Syscalls => syscalls::INTRO,
        Tab::Blocked => blocked::INTRO,
        Tab::Profile => profile::INTRO,
        Tab::Performance => perf::INTRO,
        Tab::Metrics => metrics::INTRO,
        Tab::Checkpoint => checkpoint::INTRO,
    }
}

pub fn syscall_doc_url(arch: &str, name: &str) -> String {
    format!("https://gvisor.dev/docs/user_guide/compatibility/linux/{arch}/#{name}")
}

pub mod topbar {
    pub const OPEN: &str = "Open a capture bundle.\n\nA bundle is the folder made by capture/capture.sh on a Linux host, containing manifest.json. You can also drag the folder onto the window.";
    pub const DEMO: &str = "Open the sample capture that ships with the app: a real gVisor run of a small Python probe on an arm64 Linux VM.";
    pub const RUN: &str = "Which runtime configuration to show. The capture ran the same workloads once per configuration: plain runc, gVisor (runsc) with its defaults, and runsc with one flag changed.\n\nThe Performance tab compares them all. The syscall trace, CPU profile and metrics come from one traced run; hover a configuration to see what data it has.";
}

pub mod summary {
    pub const RUNTIME: &str = "The OCI runtime used for this run.\n\n- runc: runs the container directly on the host kernel.\n- runsc: gVisor. Runs the container on gVisor's own kernel (the Sentry) in user space.";
    pub const PLATFORM: &str = "How gVisor catches the app's system calls.\n\n- systrap: the default. Uses seccomp to make every syscall trap into the Sentry.\n- kvm: runs the app in a lightweight virtual machine instead. Usually faster when nested virtualisation is available.";
    pub const NETWORK: &str = "How the sandbox's network traffic is handled.\n\n- sandbox: gVisor's own TCP/IP stack (netstack) runs inside the Sentry, so the app never touches the host network stack.\n- host: the Sentry passes socket calls to the host kernel. Faster, but a larger attack surface.";
    pub const RUNSC: &str = "The gVisor release that made this capture.";
    pub const KERNEL: &str = "The host's Linux kernel version. gVisor does not use it to run the app's syscalls, but the Sentry itself runs on it.";
    pub const EVENTS: &str = "System calls the app made inside the sandbox, as gVisor's --strace logged them. Each one was handled by the Sentry, not the host kernel.";
    pub const DISTINCT: &str = "How many different syscalls the app used.";
    pub const ERRORS: &str = "Calls that returned an error (errno). Most are normal (a missing file, a would-block socket); some come from features gVisor does not implement.";
    pub const THREADS: &str = "Threads that made syscalls. In the log they appear as [thread group : thread id], numbered inside the sandbox.";
    pub const PROBLEMS: &str = "How many of the distinct syscalls the app used are partly supported or unimplemented in gVisor's own support table (runsc help syscalls).\n\nPartial is common and usually harmless: futex, ioctl and others are partial because a few rarely used flags are missing. The Blocked tab shows what actually failed.";
    pub const SYNTHETIC: &str = "This bundle was generated, not captured from a real gVisor run. Numbers show what the views look like, not how gVisor behaves.";
}

pub mod support {
    pub const FULL: &str = "gVisor implements this syscall fully.";
    pub const PARTIAL: &str = "gVisor implements this syscall, but not every flag, argument or mode.\n\nUnsupported variants usually fail with EINVAL, EOPNOTSUPP or ENOSYS.";
    pub const UNSUPPORTED: &str = "gVisor does not implement this syscall.\n\nCalls fail (usually with ENOSYS) and gVisor logs \"Unsupported syscall\".\n\nThis is often by design, because it would widen the attack surface (bpf, perf_event_open) or make no sense in a sandbox.";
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
    pub const INTRO: &str = "Every system call the app made inside the sandbox, from gVisor's --strace log.\n\n- Handling: in a gVisor sandbox these calls never reach the host kernel. The platform (systrap or KVM) traps each one and hands it to the Sentry, gVisor's kernel written in Go, which implements it.\n- Table: groups calls by syscall and colours them by gVisor's own support level.\n- Timeline: shows when each thread was inside a syscall.\n- Treemap: shows where the time went.";
    pub const NAME: &str = "The syscall's name. The colour is gVisor's support level for it.\n\n- white: full\n- yellow: partial\n- red: unimplemented\n- grey: not listed";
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
    pub const ZOOM_HINT: &str = "Scroll or pinch over the bars to zoom, drag to pan.";
    pub const TIMELINE: &str = "One lane per thread; each bar is one syscall, from entry to exit, coloured by family.\n\n- Zoom: scroll or pinch over the bars, around the pointer.\n- Pan: drag, or scroll sideways.\n- Scroll lanes: scroll over the thread names.\n- Reset: double-click, or Reset zoom.\n- Select: click a bar to select its syscall.";
    pub const TREEMAP: &str = "Time spent in syscalls, grouped by family. The area of each box is its total time, so the biggest costs stand out.\n\nLong blocking calls (futex, epoll_pwait) dominate in most programs. That time is waiting, not overhead.";
    pub const UNTIMED: &str = "No timings in this trace, so the treemap uses call counts instead of time.";
}

pub mod how {
    pub const INTRO: &str = "A map of the pieces of gVisor and the path one system call takes through them, drawn for the selected run's settings.\n\n- Map: click a box to read what it does and jump to the data that shows it.\n- Comparison: below the map, the app's own syscalls are compared with the host syscalls the Sentry made while serving them.";
    pub const OVERVIEW: &str = "With runc, an app's system calls go straight to the host kernel. With gVisor (runsc), the platform catches each call before the host sees it and hands it to the Sentry.\n\nThe Sentry is a Linux kernel written in Go that runs as an ordinary process. It does the work itself:\n- Files: through the Gofer or directfs.\n- Networking: through its own TCP/IP stack (netstack).\n\nIt calls the host kernel only for a small set of syscalls that its own seccomp filter allows.\n\nA bug in an app-facing syscall then hits the Sentry, not the host kernel. That extra layer is also where the overhead comes from.";
    pub const APP: &str = "The container's program. It is a normal Linux binary and makes normal Linux system calls; it does not know it runs in gVisor. Its calls are in the Syscalls tab.";
    pub const PLATFORM: &str = "The platform is how gVisor stops the app's syscalls from reaching the host.\n\n- systrap: the default. Installs a seccomp filter that turns every syscall into a trap the Sentry handles. Works on any Linux host, including VMs, but each trap costs a context switch.\n- kvm: runs the app inside a lightweight virtual machine. Usually faster for syscall-heavy apps, but needs /dev/kvm (nested virtualisation in a VM).";
    pub const SENTRY: &str = "gVisor's kernel, a large Go program that implements Linux system calls, memory management, signals, /proc and /sys, pipes, and (with netstack) TCP/IP.\n\nEach syscall the app makes runs here, so the Sentry's CPU profile shows where sandboxing costs time.";
    pub const NETSTACK: &str = "gVisor's own TCP/IP stack, running inside the Sentry.\n\nThe host only sees raw packets on the container's interface, so bugs in TCP handling cannot reach the host kernel. It costs throughput and latency compared with the host stack.\n\n- --network=host: the Sentry uses host sockets instead. Faster, but a larger attack surface.";
    pub const GOFER: &str = "The Gofer is a separate, restricted process that opens files on the host for the Sentry and serves them over a protocol (lisafs).\n\n- directfs: the default in recent releases. The Gofer hands the Sentry file descriptors for the container's root, and the Sentry then opens files itself with *at syscalls, which avoids a round trip per file operation.\n- rootfs overlay: keeps changes to the root filesystem inside the sandbox (in memory or a host file) instead of writing them through to the host.";
    pub const HOST: &str = "The real Linux kernel.\n\nUnder gVisor the Sentry still needs it for threads (futex), memory (mmap), timers, and reading and writing the file descriptors the Gofer donated, but its seccomp filter allows only a short list of syscalls.\n\nUnder runc, the app talks to it directly with every syscall Linux has.";
    pub const RUNC: &str =
        "This run used runc, so there is no sandbox and everything above the host kernel is dimmed.";
    pub const HEADLINE: &str = "Two traces are compared.\n\n- App syscalls: from runsc --strace (what the app asked the Sentry for).\n- Host syscalls: from strace -f on the Sentry process (what the Sentry asked the host for).\n\nThey were taken over different time windows, so compare the per-second rates.\n\nMany app calls (clock_gettime, getpid, most file metadata) never reach the host at all; others turn into several host calls.\n\nWhen the run was traced with --strace, most host write() calls are the Sentry writing its own log, not work for the app.";
    pub const FAMILIES: &str = "The same syscall families on both sides.\n\n- Low host count: a family with many app calls and few host calls is handled inside the Sentry.\n- High host count: shows the Sentry's own work (Go runtime threads waking each other with futex, polling, memory management).";
    pub const APP_CALLS: &str = "Syscalls the app made in this family, from runsc --strace.";
    pub const HOST_CALLS: &str =
        "Syscalls the Sentry process made to the host kernel in this family, from strace -f on the host.";
    pub const HOST_TOP: &str = "The host syscalls the Sentry made most often.\n\n- futex and epoll/ppoll: from the Go runtime scheduling the Sentry's goroutines.\n- pread/pwrite and fstat: the Sentry doing file work on donated fds.";
}

pub mod blocked {
    pub const INTRO: &str = "Everything that failed because the app ran in gVisor, gathered from three places.\n\n- Debug log: \"Unsupported syscall\" lines in runsc's debug log.\n- Strace: syscalls that failed with telling errors (ENOSYS, EOPNOTSUPP, EPERM, ENODEV ...).\n- Probe: the compatibility probe, which tries features gVisor is known to restrict and is run under runc too for comparison.\n\nSelect a row to see why gVisor behaves this way and what apps usually do about it.";
    pub const NAME: &str = "The syscall or feature that failed.";
    pub const CATEGORY: &str = "What kind of feature this is (a syscall, a socket type, a /proc or /sys file, an ioctl, a namespace, or other).";
    pub const SUPPORT: &str =
        "gVisor's own support level for the syscall (blank for features that are not a single syscall).";
    pub const SOURCES: &str = "Where this failure was seen.\n\n- debug log: Unsupported syscall lines\n- strace: a call that failed\n- probe: the compatibility probe";
    pub const ERRNO: &str = "The error the app got back.";
    pub const CALLS: &str = "How many failing calls the strace recorded.";
    pub const RUNC: &str = "The same probe under plain runc.\n\n- works: this failure is caused by gVisor.\n- fails too: the container would not allow it anyway (Docker's default capabilities or seccomp profile).";
    pub const ONLY_GVISOR: &str = "Show only failures that do not happen under runc.";
}

pub mod profile {
    pub const INTRO: &str = "Where the Sentry spent CPU while the traced workload ran, from runsc debug --profile-cpu (Go's pprof).\n\n- Bars: each bar is a function. Its width is the CPU time spent in it and everything it called.\n- Colours: by gVisor subsystem, worked out from the Go package path.\n\nClick a bar to zoom into it; click the top bar or Reset to zoom out.";
    pub const SUBSYSTEMS: &str = "CPU time grouped by subsystem.\n\nThis is self time, meaning time in that subsystem's own functions, not in what they call.\n\n- Go runtime: scheduling, garbage collection and memory allocation inside the Sentry.";
    pub const TOP: &str = "The functions with the most self time.";
    pub const SELF: &str = "CPU time spent in the function itself.";
    pub const TOTAL: &str = "CPU time in the function and everything it called.";
}

pub mod perf {
    pub const INTRO: &str = "Benchmarks run under plain runc and under each runsc configuration.\n\n- Overhead: relative to runc. +50% means 50% worse (slower, or less throughput).\n- Matrix: shows every workload against every configuration.\n- Bars: compare one workload across configurations, with a short explanation of the biggest gaps.";
    pub const MATRIX: &str = "Rows are measurements, columns are runtime configurations.\n\nCell colour shows overhead against runc:\n- green: within 10%\n- yellow: up to 2x\n- red: beyond\n\nClick a cell for details.";
    pub const OVERHEAD: &str = "How much worse than runc.\n\n- Throughput: (runc / value - 1)\n- Times: (value / runc - 1)\n\nNegative means faster than runc, which happens within noise.";
    pub const NO_BASELINE: &str = "No runc result for this measurement, so no overhead can be computed.";
    pub const SKIPPED: &str = "This configuration could not run on the capture host.";
}

pub mod checkpoint {
    pub const INTRO: &str = "gVisor can save a running sandbox to disk (checkpoint) and start it again from that file (restore). The app picks up exactly where it was: memory, open files, threads.\n\nRestoring skips the slow part of starting an app: booting the sandbox, starting the interpreter and the app's own setup. This tab races a cold start against a restore of the same app, and shows what the checkpoint image is made of.";
    pub const RACE: &str = "Time from launching the sandbox to the first answered HTTP request, median of the samples.\n\n- Cold start: runsc run, then the app boots and does its setup.\n- Restore: runsc restore of a checkpoint taken after setup. With background loading (the default), restore returns before all memory is read; pages load as they are touched.\n- All memory first: restore with --background=false.\n- Compressed: restore of a flate-compressed image, which cannot load in the background.";
    pub const COLD: &str = "Median time from runsc run to the first answered request.";
    pub const RESTORE: &str = "Median time from runsc restore to the first answered request, with memory loading in the background.";
    pub const SPEEDUP: &str = "Cold start time divided by restore time.";
    pub const TAKE: &str =
        "Median time for runsc checkpoint to write the image. The sandbox is paused while it runs.";
    pub const IMAGE: &str = "Size of the uncompressed checkpoint image on disk.";
    pub const FILES: &str = "The files runsc checkpoint writes.\n\n- checkpoint.img: the Sentry's own state: processes, threads, file descriptors, sockets, timers.\n- pages.img: the contents of the app's memory.\n- pages_meta.img: where each saved page belongs.\n\nWith compression everything goes into one compressed checkpoint.img.";
    pub const MEMORY: &str = "The app's memory mappings just before the checkpoint, from /proc/1/smaps inside the sandbox, sized by resident memory. This is what fills pages.img.\n\nThe sizes do not match pages.img exactly: gVisor leaves out pages that are all zeros, and file-backed pages that are unchanged are not all saved.";
    pub const LARGEST: &str = "The mappings with the most resident memory, summed when one file is mapped several times. Hover a name for its full path.";
    pub const METADATA: &str = "Facts runsc records in the image, read back with runsc statefile.";
    pub const NONE: &str = "This bundle has no checkpoint measurements. Capture with a capture.sh that includes the checkpoint step.";
    pub const CACHE: &str =
        "The host page cache was dropped before every restore, so the image was read from disk.";
    pub const NO_CACHE_DROP: &str = "The host page cache was not dropped before restores, so the image may have been read from memory. Restore times are optimistic.";

    pub fn metadata(key: &str) -> Option<&'static str> {
        Some(match key {
            "runsc_version" => "The runsc that wrote the image. Restore with the same version.",
            "cpu_features" => "CPU features of the machine that took the checkpoint. Restore refuses to run on a host missing any of them, because the app may already be using them.",
            "compression" => "How the memory pages were compressed.",
            "network" => "The sandbox's network mode when it was saved.",
            "host_fs" => "How the sandbox's root filesystem was mounted from the host.",
            "container_count" => "Containers in the sandbox.",
            "cpu_usage" => "CPU time the sandbox had used when it was saved.",
            "gvisor_cpu_usage" => "CPU time the Sentry had used when it was saved.",
            _ => return None,
        })
    }
}

pub mod metrics {
    pub const GRAPH: &str = "Every snapshot of this metric taken while the workload ran, summed over its label combinations.\n\nFor a counter, the top graph is the rate (the change between snapshots divided by the time between them), and the bottom one is the running total gVisor reports.\n\nHover a graph to read a value.";
    pub const NO_GRAPH: &str = "Only one snapshot of this metric, so there is nothing to graph. Bundles from capture.sh record a series in metrics-series.txt.";
    pub const INTRO: &str = "gVisor's own counters and gauges for the run, exported in Prometheus format.\n\nThey count things the Sentry does internally: syscalls, file opens through the Gofer, network packets, memory.\n\nSearch by name or label; metrics with a short explanation are marked.";
    pub const NAME: &str = "Metric name. gVisor's metrics start with one of these prefixes:\n- meta_: about the sandbox\n- sentry_ / netstack_ / fs_: subsystem counters";
    pub const KIND: &str =
        "The type of metric.\n\n- counter: only goes up.\n- gauge: can go up and down.\n- histogram: a distribution split into buckets.";
    pub const VALUE: &str =
        "The value; for metrics with several label combinations, the sum over all of them.";
    pub const SERIES: &str = "How many label combinations (time series) this metric has.";
}

pub mod details {
    pub const NOTE: &str = "gVisor's note for this syscall, from its support table.";
    pub const DOCS: &str = "Open this syscall's entry in gVisor's compatibility reference.";
    pub const THREADS: &str = "Threads that made this call. Click one to filter the table to it.";
    pub const ARGS: &str = "An example call as gVisor logged it.\n\ngVisor decodes arguments, so file descriptors show what they point to and path pointers show the path.";
}

pub fn errno_text(name: &str) -> Option<&'static str> {
    Some(match name {
        "ENOENT" => "No such file or directory.\n\nUsually normal, because programs probe for optional files (ld.so.preload, config files, locale data).",
        "ENOSYS" => "Function not implemented.\n\nThe syscall does not exist here. gVisor does not implement it, or the number is unknown.\n\nPrograms normally fall back to an older call.",
        "EPERM" => "Operation not permitted.\n\nOften a seccomp filter (Docker's default profile) or a missing capability.",
        "EACCES" => "Permission denied by file permissions.",
        "EAGAIN" => "Try again.\n\nA non-blocking call had nothing ready. Normal for event loops.",
        "EINVAL" => "Invalid argument.\n\nWith gVisor this can mean a flag or mode the Sentry does not support.",
        "ENOTTY" => "Inappropriate ioctl for device.\n\nPrograms probe whether a file is a terminal; normal when output is a pipe.",
        "ENODEV" => "No such device.\n\ngVisor returns this for perf_event_open since it has no perf counters.",
        "EOPNOTSUPP" => "Operation not supported on this kind of file or socket.",
        "ECONNREFUSED" => "Nothing was listening on that address.",
        "EINPROGRESS" => "A non-blocking connect has started; the program waits for it to finish. Normal.",
        "ECHILD" => "No child processes to wait for. Normal at the end of a wait loop.",
        "EEXIST" => "File exists. Normal when creating something that may already be there.",
        "ESRCH" => "No such process or thread.",
        "ENOTDIR" => "A path component is not a directory.",
        "EBADF" => "Bad file descriptor.\n\nOften a harmless close() of an fd that was never opened.",
        "ERESTARTSYS" | "ERESTARTNOHAND" | "ERESTARTNOINTR" | "ERESTART_RESTARTBLOCK" => "A signal interrupted the call; the kernel restarts it. Internal, never seen by the program.",
        "ETIMEDOUT" => "The wait timed out. Normal for futex and poll calls with a timeout.",
        _ => return None,
    })
}

pub struct Known {
    pub reason: &'static str,
    pub why: &'static str,
    pub apps: &'static str,
}

pub fn known_blocked(name: &str) -> Option<Known> {
    let k = |reason, why, apps| Some(Known { reason, why, apps });
    match name {
        "perf_event_open" => k(
            "Security",
            "Performance counters expose the host CPU and kernel (and have been used for side-channel attacks), and the Sentry has no access to hardware counters.\n\ngVisor returns ENODEV.",
            "Profilers that need hardware counters (perf, some APM agents) stop working or fall back to timer-based sampling.\n\nIn-process profilers such as Go's pprof or py-spy in the same container still work.",
        ),
        "io_uring_setup" | "io_uring_enter" | "io_uring_register" => k(
            "Off by default",
            "gVisor has a partial io_uring implementation, but it is disabled unless runsc is started with its io_uring flag, so the call returns ENOSYS.\n\nio_uring is also a frequent source of host kernel bugs, which is why many sandboxes and Docker's own seccomp profile block it.",
            "Libraries probe for io_uring and fall back to epoll or a thread pool when it fails (libuv, liburing users, tokio-uring).\n\nUsually invisible apart from performance.",
        ),
        "bpf" => k(
            "Security (mostly not implemented)",
            "eBPF loads programs into the kernel and is one of the largest attack surfaces Linux has.\n\ngVisor implements only what container runtimes need for cgroup device programs, and those programs have no effect. Everything else fails; without CAP_BPF or CAP_SYS_ADMIN the call gets EPERM first.\n\nClassic seccomp filters (BPF through prctl/seccomp) do work.",
            "eBPF-based tools (bpftrace, Cilium agents, some observability sidecars) cannot run inside the sandbox; run them on the host instead.",
        ),
        "userfaultfd" => k(
            "Not implemented",
            "Lets a process handle its own page faults. gVisor manages app memory itself and does not offer it.",
            "Used by checkpoint/restore tools and some VMs or garbage collectors; they fall back or need a runc container.",
        ),
        "rseq" => k(
            "Platform-dependent (harmless)",
            "Restartable sequences speed up per-CPU data structures.\n\ngVisor supports them only on some platforms; on systrap the call fails. glibc 2.35+ registers one for every thread and quietly carries on when the kernel says no.",
            "Nothing to do. gVisor's own log says it can safely be ignored.",
        ),
        "fanotify_init" | "fanotify_mark" => k(
            "Not implemented",
            "fanotify is a whole-filesystem notification API mostly used by antivirus and audit tools. gVisor implements inotify but not fanotify.",
            "Use inotify, which most file watchers already do.",
        ),
        "process_madvise" | "memfd_secret" | "cachestat" | "statmount" | "listmount" | "futex_waitv" | "mseal" => k(
            "Not implemented yet",
            "A newer Linux syscall that gVisor does not implement yet. It returns ENOSYS, exactly as an older Linux kernel would.",
            "Software that uses new syscalls checks for ENOSYS and falls back, because it has to run on older kernels anyway.",
        ),
        "kcmp" => k(
            "Not implemented",
            "Compares kernel objects of two processes. gVisor returns EPERM without CAP_SYS_PTRACE and ENOSYS otherwise. Rarely used outside checkpoint/restore tools.",
            "Usually only seen in CRIU and debuggers.",
        ),
        "add_key" | "keyctl" | "request_key" | "keyring" => k(
            "Mostly not implemented",
            "The kernel keyring stores secrets in the kernel. gVisor supports only empty session keyrings: add_key returns EPERM and most keyctl operations fail.",
            "Tools that cache credentials in the keyring (some Kerberos and filesystem encryption setups) need a file-based cache instead.",
        ),
        "AF_PACKET raw socket" | "raw socket" | "SOCK_RAW" | "AF_PACKET" | "raw ICMP socket" => k(
            "Off by default",
            "Raw and packet sockets let a program craft any packet. runsc disables them unless it is started with --net-raw, even if the container has CAP_NET_RAW.",
            "ping and packet capture fail inside the sandbox. Enable --net-raw for the runtime if you need them.",
        ),
        "/proc/kcore" | "/sys/kernel/debug" | "debugfs" => k(
            "Security (not emulated)",
            "gVisor's /proc and /sys are synthetic: the Sentry builds them itself and leaves out files that expose the host kernel's memory or internals.",
            "Kernel debugging tools do not work in the sandbox, which is the point.",
        ),
        _ if name.starts_with("sys_") => k(
            "Not a syscall",
            "This syscall number has no name for this architecture, in gVisor or in Linux. The call returns ENOSYS, as it would on Linux.",
            "Programs that do this are probing for syscalls from newer kernels; they fall back.",
        ),
        _ => None,
    }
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
