package com.papo.sdk

import android.os.Build
import android.os.Debug
import android.os.SystemClock
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

/** Test measurements only; never retains a generated capability or identifies an account. */
internal class LifecycleResourceMetrics {
    private data class Sample(
        val phase: String,
        val batch: Int?,
        val elapsedNs: Long?,
        val atNs: Long,
        val resources: Map<String, Long?>,
    )

    private val started = SystemClock.elapsedRealtimeNanos()
    private val samples = mutableListOf<Sample>()
    var phase = "opening_fixture"
    var retiredObservers = 0
    var lifecycleAdapter: JSONObject? = null
    var shutdown: JSONObject? = null
    var complete = false

    fun sample(label: String, batch: Int? = null, elapsedNs: Long? = null) {
        phase = label
        val runtime = Runtime.getRuntime()
        val memory = Debug.MemoryInfo()
        Debug.getMemoryInfo(memory)
        samples.add(
            Sample(
                label,
                batch,
                elapsedNs,
                SystemClock.elapsedRealtimeNanos() - started,
                linkedMapOf(
                    "process_threads" to File("/proc/self/task").list()?.size?.toLong(),
                    "jvm_threads" to Thread.getAllStackTraces().size.toLong(),
                    "jvm_heap_used_bytes" to runtime.totalMemory() - runtime.freeMemory(),
                    "native_heap_allocated_bytes" to Debug.getNativeHeapAllocatedSize(),
                    "process_pss_bytes" to memory.totalPss.toLong() * 1024L,
                ),
            )
        )
    }

    fun write() {
        val measured = samples.filter { it.phase == "post_close" }
        val report =
            JSONObject()
                .put("status", if (complete) "measured" else "incomplete")
                .put("android_api", Build.VERSION.SDK_INT)
                .put("supported_abis", JSONArray(Build.SUPPORTED_ABIS.toList()))
                .put("unfinished_phase", if (complete) JSONObject.NULL else phase)
                .put("warmup_batches", WARMUP_BATCHES)
                .put("measured_batches", MEASURED_BATCHES)
                .put("cycles_per_batch", CYCLES_PER_BATCH)
                .put("observers_per_cycle", OBSERVERS_PER_CYCLE)
                .put("retired_observers", retiredObservers)
                .put("lifecycle_adapter", lifecycleAdapter ?: JSONObject.NULL)
                .put("shutdown", shutdown ?: JSONObject.NULL)
                .put("post_close_trends", summarize(measured, trends = true))
                .put("sampled_extrema", summarize(samples, trends = false))
                .put(
                    "samples",
                    JSONArray(
                        samples.map {
                            JSONObject()
                                .put("phase", it.phase)
                                .put("batch", it.batch ?: JSONObject.NULL)
                                .put("batch_elapsed_ns", it.elapsedNs ?: JSONObject.NULL)
                                .put("elapsed_from_start_ns", it.atNs)
                                .put("resources", JSONObject(it.resources))
                        }
                    ),
                )
                .put(
                    "scope",
                    "real generated observers and production lifecycle/Flow adapters; one warmed SDK client and one loopback fixture",
                )
                .put(
                    "retirement_scope",
                    "batch counter records successful cancel, terminal next, and generated wrapper close; excludes the two lifecycle collectors and shutdown observers",
                )
                .put(
                    "trend_scope",
                    "six post-close samples after two warmup batches; first-to-last deltas and least-squares slopes per batch, no statistical stationarity claim",
                )
                .put(
                    "memory_scope",
                    "process PSS, JVM used heap, native allocated heap and thread counts sampled after retirement; includes fixture, JVM, allocator, instrumentation and metric retention; no forced GC",
                )
                .put(
                    "limitations",
                    JSONArray(
                        listOf(
                            "sampled extrema are not continuous peaks or worst-case bounds",
                            "no attribution of individual worker threads or allocations to Rust",
                            "no allocator-return or process-independent memory threshold",
                            "short fixed workload does not prove absence of long-duration leaks",
                            "shutdown does not drain arbitrary application listener code; the test releases that code separately",
                            "headless generated image does not measure physical media device or native Surface resources",
                        )
                    ),
                )
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        File(context.filesDir, "sdk-lifecycle-metrics.json").writeText(report.toString(2))
    }

    private fun summarize(source: List<Sample>, trends: Boolean): JSONObject {
        val summary = JSONObject().put("sample_count", source.size)
        val values = JSONObject()
        for (key in samples.firstOrNull()?.resources?.keys.orEmpty()) {
            val series =
                source.mapIndexedNotNull { index, sample ->
                    sample.resources[key]?.let { index.toDouble() to it }
                }
            if (series.isEmpty()) {
                values.put(key, JSONObject.NULL)
                continue
            }
            val result =
                JSONObject()
                    .put("samples", series.size)
                    .put("minimum", series.minOf { it.second })
                    .put("maximum", series.maxOf { it.second })
            if (trends) {
                val meanX = series.map { it.first }.average()
                val meanY = series.map { it.second.toDouble() }.average()
                val denominator = series.sumOf { (it.first - meanX) * (it.first - meanX) }
                val slope =
                    if (denominator == 0.0) null
                    else
                        series.sumOf { (it.first - meanX) * (it.second.toDouble() - meanY) } /
                            denominator
                result
                    .put("first", series.first().second)
                    .put("last", series.last().second)
                    .put("first_to_last_delta", series.last().second - series.first().second)
                    .put("least_squares_per_batch", slope ?: JSONObject.NULL)
            }
            values.put(key, result)
        }
        return summary.put("resources", values)
    }

    companion object {
        const val WARMUP_BATCHES = 2
        const val MEASURED_BATCHES = 6
        const val CYCLES_PER_BATCH = 32
        const val OBSERVERS_PER_CYCLE = 4
    }
}
