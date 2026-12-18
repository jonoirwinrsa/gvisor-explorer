#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static double now_ns(void) {
	struct timespec ts;
	clock_gettime(CLOCK_MONOTONIC, &ts);
	return ts.tv_sec * 1e9 + ts.tv_nsec;
}

static double bench_getpid(long n) {
	double t0 = now_ns();
	for (long i = 0; i < n; i++) syscall(SYS_getpid);
	return (now_ns() - t0) / n;
}

static double bench_clock(long n) {
	struct timespec ts;
	double t0 = now_ns();
	for (long i = 0; i < n; i++) syscall(SYS_clock_gettime, CLOCK_MONOTONIC, &ts);
	return (now_ns() - t0) / n;
}

static double bench_read(long n) {
	char c;
	int fd = open("/dev/zero", O_RDONLY);
	if (fd < 0) return -1;
	double t0 = now_ns();
	for (long i = 0; i < n; i++) {
		if (read(fd, &c, 1) != 1) return -1;
	}
	double r = (now_ns() - t0) / n;
	close(fd);
	return r;
}

int main(int argc, char **argv) {
	long n = argc > 1 ? atol(argv[1]) : 1000000;
	bench_getpid(n / 10);
	double a = bench_getpid(n), b = bench_clock(n), c = bench_read(n);
	printf("{\"tool\":\"gx-syscall\",\"iterations\":%ld,\"results\":["
	       "{\"name\":\"getpid\",\"ns_per_call\":%.1f},"
	       "{\"name\":\"clock_gettime\",\"ns_per_call\":%.1f},"
	       "{\"name\":\"read_devzero\",\"ns_per_call\":%.1f}]}\n",
	       n, a, b, c);
	return 0;
}
