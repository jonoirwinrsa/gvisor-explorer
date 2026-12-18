#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/keyctl.h>
#include <linux/perf_event.h>
#include <linux/userfaultfd.h>
#include <net/ethernet.h>
#include <netinet/in.h>
#include <sched.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <sys/inotify.h>
#include <sys/ioctl.h>
#include <sys/mount.h>
#include <sys/personality.h>
#include <sys/ptrace.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>
#include <linux/if_packet.h>
#include <linux/bpf.h>

#ifndef SYS_io_uring_setup
#define SYS_io_uring_setup 425
#endif
#ifndef SYS_process_madvise
#define SYS_process_madvise 440
#endif
#ifndef SYS_memfd_secret
#define SYS_memfd_secret 447
#endif
#ifndef SYS_fanotify_init
#define SYS_fanotify_init 262
#endif

static int first = 1;

static const char *errname(int e) {
	switch (e) {
	case EPERM: return "EPERM";
	case ENOENT: return "ENOENT";
	case ESRCH: return "ESRCH";
	case EIO: return "EIO";
	case EBADF: return "EBADF";
	case EACCES: return "EACCES";
	case EFAULT: return "EFAULT";
	case EBUSY: return "EBUSY";
	case EEXIST: return "EEXIST";
	case ENODEV: return "ENODEV";
	case ENOTDIR: return "ENOTDIR";
	case EINVAL: return "EINVAL";
	case ENOTTY: return "ENOTTY";
	case ENOSYS: return "ENOSYS";
	case EOPNOTSUPP: return "EOPNOTSUPP";
	case EAFNOSUPPORT: return "EAFNOSUPPORT";
	case ENOMEM: return "ENOMEM";
	case EMFILE: return "EMFILE";
	case ENOSPC: return "ENOSPC";
	case EROFS: return "EROFS";
	case EPROTONOSUPPORT: return "EPROTONOSUPPORT";
	case ESOCKTNOSUPPORT: return "ESOCKTNOSUPPORT";
	case ENXIO: return "ENXIO";
	default: return NULL;
	}
}

static void json_str(const char *s) {
	putchar('"');
	for (; *s; s++) {
		if (*s == '"' || *s == '\\') { putchar('\\'); putchar(*s); }
		else if (*s == '\n') printf("\\n");
		else if ((unsigned char)*s < 0x20) putchar(' ');
		else putchar(*s);
	}
	putchar('"');
}

static void report(const char *name, const char *cat, int ok, int err, const char *fmt, ...) {
	char detail[256];
	va_list ap;
	va_start(ap, fmt);
	vsnprintf(detail, sizeof detail, fmt, ap);
	va_end(ap);
	printf("%s{\"name\":\"%s\",\"category\":\"%s\",\"ok\":%s,\"errno\":", first ? "" : ",", name, cat, ok ? "true" : "false");
	first = 0;
	if (ok) printf("null");
	else if (errname(err)) printf("\"%s\"", errname(err));
	else printf("\"E%d\"", err);
	printf(",\"detail\":");
	json_str(detail);
	printf("}");
}

#define SYSCALL_PROBE(label, cat, expr, okcond)                                  \
	do {                                                                         \
		errno = 0;                                                               \
		long r_ = (long)(expr);                                                  \
		int e_ = errno;                                                          \
		int ok_ = (okcond);                                                      \
		char d_[128];                                                            \
		if (ok_ && r_ < 0) snprintf(d_, sizeof d_, "implemented (call failed: %s)", strerror(e_)); \
		else if (ok_) snprintf(d_, sizeof d_, "returned %ld", r_);               \
		else snprintf(d_, sizeof d_, "%s", strerror(e_));                        \
		report(label, cat, ok_, e_, "%s", d_);                                   \
	} while (0)

