/*
 * Standalone test of multi-threaded large-buffer alloc/free churn (like image/GIF decoding
 * or tokio/SDK media fetches or Vulkan staging buffers) WITHOUT GStreamer, to prove whether
 * glibc's dynamic mmap_threshold + 64MiB per-thread arenas reproduce the same signature
 * purely from Rust/C multi-threaded media workloads!
 */
#define _GNU_SOURCE
#include <malloc.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static void *worker(void *arg) {
    int id = (int)(long)arg;
    /* Keep a few tiny permanent metadata objects in this arena (like GLib/Rust caches/interning) */
    void *pins[16];
    for (int i = 0; i < 16; i++) {
        pins[i] = malloc(64 + (size_t)((id + i) % 128));
        memset(pins[i], 1, 64);
    }

    /* Simulate decoding images/GIFs/video frames: 1 MiB to 4 MiB transient buffers */
    void *bufs[8];
    for (int round = 0; round < 6; round++) {
        for (int i = 0; i < 8; i++) {
            size_t sz = (size_t)(1024 * 1024 + ((id + round + i) % 4) * 768 * 1024);
            bufs[i] = malloc(sz);
            memset(bufs[i], (round + i) & 0xff, sz);
        }
        /* Pin one tiny 32-byte object at the top of the heap after the large allocs! */
        void *top_pin = malloc(32);
        memset(top_pin, 0x42, 32);
        for (int i = 0; i < 8; i++) {
            free(bufs[i]);
        }
    }
    return NULL;
}

static void dump_smaps_and_xml(const char *tag, const char *dir) {
    char p[512];
    snprintf(p, sizeof(p), "%s/%s.malloc_info.xml", dir, tag);
    FILE *fp = fopen(p, "w");
    if (fp) { malloc_info(0, fp); fclose(fp); }
    snprintf(p, sizeof(p), "%s/%s.smaps.txt", dir, tag);
    FILE *in = fopen("/proc/self/smaps", "r");
    FILE *out = fopen(p, "w");
    if (in && out) {
        char b[8192]; size_t n;
        while ((n = fread(b, 1, sizeof(b), in)) > 0) fwrite(b, 1, n, out);
    }
    if (in) fclose(in);
    if (out) fclose(out);
}

int main(int argc, char **argv) {
    int nthreads = argc > 1 ? atoi(argv[1]) : 24;
    const char *dir = argc > 2 ? argv[2] : "/tmp/synth_arena";

    pthread_t *th = calloc((size_t)nthreads, sizeof(pthread_t));
    for (int i = 0; i < nthreads; i++) pthread_create(&th[i], NULL, worker, (void *)(long)i);
    for (int i = 0; i < nthreads; i++) pthread_join(th[i], NULL);
    free(th);

    dump_smaps_and_xml("1_after", dir);
    malloc_trim(0);
    dump_smaps_and_xml("2_trimmed", dir);
    return 0;
}
