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
| checkpoint/checkpoint.json | 1 MiB |
| checkpoint/smaps.txt | 16 MiB |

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

## checkpoint/

Optional. Written by the checkpoint step of `capture.sh`, which drives `runsc` directly on a plain OCI bundle (not through Docker) with the default runsc flags. The workload is `capture/workloads/warm.py`: it imports modules and builds a large in-memory table (the slow setup a checkpoint saves), prints one JSON line, then serves HTTP on 127.0.0.1:8080.

`checkpoint.json` (cap 1 MiB):

```json
{
  "tool": "gx-checkpoint",
  "runsc_version": "release-20261214.0",
  "workload": "one sentence describing warm.py",
  "cache_dropped": true,
  "cold": [{"start_ms": 410.2, "setup_ms": 640.8, "total_ms": 1090.4}],
  "checkpoint_ms": [170.3],
  "restore_ms": [180.1],
  "restore_full_ms": [230.5],
  "files": [{"name": "checkpoint.img", "bytes": 129451}, {"name": "pages.img", "bytes": 549232640}, {"name": "pages_meta.img", "bytes": 12574}],
  "compressed": {
    "checkpoint_ms": [270.0],
    "restore_ms": [900.0],
    "files": [{"name": "checkpoint.img", "bytes": 67912390}]
  },
  "metadata": {"runsc_version": "release-20261214.0", "cpu_features": "fp,asimd,...", "compression": "none", "network": "none", "host_fs": "readonly", "container_count": "1", "cpu_usage": "356.556762ms", "gvisor_cpu_usage": "356.511595ms"}
}
```

- Every `*_ms` array holds one value per sample, in milliseconds, and every time ends at the first successful HTTP response from inside the sandbox.
- `cold`: `runsc run` of a fresh sandbox. `start_ms` runs from launch to the first line of `warm.py` (sandbox boot plus interpreter start), `setup_ms` is the time `warm.py` reports for its setup, and `total_ms` runs from launch to the first response.
- `checkpoint_ms`: `runsc checkpoint --image-path`, after setup is done.
- `restore_ms`: `runsc restore` with the default `--background=true` (memory keeps loading after the restore returns). `restore_full_ms`: `--background=false`.
- `cache_dropped`: the host page cache was dropped before every restore, so the image is read from disk.
- `files`: the uncompressed checkpoint image. `compressed`: the same with `--compression=flate-best-speed`; a compressed image cannot be restored in the background.
- `metadata`: values from `runsc statefile -get <key> checkpoint.img`. `container_specs` is left out: it holds the container's environment and paths.

`smaps.txt` (cap 16 MiB): `/proc/1/smaps` of `warm.py`, read inside the sandbox with `runsc exec` just before the checkpoint. The app uses it to show which mappings fill `pages.img`.
