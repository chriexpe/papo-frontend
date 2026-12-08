package com.papo.sdk

import android.os.Build
import android.os.Debug
import android.os.SystemClock
import androidx.test.platform.app.InstrumentationRegistry
import com.papo.sdk.generated.FfiConnectionState
import com.papo.sdk.generated.FfiConnectionStatus
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/** Numeric fixture measurements only. No account IDs, paths, payloads, credentials or raw URLs. */
internal class BoundaryMetrics {
    private val samples = JSONArray()
    private val connections = JSONArray()
    private var omittedConnections = 0L
    private val started = SystemClock.elapsedRealtimeNanos()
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

    /**
     * Coalesced observations on the test coroutine's dispatcher; slot is zero or one, never an ID.
     */
    fun connection(slot: Int, status: FfiConnectionStatus) {
        if (connections.length() == 128) {
            omittedConnections += 1
            return
        }
        val state = status.state
        val label =
            when (state) {
                FfiConnectionState.Connecting -> "connecting"
                FfiConnectionState.Online -> "online"
                is FfiConnectionState.Backoff -> "backoff"
                FfiConnectionState.Offline -> "offline"
                FfiConnectionState.Unsupported -> "unsupported"
            }
        connections.put(
            JSONObject()
                .put("account_slot", slot)
                .put("elapsed_from_start_ns", SystemClock.elapsedRealtimeNanos() - started)
                .put("generation", status.generation.toLong())
                .put("state", label)
                .put("completed_samples", samples.length())
                .put("phase", pending?.optString("scenario") ?: JSONObject.NULL)
                .put(
                    "retry_after_ms",
                    if (state is FfiConnectionState.Backoff) state.retryAfterMs.toLong()
                    else JSONObject.NULL,
                )
        )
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
                .put("connection_observations", connections)
                .put("connection_observations_omitted", omittedConnections)
                .put(
                    "connection_scope",
                    "at most 128 coalesced state/generation observations on the original two sessions; no complete transition-journal claim",
                )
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
                    "current-session shared voice readiness measured separately before one join; real SDK controls and loopback signaling with fixture media port, no physical device timing",
                )
                .put(
                    "media_scope",
                    "bounded encoded reads and SDK staging; logout proof covers bytes read before logout, not continued network authority for an unread tail",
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
