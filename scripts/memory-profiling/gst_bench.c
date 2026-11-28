/*
 * Extended GStreamer benchmark measuring:
 *  - Peak RSS (VmHWM) during playback
 *  - Immediate post-play RSS/Anon (0 ms after teardown)
 *  - Settled RSS/Anon after 2s and 6s (for jemalloc/mimalloc/tcmalloc decay!)
 *  - Post-malloc_trim RSS/Anon (for glibc)
 *  - Wall time & CPU time (user+sys) to quantify allocator contention!
 */
#define _GNU_SOURCE
#include <gst/gst.h>
#include <gst/app/gstappsink.h>
#include <malloc.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <time.h>
#include <unistd.h>

static atomic_ulong g_frames = 0;
static int g_max_threads = 4;
static const char *g_file_path = NULL;

static void read_mem(double *rss_mib, double *anon_mib, double *hwm_mib) {
    *rss_mib = *anon_mib = *hwm_mib = 0.0;
    FILE *f = fopen("/proc/self/status", "r");
    if (f) {
        char line[256];
        while (fgets(line, sizeof(line), f)) {
            unsigned long v = 0;
            if (sscanf(line, "VmHWM: %lu kB", &v) == 1) *hwm_mib = v / 1024.0;
            else if (sscanf(line, "VmRSS: %lu kB", &v) == 1) *rss_mib = v / 1024.0;
            else if (sscanf(line, "RssAnon: %lu kB", &v) == 1) *anon_mib = v / 1024.0;
        }
        fclose(f);
    }
}

static int is_hw(GstElementFactory *f) {
    const char *klass = gst_element_factory_get_metadata(f, GST_ELEMENT_METADATA_KLASS);
    return klass && strstr(klass, "Hardware") != NULL;
}

static gint on_autoplug_select(GstElement *bin, GstPad *pad, GstCaps *caps, GstElementFactory *factory, gpointer data) {
    (void)bin; (void)pad; (void)caps; (void)data;
    return is_hw(factory) ? 2 : 0;
}

static void on_element_added(GstBin *bin, GstElement *el, gpointer data) {
    (void)bin; (void)data;
    if (g_max_threads <= 0) return;
    GParamSpec *ps = g_object_class_find_property(G_OBJECT_GET_CLASS(el), "max-threads");
    if (ps && ps->value_type == G_TYPE_INT) {
        g_object_set(el, "max-threads", g_max_threads, NULL);
    }
}

static GstFlowReturn on_new_sample(GstAppSink *sink, gpointer user_data) {
    (void)user_data;
    GstSample *sample = gst_app_sink_pull_sample(sink);
    if (sample) {
        atomic_fetch_add(&g_frames, 1);
        gst_sample_unref(sample);
    }
    return GST_FLOW_OK;
}

static void on_pad_added(GstElement *decode, GstPad *pad, gpointer data) {
    (void)decode;
    GstElement *pipeline = (GstElement *)data;
    GstCaps *caps = gst_pad_get_current_caps(pad);
    if (!caps) caps = gst_pad_query_caps(pad, NULL);
    if (!caps) return;
    const char *name = gst_structure_get_name(gst_caps_get_structure(caps, 0));
    if (g_str_has_prefix(name, "video/")) {
        GstElement *q = gst_element_factory_make("queue", NULL);
        g_object_set(q, "max-size-buffers", 3, "max-size-bytes", 0, "max-size-time", (guint64)0, NULL);
        GstElement *conv = gst_element_factory_make("videoconvert", NULL);
        GstElement *scale = gst_element_factory_make("videoscale", NULL);
        GstElement *cf = gst_element_factory_make("capsfilter", NULL);
        GstCaps *vcaps = gst_caps_from_string("video/x-raw,format=NV12,width=640,height=360");
        g_object_set(cf, "caps", vcaps, NULL);
        gst_caps_unref(vcaps);
        GstElement *sink = gst_element_factory_make("appsink", NULL);
        g_object_set(sink, "max-buffers", 1, "drop", TRUE, "sync", FALSE, "enable-last-sample", FALSE, NULL);
        GstAppSinkCallbacks cbs = {0};
        cbs.new_sample = on_new_sample;
        gst_app_sink_set_callbacks(GST_APP_SINK(sink), &cbs, NULL, NULL);
        gst_bin_add_many(GST_BIN(pipeline), q, conv, scale, cf, sink, NULL);
        gst_element_link_many(q, conv, scale, cf, sink, NULL);
        gst_element_sync_state_with_parent(q);
        gst_element_sync_state_with_parent(conv);
        gst_element_sync_state_with_parent(scale);
        gst_element_sync_state_with_parent(cf);
        gst_element_sync_state_with_parent(sink);
        GstPad *sp = gst_element_get_static_pad(q, "sink");
        gst_pad_link(pad, sp);
        gst_object_unref(sp);
    } else if (g_str_has_prefix(name, "audio/")) {
        GstElement *q = gst_element_factory_make("queue", NULL);
        GstElement *ac = gst_element_factory_make("audioconvert", NULL);
        GstElement *ar = gst_element_factory_make("audioresample", NULL);
        GstElement *vol = gst_element_factory_make("volume", NULL);
        GstElement *fs = gst_element_factory_make("fakesink", NULL);
        gst_bin_add_many(GST_BIN(pipeline), q, ac, ar, vol, fs, NULL);
        gst_element_link_many(q, ac, ar, vol, fs, NULL);
        gst_element_sync_state_with_parent(q);
        gst_element_sync_state_with_parent(ac);
        gst_element_sync_state_with_parent(ar);
        gst_element_sync_state_with_parent(vol);
        gst_element_sync_state_with_parent(fs);
        GstPad *sp = gst_element_get_static_pad(q, "sink");
        gst_pad_link(pad, sp);
        gst_object_unref(sp);
    }
    gst_caps_unref(caps);
}

