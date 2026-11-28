
#define _GNU_SOURCE
#include <malloc.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static void *worker(void *arg) {
    int id = (int)(long)arg;
    void *ring[64] = {0};
    unsigned int seed = (unsigned int)(id * 2654435761u + 1);
    for (int i = 0; i < 400000; i++) {
        seed = seed * 1664525u + 1013904223u;
        size_t sz = 32 + (seed % 4096);
        int slot = i & 63;
        free(ring[slot]);
        ring[slot] = malloc(sz);
    }
    for (int i = 0; i < 64; i++) free(ring[i]);
    return NULL;
}

int main(int argc, char **argv) {
    int nt = argc > 1 ? atoi(argv[1]) : 8;
    struct timespec t0, t1;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    pthread_t th[32];
    for (int i = 0; i < nt; i++) pthread_create(&th[i], NULL, worker, (void *)(long)i);
    for (int i = 0; i < nt; i++) pthread_join(th[i], NULL);
    clock_gettime(CLOCK_MONOTONIC, &t1);
    double dt = (t1.tv_sec - t0.tv_sec) + (t1.tv_nsec - t0.tv_nsec) / 1e9;
    printf("threads=%d ops=%.1fM wall=%.3fs\n", nt, (nt * 0.4), dt);
    return 0;
}
