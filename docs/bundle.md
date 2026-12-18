# Capture bundle format (version 1)

A capture bundle is a directory made by `capture/capture.sh` on a Linux host. The app treats it as untrusted input: every file has a size cap, run ids are checked before they are used as paths, and symlinks are refused.

```
bundle/
  manifest.json
  syscalls.json
  runs/<run-id>/
    config.json
    strace.log
    host-strace.log
    debug.log
    cpu.pprof
    metrics.txt
    metrics-series.txt
    bench/*.json
```

Only `manifest.json` and each listed run's `config.json` are required. A missing optional file hides the parts of the app that need it.

## manifest.json

| Field | Type | Meaning |
|---|---|---|
| `version` | number | Must be `1`. |
| `synthetic` | bool | `true` if generated rather than captured. The app labels such bundles. |
| `created` | string | UTC time of the capture, RFC 3339. |
| `host` | object | `kernel`, `arch` (`aarch64` / `x86_64`), `cpu`, `cpus`, `memory_mb`, `kvm`. No host or user names. |
| `runsc_version`, `docker_version` | string | As reported by `runsc --version` and `docker version`. |
| `commands` | object | Name to the exact command line used, for reproducibility. |
| `runs` | string[] | Run ids, in display order. Letters, digits, `-`, `_` and `.` only, at most 64 characters, at most 64 runs. |
| `notes` | string[] | Free text shown in the details panel. |

## syscalls.json

The unmodified output of `runsc help syscalls --format=json`:
`{"linux": {"<arch>": {"syscalls": {"<number>": {"name", "support", "note", "urls"?}}}}}`.
`support` is `Full Support`, `Partial Support` or `Unimplemented`. The tables are keyed by Go architecture names (`amd64`, `arm64`); the app maps `host.arch` (`x86_64`, `aarch64`) onto them.

## runs/&lt;id&gt;/config.json

| Field | Meaning |
|---|---|
| `runtime` | `runc` or `runsc`. |
| `label`, `description` | Shown in the run picker and details panel. |
| `flags` | runsc flags without the leading `--`, e.g. `{"platform": "systrap", "network": "sandbox"}`. |
| `skipped` | If set, why this configuration could not run on the host (for example no `/dev/kvm`). |

## runs/&lt;id&gt;/strace.log

The runsc boot log written with `--strace --debug --debug-log=<dir>/` (the `*.boot.txt` file). Syscall lines look like:

```
I1218 11:06:19.972928       1 strace.go:571] [   1:   1] python3 E openat(AT_FDCWD /, 0xfd47bf12a950 /proc/self/mountinfo, O_RDONLY|O_CLOEXEC, 0o0)
I1218 11:06:19.972963       1 strace.go:609] [   1:   1] python3 X openat(...) = 3 (0x3) (33.208µs)
I1218 11:06:19.805308       1 strace.go:609] [   1:   1] python3 X faccessat(...) = -1 errno=2 (no such file or directory) (11.75µs)
```

`[thread group: thread]` ids are inside the sandbox. `E` is entry, `X` is exit with the result and the Sentry-measured duration. Other lines (including `Unsupported syscall ...` from `compat.go`) are kept for the Blocked view and skipped by the syscall parser. Arguments are kept up to 400 bytes; at most 2,000,000 events are loaded per log.

## runs/&lt;id&gt;/host-strace.log

`strace -f -tt -T -p <pid>` of the Sentry process (`gvisor_sentry` in current releases) on the host: the host syscalls gVisor itself makes. `<unfinished ...>` / `<... resumed>` pairs are joined per thread.

## Size caps

| File | Cap |
|---|---|
| manifest.json | 1 MiB |
| config.json | 64 KiB |
| syscalls.json | 16 MiB |
| strace.log, host-strace.log | 256 MiB |
| debug.log | 64 MiB |
| bench/*.json, probe.json | 32 MiB each, at most 64 bench files |
| cpu.pprof | 64 MiB (256 MiB decompressed) |
| metrics.txt, metrics-series.txt | 32 MiB each |

## runs/&lt;id&gt;/bench/

Benchmarks run without tracing (tracing slows the Sentry down). Every file is optional.

| File | Producer | Content |
|---|---|---|
| `syscall.json` | `capture/workloads/syscall.c` | `{"tool":"gx-syscall","iterations":N,"results":[{"name":"getpid","ns_per_call":F}, {"name":"clock_gettime",...}, {"name":"read_devzero",...}]}` |
| `fio-<job>.json` | `fio --output-format=json` | Unmodified fio JSON. Jobs: `seqread`, `seqwrite`, `randread`, `randwrite`, `fsync`. |
| `metadata.json` | `capture/workloads/metadata.c` | `{"tool":"gx-metadata","files":N,"create_s":F,"stat_s":F,"delete_s":F}` |
| `iperf3-host.json`, `iperf3-c2c.json` | `iperf3 -J` | Unmodified iperf3 JSON, container to host and container to container. |
| `netlat.json` | `capture/workloads/netlat.c` | `{"tool":"gx-netlat","samples":N,"p50_us":F,"p99_us":F,"mean_us":F}` TCP request/response round trips. |
| `startup.json` | `capture.sh` | `{"tool":"gx-startup","samples_ms":[F,...]}` from `docker run` to the first line of output. |

## runs/&lt;id&gt;/probe.json

Compatibility probe (`capture/workloads/probe.c`), run under every runtime so results can be compared with runc:
`{"tool":"gx-probe","results":[{"name":"io_uring_setup","category":"syscall","ok":false,"errno":"ENOSYS","detail":"..."}]}`.
`errno` is null when `ok` is true.

## runs/&lt;id&gt;/cpu.pprof, metrics.txt, metrics-series.txt

`cpu.pprof`: gzipped pprof protobuf from `runsc debug --profile-cpu` of the Sentry while the traced workload ran. `metrics.txt`: gVisor metrics in Prometheus text format. `metrics-series.txt`: repeated `runsc export-metrics` snapshots taken every half second while the workload ran, concatenated. Each sample keeps its millisecond timestamp, and the app groups samples by timestamp to draw graphs. When it is present, the app uses it in place of `metrics.txt`.
