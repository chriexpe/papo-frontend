#!/usr/bin/env bash
# Require real instrumentation results; an empty test discovery is not a pass.
set -euo pipefail
cd "$(dirname "$0")/.."

adb install -r android/sdk-proof/build/outputs/apk/debug/sdk-proof-debug.apk
adb install -r android/sdk-proof/build/outputs/apk/androidTest/debug/sdk-proof-debug-androidTest.apk
report=android/sdk-proof/build/reports/instrumentation.txt
metrics=android/sdk-proof/build/reports/sdk-boundary-metrics.json
mkdir -p android/sdk-proof/build/reports
adb shell run-as io.github.chriexpe.papo.sdkproof rm -f files/sdk-boundary-metrics.json
set +e
adb shell am instrument -w -r \
    -e class io.github.chriexpe.papo.sdkproof.TimelineProofTest,com.papo.sdk.CredentialBoundaryProofTest,com.papo.sdk.AndroidSecretStoreTest,com.papo.sdk.TimelineBoundaryProofTest,com.papo.sdk.ComposerBoundaryProofTest,com.papo.sdk.LifecycleBoundaryProofTest,com.papo.sdk.MediaBoundaryProofTest,com.papo.sdk.BoundaryPerformanceTest \
    io.github.chriexpe.papo.sdkproof.test/androidx.test.runner.AndroidJUnitRunner | tee "$report"
sdk_instrument_status=${PIPESTATUS[0]}
set -e
if ! adb exec-out run-as io.github.chriexpe.papo.sdkproof cat files/sdk-boundary-metrics.json > "$metrics"; then
    rm -f "$metrics"
fi
python3 - "$report" "$metrics" "$sdk_instrument_status" <<'PY'
from pathlib import Path
import json
import re
import sys

result = Path(sys.argv[1]).read_text()
passed = re.search(r"OK \((\d+) tests?\)", result)
if int(sys.argv[3]) or not passed or int(passed[1]) != 18 or "FAILURES" in result or "INSTRUMENTATION_FAILED" in result:
    raise SystemExit("SDK instrumentation did not pass all eighteen required proof tests")
metrics_path = Path(sys.argv[2])
if not metrics_path.is_file():
    raise SystemExit("SDK instrumentation produced no boundary measurements")
measurements = json.loads(metrics_path.read_text())
if measurements.get("status") != "measured" or not measurements.get("samples"):
    raise SystemExit("SDK instrumentation boundary measurements are incomplete")
PY
