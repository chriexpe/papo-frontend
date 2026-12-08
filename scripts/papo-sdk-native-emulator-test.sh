#!/usr/bin/env bash
# Require actual same-image JNI/Surface execution; library compilation alone is insufficient.
set -euo pipefail
cd "$(dirname "$0")/.."

adb install -r android/sdk-native-proof/build/outputs/apk/debug/sdk-native-proof-debug.apk
adb install -r android/sdk-native-proof/build/outputs/apk/androidTest/debug/sdk-native-proof-debug-androidTest.apk
sdk_native_reports=android/sdk-native-proof/build/reports
mkdir -p "$sdk_native_reports"
adb shell run-as io.github.chriexpe.papo.sdknativeproof rm -f files/sdk-native-proof.json
set +e
adb shell am instrument -w -r \
    -e class com.papo.sdk.NativeSurfaceBoundaryTest \
    io.github.chriexpe.papo.sdknativeproof.test/androidx.test.runner.AndroidJUnitRunner \
    | tee "$sdk_native_reports/instrumentation.txt"
sdk_native_status=${PIPESTATUS[0]}
set -e
if ! adb exec-out run-as io.github.chriexpe.papo.sdknativeproof cat files/sdk-native-proof.json \
    > "$sdk_native_reports/sdk-native-proof.json"; then
    rm -f "$sdk_native_reports/sdk-native-proof.json"
fi
python3 - "$sdk_native_reports" "$sdk_native_status" <<'PY'
from pathlib import Path
import json
import re
import sys

directory = Path(sys.argv[1])
output = (directory / "instrumentation.txt").read_text()
passed = re.search(r"OK \((\d+) tests?\)", output)
if int(sys.argv[2]) or not passed or int(passed[1]) != 1 or "FAILURES" in output or "INSTRUMENTATION_FAILED" in output:
    raise SystemExit("native SDK instrumentation did not pass its required real Surface proof")
report = json.loads((directory / "sdk-native-proof.json").read_text())
expected = {"single_image_package", "native_services_bootstrap", "native_surface_frame", "surface_replacement", "attempt_fencing", "replacement_attempt_frame", "actual_native_retirement"}
if report.get("status") != "verified" or not expected.issubset(report.get("checks", [])):
    raise SystemExit("native SDK runtime proof is incomplete")
PY
