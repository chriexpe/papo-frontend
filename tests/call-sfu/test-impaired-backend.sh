#!/usr/bin/env bash
# Focused regression for tests/call-sfu/impaired-backend.sh shaping and error propagation.
# Exercises the real impaired-backend.sh inside unprivileged user/net namespaces without needing
# PostgreSQL or building the backend/client binaries.
set -euo pipefail

cd "$(dirname "$0")/../.."
harness=$PWD/tests/call-sfu/impaired-backend.sh
tmp=$(mktemp -d /tmp/papo-impaired-test.XXXXXX)
trap 'rm -rf "$tmp"' EXIT

run_case() {
    local name=$1 expect_rc=$2 client_cmd=$3 schedule_body=$4 extra_path=${5:-}
    local sched=$tmp/$name.sched
    local out=$tmp/$name.out
    printf '%s\n' "$schedule_body" > "$sched"
    local rc=0
    local run_path=$PATH
    [[ -n "$extra_path" ]] && run_path="$extra_path:$PATH"
    PATH="$run_path" PAPO_IMPAIRED_SKIP_BACKEND=1 PAPO_IMPAIRED_CLIENT_CMD="$client_cmd" \
        bash "$harness" /unused vp8 unused "$sched" > "$out" 2>&1 || rc=$?
    if [[ "$expect_rc" == "zero" && "$rc" -ne 0 ]]; then
        echo "FAIL [$name]: expected exit 0, got $rc" >&2
        cat "$out" >&2
        exit 1
    elif [[ "$expect_rc" == "nonzero" && "$rc" -eq 0 ]]; then
        echo "FAIL [$name]: expected non-zero exit, got 0" >&2
        cat "$out" >&2
        exit 1
    fi
    echo "PASS [$name] (rc=$rc)"
}

# 1. Happy path: 0s profile applied before client starts, >0s transition + none dumps counters.
run_case happy_transition zero "sleep 0.9" \
    $'0 up tbf rate 1500kbit burst 16kb latency 60ms\n0.3 up tbf rate 400kbit burst 16kb latency 60ms\n0.6 up none'
grep -q 'up (at 0s): qdisc tbf ' "$tmp/happy_transition.out"
grep -q 'up (before 0.3s): qdisc tbf ' "$tmp/happy_transition.out"
grep -q 'up (at 0.3s): qdisc tbf ' "$tmp/happy_transition.out"
grep -q 'up (before 0.6s): qdisc tbf ' "$tmp/happy_transition.out"
grep -q 'up (at 0.6s): qdisc noqueue ' "$tmp/happy_transition.out"
grep -q 'up (final): qdisc noqueue ' "$tmp/happy_transition.out"
grep -q 'down (final): qdisc noqueue ' "$tmp/happy_transition.out"

# 2. Invalid 0s shaping command fails before client ever runs.
marker=$tmp/ran_despite_0s_failure
run_case invalid_0s nonzero "touch $marker" \
    $'0 up netem bogus_param'
if [[ -e "$marker" ]]; then
    echo "FAIL [invalid_0s]: client ran despite 0s shaping failure" >&2
    exit 1
fi

# 3. Later (>0s) invalid uplink shaping command fails the run and stops the client early.
run_case invalid_later_up nonzero "sleep 5" \
    $'0 up tbf rate 1500kbit burst 16kb latency 60ms\n0.2 up netem bogus_param'
grep -q 'impaired-backend.sh: shaping failed during run' "$tmp/invalid_later_up.out"

# 4. Later (>0s) invalid downlink shaping command fails the run.
run_case invalid_later_down nonzero "sleep 5" \
    $'0 down tbf rate 1500kbit burst 16kb latency 60ms\n0.2 down netem bogus_param'
grep -q 'impaired-backend.sh: shaping failed during run' "$tmp/invalid_later_down.out"

# 5. Later (>0s) invalid direction on the `none` conditional path fails the run.
run_case invalid_later_none_dir nonzero "sleep 5" \
    $'0 up tbf rate 1500kbit burst 16kb latency 60ms\n0.2 sideways none'
grep -q 'impaired-backend.sh: shaping failed during run' "$tmp/invalid_later_none_dir.out"

# 6. Later (>0s) `tc qdisc show` failure inside the `none` conditional path fails the run.
real_tc=$(command -v tc)
mkdir -p "$tmp/fail_show"
cat > "$tmp/fail_show/tc" <<EOF
#!/usr/bin/env bash
if [[ "\${1:-}" == "qdisc" && "\${2:-}" == "show" && "\$*" == *"dev vcli"* ]]; then
    echo "injected tc show failure" >&2
    exit 23
fi
exec "$real_tc" "\$@"
EOF
chmod +x "$tmp/fail_show/tc"
run_case injected_none_show_fail nonzero "sleep 5" \
    $'0 up tbf rate 1500kbit burst 16kb latency 60ms\n0.2 up none' \
    "$tmp/fail_show"
grep -q 'injected tc show failure' "$tmp/injected_none_show_fail.out"
grep -q 'impaired-backend.sh: shaping failed during run' "$tmp/injected_none_show_fail.out"

# 7. Later (>0s) `tc qdisc del` failure inside the `none` conditional path fails the run.
mkdir -p "$tmp/fail_del"
cat > "$tmp/fail_del/tc" <<EOF
#!/usr/bin/env bash
if [[ "\$*" == *"qdisc del dev vcli"* ]]; then
    echo "injected tc del failure" >&2
    exit 24
fi
exec "$real_tc" "\$@"
EOF
chmod +x "$tmp/fail_del/tc"
run_case injected_none_del_fail nonzero "sleep 5" \
    $'0 up tbf rate 1500kbit burst 16kb latency 60ms\n0.2 up none' \
    "$tmp/fail_del"
grep -q 'injected tc del failure' "$tmp/injected_none_del_fail.out"
grep -q 'impaired-backend.sh: shaping failed during run' "$tmp/injected_none_del_fail.out"

echo "All impaired-backend.sh regression checks passed."
