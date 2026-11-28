#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <execinfo.h>
#include <fcntl.h>
#include <malloc.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/types.h>
#include <unistd.h>

#define UNW_LOCAL_ONLY
#include <libunwind.h>

/*
 * Process-wide native allocation & mmap tracker on top of glibc.
 * Tracks every live malloc/calloc/realloc/posix_memalign/aligned_alloc/memalign
 * and every external mmap/munmap/madvise, with full C/C++/Rust stack traces
 * and exact 64 MiB glibc secondary heap address attribution!
 */

#define MAX_FRAMES 20
#define PTR_BUCKETS (1 << 20) /* 1M buckets open-addressed hash table, grows via static mmap */
#define STACK_BUCKETS (1 << 16) /* 64K unique stacks */
#define MMAP_LOG_MAX (1 << 15)

typedef struct {
    uintptr_t ptr;
    size_t size;
    uint32_t stack_id;
    uint32_t tid;
} PtrEntry;

typedef struct {
    uint64_t hash;
    int depth;
    void *frames[MAX_FRAMES];
    int64_t live_bytes;
    int64_t live_count;
    uint64_t total_bytes;
    uint64_t total_count;
    int64_t peak_bytes;
} StackEntry;

typedef struct {
    uintptr_t addr;
    size_t len;
    int prot;
    int flags;
    int fd;
    uint32_t stack_id;
    uint32_t tid;
    uint8_t op; /* 1=mmap, 2=munmap, 3=madvise */
    int advice;
} MmapEvent;

static void *(*real_malloc)(size_t) = NULL;
static void *(*real_calloc)(size_t, size_t) = NULL;
static void *(*real_realloc)(void *, size_t) = NULL;
static void (*real_free)(void *) = NULL;
static int (*real_posix_memalign)(void **, size_t, size_t) = NULL;
static void *(*real_aligned_alloc)(size_t, size_t) = NULL;
static void *(*real_memalign)(size_t, size_t) = NULL;
static void *(*real_mmap)(void *, size_t, int, int, int, off_t) = NULL;
static int (*real_munmap)(void *, size_t) = NULL;
static int (*real_madvise)(void *, size_t, int) = NULL;

static PtrEntry *g_ptrs = NULL;
static size_t g_ptr_cap = PTR_BUCKETS;
static size_t g_ptr_count = 0;

static StackEntry *g_stacks = NULL;
static uint32_t g_stack_count = 0;
static uint32_t *g_stack_hash = NULL;

static MmapEvent *g_mmap_log = NULL;
static uint32_t g_mmap_log_count = 0;

static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
static __thread int t_in_hook = 0;
static volatile int g_initialized = 0;
static volatile int g_initializing = 0;

static size_t g_min_stack_size = 0; /* track stacks for allocs >= this size */
static char g_out_dir[512] = "/tmp/alloc_trace";
static volatile int g_snap_idx = 0;

/* Early bootstrap buffer for dlsym's own calloc before real_calloc is resolved */
static unsigned char g_boot_buf[131072];
static size_t g_boot_off = 0;

static int is_boot_ptr(void *p) {
    uintptr_t a = (uintptr_t)p;
    uintptr_t s = (uintptr_t)g_boot_buf;
    return a >= s && a < s + sizeof(g_boot_buf);
}

static void *boot_alloc(size_t sz) {
    size_t aligned = (sz + 15) & ~(size_t)15;
    size_t off = __sync_fetch_and_add(&g_boot_off, aligned);
    if (off + aligned > sizeof(g_boot_buf)) return NULL;
    return g_boot_buf + off;
}

