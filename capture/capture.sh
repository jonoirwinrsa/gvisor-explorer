#!/usr/bin/env bash
set -euo pipefail

usage() { echo "usage: capture.sh <out-dir>" >&2; exit 2; }
[ $# -eq 1 ] || usage

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
mkdir -p "$1"
OUT="$(cd "$1" && pwd)"
WORK=/var/lib/gvx-capture
LOGDIR="$WORK/runsc-logs"
BIN="$WORK/bin"
DOCKER_RUNSC_ROOT=/var/run/docker/runtime-runc/moby

PY_IMG=python:3.12-slim-bookworm
GCC_IMG=gcc:14.2.0
BASE_IMG=debian:12.8-slim
BENCH_IMG=gvx-bench:1

FIO_SIZE=256M
FIO_RUNTIME=10
IPERF_SECS=5
STARTUP_N=10
NETLAT_N=20000
META_FILES=5000
SYSCALL_ITERS=2000000
TRACE_SECS=5
WORKLOAD_SECS=30
METRICS_INTERVAL=0.5
METRICS_MAX_SAMPLES=600
STRACE_MAX_BYTES=$((8 * 1024 * 1024))

log() { printf '[%s] %s\n' "$(date -u +%H:%M:%S)" "$*" >&2; }
die() { log "ERROR: $*"; exit 1; }

command -v docker >/dev/null || die "docker not found"
RUNSC="$(command -v runsc)" || die "runsc not found"
[ "$(id -u)" -eq 0 ] || die "run as root (needs to edit /etc/docker/daemon.json and attach strace)"

json_escape() { printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g' | tr -d '\n\r\t'; }

declare -a COMMANDS_K=() COMMANDS_V=() NOTES=() RUN_IDS=()
add_command() { COMMANDS_K+=("$1"); COMMANDS_V+=("$2"); }
add_note() { NOTES+=("$1"); }

pyx() {
	docker run --rm -i -v /etc/docker:/etc/docker -e GX_RUNTIMES "$PY_IMG" python3 -I - "$@"
}

KERNEL_RAW="$(uname -r)"
KERNEL="$(printf '%s' "$KERNEL_RAW" | sed -E 's/^([0-9]+\.[0-9]+(\.[0-9]+)?).*/\1/')"
ARCH="$(uname -m)"
CPUS="$(nproc)"
MEM_MB="$(awk '/MemTotal/ {printf "%d", $2/1024}' /proc/meminfo)"
CPU_MODEL="$(lscpu 2>/dev/null | sed -n 's/^Model name:[[:space:]]*//p' | head -1 || true)"
if [ -z "$CPU_MODEL" ] || [ "$CPU_MODEL" = "-" ]; then
	CPU_MODEL="$(sed -n 's/^model name[[:space:]]*:[[:space:]]*//p' /proc/cpuinfo | head -1 || true)"
fi
if [ -z "$CPU_MODEL" ] || [ "$CPU_MODEL" = "-" ]; then
	if grep -qi '^CPU implementer.*0x61' /proc/cpuinfo 2>/dev/null; then
		CPU_MODEL="Apple silicon (Linux VM)"
	else
		CPU_MODEL="unknown $ARCH CPU"
	fi
fi
if [ -e /dev/kvm ]; then HAVE_KVM=true; else HAVE_KVM=false; fi
RUNSC_VERSION="$("$RUNSC" --version 2>&1 | head -1 | sed 's/^runsc version //')"
DOCKER_VERSION="$(docker version --format '{{.Server.Version}}')"
log "host: kernel=$KERNEL arch=$ARCH cpus=$CPUS mem=${MEM_MB}MB kvm=$HAVE_KVM"
log "runsc $RUNSC_VERSION, docker $DOCKER_VERSION"

log "verifying runsc flags against 'runsc flags'"
RUNSC_FLAGS="$("$RUNSC" flags 2>&1)"
for f in platform network overlay2 directfs strace debug debug-log profile metric-server; do
	grep -qE "^[[:space:]]+-$f( |$)" <<<"$RUNSC_FLAGS" || die "runsc has no --$f flag"
done
DEBUG_HELP="$("$RUNSC" help debug 2>&1)"
grep -q -- '-profile-cpu' <<<"$DEBUG_HELP" || die "runsc debug has no --profile-cpu"
"$RUNSC" help export-metrics >/dev/null 2>&1 || die "runsc has no export-metrics"
"$RUNSC" help syscalls >/dev/null 2>&1 || die "runsc has no syscalls help"
OVERLAY_HELP="$(printf '%s\n' "$RUNSC_FLAGS" | sed -n '/^[[:space:]]*-overlay2/,/^[[:space:]]*-override-procs/p' | sed '$d')"
log "overlay2 flag: $(printf '%s' "$OVERLAY_HELP" | tr -s ' \n\t' ' ')"
add_note "Flags verified against 'runsc flags' of $RUNSC_VERSION: --platform, --network, --overlay2 (values none | root:self | root:memory | all:memory; default root:self; --overlay is deprecated), --directfs (default true), --strace, --debug, --debug-log, --profile, --metric-server."

rm -rf "${OUT:?}/runs" "${OUT:?}/manifest.json" "${OUT:?}/syscalls.json"
mkdir -p "$OUT/runs" "$WORK" "$BIN"
rm -rf "${LOGDIR:?}"
mkdir -p "$LOGDIR"

declare -a CFG_ID=() CFG_RT=() CFG_LABEL=() CFG_DESC=() CFG_ARGS=() CFG_FLAGS=() CFG_SKIP=()
add_config() {
	CFG_ID+=("$1"); CFG_RT+=("$2"); CFG_LABEL+=("$3"); CFG_DESC+=("$4"); CFG_ARGS+=("$5"); CFG_FLAGS+=("$6"); CFG_SKIP+=("${7:-}")
}
add_config runc runc "runc" "Plain runc (Docker default runtime) on the host kernel, the baseline." "" ""
add_config runsc-default runsc "runsc (defaults)" "gVisor with its defaults: systrap platform, netstack networking, rootfs overlay backed by a file, directfs on." "" '"platform": "systrap", "network": "sandbox", "overlay2": "root:self", "directfs": "true"'
KVM_SKIP=""
[ "$HAVE_KVM" = true ] || KVM_SKIP="No /dev/kvm on this host (nested virtualization is not available), so the kvm platform cannot run."
add_config runsc-kvm runsc "runsc --platform=kvm" "gVisor with the KVM platform: the Sentry runs as a guest kernel using hardware virtualization." "--platform=kvm" '"platform": "kvm", "network": "sandbox", "overlay2": "root:self", "directfs": "true"' "$KVM_SKIP"
add_config runsc-hostnet runsc "runsc --network=host" "gVisor using the host network stack instead of netstack: fewer layers for packets, weaker isolation." "--network=host" '"platform": "systrap", "network": "host", "overlay2": "root:self", "directfs": "true"'
add_config runsc-overlay-off runsc "runsc --overlay2=none" "Rootfs overlay off: writes to the container rootfs go through the Gofer to the host filesystem." "--overlay2=none" '"platform": "systrap", "network": "sandbox", "overlay2": "none", "directfs": "true"'
add_config runsc-overlay-memory runsc "runsc --overlay2=root:memory" "Rootfs overlay whose upper layer lives in sandbox memory instead of a host file." "--overlay2=root:memory" '"platform": "systrap", "network": "sandbox", "overlay2": "root:memory", "directfs": "true"'
add_config runsc-nodirectfs runsc "runsc --directfs=false" "directfs off: file access goes through the Gofer over LISAFS instead of the Sentry using host file descriptors directly." "--directfs=false" '"platform": "systrap", "network": "sandbox", "overlay2": "root:self", "directfs": "false"'

TRACE_ARGS="--strace --debug --debug-log=$LOGDIR/ --profile"

log "registering docker runtimes in /etc/docker/daemon.json"
RT_SPEC=""
for i in "${!CFG_ID[@]}"; do
	[ "${CFG_RT[$i]}" = runsc ] || continue
	[ -z "${CFG_SKIP[$i]}" ] || continue
	RT_SPEC+="${CFG_ID[$i]}|${CFG_ARGS[$i]}"$'\n'
done
RT_SPEC+="runsc-trace|$TRACE_ARGS"$'\n'
GX_RUNTIMES="runsc_path=$RUNSC"$'\n'"$RT_SPEC"
export GX_RUNTIMES
CHANGED="$(pyx <<'PY'
import json, os, shutil
path = "/etc/docker/daemon.json"
try:
    cfg = json.load(open(path))
except FileNotFoundError:
    cfg = {}
lines = [l for l in os.environ["GX_RUNTIMES"].split("\n") if l]
runsc = lines[0].split("=", 1)[1]
before = json.dumps(cfg, sort_keys=True)
rts = cfg.setdefault("runtimes", {})
for l in lines[1:]:
    name, args = l.split("|", 1)
    entry = {"path": runsc}
    if args.strip():
        entry["runtimeArgs"] = args.split()
    rts[name] = entry
if json.dumps(cfg, sort_keys=True) != before:
    if os.path.exists(path):
        shutil.copy(path, path + ".gvx-bak")
    json.dump(cfg, open(path, "w"), indent=2)
    print("changed")
PY
)"
if [ "$CHANGED" = changed ]; then
	log "daemon.json changed, restarting docker"
	if command -v systemctl >/dev/null && systemctl is-active --quiet docker; then
		systemctl restart docker
	else
		kill -HUP "$(pidof dockerd)"
	fi
	for _ in $(seq 1 60); do docker info >/dev/null 2>&1 && break; sleep 1; done
fi
for i in "${!CFG_ID[@]}"; do
	{ [ "${CFG_RT[$i]}" = runsc ] && [ -z "${CFG_SKIP[$i]}" ]; } || continue
	grep -q "\"${CFG_ID[$i]}\"" <<<"$(docker info --format '{{json .Runtimes}}')" || die "docker runtime ${CFG_ID[$i]} not registered"
done
add_command "runtimes" "daemon.json runtimes: $(printf '%s' "$RT_SPEC" | tr '\n' ';' | sed 's/|/ => runsc /g')"

log "pulling pinned images"
for img in "$PY_IMG" "$GCC_IMG" "$BASE_IMG"; do docker pull -q "$img" >/dev/null; done
digest() { docker image inspect --format '{{index .RepoDigests 0}}' "$1" 2>/dev/null || echo "$1 (local)"; }

log "building static workload binaries with $GCC_IMG"
BUILD_CMD='for f in syscall metadata netlat probe; do gcc -static -O2 -Wall -o /out/gx-$f /src/$f.c || exit 1; done'
docker run --rm -v "$SCRIPT_DIR/workloads:/src:ro" -v "$BIN:/out" "$GCC_IMG" sh -c "$BUILD_CMD"
add_command "build" "docker run --rm -v workloads:/src:ro -v bin:/out $GCC_IMG sh -c '$BUILD_CMD'"

if ! docker image inspect "$BENCH_IMG" >/dev/null 2>&1; then
	log "building $BENCH_IMG (fio + iperf3 on $BASE_IMG)"
	docker build -q -t "$BENCH_IMG" - >/dev/null <<DOCKERFILE
FROM $BASE_IMG
RUN apt-get update && apt-get install -y --no-install-recommends fio iperf3 ca-certificates && rm -rf /var/lib/apt/lists/*
DOCKERFILE
fi
FIO_VERSION="$(docker run --rm "$BENCH_IMG" fio --version)"
IPERF_VERSION="$(docker run --rm "$BENCH_IMG" iperf3 --version | head -1)"
add_note "Images: $PY_IMG = $(digest "$PY_IMG"); $GCC_IMG = $(digest "$GCC_IMG"); $BASE_IMG = $(digest "$BASE_IMG"); $BENCH_IMG is $BASE_IMG plus apt fio and iperf3 ($FIO_VERSION, $IPERF_VERSION)."
add_note "All containers use Docker's default security options (default seccomp profile and capabilities); except the compatibility probe, which runs with seccomp=unconfined so that Docker's default seccomp profile (which answers EPERM to many syscalls under both runtimes) does not hide the runtime's own behaviour."
add_note "Benchmarks run without tracing. Parameters: fio size=$FIO_SIZE runtime=${FIO_RUNTIME}s (psync, buffered, container rootfs); iperf3 -t $IPERF_SECS; netlat $NETLAT_N round trips of 64 bytes; metadata $META_FILES files; syscall $SYSCALL_ITERS iterations; startup $STARTUP_N samples."

SERVERS=(gvx-iperf-host gvx-iperf-c2c gvx-netlat gvx-trace)
cleanup() {
	docker rm -f "${SERVERS[@]}" >/dev/null 2>&1 || true
}
trap cleanup EXIT
cleanup

log "starting servers (runc): iperf3 on host network, iperf3 + netlat on the bridge"
docker run -d --name gvx-iperf-host --runtime=runc --network=host "$BENCH_IMG" iperf3 -s -p 5301 >/dev/null
docker run -d --name gvx-iperf-c2c --runtime=runc "$BENCH_IMG" iperf3 -s -p 5201 >/dev/null
docker run -d --name gvx-netlat --runtime=runc -v "$BIN:/gx:ro" "$BENCH_IMG" /gx/gx-netlat server 7000 >/dev/null
HOST_GW="$(docker network inspect bridge --format '{{(index .IPAM.Config 0).Gateway}}')"
C2C_IP="$(docker inspect -f '{{(index .NetworkSettings.Networks "bridge").IPAddress}}' gvx-iperf-c2c)"
NETLAT_IP="$(docker inspect -f '{{(index .NetworkSettings.Networks "bridge").IPAddress}}' gvx-netlat)"
log "bridge gateway=$HOST_GW iperf3-c2c=$C2C_IP netlat=$NETLAT_IP"
sleep 2

only_json() { sed -n '/^{/,$p'; }

run_in() {
	local rt="$1"; shift
	local opts=()
	while [ "${1:-}" = --security-opt ]; do opts+=("$1" "$2"); shift 2; done
	docker run --rm --runtime="$rt" "${opts[@]}" -v "$BIN:/gx:ro" "$BENCH_IMG" "$@"
}

bench_step() {
	local name="$1" file="$2"; shift 2
	log "  $name"
	if "$@" 2>"$file.err" | only_json >"$file.tmp" && [ -s "$file.tmp" ]; then
		mv "$file.tmp" "$file"
	else
		log "  WARN: $name failed: $(tail -c 300 "$file.err" | tr '\n' ' ')"
		rm -f "$file.tmp"
	fi
	rm -f "$file.err"
}

write_config() {
	local dir="$1" runtime="$2" label="$3" desc="$4" flags="$5" skip="$6"
	{
		printf '{\n  "runtime": "%s",\n  "label": "%s",\n  "description": "%s",\n  "flags": {%s}' \
			"$runtime" "$(json_escape "$label")" "$(json_escape "$desc")" "$flags"
		[ -z "$skip" ] || printf ',\n  "skipped": "%s"' "$(json_escape "$skip")"
		printf '\n}\n'
	} >"$dir/config.json"
}

fio_job() {
	local rt="$1" name="$2"; shift 2
	run_in "$rt" sh -c "mkdir -p /var/tmp/gx && fio --name=$name --directory=/var/tmp/gx --size=$FIO_SIZE --ioengine=psync --output-format=json $* ; rm -rf /var/tmp/gx"
}

bench_config() {
	local id="$1" rt="$2" dir="$OUT/runs/$1"
	local b="$dir/bench"
	mkdir -p "$b"
	log "== benchmarking $id (runtime $rt)"
	run_in "$rt" true >/dev/null 2>&1 || { log "WARN: $id cannot start a container"; return 1; }

	bench_step "syscall" "$b/syscall.json" run_in "$rt" /gx/gx-syscall "$SYSCALL_ITERS"
	bench_step "metadata" "$b/metadata.json" run_in "$rt" /gx/gx-metadata /var/tmp/gx-meta "$META_FILES"
	bench_step "fio seqread" "$b/fio-seqread.json" fio_job "$rt" seqread --rw=read --bs=1M --runtime=$FIO_RUNTIME --time_based
	bench_step "fio seqwrite" "$b/fio-seqwrite.json" fio_job "$rt" seqwrite --rw=write --bs=1M --runtime=$FIO_RUNTIME --time_based
	bench_step "fio randread" "$b/fio-randread.json" fio_job "$rt" randread --rw=randread --bs=4k --runtime=$FIO_RUNTIME --time_based
	bench_step "fio randwrite" "$b/fio-randwrite.json" fio_job "$rt" randwrite --rw=randwrite --bs=4k --runtime=$FIO_RUNTIME --time_based
	bench_step "fio fsync" "$b/fio-fsync.json" fio_job "$rt" fsync --rw=write --bs=4k --fsync=1 --runtime=$FIO_RUNTIME --time_based
	bench_step "iperf3 container->host" "$b/iperf3-host.json" run_in "$rt" iperf3 -J -c "$HOST_GW" -p 5301 -t "$IPERF_SECS"
	bench_step "iperf3 container->container" "$b/iperf3-c2c.json" run_in "$rt" iperf3 -J -c "$C2C_IP" -p 5201 -t "$IPERF_SECS"
	bench_step "netlat" "$b/netlat.json" run_in "$rt" /gx/gx-netlat client "$NETLAT_IP" 7000 "$NETLAT_N"
	bench_step "probe" "$dir/probe.json" run_in "$rt" --security-opt seccomp=unconfined /gx/gx-probe

	log "  startup x$STARTUP_N"
	run_in "$rt" echo warm >/dev/null 2>&1 || true
	local samples="" s e
	for _ in $(seq 1 "$STARTUP_N"); do
		s="$(date +%s%N)"
		e="$(docker run --rm --runtime="$rt" "$BASE_IMG" echo ready | { read -r _; date +%s%N; cat >/dev/null; })"
		samples+="$(awk -v s="$s" -v e="$e" 'BEGIN{printf "%.1f", (e-s)/1e6}'),"
	done
	printf '{"tool":"gx-startup","samples_ms":[%s]}\n' "${samples%,}" >"$b/startup.json"
}

add_command "syscall" "docker run --rm --runtime=<rt> -v bin:/gx:ro $BENCH_IMG /gx/gx-syscall $SYSCALL_ITERS"
add_command "metadata" "docker run --rm --runtime=<rt> -v bin:/gx:ro $BENCH_IMG /gx/gx-metadata /var/tmp/gx-meta $META_FILES"
add_command "fio" "docker run --rm --runtime=<rt> $BENCH_IMG fio --name=<job> --directory=/var/tmp/gx --size=$FIO_SIZE --ioengine=psync --output-format=json --runtime=$FIO_RUNTIME [seqread: --rw=read --bs=1M --time_based | seqwrite: --rw=write --bs=1M --time_based | randread: --rw=randread --bs=4k --time_based | randwrite: --rw=randwrite --bs=4k --time_based | fsync: --rw=write --bs=4k --fsync=1 --time_based]"
add_command "iperf3-host" "server: docker run -d --runtime=runc --network=host $BENCH_IMG iperf3 -s -p 5301; client: docker run --rm --runtime=<rt> $BENCH_IMG iperf3 -J -c <bridge gateway> -p 5301 -t $IPERF_SECS"
add_command "iperf3-c2c" "server: docker run -d --runtime=runc $BENCH_IMG iperf3 -s -p 5201; client: docker run --rm --runtime=<rt> $BENCH_IMG iperf3 -J -c <server container ip> -p 5201 -t $IPERF_SECS"
add_command "netlat" "server: docker run -d --runtime=runc -v bin:/gx:ro $BENCH_IMG /gx/gx-netlat server 7000; client: docker run --rm --runtime=<rt> -v bin:/gx:ro $BENCH_IMG /gx/gx-netlat client <server container ip> 7000 $NETLAT_N"
add_command "probe" "docker run --rm --runtime=<rt> --security-opt seccomp=unconfined -v bin:/gx:ro $BENCH_IMG /gx/gx-probe"
add_command "startup" "docker run --rm --runtime=<rt> $BASE_IMG echo ready (wall time to first output line, $STARTUP_N samples)"

for i in "${!CFG_ID[@]}"; do
	id="${CFG_ID[$i]}"
	mkdir -p "$OUT/runs/$id"
	write_config "$OUT/runs/$id" "${CFG_RT[$i]}" "${CFG_LABEL[$i]}" "${CFG_DESC[$i]}" "${CFG_FLAGS[$i]}" "${CFG_SKIP[$i]}"
	RUN_IDS+=("$id")
	if [ -n "${CFG_SKIP[$i]}" ]; then
		log "== skipping $id: ${CFG_SKIP[$i]}"
		continue
	fi
	bench_config "$id" "${CFG_RT[$i]/runsc/$id}" || write_config "$OUT/runs/$id" "${CFG_RT[$i]}" "${CFG_LABEL[$i]}" "${CFG_DESC[$i]}" "${CFG_FLAGS[$i]}" "Could not run benchmarks for this configuration."
done

log "== traced run (runsc-trace) of the realistic workload"
TRACE_DIR="$OUT/runs/runsc-default"
rm -f "${LOGDIR:?}"/*
TRACE_RUN="docker run -d --name gvx-trace --runtime=runsc-trace --security-opt seccomp=unconfined -v workloads:/work:ro -e GX_DURATION=$WORKLOAD_SECS $PY_IMG python3 /work/realistic.py"
docker run -d --name gvx-trace --runtime=runsc-trace --security-opt seccomp=unconfined -v "$SCRIPT_DIR/workloads:/work:ro" -e GX_DURATION="$WORKLOAD_SECS" "$PY_IMG" python3 /work/realistic.py >/dev/null
CID="$(docker inspect -f '{{.Id}}' gvx-trace)"
: >"$TRACE_DIR/metrics-series.txt"
(
	n=0
	while [ "$n" -lt "$METRICS_MAX_SAMPLES" ] && "$RUNSC" --root "$DOCKER_RUNSC_ROOT" export-metrics "$CID" >>"$TRACE_DIR/metrics-series.txt" 2>/dev/null; do
		n=$((n + 1))
		sleep "$METRICS_INTERVAL"
	done
) &
SAMPLER_PID=$!
sleep 6
SENTRY_PID="$(ps -eLo pid=,comm= | awk '$2 ~ /^(gvisor_sentry|runsc-sandbox|runsc)$/ {c[$1]++} END {for (p in c) print c[p], p}' | sort -rn | head -1 | awk '{print $2}')"
[ -n "$SENTRY_PID" ] || SENTRY_PID="$(docker inspect -f '{{.State.Pid}}' gvx-trace)"
log "sentry pid $SENTRY_PID ($(cat /proc/"$SENTRY_PID"/comm 2>/dev/null), $(ls /proc/"$SENTRY_PID"/task | wc -l) threads)"

PROFILE_CMD="runsc --root $DOCKER_RUNSC_ROOT debug --profile-cpu=<out>/cpu.pprof --duration=${TRACE_SECS}s <container-id>"
log "  cpu profile (${TRACE_SECS}s)"
"$RUNSC" --root "$DOCKER_RUNSC_ROOT" debug --profile-cpu="$TRACE_DIR/cpu.pprof" --duration="${TRACE_SECS}s" "$CID" >/dev/null 2>&1 \
	|| log "  WARN: cpu profile failed"

if command -v strace >/dev/null; then
	log "  host strace (${TRACE_SECS}s)"
	timeout "$TRACE_SECS" strace -f -tt -T -p "$SENTRY_PID" -o "$TRACE_DIR/host-strace.log" 2>/dev/null || true
	HOST_STRACE_CMD="timeout ${TRACE_SECS} strace -f -tt -T -p <sentry pid> -o host-strace.log"
	hsize="$(stat -c %s "$TRACE_DIR/host-strace.log" 2>/dev/null || echo 0)"
	if [ "$hsize" -gt "$STRACE_MAX_BYTES" ]; then
		head -c "$STRACE_MAX_BYTES" "$TRACE_DIR/host-strace.log" | sed '$d' >"$TRACE_DIR/host-strace.log.tmp"
		mv "$TRACE_DIR/host-strace.log.tmp" "$TRACE_DIR/host-strace.log"
		add_note "host-strace.log was truncated to the first $((STRACE_MAX_BYTES / 1048576)) MiB of whole lines (original $((hsize / 1048576)) MiB)."
	fi
	if [ ! -s "$TRACE_DIR/host-strace.log" ]; then
		log "  WARN: host strace empty"
		rm -f "$TRACE_DIR/host-strace.log"
		add_note "host-strace.log is missing: strace could not attach to the Sentry."
	fi
else
	HOST_STRACE_CMD="(skipped: strace not installed on host)"
	log "  strace not installed on the host: skipping host-strace"
	add_note "host-strace.log is missing: strace is not installed on the capture host."
fi

log "  metrics"
METRICS_CMD="runsc --root $DOCKER_RUNSC_ROOT export-metrics <container-id>"
"$RUNSC" --root "$DOCKER_RUNSC_ROOT" export-metrics "$CID" >"$TRACE_DIR/metrics.txt" 2>/dev/null || { log "  WARN: export-metrics failed"; rm -f "$TRACE_DIR/metrics.txt"; }

log "  waiting for the workload to finish"
docker wait gvx-trace >/dev/null
wait "$SAMPLER_PID" || true
[ -s "$TRACE_DIR/metrics-series.txt" ] || rm -f "$TRACE_DIR/metrics-series.txt"
docker logs gvx-trace 2>&1 | tail -3 | sed 's/^/    /' >&2 || true
docker rm -f gvx-trace >/dev/null

BOOT_LOG="$(ls -S "$LOGDIR"/*.boot.txt 2>/dev/null | head -1 || true)"
if [ -n "$BOOT_LOG" ]; then
	size="$(stat -c %s "$BOOT_LOG")"
	if [ "$size" -gt "$STRACE_MAX_BYTES" ]; then
		head -c "$STRACE_MAX_BYTES" "$BOOT_LOG" | sed '$d' >"$TRACE_DIR/strace.log"
		add_note "strace.log was truncated to the first $((STRACE_MAX_BYTES / 1048576)) MiB of whole lines (original $((size / 1048576)) MiB)."
	else
		cp "$BOOT_LOG" "$TRACE_DIR/strace.log"
	fi
else
	log "WARN: no boot log found in $LOGDIR"
fi
for f in "$LOGDIR"/*.txt; do
	[ -e "$f" ] || continue
	case "$f" in *.boot.txt) continue ;; esac
	cat "$f"
done >"$TRACE_DIR/debug.log"
[ -s "$TRACE_DIR/debug.log" ] || rm -f "$TRACE_DIR/debug.log"
add_command "trace-runtime" "docker runtime runsc-trace = runsc $TRACE_ARGS"
add_command "trace-run" "$TRACE_RUN"
add_command "cpu-profile" "$PROFILE_CMD"
add_command "host-strace" "$HOST_STRACE_CMD"
add_command "metrics" "$METRICS_CMD"
add_command "metrics-series" "while running: $METRICS_CMD >> metrics-series.txt; sleep $METRICS_INTERVAL"
add_note "strace.log, host-strace.log, cpu.pprof, metrics.txt, metrics-series.txt and debug.log come from one traced run of capture/workloads/realistic.py (probe mix, http.server + urllib, sqlite3, ssl, json) under runsc-trace, shown under runsc-default. cpu.pprof and host-strace.log each cover ${TRACE_SECS}s of that run, taken one after the other. Tracing slows the Sentry, so no benchmark numbers come from this run."

log "syscalls.json"
"$RUNSC" help syscalls --format=json >"$OUT/syscalls.json"
add_command "syscalls" "runsc help syscalls --format=json"
add_command "version" "runsc --version; docker version --format '{{.Server.Version}}'"
add_note "runsc help syscalls --format=json keys its tables by Go arch names (amd64, arm64), not by uname -m names."

log "manifest.json"
{
	printf '{\n  "version": 1,\n  "synthetic": false,\n  "created": "%s",\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
	printf '  "host": {"kernel": "%s", "arch": "%s", "cpu": "%s", "cpus": %s, "memory_mb": %s, "kvm": %s},\n' \
		"$KERNEL" "$ARCH" "$(json_escape "$CPU_MODEL")" "$CPUS" "$MEM_MB" "$HAVE_KVM"
	printf '  "runsc_version": "%s",\n  "docker_version": "%s",\n' "$(json_escape "$RUNSC_VERSION")" "$(json_escape "$DOCKER_VERSION")"
	printf '  "commands": {\n'
	for i in "${!COMMANDS_K[@]}"; do
		sep=","; [ "$i" -lt $((${#COMMANDS_K[@]} - 1)) ] || sep=""
		printf '    "%s": "%s"%s\n' "$(json_escape "${COMMANDS_K[$i]}")" "$(json_escape "${COMMANDS_V[$i]}")" "$sep"
	done
	printf '  },\n  "runs": ['
	for i in "${!RUN_IDS[@]}"; do printf '%s"%s"' "$([ "$i" -eq 0 ] || echo ', ')" "${RUN_IDS[$i]}"; done
	printf '],\n  "notes": [\n'
	for i in "${!NOTES[@]}"; do
		sep=","; [ "$i" -lt $((${#NOTES[@]} - 1)) ] || sep=""
		printf '    "%s"%s\n' "$(json_escape "${NOTES[$i]}")" "$sep"
	done
	printf '  ]\n}\n'
} >"$OUT/manifest.json"

log "scrubbing bundle"
HOSTNAME_NOW="$(hostname)"
SCRUB_USER="${SUDO_USER:-${USER:-root}}"
while IFS= read -r f; do
	sed -i -E -e "s/${KERNEL_RAW//./\\.}/$KERNEL/g" \
		-e 's/\b([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}\b/xx:xx:xx:xx:xx:xx/g' "$f"
	if [ -n "$HOSTNAME_NOW" ] && [ "$HOSTNAME_NOW" != localhost ]; then
		sed -i "s/\b${HOSTNAME_NOW//./\\.}\b/host/g" "$f"
	fi
	sed -i "s|$SCRIPT_DIR/|/capture/|g" "$f"
	if [ -n "$SCRUB_USER" ] && [ "$SCRUB_USER" != root ]; then sed -i "s/\b$SCRUB_USER\b/user/g" "$f"; fi
	sed -i -E '/"(local_host|remote_host|host)"/ s/\b([0-9]{1,3}\.){3}[0-9]{1,3}\b/192.0.2.1/g' "$f"
done < <(grep -rIl . "$OUT" || true)
chmod -R a+rX "$OUT"
log "done: $OUT"
