#!/usr/bin/env bash
# Require real instrumentation results; an empty test discovery is not a pass.
set -euo pipefail
cd "$(dirname "$0")/.."

adb install -r android/sdk-proof/build/outputs/apk/debug/sdk-proof-debug.apk
adb install -r android/sdk-proof/build/outputs/apk/androidTest/debug/sdk-proof-debug-androidTest.apk
report=android/sdk-proof/build/reports/instrumentation.txt
metrics=android/sdk-proof/build/reports/sdk-boundary-metrics.json
lifecycle=android/sdk-proof/build/reports/sdk-lifecycle-metrics.json
mkdir -p android/sdk-proof/build/reports
adb shell run-as io.github.chriexpe.papo.sdkproof rm -f files/sdk-boundary-metrics.json files/sdk-lifecycle-metrics.json
set +e
adb shell am instrument -w -r \
    -e class io.github.chriexpe.papo.sdkproof.TimelineProofTest,com.papo.sdk.CredentialBoundaryProofTest,com.papo.sdk.AndroidSecretStoreTest,com.papo.sdk.TimelineBoundaryProofTest,com.papo.sdk.ComposerBoundaryProofTest,com.papo.sdk.LifecycleBoundaryProofTest,com.papo.sdk.MediaBoundaryProofTest,com.papo.sdk.BoundaryPerformanceTest,com.papo.sdk.ProjectionBoundaryProofTest,com.papo.sdk.ContentBoundaryProofTest,com.papo.sdk.ExpressionWaveformBoundaryProofTest,com.papo.sdk.ServiceBoundaryProofTest,com.papo.sdk.LifecycleResourceProofTest,com.papo.sdk.EmbedAuthoringBoundaryProofTest,com.papo.sdk.ProvisioningBoundaryProofTest,com.papo.sdk.TimedMuteBoundaryProofTest,com.papo.sdk.PushRemovalBoundaryProofTest,com.papo.sdk.OwnedGifBoundaryProofTest \
    io.github.chriexpe.papo.sdkproof.test/androidx.test.runner.AndroidJUnitRunner | tee "$report"
sdk_instrument_status=${PIPESTATUS[0]}
set -e
if ! adb exec-out run-as io.github.chriexpe.papo.sdkproof cat files/sdk-boundary-metrics.json > "$metrics"; then
    rm -f "$metrics"
fi
if ! adb exec-out run-as io.github.chriexpe.papo.sdkproof cat files/sdk-lifecycle-metrics.json > "$lifecycle"; then
    rm -f "$lifecycle"
fi
python3 - "$report" "$metrics" "$sdk_instrument_status" "$lifecycle" <<'PY'
from pathlib import Path
import json
import re
import sys

result = Path(sys.argv[1]).read_text()
passed = re.search(r"OK \((\d+) tests?\)", result)
if int(sys.argv[3]) or not passed or int(passed[1]) != 44 or "FAILURES" in result or "INSTRUMENTATION_FAILED" in result:
    raise SystemExit("SDK instrumentation did not pass all 44 required proof tests")
metrics_path = Path(sys.argv[2])
if not metrics_path.is_file():
    raise SystemExit("SDK instrumentation produced no boundary measurements")
measurements = json.loads(metrics_path.read_text())
if measurements.get("status") != "measured" or not measurements.get("samples"):
    raise SystemExit("SDK instrumentation boundary measurements are incomplete")
lifecycle_path = Path(sys.argv[4])
if not lifecycle_path.is_file():
    raise SystemExit("SDK instrumentation produced no lifecycle measurements")
lifecycle = json.loads(lifecycle_path.read_text())
shutdown = lifecycle.get("shutdown", {})
adapter = lifecycle.get("lifecycle_adapter", {})
post_close = [sample for sample in lifecycle.get("samples", []) if sample.get("phase") == "post_close"]
if (
    lifecycle.get("status") != "measured"
    or lifecycle.get("warmup_batches") != 2
    or lifecycle.get("measured_batches") != 6
    or lifecycle.get("cycles_per_batch") != 32
    or lifecycle.get("observers_per_cycle") != 4
    or lifecycle.get("retired_observers") != 1024
    or len(post_close) != 6
    or shutdown.get("listener_blocked_at_completion") is not True
    or shutdown.get("held_request_rejected") is not True
    or not isinstance(shutdown.get("elapsed_ns"), int)
    or shutdown.get("elapsed_ns", 0) <= 0
    or adapter.get("collector_starts") != 2
    or adapter.get("collector_completions") != 2
    or adapter.get("serialized_restart") is not True
    or adapter.get("late_state_ignored") is not True
):
    raise SystemExit("SDK instrumentation lifecycle measurements are incomplete")
for sample in post_close:
    resources = sample.get("resources", {})
    for key in ("process_threads", "jvm_threads", "jvm_heap_used_bytes", "native_heap_allocated_bytes", "process_pss_bytes"):
        value = resources.get(key)
        minimum = 1 if key.endswith("threads") else 0
        if type(value) is not int or value < minimum:
            raise SystemExit(f"SDK instrumentation did not measure lifecycle resource {key}")
PY
