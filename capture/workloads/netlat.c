#define _GNU_SOURCE
#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

#define MSG 64

static int full(int fd, char *buf, int n, int wr) {
	int off = 0;
	while (off < n) {
		ssize_t r = wr ? write(fd, buf + off, n - off) : read(fd, buf + off, n - off);
		if (r <= 0) return -1;
		off += r;
	}
	return 0;
}

static double now_us(void) {
	struct timespec ts;
	clock_gettime(CLOCK_MONOTONIC, &ts);
	return ts.tv_sec * 1e6 + ts.tv_nsec / 1e3;
}

static int cmp(const void *a, const void *b) {
	double x = *(const double *)a, y = *(const double *)b;
	return (x > y) - (x < y);
}

static int serve(int port) {
	int ls = socket(AF_INET, SOCK_STREAM, 0), one = 1;
	setsockopt(ls, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
	struct sockaddr_in a = {.sin_family = AF_INET, .sin_port = htons(port), .sin_addr.s_addr = htonl(INADDR_ANY)};
	if (bind(ls, (struct sockaddr *)&a, sizeof a) || listen(ls, 8)) { perror("bind/listen"); return 1; }
	for (;;) {
		int c = accept(ls, NULL, NULL);
		if (c < 0) continue;
		setsockopt(c, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
		char buf[MSG];
		while (full(c, buf, MSG, 0) == 0 && full(c, buf, MSG, 1) == 0) {}
		close(c);
	}
}

static int client(const char *host, int port, int n) {
	int fd = -1, one = 1;
	for (int tries = 0; tries < 100; tries++) {
		fd = socket(AF_INET, SOCK_STREAM, 0);
		struct sockaddr_in a = {.sin_family = AF_INET, .sin_port = htons(port)};
		inet_pton(AF_INET, host, &a.sin_addr);
		if (connect(fd, (struct sockaddr *)&a, sizeof a) == 0) break;
		close(fd);
		fd = -1;
		usleep(100000);
	}
	if (fd < 0) { fprintf(stderr, "connect failed\n"); return 1; }
	setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
	char buf[MSG];
	memset(buf, 'x', MSG);
	double *lat = malloc(sizeof(double) * n), sum = 0;
	for (int i = 0; i < n + 500; i++) {
		double t0 = now_us();
		if (full(fd, buf, MSG, 1) || full(fd, buf, MSG, 0)) { fprintf(stderr, "io failed\n"); return 1; }
		double d = now_us() - t0;
		if (i >= 500) { lat[i - 500] = d; sum += d; }
	}
	qsort(lat, n, sizeof(double), cmp);
	printf("{\"tool\":\"gx-netlat\",\"samples\":%d,\"p50_us\":%.1f,\"p99_us\":%.1f,\"mean_us\":%.1f}\n",
	       n, lat[n / 2], lat[(int)(n * 0.99)], sum / n);
	return 0;
}

int main(int argc, char **argv) {
	if (argc >= 3 && !strcmp(argv[1], "server")) return serve(atoi(argv[2]));
	if (argc >= 4 && !strcmp(argv[1], "client")) return client(argv[2], atoi(argv[3]), argc > 4 ? atoi(argv[4]) : 20000);
	fprintf(stderr, "usage: netlat server <port> | client <ip> <port> [n]\n");
	return 2;
}