static void *play_once(void *arg) {
    (void)arg;
    GstElement *pipeline = gst_pipeline_new(NULL);
    GstElement *src = gst_element_factory_make("filesrc", NULL);
    GstElement *dec = gst_element_factory_make("decodebin", NULL);
    g_object_set(src, "location", g_file_path, NULL);
    gst_bin_add_many(GST_BIN(pipeline), src, dec, NULL);
    gst_element_link(src, dec);
    g_signal_connect(dec, "autoplug-select", G_CALLBACK(on_autoplug_select), NULL);
    g_signal_connect(dec, "element-added", G_CALLBACK(on_element_added), NULL);
    g_signal_connect(dec, "pad-added", G_CALLBACK(on_pad_added), pipeline);
    gst_element_set_state(pipeline, GST_STATE_PLAYING);
    GstBus *bus = gst_element_get_bus(pipeline);
    GstMessage *msg = gst_bus_timed_pop_filtered(bus, 30 * GST_SECOND, GST_MESSAGE_EOS | GST_MESSAGE_ERROR);
    if (msg) gst_message_unref(msg);
    gst_object_unref(bus);
    gst_element_set_state(pipeline, GST_STATE_NULL);
    gst_object_unref(pipeline);
    return NULL;
}

int main(int argc, char **argv) {
    if (argc < 5) return 1;
    g_file_path = argv[1];
    int conc = atoi(argv[2]);
    int rounds = atoi(argv[3]);
    g_max_threads = atoi(argv[4]);
    int sleep_sec = argc >= 6 ? atoi(argv[5]) : 2;

    gst_init(&argc, &argv);

    struct timespec t0, t1;
    struct rusage ru0, ru1;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    getrusage(RUSAGE_SELF, &ru0);

    for (int r = 0; r < rounds; r++) {
        pthread_t *th = calloc((size_t)conc, sizeof(pthread_t));
        for (int i = 0; i < conc; i++) pthread_create(&th[i], NULL, play_once, NULL);
        for (int i = 0; i < conc; i++) pthread_join(th[i], NULL);
        free(th);
    }

    clock_gettime(CLOCK_MONOTONIC, &t1);
    getrusage(RUSAGE_SELF, &ru1);

    double wall = (t1.tv_sec - t0.tv_sec) + (t1.tv_nsec - t0.tv_nsec) / 1e9;
    double cpu_u = (ru1.ru_utime.tv_sec - ru0.ru_utime.tv_sec) + (ru1.ru_utime.tv_usec - ru0.ru_utime.tv_usec) / 1e6;
    double cpu_s = (ru1.ru_stime.tv_sec - ru0.ru_stime.tv_sec) + (ru1.ru_stime.tv_usec - ru0.ru_stime.tv_usec) / 1e6;

    double rss0, anon0, hwm0;
    read_mem(&rss0, &anon0, &hwm0);

    /* Wait sleep_sec and touch one small alloc/free so lazy decay/purge triggers */
    if (sleep_sec > 0) {
        sleep((unsigned)sleep_sec);
        void *p = malloc(64);
        free(p);
    }
    double rss_idle, anon_idle, hwm_idle;
    read_mem(&rss_idle, &anon_idle, &hwm_idle);

    malloc_trim(0);
    double rss_trim, anon_trim, hwm_trim;
    read_mem(&rss_trim, &anon_trim, &hwm_trim);

    printf("frames=%lu wall=%.3fs cpu_u=%.3fs cpu_s=%.3fs hwm=%.1fM imm_anon=%.1fM idle_%ds_anon=%.1fM trim_anon=%.1fM imm_rss=%.1fM idle_rss=%.1fM trim_rss=%.1fM\n",
           (unsigned long)atomic_load(&g_frames), wall, cpu_u, cpu_s,
           hwm0, anon0, sleep_sec, anon_idle, anon_trim, rss0, rss_idle, rss_trim);
    return 0;
}
