use std::collections::HashMap;

use gx_model::{errno_code, errno_name, Errno, SyscallEvent, Trace};

pub const MAX_EVENTS: usize = 2_000_000;
pub const MAX_ARGS: usize = 400;
pub const MAX_COMM: usize = 32;
pub const MAX_UNSUPPORTED: usize = 100_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Unsupported {
    pub name: String,
    pub args: String,
    pub url: Option<String>,
    pub time_ns: Option<u64>,
}

fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &s[..end])
}

fn clock_ns(t: &str) -> Option<u64> {
    let (hms, frac) = t.split_once('.')?;
    let mut parts = hms.split(':');
    let h: u64 = parts.next()?.parse().ok()?;
    let m: u64 = parts.next()?.parse().ok()?;
    let s: u64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || h > 23 || m > 59 || s > 60 || frac.is_empty() || frac.len() > 9 {
        return None;
    }
    let digits: u64 = frac.parse().ok()?;
    let frac_ns = digits.checked_mul(10u64.pow(9 - frac.len() as u32))?;
    Some(((h * 60 + m) * 60 + s) * 1_000_000_000 + frac_ns)
}

fn glog_time(level_date: &str, clock: &str) -> Option<u64> {
    let mut chars = level_date.chars();
    if !matches!(chars.next()?, 'I' | 'D' | 'W' | 'E' | 'F') {
        return None;
    }
    let date = chars.as_str();
    if date.len() != 4 || !date.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let month: u64 = date[..2].parse().ok()?;
    let day: u64 = date[2..].parse().ok()?;
    let days = month.checked_mul(31)?.checked_add(day)?;
    days.checked_mul(86_400_000_000_000)?
        .checked_add(clock_ns(clock)?)
}

pub fn duration_ns(s: &str) -> Option<u64> {
    let (num, mult) = if let Some(n) = s.strip_suffix("ns") {
        (n, 1.0)
    } else if let Some(n) = s.strip_suffix("µs").or_else(|| s.strip_suffix("us")) {
        (n, 1e3)
    } else if let Some(n) = s.strip_suffix("ms") {
        (n, 1e6)
    } else if let Some(n) = s.strip_suffix('s') {
        (n, 1e9)
    } else {
        return None;
    };
    let mut total = 0.0;
    let mut rest = num;
    if let Some((m, sec)) = num.split_once('m') {
        total += m.parse::<f64>().ok()? * 60e9;
        rest = sec;
        if rest.is_empty() {
            return None;
        }
    }
    let v: f64 = rest.parse().ok()?;
    total += v * mult;
    (0.0..1e18).contains(&total).then_some(total.round() as u64)
}

struct Call<'a> {
    name: &'a str,
    args: &'a str,
    result: Option<&'a str>,
}

fn split_call(s: &str) -> Option<Call<'_>> {
    let open = s.find('(')?;
    let name = &s[..open];
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let body = &s[open + 1..];
    match body.rfind(") = ") {
        Some(eq) => Some(Call {
            name,
            args: &body[..eq],
            result: Some(&body[eq + 4..]),
        }),
        None => Some(Call {
            name,
            args: body.strip_suffix(')').unwrap_or(body),
            result: None,
        }),
    }
}

struct Outcome {
    ret: Option<i64>,
    errno: Option<Errno>,
    duration_ns: Option<u64>,
}

fn runsc_outcome(r: &str) -> Outcome {
    let mut r = r.trim_end();
    let mut duration = None;
    if r.ends_with(')') {
        if let Some(open) = r.rfind(" (") {
            if let Some(d) = duration_ns(&r[open + 2..r.len() - 1]) {
                duration = Some(d);
                r = &r[..open];
            }
        }
    }
    let ret_tok = r.split_whitespace().next().unwrap_or("");
    let ret = ret_tok.parse::<i64>().ok();
    let errno = r.find("errno=").and_then(|i| {
        let code: u32 = r[i + 6..]
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()?;
        Some(Errno {
            code,
            name: errno_name(code)
                .map(str::to_string)
                .unwrap_or_else(|| format!("errno {code}")),
        })
    });
    Outcome {
        ret,
        errno,
        duration_ns: duration,
    }
}

fn runsc_tids(s: &str) -> Option<(u32, u32, &str)> {
    let s = s.strip_prefix('[')?;
    let close = s.find(']')?;
    let (a, b) = s[..close].split_once(':')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?, &s[close + 1..]))
}

pub fn parse_runsc(text: &str) -> Trace {
    let mut trace = Trace::default();
    let mut pending: HashMap<u32, usize> = HashMap::new();
    for line in text.lines() {
        trace.lines += 1;
        if trace.events.len() >= MAX_EVENTS {
            trace.truncated = true;
            break;
        }
        if parse_runsc_line(line, &mut trace, &mut pending).is_none() {
            trace.skipped_lines += 1;
        }
    }
    trace
}

