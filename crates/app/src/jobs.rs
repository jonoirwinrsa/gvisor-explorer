use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

use gx_model::Bundle;

use crate::data::RunExtras;

use crate::worker;

pub enum JobKind {
    Open(PathBuf),
    Demo,
}

pub enum Msg {
    Status(String),
    Done(Result<Box<(Bundle, Vec<RunExtras>)>, String>),
}

pub fn spawn(kind: JobKind, ctx: egui::Context) -> Receiver<Msg> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let progress = |s: String| {
            let _ = tx.send(Msg::Status(s));
            ctx.request_repaint();
        };
        let result = worker::catch("loader", || run(kind, &progress));
        let _ = tx.send(Msg::Done(result));
        ctx.request_repaint();
    });
    rx
}

fn run(kind: JobKind, progress: &dyn Fn(String)) -> Result<Box<(Bundle, Vec<RunExtras>)>, String> {
    let bundle = match kind {
        JobKind::Open(path) => {
            progress(format!("Reading {}…", path.display()));
            gx_bundle::load_dir(&path)
        }
        JobKind::Demo => {
            progress("Reading the demo capture…".into());
            crate::demo::bundle()
        }
    };
    let mut bundle = bundle.map_err(|e| format!("{e:#}"))?;
    progress("Reading benchmarks and profiles…".into());
    let (extras, warnings) = crate::data::build_extras(&bundle);
    bundle.warnings.extend(warnings);
    Ok(Box::new((bundle, extras)))
}
