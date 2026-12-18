#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

static double now_s(void) {
	struct timespec ts;
	clock_gettime(CLOCK_MONOTONIC, &ts);
	return ts.tv_sec + ts.tv_nsec / 1e9;
}

int main(int argc, char **argv) {
	const char *dir = argc > 1 ? argv[1] : "/tmp/gx-meta";
	int n = argc > 2 ? atoi(argv[2]) : 5000;
	char path[512];
	struct stat st;
	mkdir(dir, 0755);

	double t0 = now_s();
	for (int i = 0; i < n; i++) {
		snprintf(path, sizeof path, "%s/f%d", dir, i);
		int fd = open(path, O_CREAT | O_WRONLY | O_TRUNC, 0644);
		if (fd < 0) { perror("open"); return 1; }
		if (write(fd, "x", 1) != 1) { perror("write"); return 1; }
		close(fd);
	}
	double t1 = now_s();
	for (int i = 0; i < n; i++) {
		snprintf(path, sizeof path, "%s/f%d", dir, i);
		if (stat(path, &st) != 0) { perror("stat"); return 1; }
	}
	double t2 = now_s();
	for (int i = 0; i < n; i++) {
		snprintf(path, sizeof path, "%s/f%d", dir, i);
		if (unlink(path) != 0) { perror("unlink"); return 1; }
	}
	double t3 = now_s();
	rmdir(dir);
	printf("{\"tool\":\"gx-metadata\",\"files\":%d,\"create_s\":%.4f,\"stat_s\":%.4f,\"delete_s\":%.4f}\n",
	       n, t1 - t0, t2 - t1, t3 - t2);
	return 0;
}