fn parse_runsc_line(line: &str, trace: &mut Trace, pending: &mut HashMap<u32, usize>) -> Option<()> {
    let mut head = line.splitn(5, ' ').filter(|s| !s.is_empty());
    let level_date = head.next()?;
    let clock = head.next()?;
    let pos = line.find("strace.go:")?;
    let after = line[pos..].split_once("] ")?.1;
    let (pid, tid, rest) = runsc_tids(after)?;
    let rest = rest.trim_start();
    let (comm, rest) = rest.split_once(' ')?;
    let (kind, call) = rest.split_once(' ')?;
    let time = glog_time(level_date, clock);
    let c = split_call(call)?;
    match kind {
        "E" => {
            if let Some(prev) = pending.remove(&tid) {
                trace.events[prev].complete = false;
            }
            pending.insert(tid, trace.events.len());
            trace.events.push(SyscallEvent {
                pid,
                tid,
                comm: clip(comm, MAX_COMM),
                name: c.name.to_string(),
                args: clip(c.args, MAX_ARGS),
                start_ns: time,
                ..Default::default()
            });
        }
        "X" => {
            let out = runsc_outcome(c.result?);
            let idx = match pending.remove(&tid) {
                Some(i) if trace.events[i].name == c.name => i,
                _ => {
                    let start = match (time, out.duration_ns) {
                        (Some(t), Some(d)) => t.checked_sub(d),
                        _ => time,
                    };
                    trace.events.push(SyscallEvent {
                        pid,
                        tid,
                        comm: clip(comm, MAX_COMM),
                        name: c.name.to_string(),
                        args: clip(c.args, MAX_ARGS),
                        start_ns: start,
                        ..Default::default()
                    });
                    trace.events.len() - 1
                }
            };
            let e = &mut trace.events[idx];
            e.ret = out.ret;
            e.errno = out.errno;
            e.duration_ns = out.duration_ns;
            e.complete = true;
        }
        _ => return None,
    }
    Some(())
}

pub fn parse_unsupported(text: &str) -> Vec<Unsupported> {
    let mut out = Vec::new();
    for line in text.lines() {
        if out.len() >= MAX_UNSUPPORTED {
            break;
        }
        let Some(i) = line.find("Unsupported syscall ") else {
            continue;
        };
        let rest = &line[i + 20..];
        let Some(open) = rest.find('(') else { continue };
        let name = &rest[..open];
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            continue;
        }
        let args = rest[open + 1..].split(')').next().unwrap_or("");
        let url = rest.find("https://gvisor.dev/").map(|u| {
            let s = &rest[u..];
            let end = s.find(|c: char| c.is_whitespace()).unwrap_or(s.len());
            clip(s[..end].trim_end_matches('.'), 200)
        });
        let mut head = line.split_whitespace();
        let time = match (head.next(), head.next()) {
            (Some(a), Some(b)) => glog_time(a, b),
            _ => None,
        };
        out.push(Unsupported {
            name: clip(name, 64),
            args: clip(args, MAX_ARGS),
            url,
            time_ns: time,
        });
    }
    out
}

