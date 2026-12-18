use std::collections::HashMap;

const MAX_HEADERS: usize = 200_000;
const MAX_LINE: usize = 64 * 1024;
const MAX_NAME: usize = 4096;
const ANON: &str = "[anon]";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    AppMemory,
    Stack,
    Libraries,
    Program,
    Files,
    Kernel,
}

impl Category {
    pub const ALL: [Category; 6] = [
        Category::AppMemory,
        Category::Stack,
        Category::Libraries,
        Category::Program,
        Category::Files,
        Category::Kernel,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::AppMemory => "App memory",
            Category::Stack => "Stacks",
            Category::Libraries => "Shared libraries",
            Category::Program => "Program",
            Category::Files => "Other files",
            Category::Kernel => "Kernel-provided",
        }
    }

    pub fn help(self) -> &'static str {
        match self {
            Category::AppMemory => {
                "Anonymous memory and the heap: everything the program allocated itself. It is written to \
                 pages.img, and it is almost always the bulk of the image."
            }
            Category::Stack => {
                "Thread stacks. They are anonymous memory, so the touched pages are written to pages.img, \
                 but they are usually small."
            }
            Category::Libraries => {
                "Shared libraries and extension modules. Pages that were only read are file-backed and \
                 reloaded from the image's filesystem; pages the loader wrote to are saved in pages.img."
            }
            Category::Program => {
                "The main executable. Its read-only pages are file-backed and not stored in pages.img; \
                 only modified pages (relocations, data) are."
            }
            Category::Files => {
                "Other memory-mapped files, such as data files or caches. Unmodified pages are re-read from \
                 the file, so they mostly stay out of pages.img."
            }
            Category::Kernel => {
                "Regions the sandbox kernel provides, such as the vDSO and vvar. They are recreated on \
                 restore and are not part of pages.img."
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mapping {
    pub name: String,
    pub category: Category,
    pub size_kb: u64,
    pub rss_kb: u64,
    pub anon_kb: u64,
    pub count: usize,
}

struct Acc {
    size: u64,
    rss: u64,
    anon: u64,
    count: usize,
    exec: bool,
}

fn truncate(s: &str) -> String {
    if s.len() <= MAX_NAME {
        return s.to_string();
    }
    let mut end = MAX_NAME;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

fn parse_header(line: &str) -> Option<(String, bool)> {
    let mut rest = line;
    let mut fields = [""; 5];
    for f in fields.iter_mut() {
        rest = rest.trim_start();
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        if end == 0 {
            return None;
        }
        *f = &rest[..end];
        rest = &rest[end..];
    }
    let (a, b) = fields[0].split_once('-')?;
    let hex = |s: &str| !s.is_empty() && s.len() <= 16 && s.bytes().all(|c| c.is_ascii_hexdigit());
    if !hex(a) || !hex(b) {
        return None;
    }
    let perms = fields[1].as_bytes();
    if perms.len() != 4
        || !perms
            .iter()
            .all(|c| matches!(c, b'r' | b'w' | b'x' | b'p' | b's' | b'-'))
    {
        return None;
    }
    let name = rest.trim();
    let name = if name.is_empty() {
        ANON.to_string()
    } else {
        truncate(name)
    };
    Some((name, perms[2] == b'x'))
}

fn parse_kb(rest: &str) -> Option<u64> {
    rest.split_whitespace().next()?.parse().ok()
}

fn categorize(name: &str, exec: bool) -> Category {
    if name == ANON || name == "[heap]" || name.starts_with("[anon") {
        Category::AppMemory
    } else if name.starts_with("[stack") {
        Category::Stack
    } else if name.starts_with('[') {
        Category::Kernel
    } else if name.contains(".so") {
        Category::Libraries
    } else if name.starts_with('/') && exec {
        Category::Program
    } else {
        Category::Files
    }
}

pub fn parse_smaps(text: &str) -> Vec<Mapping> {
    let mut acc: HashMap<String, Acc> = HashMap::new();
    let mut current: Option<String> = None;
    let mut headers = 0usize;
    for line in text.lines() {
        if line.len() > MAX_LINE {
            continue;
        }
        if let Some((name, exec)) = parse_header(line) {
            if headers >= MAX_HEADERS {
                break;
            }
            headers += 1;
            let e = acc.entry(name.clone()).or_insert(Acc {
                size: 0,
                rss: 0,
                anon: 0,
                count: 0,
                exec: false,
            });
            e.count += 1;
            e.exec |= exec;
            current = Some(name);
            continue;
        }
        let Some(name) = &current else { continue };
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(e) = acc.get_mut(name) else { continue };
        let slot = match key {
            "Size" => &mut e.size,
            "Rss" => &mut e.rss,
            "Anonymous" => &mut e.anon,
            _ => continue,
        };
        if let Some(kb) = parse_kb(rest) {
            *slot = slot.saturating_add(kb);
        }
    }
    let mut out: Vec<Mapping> = acc
        .into_iter()
        .map(|(name, a)| Mapping {
            category: categorize(&name, a.exec),
            name,
            size_kb: a.size,
            rss_kb: a.rss,
            anon_kb: a.anon,
            count: a.count,
        })
        .collect();
    out.sort_by(|a, b| b.rss_kb.cmp(&a.rss_kb).then_with(|| a.name.cmp(&b.name)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../fixtures/smaps.txt");

    fn find<'a>(m: &'a [Mapping], name: &str) -> Option<&'a Mapping> {
        m.iter().find(|x| x.name == name)
    }

    fn total(m: &[Mapping], c: Category) -> u64 {
        m.iter().filter(|x| x.category == c).map(|x| x.rss_kb).sum()
    }

    #[test]
    fn real_fixture() {
        let m = parse_smaps(FIXTURE);
        assert!(!m.is_empty());
        assert_eq!(m[0].name, "[anon]");
        assert_eq!(m[0].category, Category::AppMemory);
        let app = total(&m, Category::AppMemory);
        for c in Category::ALL {
            if c != Category::AppMemory {
                assert!(app > total(&m, c), "{c:?}");
            }
        }
        assert!(app > 500_000);
        assert_eq!(find(&m, "[heap]").unwrap().category, Category::AppMemory);
        let py = m.iter().find(|x| x.name.contains("libpython3.12.so")).unwrap();
        assert_eq!(py.category, Category::Libraries);
        assert!(py.rss_kb > 1000);
        assert_eq!(
            find(&m, "/usr/local/bin/python3.12").unwrap().category,
            Category::Program
        );
        if let Some(v) = find(&m, "[vdso]") {
            assert_eq!(v.category, Category::Kernel);
        }
        assert!(m.windows(2).all(|w| w[0].rss_kb >= w[1].rss_kb));
    }

    #[test]
    fn small_sample() {
        let text = "\
00400000-00401000 r-xp 00000000 00:01 5 /usr/bin/prog
Size:                  4 kB
Rss:                   4 kB
Anonymous:             0 kB
VmFlags: rd ex mr mw me
00600000-00602000 rw-p 00000000 00:00 0
Size:                  8 kB
Rss:                   8 kB
Anonymous:             8 kB
00800000-00801000 rw-p 00000000 00:00 0
Size:                  4 kB
Rss:                   2 kB
Anonymous:             2 kB
7f000000-7f001000 r-xp 00000000 00:01 7 /lib/libc.so.6
Size:                  4 kB
Rss:                   4 kB
7f100000-7f101000 r--p 00000000 00:01 8 /data/blob.bin
Size:                  4 kB
Rss:                   1 kB
7f200000-7f201000 rw-p 00000000 00:00 0 [stack]
Size:                  4 kB
Rss:                   4 kB
7f300000-7f301000 r--p 00000000 00:00 0 [vvar]
Size:                  4 kB
Rss:                   0 kB
7f400000-7f401000 r--p 00000000 00:01 9 /path with spaces/file.txt
Size:                  4 kB
";
        let m = parse_smaps(text);
        let anon = find(&m, "[anon]").unwrap();
        assert_eq!(
            (anon.size_kb, anon.rss_kb, anon.anon_kb, anon.count),
            (12, 10, 10, 2)
        );
        assert_eq!(find(&m, "/usr/bin/prog").unwrap().category, Category::Program);
        assert_eq!(find(&m, "/lib/libc.so.6").unwrap().category, Category::Libraries);
        assert_eq!(find(&m, "/data/blob.bin").unwrap().category, Category::Files);
        assert_eq!(find(&m, "[stack]").unwrap().category, Category::Stack);
        assert_eq!(find(&m, "[vvar]").unwrap().category, Category::Kernel);
        assert!(find(&m, "/path with spaces/file.txt").is_some());
        assert_eq!(m[0].name, "[anon]");
    }

    #[test]
    fn saturates() {
        let text = "\
1000-2000 rw-p 00000000 00:00 0
Rss: 18446744073709551615 kB
2000-3000 rw-p 00000000 00:00 0
Rss: 5 kB
";
        let m = parse_smaps(text);
        assert_eq!(m[0].rss_kb, u64::MAX);
    }

    #[test]
    fn caps_and_limits() {
        let mut text = String::new();
        for i in 0..200_010u64 {
            text.push_str(&format!("{i:x}-{:x} rw-p 00000000 00:00 0\nRss: 1 kB\n", i + 1));
        }
        let m = parse_smaps(&text);
        assert_eq!(m[0].count, 200_000);

        let long = "x".repeat(70_000);
        let m = parse_smaps(&format!("1000-2000 rw-p 0 0:0 0 /{long}\nRss: 1 kB\n"));
        assert!(m.is_empty());

        let name = format!("/{}", "é".repeat(5000));
        let m = parse_smaps(&format!("1000-2000 r--p 0 0:0 0 {name}\nRss: 1 kB\n"));
        assert!(m[0].name.len() <= 4096);
    }

    #[test]
    fn garbage_never_panics() {
        for s in [
            "",
            "\n\n",
            "Rss: 5 kB\n",
            "zz-yy rwxp 0 0 0\n",
            "1000-2000\n",
            "1000-2000 rw-p\nRss: abc kB\nRss:\nSize\n:\n",
            "-- ---- - - -\n",
            "1000-2000 rw-p 0 0:0 0 [\nRss: -5 kB\n",
            "\u{0}\u{1}\u{ffff}é\n",
        ] {
            let _ = parse_smaps(s);
        }
        let _ = parse_smaps(&"1000-2000 rw-p 0 0:0 0 /é\n".repeat(1000));
    }

    #[test]
    fn category_text() {
        for c in Category::ALL {
            assert!(!c.label().is_empty());
            assert!(!c.help().is_empty());
        }
        assert_eq!(Category::AppMemory.label(), "App memory");
        assert_eq!(Category::Stack.label(), "Stacks");
        assert_eq!(Category::Libraries.label(), "Shared libraries");
        assert_eq!(Category::Program.label(), "Program");
        assert_eq!(Category::Files.label(), "Other files");
        assert_eq!(Category::Kernel.label(), "Kernel-provided");
    }
}
