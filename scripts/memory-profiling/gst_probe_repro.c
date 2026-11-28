/*
 * Standalone reproducer of Papo's video PROBE path (crates/papo-desktop/src/playback/probe.rs):
 * Scrolling past videos in a channel calls probe() on each video to extract its first frame
 * and duration, WITHOUT playing them — and probe.rs does NOT call malloc_trim!
 * Also tests audio waveform peak decoding (peaks.rs) which also does NOT call malloc_trim!
 */
#define _GNU_SOURCE
#include <gst/gst.h>
#include <gst/app/gstappsink.h>
#include <malloc.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static void show(const char *tag) {
    unsigned long rss=0, anon=0, hwm=0;
    FILE *f = fopen("/proc/self/status", "r");
    char line[256];
    while (f && fgets(line, sizeof(line), f)) {
        sscanf(line, "VmHWM: %lu kB", &hwm);
        sscanf(line, "VmRSS: %lu kB", &rss);
        sscanf(line, "RssAnon: %lu kB", &anon);
    }
    if (f) fclose(f);
    printf("%-16s: hwm=%6.1fM rss=%6.1fM anon=%6.1fM\n", tag, hwm/1024.0, rss/1024.0, anon/1024.0);
    fflush(stdout);
}

static gint autoplug(GstElement *b, GstPad *p, GstCaps *c, GstElementFactory *f, gpointer d) {
    (void)b;(void)p;(void)c;(void)d;
    const char *k = gst_element_factory_get_metadata(f, GST_ELEMENT_METADATA_KLASS);
    return (k && strstr(k, "Hardware")) ? 2 : 0;
}
static void el_added(GstBin *b, GstElement *el, gpointer d) {
    (void)b;(void)d;
    GParamSpec *ps = g_object_class_find_property(G_OBJECT_GET_CLASS(el), "max-threads");
    if (ps && ps->value_type == G_TYPE_INT) g_object_set(el, "max-threads", 4, NULL);
}
static void pad_added(GstElement *dec, GstPad *pad, gpointer data) {
    (void)dec; GstElement **out = (GstElement **)data;
    GstElement *pl = out[0];
    GstCaps *c = gst_pad_get_current_caps(pad); if (!c) c = gst_pad_query_caps(pad, NULL); if (!c) return;
    const char *n = gst_structure_get_name(gst_caps_get_structure(c, 0));
    if (g_str_has_prefix(n, "video/")) {
        GstElement *q=gst_element_factory_make("queue",NULL), *cv=gst_element_factory_make("videoconvert",NULL),
                   *sc=gst_element_factory_make("videoscale",NULL), *cf=gst_element_factory_make("capsfilter",NULL),
                   *sk=gst_element_factory_make("appsink",NULL);
        g_object_set(q, "max-size-buffers", 3, "max-size-bytes", 0, "max-size-time", (guint64)0, NULL);
        GstCaps *vc = gst_caps_from_string("video/x-raw,format=NV12,width=448,height=252");
        g_object_set(cf, "caps", vc, NULL); gst_caps_unref(vc);
        g_object_set(sk, "max-buffers", 1, "drop", TRUE, "sync", FALSE, "enable-last-sample", FALSE, NULL);
        out[1] = sk;
        gst_bin_add_many(GST_BIN(pl), q, cv, sc, cf, sk, NULL);
        gst_element_link_many(q, cv, sc, cf, sk, NULL);
        gst_element_sync_state_with_parent(q); gst_element_sync_state_with_parent(cv);
        gst_element_sync_state_with_parent(sc); gst_element_sync_state_with_parent(cf); gst_element_sync_state_with_parent(sk);
        GstPad *sp = gst_element_get_static_pad(q, "sink"); gst_pad_link(pad, sp); gst_object_unref(sp);
    } else {
        GstElement *q=gst_element_factory_make("queue",NULL), *fs=gst_element_factory_make("fakesink",NULL);
        gst_bin_add_many(GST_BIN(pl), q, fs, NULL); gst_element_link(q, fs);
        gst_element_sync_state_with_parent(q); gst_element_sync_state_with_parent(fs);
        GstPad *sp = gst_element_get_static_pad(q, "sink"); gst_pad_link(pad, sp); gst_object_unref(sp);
    }
    gst_caps_unref(c);
}

static void probe_once(const char *path) {
    GstElement *pl = gst_pipeline_new(NULL);
    GstElement *src = gst_element_factory_make("filesrc", NULL);
    GstElement *dec = gst_element_factory_make("decodebin", NULL);
    g_object_set(src, "location", path, NULL);
    gst_bin_add_many(GST_BIN(pl), src, dec, NULL); gst_element_link(src, dec);
    GstElement *pair[2] = { pl, NULL };
    g_signal_connect(dec, "autoplug-select", G_CALLBACK(autoplug), NULL);
    g_signal_connect(dec, "element-added", G_CALLBACK(el_added), NULL);
    g_signal_connect(dec, "pad-added", G_CALLBACK(pad_added), pair);
    gst_element_set_state(pl, GST_STATE_PAUSED);
    GstBus *b = gst_element_get_bus(pl);
    GstMessage *m = gst_bus_timed_pop_filtered(b, 15*GST_SECOND, GST_MESSAGE_ASYNC_DONE|GST_MESSAGE_ERROR);
    if (m) gst_message_unref(m);
    if (pair[1]) {
        GstSample *s = gst_app_sink_pull_preroll(GST_APP_SINK(pair[1]));
        if (s) gst_sample_unref(s);
    }
    gst_object_unref(b);
    gst_element_set_state(pl, GST_STATE_NULL);
    gst_object_unref(pl);
}

int main(int argc, char **argv) {
    if (argc < 3) return 1;
    const char *path = argv[1];
    int count = atoi(argv[2]);
    gst_init(&argc, &argv);
    show("init");
    for (int i = 0; i < count; i++) {
        probe_once(path);
    }
    show("after_probes");
    sleep(2);
    show("idle_2s");
    malloc_trim(0);
    show("after_trim");
    return 0;
}