fn host_outcome(r: &str) -> Outcome {
    let mut r = r.trim_end();
    let mut duration = None;
    if r.ends_with('>') {
        if let Some(open) = r.rfind(" <") {
            duration = r[open + 2..r.len() - 1]
                .parse::<f64>()
                .ok()
                .filter(|v| (0.0..1e9).contains(v))
                .map(|v| (v * 1e9).round() as u64);
            r = &r[..open];
        }
    }
    let mut toks = r.split_whitespace();
    let ret = toks.next().and_then(|t| {
        t.parse::<i64>()
            .ok()
            .or_else(|| i64::from_str_radix(t.strip_prefix("0x")?, 16).ok())
    });
    let errno = toks
        .next()
        .filter(|t| t.starts_with('E') && t.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
        .map(|name| Errno {
            code: errno_code(name).unwrap_or(0),
            name: name.to_string(),
        });
    Outcome {
        ret,
        errno: if ret.is_some_and(|v| v < 0) { errno } else { None },
        duration_ns: duration,
    }
}

pub fn parse_host(text: &str) -> Trace {
    let mut trace = Trace::default();
    let mut pending: HashMap<u32, usize> = HashMap::new();
    for line in text.lines() {
        trace.lines += 1;
        if trace.events.len() >= MAX_EVENTS {
            trace.truncated = true;
            break;
        }
        if parse_host_line(line, &mut trace, &mut pending).is_none() {
            trace.skipped_lines += 1;
        }
    }
    trace
}

fn parse_host_line(line: &str, trace: &mut Trace, pending: &mut HashMap<u32, usize>) -> Option<()> {
    let mut s = line.trim_start();
    let tid: u32 = if let Some(r) = s.strip_prefix("[pid") {
        let (n, rest) = r.trim_start().split_once(']')?;
        s = rest.trim_start();
        n.trim().parse().ok()?
    } else {
        let (n, rest) = s.split_once(' ')?;
        s = rest.trim_start();
        n.parse().ok()?
    };
    let mut time = None;
    if let Some((first, rest)) = s.split_once(' ') {
        if let Some(t) = clock_ns(first) {
            time = Some(t);
            s = rest.trim_start();
        }
    }
    if let Some(r) = s.strip_prefix("<... ") {
        let (name, rest) = r.split_once(" resumed>")?;
        let result = rest
            .rsplit_once(") = ")
            .map(|x| x.1)
            .or_else(|| rest.rsplit_once(" = ").map(|x| x.1))?;
        let out = host_outcome(result);
        let idx = match pending.remove(&tid) {
            Some(i) if trace.events[i].name == name => i,
            _ => {
                trace.events.push(SyscallEvent {
                    pid: tid,
                    tid,
                    name: clip(name, 64),
                    start_ns: match (time, out.duration_ns) {
                        (Some(t), Some(d)) => t.checked_sub(d),
                        _ => time,
                    },
                    ..Default::default()
                });
                trace.events.len() - 1
            }
        };
        let e = &mut trace.events[idx];
        e.ret = out.ret;
        e.errno = out.errno;
        e.duration_ns = out.duration_ns;
        e.complete = true;
        return Some(());
    }
    if let Some(args) = s.strip_suffix(" <unfinished ...>") {
        let open = args.find('(')?;
        let name = &args[..open];
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return None;
        }
        pending.insert(tid, trace.events.len());
        trace.events.push(SyscallEvent {
            pid: tid,
            tid,
            name: name.to_string(),
            args: clip(args[open + 1..].trim_end().trim_end_matches(','), MAX_ARGS),
            start_ns: time,
            ..Default::default()
        });
        return Some(());
    }
    let c = split_call(s)?;
    let out = host_outcome(c.result?);
    trace.events.push(SyscallEvent {
        pid: tid,
        tid,
        name: c.name.to_string(),
        args: clip(c.args, MAX_ARGS),
        start_ns: time,
        ret: out.ret,
        errno: out.errno,
        duration_ns: out.duration_ns,
        complete: true,
        ..Default::default()
    });
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: &str = "I1218 11:06:19.972928       1 strace.go:571] [   1:   1] python3 E openat(AT_FDCWD /, 0xfd47bf12a950 /proc/self/mountinfo, O_RDONLY|O_CLOEXEC, 0o0)";
    const X: &str = "I1218 11:06:19.972963       1 strace.go:609] [   1:   1] python3 X openat(AT_FDCWD /, 0xfd47bf12a950 /proc/self/mountinfo, O_RDONLY|O_CLOEXEC, 0o0) = 3 (0x3) (33.208µs)";
    const XERR: &str = "I1218 11:06:19.805308       1 strace.go:609] [   1:   1] python3 X faccessat(AT_FDCWD /, 0xfd47c04aa570 /etc/ld.so.preload, 0o4, 0x6474e552) = -1 errno=2 (no such file or directory) (11.75µs)";

    #[test]
    fn pairs_entry_and_exit() {
        let t = parse_runsc(&format!("{E}\n{X}\n"));
        assert_eq!(t.events.len(), 1);
        let e = &t.events[0];
        assert_eq!((e.pid, e.tid), (1, 1));
        assert_eq!(e.comm, "python3");
        assert_eq!(e.name, "openat");
        assert_eq!(e.ret, Some(3));
        assert_eq!(e.duration_ns, Some(33_208));
        assert!(e.complete);
        assert!(e.args.contains("/proc/self/mountinfo"));
        let start = e.start_ns.unwrap();
        assert_eq!(
            start % 86_400_000_000_000,
            ((11 * 60 + 6) * 60 + 19) * 1_000_000_000 + 972_928_000
        );
    }

    #[test]
    fn exit_without_entry_backdates_start_and_reads_errno() {
        let t = parse_runsc(XERR);
        let e = &t.events[0];
        assert_eq!(e.ret, Some(-1));
        assert_eq!(
            e.errno,
            Some(Errno {
                code: 2,
                name: "ENOENT".into()
            })
        );
        assert_eq!(e.duration_ns, Some(11_750));
        let end = glog_time("I1218", "11:06:19.805308").unwrap();
        assert_eq!(e.start_ns, Some(end - 11_750));
    }

    #[test]
    fn unfinished_entries_stay_incomplete() {
        let t = parse_runsc(&format!("{E}\n{E}\n"));
        assert_eq!(t.events.len(), 2);
        assert!(t.events.iter().all(|e| !e.complete));
    }

    #[test]
    fn durations() {
        assert_eq!(duration_ns("375ns"), Some(375));
        assert_eq!(duration_ns("3.292µs"), Some(3292));
        assert_eq!(duration_ns("1.5ms"), Some(1_500_000));
        assert_eq!(duration_ns("2.25s"), Some(2_250_000_000));
        assert_eq!(duration_ns("1m2s"), Some(62_000_000_000));
        assert_eq!(duration_ns("0x3"), None);
        assert_eq!(duration_ns("no such file"), None);
        assert_eq!(duration_ns("1e300s"), None);
    }

    #[test]
    fn quoted_args_with_equals_and_parens() {
        let line = r#"I1218 11:06:19.805308       1 strace.go:606] [   1:   2] x X write(0x1 pipe:[3], 0xaa "a) = 5 (b", 0x9) = 9 (0x9) (2µs)"#;
        let t = parse_runsc(line);
        assert_eq!(t.events[0].ret, Some(9));
        assert_eq!(t.events[0].duration_ns, Some(2000));
        assert_eq!(t.events[0].tid, 2);
    }

    #[test]
    fn host_lines() {
        let t = parse_host(
            "8787  11:07:11.911393 futex(0x61, FUTEX_WAKE_PRIVATE, 1) = 1 <0.000030>\n\
             8787  11:07:11.911464 statx(31, \"\", AT_EMPTY_PATH, STATX_ALL,  <unfinished ...>\n\
             8737  11:07:11.911452 <... futex resumed>) = 0 <0.000403>\n\
             8787  11:07:11.911533 <... statx resumed>{stx_mask=STATX_ALL}) = 0 <0.000041>\n\
             [pid 12] 11:07:11.911600 openat(AT_FDCWD, \"/x\", O_RDONLY) = -1 ENOENT (No such file or directory) <0.000010>\n\
             8787  11:07:11.911700 +++ exited with 0 +++\n",
        );
        assert_eq!(t.events.len(), 4);
        assert_eq!(t.events[0].duration_ns, Some(30_000));
        assert_eq!(t.events[1].name, "statx");
        assert!(t.events[1].complete);
        assert_eq!(t.events[1].duration_ns, Some(41_000));
        assert_eq!(t.events[2].name, "futex");
        assert_eq!(
            t.events[2].start_ns,
            Some(clock_ns("11:07:11.911452").unwrap() - 403_000)
        );
        assert_eq!(t.events[3].tid, 12);
        assert_eq!(t.events[3].errno.as_ref().unwrap().code, 2);
        assert_eq!(t.skipped_lines, 1);
    }

    fn noise(seed: u64, n: usize) -> String {
        let mut state = seed | 1;
        let alphabet = b"IEX[]():=0123456789 abcdefghijklmnop\n.,\"\\-<>";
        (0..n)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                alphabet[(state % alphabet.len() as u64) as usize] as char
            })
            .collect()
    }

    #[test]
    fn hostile_input_never_panics() {
        for seed in 0..200u64 {
            let s = noise(seed, 2000);
            let _ = parse_runsc(&s);
            let _ = parse_host(&s);
            let _ = parse_unsupported(&s);
        }
        for line in [E, X, XERR] {
            for cut in 0..line.len() {
                if line.is_char_boundary(cut) {
                    let _ = parse_runsc(&line[..cut]);
                    let _ = parse_host(&line[..cut]);
                }
            }
        }
        let weird = [
            "I9999 99:99:99.9999999999 1 strace.go:1] [ 99999999999: 1] a E x(",
            "I1218 11:06:19.1 1 strace.go:1] [1:1] a X x() = 1 (0x1) (99999999999999999999999s)",
            "I1218 11:06:19.1 1 strace.go:1] [1:1] a X x() = errno= (",
            "1 11:07:11.9 <... resumed>",
            "[pid  ] <... x resumed> = ",
            "4294967296 11:07:11.9 x() = 1 <1e400>",
        ];
        for w in weird {
            let _ = parse_runsc(w);
            let _ = parse_host(w);
            let _ = parse_unsupported(w);
        }
    }

    #[test]
    fn long_args_are_clipped_on_char_boundaries() {
        let arg = "µ".repeat(1000);
        let line = format!("I1218 11:06:19.1 1 strace.go:1] [1:1] a E write({arg})");
        let t = parse_runsc(&line);
        assert!(t.events[0].args.len() <= MAX_ARGS + 3);
    }
}
