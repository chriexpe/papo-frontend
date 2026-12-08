package com.papo.sdk

import android.os.Build
import android.os.Debug
import android.os.SystemClock
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/** Numeric fixture measurements only. No account IDs, paths, payloads, credentials or raw URLs. */
internal class BoundaryMetrics {
    private val samples = JSONArray()
    private val baseline = resources()
    private var pending: JSONObject? = null
    var complete = false
    var foreignCredentialCallbacks: Long? = null
    var foreignCredentialThreads: Int? = null

    fun start(scenario: String, iteration: Int? = null): Long {
        pending = JSONObject().put("scenario", scenario)
        iteration?.let { pending?.put("iteration", it) }
        return SystemClock.elapsedRealtimeNanos()
    }

    /** Fixture counters and state only; never include the target identity or row contents. */
    fun progress(name: String, value: Long) {
        pending?.put(name, value)
    }

    fun progress(name: String, value: Boolean) {
        pending?.put(name, value)
    }

    fun record(name: String, started: Long, rows: Int = 0, bytes: Long = 0) {
        val elapsed = SystemClock.elapsedRealtimeNanos() - started
        samples.put(
            JSONObject()
                .put("scenario", name)
                .put("elapsed_ns", elapsed)
                .put("projection_rows_marshaled", rows)
                .put("encoded_payload_bytes", bytes)
                .put("resources_after", resources())
        )
        pending = null
    }

    fun write() {
        val report =
            JSONObject()
                .put("status", if (complete) "measured" else "incomplete")
                .put("android_api", Build.VERSION.SDK_INT)
                .put("supported_abis", JSONArray(Build.SUPPORTED_ABIS.toList()))
                .put("resource_baseline", baseline)
                .put("resource_after_close", resources())
                .put("credential_callback_count", foreignCredentialCallbacks ?: JSONObject.NULL)
                .put(
                    "credential_callback_threads_seen",
                    foreignCredentialThreads ?: JSONObject.NULL,
                )
                .put("unfinished_phase", pending ?: JSONObject.NULL)
                .put("samples", samples)
                .put(
                    "scope",
                    "real generated production bindings, loopback fixture, same production Kotlin adapters",
                )
                .put(
                    "memory_scope",
                    "sampled process/JVM/native heap; includes allocator retention, no forced GC or peak-allocation claim",
                )
                .put(
                    "byte_scope",
                    "exact encoded stream and staging payload only; typed record ABI bytes not instrumented",
                )
                .put(
                    "call_scope",
                    "real SDK call controls and loopback signaling with fixture media port; no physical device timing",
                )
                .put(
                    "not_measured",
                    JSONArray(
                        listOf(
                            "individual Rust worker thread attribution",
                            "typed record ABI byte and allocation totals",
                            "radio-network throughput and upload-progress load",
                            "held-account startup latency distribution",
                            "physical camera microphone and MediaProjection lifecycle",
                            "final native image JNI Surface completion and device exclusivity",
                            "long-duration thermal and battery cost",
                        )
                    ),
                )
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        File(context.filesDir, "sdk-boundary-metrics.json").writeText(report.toString(2))
    }

    private fun resources(): JSONObject {
        val runtime = Runtime.getRuntime()
        return JSONObject()
            .put("process_threads", File("/proc/self/task").list()?.size ?: JSONObject.NULL)
            .put("jvm_threads", Thread.getAllStackTraces().size)
            .put("jvm_heap_used_bytes", runtime.totalMemory() - runtime.freeMemory())
            .put("native_heap_allocated_bytes", Debug.getNativeHeapAllocatedSize())
    }
}