static void probe_open(const char *name, const char *cat, const char *path, int flags) {
	errno = 0;
	int fd = open(path, flags);
	int e = errno;
	if (fd >= 0) {
		char buf[64];
		ssize_t n = (flags & O_DIRECTORY) ? 0 : read(fd, buf, sizeof buf);
		report(name, cat, 1, 0, "%s opened (read %zd bytes)", path, n);
		close(fd);
	} else {
		report(name, cat, 0, e, "%s: %s", path, strerror(e));
	}
}

static void probe_listdir(const char *name, const char *cat, const char *path) {
	DIR *d = opendir(path);
	if (!d) { int e = errno; report(name, cat, 0, e, "%s: %s", path, strerror(e)); return; }
	int n = 0;
	while (readdir(d)) n++;
	closedir(d);
	report(name, cat, 1, 0, "%s has %d entries", path, n);
}

int main(void) {
	setvbuf(stdout, NULL, _IONBF, 0);
	printf("{\"tool\":\"gx-probe\",\"results\":[");

	SYSCALL_PROBE("io_uring_setup", "syscall", ({ struct { char b[120]; } p = {{0}}; syscall(SYS_io_uring_setup, 4, &p); }), r_ >= 0);
	{
		struct perf_event_attr a;
		memset(&a, 0, sizeof a);
		a.type = PERF_TYPE_SOFTWARE;
		a.size = sizeof a;
		a.config = PERF_COUNT_SW_CPU_CLOCK;
		SYSCALL_PROBE("perf_event_open", "syscall", syscall(SYS_perf_event_open, &a, 0, -1, -1, 0), r_ >= 0);
	}
	{
		union bpf_attr b;
		memset(&b, 0, sizeof b);
		b.map_type = BPF_MAP_TYPE_ARRAY;
		b.key_size = 4;
		b.value_size = 4;
		b.max_entries = 1;
		SYSCALL_PROBE("bpf", "syscall", syscall(SYS_bpf, BPF_MAP_CREATE, &b, sizeof b), r_ >= 0);
	}
	SYSCALL_PROBE("userfaultfd", "syscall", syscall(SYS_userfaultfd, O_CLOEXEC | O_NONBLOCK), r_ >= 0);
	SYSCALL_PROBE("kcmp", "syscall", syscall(SYS_kcmp, getpid(), getpid(), 0, 0, 0), r_ >= 0);
	SYSCALL_PROBE("process_madvise", "syscall", syscall(SYS_process_madvise, -1, NULL, 0, 0, 0), r_ >= 0 || errno != ENOSYS);
	SYSCALL_PROBE("memfd_secret", "syscall", syscall(SYS_memfd_secret, 0), r_ >= 0);
	SYSCALL_PROBE("add_key", "syscall", syscall(SYS_add_key, "user", "gx-probe", "x", 1, KEY_SPEC_SESSION_KEYRING), r_ >= 0);
	SYSCALL_PROBE("keyctl", "syscall", syscall(SYS_keyctl, KEYCTL_GET_KEYRING_ID, KEY_SPEC_SESSION_KEYRING, 0), r_ >= 0);
	SYSCALL_PROBE("fanotify_init", "syscall", syscall(SYS_fanotify_init, 0, O_RDONLY), r_ >= 0);
	{
		struct { unsigned int bytes; int type; unsigned char h[128]; } fh = {128, 0, {0}};
		SYSCALL_PROBE("open_by_handle_at", "syscall", syscall(SYS_open_by_handle_at, AT_FDCWD, &fh, O_RDONLY), r_ >= 0);
	}
	SYSCALL_PROBE("personality", "syscall", personality(0xffffffff), r_ >= 0);
	SYSCALL_PROBE("syscall_9999", "syscall", syscall(9999), r_ >= 0);
	SYSCALL_PROBE("inotify_init1", "syscall", inotify_init1(IN_NONBLOCK), r_ >= 0);

	SYSCALL_PROBE("socket_af_packet_raw", "socket", socket(AF_PACKET, SOCK_RAW, htons(ETH_P_ALL)), r_ >= 0);
	SYSCALL_PROBE("socket_raw_icmp", "socket", socket(AF_INET, SOCK_RAW, IPPROTO_ICMP), r_ >= 0);
	SYSCALL_PROBE("socket_dgram_icmp", "socket", socket(AF_INET, SOCK_DGRAM, IPPROTO_ICMP), r_ >= 0);
	SYSCALL_PROBE("socket_netlink_route", "socket", socket(AF_NETLINK, SOCK_RAW, 0), r_ >= 0);

	{
		pid_t p = fork();
		if (p == 0) {
			_exit(ptrace(PTRACE_TRACEME, 0, 0, 0) == 0 ? 0 : (errno & 0x7f));
		}
		int st = 0;
		waitpid(p, &st, 0);
		int code = WIFEXITED(st) ? WEXITSTATUS(st) : -1;
		report("ptrace_traceme", "syscall", code == 0, code > 0 ? code : EPERM, code == 0 ? "PTRACE_TRACEME succeeded in child" : "PTRACE_TRACEME failed in child (exit %d)", code);
	}
	{
		pid_t p = fork();
		if (p == 0) {
			int r = unshare(CLONE_NEWUSER);
			_exit(r == 0 ? 0 : (errno & 0x7f));
		}
		int st = 0;
		waitpid(p, &st, 0);
		int code = WIFEXITED(st) ? WEXITSTATUS(st) : -1;
		report("unshare_newuser", "namespace", code == 0, code > 0 ? code : EPERM, code == 0 ? "unshare(CLONE_NEWUSER) succeeded in child" : "unshare(CLONE_NEWUSER) failed in child (exit %d)", code);
	}
	{
		mkdir("/tmp/gx-mnt", 0755);
		errno = 0;
		int r = mount("tmpfs", "/tmp/gx-mnt", "tmpfs", 0, "size=1m");
		int e = errno;
		report("mount_tmpfs", "other", r == 0, e, r == 0 ? "mounted tmpfs on /tmp/gx-mnt" : "%s", strerror(e));
		if (r == 0) umount("/tmp/gx-mnt");
	}

	probe_open("open_proc_kcore", "proc", "/proc/kcore", O_RDONLY);
	probe_open("read_proc_randomize_va_space", "proc", "/proc/sys/kernel/randomize_va_space", O_RDONLY);
	probe_open("read_proc_self_mountinfo", "proc", "/proc/self/mountinfo", O_RDONLY);
	probe_open("read_proc_cpuinfo", "proc", "/proc/cpuinfo", O_RDONLY);
	probe_open("read_proc_kallsyms", "proc", "/proc/kallsyms", O_RDONLY);
	probe_open("open_sys_kernel_debug", "sys", "/sys/kernel/debug", O_RDONLY | O_DIRECTORY);
	probe_listdir("list_sys_fs_cgroup", "sys", "/sys/fs/cgroup");
	probe_listdir("list_sys_class_net", "sys", "/sys/class/net");

	{
		struct winsize { unsigned short a, b, c, d; } ws;
		int fd = open("/dev/null", O_RDONLY);
		errno = 0;
		int r = ioctl(fd, TIOCGWINSZ, &ws);
		int e = errno;
		report("ioctl_tiocgwinsz_devnull", "ioctl", r == 0, e, r == 0 ? "ok" : "%s (expected ENOTTY on a non-tty)", strerror(e));
		close(fd);
	}
	{
		int fd = open("/dev/null", O_RDONLY);
		errno = 0;
		int r = ioctl(fd, 0x5401 /* TCGETS */, (void *)0);
		int e = errno;
		report("ioctl_tcgets_devnull", "ioctl", r == 0, e, r == 0 ? "ok" : "%s (expected ENOTTY on a non-tty)", strerror(e));
		close(fd);
	}

	printf("]}\n");
	return 0;
}
