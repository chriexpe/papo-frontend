#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <malloc.h>
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <time.h>
#include <unistd.h>
#include <dirent.h>

static char g_out_dir[512] = "/tmp/mem_probe";
static int g_interval_sec = 0;
static volatile int g_snap_idx = 0;
static pthread_t g_thread;
static int g_started = 0;

static void copy_file(const char *src, const char *dst) {
    int in_fd = open(src, O_RDONLY);
    if (in_fd < 0) return;
    int out_fd = open(dst, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (out_fd < 0) { close(in_fd); return; }
    char buf[8192];
    ssize_t n;
    while ((n = read(in_fd, buf, sizeof(buf))) > 0) {
        ssize_t off = 0;
        while (off < n) {
            ssize_t w = write(out_fd, buf + off, (size_t)(n - off));
            if (w <= 0) break;
            off += w;
        }
    }
    close(in_fd);
    close(out_fd);
}

static void dump_threads(const char *dst) {
    FILE *fp = fopen(dst, "w");
    if (!fp) return;
    DIR *d = opendir("/proc/self/task");
    if (!d) { fclose(fp); return; }
    struct dirent *ent;
    while ((ent = readdir(d)) != NULL) {
        if (ent->d_name[0] < '0' || ent->d_name[0] > '9') continue;
        char path[256];
        snprintf(path, sizeof(path), "/proc/self/task/%s/comm", ent->d_name);
        FILE *cf = fopen(path, "r");
        char comm[128] = "?";
        if (cf) {
            if (fgets(comm, sizeof(comm), cf)) {
                size_t len = strlen(comm);
                if (len > 0 && comm[len - 1] == '\n') comm[len - 1] = '\0';
            }
            fclose(cf);
        }
        fprintf(fp, "%s %s\n", ent->d_name, comm);
    }
    closedir(d);
    fclose(fp);
}

static void dump_snapshot(const char *tag) {
    int idx = __sync_fetch_and_add(&g_snap_idx, 1);
    pid_t pid = getpid();
    char path[768];

    snprintf(path, sizeof(path), "%s/pid%d_%03d_%s.malloc_info.xml", g_out_dir, pid, idx, tag);
    FILE *fp = fopen(path, "w");
    if (fp) {
        malloc_info(0, fp);
        fclose(fp);
    }

    snprintf(path, sizeof(path), "%s/pid%d_%03d_%s.smaps_rollup.txt", g_out_dir, pid, idx, tag);
    copy_file("/proc/self/smaps_rollup", path);

    snprintf(path, sizeof(path), "%s/pid%d_%03d_%s.smaps.txt", g_out_dir, pid, idx, tag);
    copy_file("/proc/self/smaps", path);

    snprintf(path, sizeof(path), "%s/pid%d_%03d_%s.status.txt", g_out_dir, pid, idx, tag);
    copy_file("/proc/self/status", path);

    snprintf(path, sizeof(path), "%s/pid%d_%03d_%s.threads.txt", g_out_dir, pid, idx, tag);
    dump_threads(path);
}

static void *probe_thread(void *arg) {
    (void)arg;
    sigset_t set;
    sigemptyset(&set);
    sigaddset(&set, SIGUSR1);
    sigaddset(&set, SIGUSR2);

    struct timespec ts;
    ts.tv_sec = g_interval_sec > 0 ? g_interval_sec : 3600;
    ts.tv_nsec = 0;

    for (;;) {
        int sig = sigtimedwait(&set, NULL, &ts);
        if (sig == SIGUSR1) {
            dump_snapshot("usr1");
        } else if (sig == SIGUSR2) {
            dump_snapshot("pre_trim");
            int trimmed = malloc_trim(0);
            dump_snapshot(trimmed ? "post_trim_1" : "post_trim_0");
        } else if (sig < 0 && errno == EAGAIN) {
            if (g_interval_sec > 0) {
                dump_snapshot("tick");
            }
        }
    }
    return NULL;
}

__attribute__((constructor))
static void mem_probe_init(void) {
    const char *dir = getenv("MEM_PROBE_DIR");
    if (dir && dir[0]) {
        snprintf(g_out_dir, sizeof(g_out_dir), "%s", dir);
    }
    mkdir(g_out_dir, 0755);

    const char *iv = getenv("MEM_PROBE_INTERVAL");
    if (iv && iv[0]) {
        g_interval_sec = atoi(iv);
    }

    sigset_t set;
    sigemptyset(&set);
    sigaddset(&set, SIGUSR1);
    sigaddset(&set, SIGUSR2);
    pthread_sigmask(SIG_BLOCK, &set, NULL);

    if (pthread_create(&g_thread, NULL, probe_thread, NULL) == 0) {
        pthread_setname_np(g_thread, "mem-probe");
        pthread_detach(g_thread);
        g_started = 1;
    }
}

__attribute__((destructor))
static void mem_probe_fini(void) {
    if (getenv("MEM_PROBE_ON_EXIT")) {
        dump_snapshot("exit");
    }
}
