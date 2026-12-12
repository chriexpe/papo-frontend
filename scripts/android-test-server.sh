#!/usr/bin/env bash
# Runs the SDK test server for the Android client on a connected emulator or device: builds it,
# starts it with a seeded server (one public server, a channel with history), forwards its port
# to the device and turns on the debug build's loopback switch, so the app can add
# http://127.0.0.1:<port>. Stops with Ctrl-C and then undoes the forward and the switch.
#
# Usage: scripts/android-test-server.sh [port]
set -euo pipefail
cd "$(dirname "$0")/.."

port="${1:-18090}"
adb="${ANDROID_HOME:-$HOME/Android/Sdk}/platform-tools/adb"

cargo build --locked -p papo-test-server --bin papo-test-server

config="$(mktemp --suffix=.json)"
cleanup() {
    rm -f "$config"
    "$adb" reverse --remove "tcp:$port" >/dev/null 2>&1 || true
    "$adb" shell setprop debug.papo.dev_loopback 0 >/dev/null 2>&1 || true
}
trap cleanup EXIT

# Fixed identities and times: the same seed every run. The history ends before the fixed
# times the server gives new messages (from 2026-02-01), so new messages are the newest.
cat >"$config" <<'JSON'
{
  "server_name": "Papo Test",
  "server_exists": true,
  "public": true,
  "history": [
    {
      "channel_id": "00000000-0000-4000-8000-000000000001",
      "author_id": "00000000-0000-4000-8000-0000000000a1",
      "first_message_id": "00000000-0000-4000-8000-000000001000",
      "count": 300,
      "first_created_at": "2025-12-01T12:00:00Z",
      "timestamp_step_us": 600000000,
      "equal_timestamp_count": 1
    }
  ]
}
JSON

"$adb" reverse "tcp:$port" "tcp:$port"
"$adb" shell setprop debug.papo.dev_loopback 1
echo "Restart the app (it reads the loopback switch when it starts), then add http://127.0.0.1:$port."
echo "While the switch is on, the app reaches only loopback servers."
target/debug/papo-test-server --port "$port" --config "$config"