static void resolve_real_syms(void) {
    if (g_initialized) return;
    if (__sync_lock_test_and_set(&g_initializing, 1)) {
        while (!g_initialized) { /* spin */ }
        return;
    }
    t_in_hook = 1;
    real_malloc = dlsym(RTLD_NEXT, "malloc");
    real_calloc = dlsym(RTLD_NEXT, "calloc");
    real_realloc = dlsym(RTLD_NEXT, "realloc");
    real_free = dlsym(RTLD_NEXT, "free");
    real_posix_memalign = dlsym(RTLD_NEXT, "posix_memalign");
    real_aligned_alloc = dlsym(RTLD_NEXT, "aligned_alloc");
    real_memalign = dlsym(RTLD_NEXT, "memalign");
    real_mmap = dlsym(RTLD_NEXT, "mmap");
    real_munmap = dlsym(RTLD_NEXT, "munmap");
    real_madvise = dlsym(RTLD_NEXT, "madvise");

    const char *dir = getenv("ALLOC_TRACE_DIR");
    if (dir && dir[0]) snprintf(g_out_dir, sizeof(g_out_dir), "%s", dir);
    mkdir(g_out_dir, 0755);

    const char *minsz = getenv("ALLOC_TRACE_MIN_SIZE");
    if (minsz && minsz[0]) g_min_stack_size = (size_t)strtoull(minsz, NULL, 10);

    /* Allocate internal tables via real_mmap so we NEVER distort glibc heaps! */
    g_ptrs = real_mmap(NULL, g_ptr_cap * sizeof(PtrEntry), PROT_READ | PROT_WRITE,
                       MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    g_stacks = real_mmap(NULL, STACK_BUCKETS * sizeof(StackEntry), PROT_READ | PROT_WRITE,
                         MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    g_stack_hash = real_mmap(NULL, STACK_BUCKETS * 2 * sizeof(uint32_t), PROT_READ | PROT_WRITE,
                             MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    g_mmap_log = real_mmap(NULL, MMAP_LOG_MAX * sizeof(MmapEvent), PROT_READ | PROT_WRITE,
                           MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);

    __sync_synchronize();
    g_initialized = 1;
    t_in_hook = 0;
}

static inline uint64_t mix64(uint64_t x) {
    x ^= x >> 33;
    x *= 0xff51afd7ed558ccdULL;
    x ^= x >> 33;
    x *= 0xc4ceb9fe1a85ec53ULL;
    x ^= x >> 33;
    return x;
}

static int capture_stack(void **out, int max_frames) {
    void *tmp[MAX_FRAMES + 4];
    int n = unw_backtrace(tmp, max_frames + 3);
    if (n <= 2) return 0;
    int skip = 2; /* skip capture_stack and hook */
    int cnt = n - skip;
    if (cnt > max_frames) cnt = max_frames;
    memcpy(out, tmp + skip, (size_t)cnt * sizeof(void *));
    return cnt;
}

static uint32_t intern_stack_locked(void **frames, int depth) {
    uint64_t h = 1469598103934665603ULL;
    for (int i = 0; i < depth; i++) {
        h ^= (uintptr_t)frames[i];
        h *= 1099511628211ULL;
    }
    if (h == 0) h = 1;
    size_t mask = (STACK_BUCKETS * 2) - 1;
    size_t slot = (size_t)h & mask;
    for (;;) {
        uint32_t idx = g_stack_hash[slot];
        if (idx == 0) {
            if (g_stack_count + 1 >= STACK_BUCKETS) return 0; /* overflow -> bucket 0 */
            uint32_t new_id = ++g_stack_count;
            StackEntry *se = &g_stacks[new_id];
            se->hash = h;
            se->depth = depth;
            memcpy(se->frames, frames, (size_t)depth * sizeof(void *));
            g_stack_hash[slot] = new_id;
            return new_id;
        }
        StackEntry *se = &g_stacks[idx];
        if (se->hash == h && se->depth == depth &&
            memcmp(se->frames, frames, (size_t)depth * sizeof(void *)) == 0) {
            return idx;
        }
        slot = (slot + 1) & mask;
    }
}

static void ptr_grow_locked(void) {
    size_t new_cap = g_ptr_cap * 2;
    PtrEntry *nt = real_mmap(NULL, new_cap * sizeof(PtrEntry), PROT_READ | PROT_WRITE,
                             MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (nt == MAP_FAILED) return;
    size_t mask = new_cap - 1;
    for (size_t i = 0; i < g_ptr_cap; i++) {
        uintptr_t p = g_ptrs[i].ptr;
        if (p > 1) {
            size_t slot = (size_t)mix64(p) & mask;
            while (nt[slot].ptr != 0) slot = (slot + 1) & mask;
            nt[slot] = g_ptrs[i];
        }
    }
    real_munmap(g_ptrs, g_ptr_cap * sizeof(PtrEntry));
    g_ptrs = nt;
    g_ptr_cap = new_cap;
}

static void record_alloc(void *ptr, size_t size) {
    if (!ptr || !g_initialized || g_ptrs == MAP_FAILED) return;
    void *frames[MAX_FRAMES];
    int depth = 0;
    if (size >= g_min_stack_size) {
        depth = capture_stack(frames, MAX_FRAMES);
    }
    uint32_t tid = (uint32_t)syscall(SYS_gettid);
    pthread_mutex_lock(&g_lock);
    if (g_ptr_count * 10 >= g_ptr_cap * 7) {
        ptr_grow_locked();
    }
    uint32_t sid = depth > 0 ? intern_stack_locked(frames, depth) : 0;
    size_t mask = g_ptr_cap - 1;
    uintptr_t p = (uintptr_t)ptr;
    size_t slot = (size_t)mix64(p) & mask;
    size_t first_tomb = (size_t)-1;
    for (;;) {
        uintptr_t cur = g_ptrs[slot].ptr;
        if (cur == 0) {
            size_t dst = (first_tomb != (size_t)-1) ? first_tomb : slot;
            g_ptrs[dst].ptr = p;
            g_ptrs[dst].size = size;
            g_ptrs[dst].stack_id = sid;
            g_ptrs[dst].tid = tid;
            g_ptr_count++;
            break;
        }
        if (cur == 1 && first_tomb == (size_t)-1) {
            first_tomb = slot;
        } else if (cur == p) {
            /* overwrite */
            StackEntry *old_se = &g_stacks[g_ptrs[slot].stack_id];
            old_se->live_bytes -= (int64_t)g_ptrs[slot].size;
            old_se->live_count--;
            g_ptrs[slot].size = size;
            g_ptrs[slot].stack_id = sid;
            g_ptrs[slot].tid = tid;
            break;
        }
        slot = (slot + 1) & mask;
    }
    StackEntry *se = &g_stacks[sid];
    se->live_bytes += (int64_t)size;
    se->live_count++;
    se->total_bytes += size;
    se->total_count++;
    if (se->live_bytes > se->peak_bytes) se->peak_bytes = se->live_bytes;
    pthread_mutex_unlock(&g_lock);
}

static void record_free(void *ptr) {
    if (!ptr || !g_initialized || g_ptrs == MAP_FAILED) return;
    uintptr_t p = (uintptr_t)ptr;
    pthread_mutex_lock(&g_lock);
    size_t mask = g_ptr_cap - 1;
    size_t slot = (size_t)mix64(p) & mask;
    for (;;) {
        uintptr_t cur = g_ptrs[slot].ptr;
        if (cur == 0) break;
        if (cur == p) {
            StackEntry *se = &g_stacks[g_ptrs[slot].stack_id];
            se->live_bytes -= (int64_t)g_ptrs[slot].size;
            se->live_count--;
            g_ptrs[slot].ptr = 1; /* tombstone */
            g_ptr_count--;
            break;
        }
        slot = (slot + 1) & mask;
    }
    pthread_mutex_unlock(&g_lock);
}

void *malloc(size_t size) {
    if (!g_initialized) resolve_real_syms();
    if (t_in_hook || !real_malloc) return real_malloc ? real_malloc(size) : boot_alloc(size);
    t_in_hook = 1;
    void *p = real_malloc(size);
    record_alloc(p, size);
    t_in_hook = 0;
    return p;
}

void free(void *ptr) {
    if (!ptr || is_boot_ptr(ptr)) return;
    if (!g_initialized) resolve_real_syms();
    if (t_in_hook || !real_free) { if (real_free) real_free(ptr); return; }
    t_in_hook = 1;
    record_free(ptr);
    real_free(ptr);
    t_in_hook = 0;
}

void *calloc(size_t nmemb, size_t size) {
    if (!g_initialized) {
        if (g_initializing) return boot_alloc(nmemb * size);
        resolve_real_syms();
    }
    if (t_in_hook || !real_calloc) return real_calloc ? real_calloc(nmemb, size) : boot_alloc(nmemb * size);
    t_in_hook = 1;
    void *p = real_calloc(nmemb, size);
    record_alloc(p, nmemb * size);
    t_in_hook = 0;
    return p;
}

void *realloc(void *ptr, size_t size) {
    if (!g_initialized) resolve_real_syms();
    if (t_in_hook || !real_realloc) return real_realloc ? real_realloc(ptr, size) : NULL;
    t_in_hook = 1;
    if (ptr && !is_boot_ptr(ptr)) record_free(ptr);
    void *p = real_realloc(is_boot_ptr(ptr) ? NULL : ptr, size);
    if (p) record_alloc(p, size);
    t_in_hook = 0;
    return p;
}

int posix_memalign(void **memptr, size_t alignment, size_t size) {
    if (!g_initialized) resolve_real_syms();
    if (t_in_hook || !real_posix_memalign) return real_posix_memalign(memptr, alignment, size);
    t_in_hook = 1;
    int r = real_posix_memalign(memptr, alignment, size);
    if (r == 0 && memptr && *memptr) record_alloc(*memptr, size);
    t_in_hook = 0;
    return r;
}

void *aligned_alloc(size_t alignment, size_t size) {
    if (!g_initialized) resolve_real_syms();
    if (t_in_hook || !real_aligned_alloc) return real_aligned_alloc(alignment, size);
    t_in_hook = 1;
    void *p = real_aligned_alloc(alignment, size);
    record_alloc(p, size);
    t_in_hook = 0;
    return p;
}

void *memalign(size_t alignment, size_t size) {
    if (!g_initialized) resolve_real_syms();
    if (t_in_hook || !real_memalign) return real_memalign(alignment, size);
    t_in_hook = 1;
    void *p = real_memalign(alignment, size);
    record_alloc(p, size);
    t_in_hook = 0;
    return p;
}

static void record_mmap_event(uint8_t op, void *addr, size_t len, int prot, int flags, int fd, int advice) {
    if (!g_initialized || g_mmap_log == MAP_FAILED) return;
    if (len < 65536) return; /* only log >= 64 KiB mappings/madvise */
    void *frames[MAX_FRAMES];
    int depth = capture_stack(frames, MAX_FRAMES);
    uint32_t tid = (uint32_t)syscall(SYS_gettid);
    pthread_mutex_lock(&g_lock);
    uint32_t sid = depth > 0 ? intern_stack_locked(frames, depth) : 0;
    uint32_t idx = g_mmap_log_count;
    if (idx < MMAP_LOG_MAX) {
        g_mmap_log[idx] = (MmapEvent){
            .addr = (uintptr_t)addr, .len = len, .prot = prot, .flags = flags,
            .fd = fd, .stack_id = sid, .tid = tid, .op = op, .advice = advice
        };
        g_mmap_log_count++;
    }
    pthread_mutex_unlock(&g_lock);
}

void *mmap(void *addr, size_t length, int prot, int flags, int fd, off_t offset) {
    if (!g_initialized) resolve_real_syms();
    if (t_in_hook || !real_mmap) return real_mmap(addr, length, prot, flags, fd, offset);
    t_in_hook = 1;
    void *p = real_mmap(addr, length, prot, flags, fd, offset);
    if (p != MAP_FAILED) record_mmap_event(1, p, length, prot, flags, fd, 0);
    t_in_hook = 0;
    return p;
}

int munmap(void *addr, size_t length) {
    if (!g_initialized) resolve_real_syms();
    if (t_in_hook || !real_munmap) return real_munmap(addr, length);
    t_in_hook = 1;
    int r = real_munmap(addr, length);
    if (r == 0) record_mmap_event(2, addr, length, 0, 0, -1, 0);
    t_in_hook = 0;
    return r;
}

int madvise(void *addr, size_t length, int advice) {
    if (!g_initialized) resolve_real_syms();
    if (t_in_hook || !real_madvise) return real_madvise(addr, length, advice);
    t_in_hook = 1;
    int r = real_madvise(addr, length, advice);
    if (r == 0) record_mmap_event(3, addr, length, 0, 0, -1, advice);
    t_in_hook = 0;
    return r;
}

static void copy_proc_file(const char *src, const char *dst) {
    int in_fd = open(src, O_RDONLY);
    if (in_fd < 0) return;
    int out_fd = open(dst, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (out_fd < 0) { close(in_fd); return; }
    char buf[8192];
    ssize_t n;
    while ((n = read(in_fd, buf, sizeof(buf))) > 0) {
        ssize_t w = write(out_fd, buf, (size_t)n);
        (void)w;
    }
    close(in_fd);
    close(out_fd);
}

static void dump_trace(const char *tag) {
    t_in_hook = 1;
    int idx = __sync_fetch_and_add(&g_snap_idx, 1);
    pid_t pid = getpid();
    char path[768];

    snprintf(path, sizeof(path), "%s/pid%d_%03d_%s.maps.txt", g_out_dir, pid, idx, tag);
    copy_proc_file("/proc/self/maps", path);

    snprintf(path, sizeof(path), "%s/pid%d_%03d_%s.smaps.txt", g_out_dir, pid, idx, tag);
    copy_proc_file("/proc/self/smaps", path);

    snprintf(path, sizeof(path), "%s/pid%d_%03d_%s.malloc_info.xml", g_out_dir, pid, idx, tag);
    FILE *mfp = fopen(path, "w");
    if (mfp) {
        malloc_info(0, mfp);
        fclose(mfp);
    }

    snprintf(path, sizeof(path), "%s/pid%d_%03d_%s.trace.txt", g_out_dir, pid, idx, tag);
    FILE *fp = fopen(path, "w");
    if (!fp) { t_in_hook = 0; return; }

    pthread_mutex_lock(&g_lock);

    /* 1. Summary + per-64MiB-region live allocation breakdown */
    fprintf(fp, "# LIVE_PTR_COUNT %zu STACK_COUNT %u MMAP_EVENTS %u\n",
            g_ptr_count, g_stack_count, g_mmap_log_count);

    /* Emit every live allocation grouped by 64MiB region + stack_id (aggregated in dump) */
    typedef struct { uintptr_t region; uint64_t bytes; uint64_t count; } RegAgg;
    RegAgg regs[256];
    int nregs = 0;
    uint64_t total_live = 0;
    uint64_t total_usable = 0;

    for (size_t i = 0; i < g_ptr_cap; i++) {
        uintptr_t p = g_ptrs[i].ptr;
        if (p <= 1) continue;
        size_t sz = g_ptrs[i].size;
        total_live += sz;
        total_usable += malloc_usable_size((void *)p);
        uintptr_t reg = p & ~((uintptr_t)(64ULL * 1024 * 1024 - 1));
        int found = -1;
        for (int r = 0; r < nregs; r++) {
            if (regs[r].region == reg) { found = r; break; }
        }
        if (found >= 0) {
            regs[found].bytes += sz;
            regs[found].count++;
        } else if (nregs < 256) {
            regs[nregs++] = (RegAgg){ reg, sz, 1 };
        }
    }

    fprintf(fp, "# TOTAL_LIVE_REQ_BYTES %llu TOTAL_LIVE_USABLE_BYTES %llu\n",
            (unsigned long long)total_live, (unsigned long long)total_usable);

    for (int r = 0; r < nregs; r++) {
        fprintf(fp, "REGION %012lx %llu %llu\n",
                (unsigned long)regs[r].region,
                (unsigned long long)regs[r].bytes,
                (unsigned long long)regs[r].count);
    }

    /* Emit all stacks with live_bytes > 0 or peak_bytes >= 64 KiB or total_bytes >= 1 MiB */
    for (uint32_t s = 0; s <= g_stack_count; s++) {
        StackEntry *se = &g_stacks[s];
        if (se->live_bytes >= 4096 || se->peak_bytes >= 65536 || se->total_bytes >= 1048576 || s == 0) {
            fprintf(fp, "STACK %u live=%lld cnt=%lld peak=%lld tot=%llu totcnt=%llu",
                    s, (long long)se->live_bytes, (long long)se->live_count,
                    (long long)se->peak_bytes, (unsigned long long)se->total_bytes,
                    (unsigned long long)se->total_count);
            for (int f = 0; f < se->depth; f++) {
                fprintf(fp, " %lx", (unsigned long)(uintptr_t)se->frames[f]);
            }
            fprintf(fp, "\n");
        }
    }

    /* Emit mmap/munmap/madvise events */
    for (uint32_t m = 0; m < g_mmap_log_count; m++) {
        MmapEvent *e = &g_mmap_log[m];
        fprintf(fp, "MMAP op=%u addr=%012lx len=%zu prot=%d flags=%d fd=%d adv=%d tid=%u sid=%u\n",
                e->op, (unsigned long)e->addr, e->len, e->prot, e->flags, e->fd,
                e->advice, e->tid, e->stack_id);
        /* Also emit stack if it wasn't emitted above */
        StackEntry *se = &g_stacks[e->stack_id];
        if (e->stack_id > 0 && se->live_bytes < 4096 && se->peak_bytes < 65536 && se->total_bytes < 1048576) {
            fprintf(fp, "MMAP_STACK %u", e->stack_id);
            for (int f = 0; f < se->depth; f++) {
                fprintf(fp, " %lx", (unsigned long)(uintptr_t)se->frames[f]);
            }
            fprintf(fp, "\n");
        }
    }

    pthread_mutex_unlock(&g_lock);
    fclose(fp);
    t_in_hook = 0;
}

static void *sig_thread(void *arg) {
    (void)arg;
    sigset_t set;
    sigemptyset(&set);
    sigaddset(&set, SIGUSR1);
    sigaddset(&set, SIGUSR2);
    for (;;) {
        int sig = 0;
        if (sigwait(&set, &sig) == 0) {
            if (sig == SIGUSR1) {
                dump_trace("usr1");
            } else if (sig == SIGUSR2) {
                dump_trace("pre_trim");
                t_in_hook = 1;
                int r = malloc_trim(0);
                t_in_hook = 0;
                dump_trace(r ? "post_trim_1" : "post_trim_0");
            }
        }
    }
    return NULL;
}

__attribute__((constructor))
static void alloc_trace_init(void) {
    resolve_real_syms();
    t_in_hook = 1;
    sigset_t set;
    sigemptyset(&set);
    sigaddset(&set, SIGUSR1);
    sigaddset(&set, SIGUSR2);
    pthread_sigmask(SIG_BLOCK, &set, NULL);
    pthread_t th;
    if (pthread_create(&th, NULL, sig_thread, NULL) == 0) {
        pthread_setname_np(th, "alloc-trace");
        pthread_detach(th);
    }
    t_in_hook = 0;
}

__attribute__((destructor))
static void alloc_trace_fini(void) {
    if (getenv("ALLOC_TRACE_ON_EXIT")) {
        dump_trace("exit");
    }
}
