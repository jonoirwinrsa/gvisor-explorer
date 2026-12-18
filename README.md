# gVisor Explorer

A macOS desktop app for learning how [gVisor](https://gvisor.dev) works, from real captures of containers running under it.

gVisor runs containers on its own kernel, the *Sentry*, instead of the host's. This app shows what that means in practice:

- **How it works**: the path one system call takes (app, platform trap, Sentry, netstack or Gofer, host kernel), drawn for the run's settings, and how many host syscalls the Sentry made while serving the app's.
- **What it blocks**: which syscalls and features failed or are not implemented, gathered from gVisor's own logs, the syscall trace and a compatibility probe, with the reason and what apps usually do about it.
- **What it costs**: disk, network, syscall and startup benchmarks under plain runc and several runsc configurations, with the overhead and a short explanation of each gap.
- **What checkpointing buys**: a cold start raced against a restore of the same app from a gVisor checkpoint, and what the checkpoint image is made of.

gVisor only runs on Linux, so the app never runs it. A capture script runs the workloads on a Linux host and writes a *capture bundle*; the app opens the bundle. A real capture ships with the app, so it works without Linux at all.

![How it works](docs/how.png)

## Views

- **How it works**: a diagram of gVisor's parts. Click a component for an explanation and a link to the data that shows it. Below it, the app's syscalls against the host syscalls the Sentry made, per family.
- **Syscalls**: every syscall the app made, from `runsc --strace`, coloured by gVisor's support level (from `runsc help syscalls`). Filter by thread, error code, or partial/unimplemented only. A zoomable per-thread timeline and a treemap of where the time went.
- **Blocked**: unsupported syscalls from the debug log, calls that failed with telling errors, and probe results compared with runc.
- **Profile**: the Sentry's CPU profile (`runsc debug --profile-cpu`) as a flame graph, coloured by gVisor subsystem (syscalls, VFS, filesystems, Gofer, netstack, platform, memory, Go runtime).
- **Performance**: a matrix of every measurement against every runtime configuration, coloured by overhead against runc, and bars for one measurement with the reason for the largest gap.
- **Metrics**: gVisor's own Prometheus metrics for the run, searchable, with explanations for the useful ones. Click one to graph it over the run (rate and running total for counters).
- **Checkpoint**: a Python app with slow setup, cold-started with `runsc run` and restored with `runsc restore`, timed to its first answered request, split into sandbox boot, interpreter start and setup. Next to it, the image files, the effect of compression, what `runsc statefile` recorded, and a treemap of the memory mappings that fill `pages.img`.

Every column header, number and component has a tooltip; each view has an (i) at the top right that explains it, and **? Help** opens a glossary.

![Syscalls](docs/syscalls.png)

![Performance](docs/performance.png)

![Checkpoint](docs/checkpoint.png)

## What the demo capture shows

Measured on an arm64 Linux VM with the systrap platform (no KVM), so treat the exact numbers as illustrative:

- **Syscalls are about 12x slower** (getpid: 98 ns under runc, about 1.2 µs under runsc). Every call is trapped and handled by the Sentry, so cheap calls show the biggest relative cost. The setting barely matters here, because all of these configurations use systrap.
- **Networking costs throughput**: container-to-host iperf3 drops from about 103 Gbit/s under runc to about 33 Gbit/s with netstack, and recovers to about 67 Gbit/s with `--network=host`.
- **fsync looks over 100x faster** under the default rootfs overlay, because writes stay inside the sandbox and never wait for the host disk. With `--overlay2=none` fsync costs the same as runc. This is a durability trade-off, not a speed-up.
- **Blocked**: `perf_event_open` (ENODEV), `io_uring_setup` (ENOSYS, off by default), `userfaultfd`, `fanotify_init` and new syscalls such as `process_madvise` fail; most programs fall back without noticing.
- **Restoring beats starting**: a Python app that spends about 0.9 s building a 3-million-entry table answers its first request 1.01 s after `runsc run`, but 195 ms after `runsc restore` of a checkpoint taken after setup (5.2x faster). Taking the checkpoint takes 135 ms. The 524 MiB image is almost all `pages.img` (the app's memory; the Sentry's own state is 126 KiB). Compressed it shrinks 8x to 65 MiB, but then it restores in 599 ms, because it can't load in the background.
- **The Sentry's CPU** goes mostly to the Go runtime, the systrap platform and netstack; in a traced run, writing the `--strace` log itself is a large share, and the Profile view says so.

## Install and run

Requires Rust (the toolchain is pinned in `rust-toolchain.toml`; rustup installs it).

```sh
cargo build --release
./target/release/gvisor-explorer --demo
```

```sh
gvisor-explorer                # empty window: Open bundle..., or drop a bundle folder on the window
gvisor-explorer <bundle-dir>   # open a capture bundle
gvisor-explorer --demo         # the bundled real capture
```

Keyboard: `⌘I` shows or hides the details panel. In the timeline, scrolling or pinching over the bars zooms, drag or horizontal scroll pans, double-click resets.

## Capturing your own bundle

On a Linux host (or VM) with Docker and `runsc` installed:

```sh
sudo capture/capture.sh ./my-bundle
```

The script registers the runsc runtime variants it needs with Docker, runs small, repeatable workloads (syscall loop, fio, file metadata, iperf3, TCP round trips, startup, a compatibility probe and a traced Python workload) under runc and each runsc configuration, and writes the bundle. It records the exact commands in `manifest.json` and strips host and user names. KVM runs are skipped, with a reason, when `/dev/kvm` is missing. The format is described in [docs/bundle.md](docs/bundle.md).

The demo bundle was captured with runsc `release-20261214.0` on an arm64 Linux VM on Apple silicon, with the systrap platform. Numbers from a VM are noisier than from bare metal; they are there to explain gVisor, not to benchmark it.

## Project layout

| Crate | What it does |
|---|---|
| `crates/model` (`gx-model`) | Bundle types: manifest, runs, syscall events, gVisor's support table |
| `crates/bundle` (`gx-bundle`) | Loads and validates bundles; size caps, no path traversal, no symlinks |
| `crates/strace` (`gx-strace`) | Parses `runsc --strace` logs, host `strace -f` output and "Unsupported syscall" lines |
| `crates/pprof` (`gx-pprof`) | Decodes gzipped pprof profiles and folds stacks by gVisor subsystem |
| `crates/bench` (`gx-bench`) | Parses fio, iperf3 and the capture's own JSON, the compatibility probe and Prometheus metrics |
| `crates/checkpoint` (`gx-checkpoint`) | Parses the checkpoint measurements and `/proc/<pid>/smaps` |
| `crates/analysis` (`gx-analysis`) | Per-syscall and per-thread stats, syscall families, blocked items, app/host comparison |
| `crates/treemap` (`gx-treemap`) | Squarified treemap layout |
| `crates/app` (`gvisor-explorer`) | The egui app |
| `capture/` | The capture script and its workloads |

Bundles are treated as untrusted input: every file has a size cap, run ids are checked before they become paths, parsers never panic on malformed lines (there are hostile-input tests for each), and counts are capped.

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The screenshots in `docs/` are rendered offscreen from the demo bundle:

```sh
GX_SHOT_DIR=docs cargo test -p gvisor-explorer -- --ignored screenshots
```

The icon is generated by `cargo run -p gvisor-explorer --example make_icon`.

## License

MIT. See [LICENSE](LICENSE).
