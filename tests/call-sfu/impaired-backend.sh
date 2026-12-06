#!/usr/bin/env bash
# Runs the call proof client against the real backend across an impaired link, unprivileged.
#
# Two network namespaces inside a user namespace, joined by a veth pair: the backend on
# 10.200.0.1, the proof client on 10.200.0.2 (Papo drops loopback ICE candidates, so media needs a
# real interface). Only media crosses the veth: the client reaches the backend's HTTP and WebSocket
# on its own 127.0.0.1 through a Unix-socket relay, and the backend reaches PostgreSQL (on the host's
# loopback) the same way. Unix sockets are files, so they cross network namespaces. Shaping the
# client's end of the veth limits its uplink, the backend's end its downlink. Nothing on the host
# changes; the namespaces go with the processes.
#
#   tests/call-sfu/impaired-backend.sh <backend checkout> <vp8|h264> <database> <schedule> [log]
#
# <database> is a fresh database on the PostgreSQL at 127.0.0.1:55432, or at the port in
# PAPO_IMPAIRED_DATABASE_PORT (user postgres, password proof). <schedule> holds one change per
# line, "<seconds> <up|down> <tc qdisc arguments|none>", applied that long after the client starts,
# for example:
#   0  up   tbf rate 1mbit burst 16kb latency 60ms
#   0  down netem delay 50ms 10ms
#   30 up   none
# The client runs with PAPO_CALL_PROOF_ADDRESS, PAPO_CALL_PROOF_CODEC and the caller's environment
# (PAPO_PROOF_PASSWORD and the proof's mode). [log] receives the backend's output.
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD

if [[ "${PAPO_IMPAIRED_INSIDE:-}" != 1 ]]; then
    backend=$(cd "$1" && pwd)
    pin=$(cat crates/sdk/api/protocol/backend-commit)
    [[ "$(git -C "$backend" rev-parse HEAD)" == "$pin" ]] || {
        echo "Backend checkout does not match the protocol pin" >&2
        exit 1
    }
    proof=$backend/backend/cmd/sdk-proof
    mkdir -p "$proof"
    cp scripts/papo-backend-proof.go "$proof/main.go"
    cp scripts/papo-permission-proof.go "$proof/permissions.go"
    cp scripts/papo-operations-proof.go "$proof/operations.go"
    (cd "$backend/backend" && go build -o "$root/target/papo-backend-proof" ./cmd/sdk-proof)
    cargo build -q --locked -p papo-call-proof --features telemetry
    work=$(mktemp -d /tmp/papo-impaired.XXXXXX)
    socat UNIX-LISTEN:"$work/pg.sock",fork TCP:127.0.0.1:"${PAPO_IMPAIRED_DATABASE_PORT:-55432}" > /dev/null 2>&1 &
    database_relay=$!
    trap 'kill $database_relay 2>/dev/null; rm -rf "$work"' EXIT
    status=0
    PAPO_IMPAIRED_INSIDE=1 PAPO_IMPAIRED_WORK=$work PAPO_IMPAIRED_BACKEND=$backend \
        unshare --user --map-root-user --net --fork --kill-child "$0" "$@" || status=$?
    exit "$status"
fi

codec=$2
database=$3
schedule=$(cat "$4")
log=${5:-/dev/null}
work=$PAPO_IMPAIRED_WORK
backend=$PAPO_IMPAIRED_BACKEND
server=10.200.0.1
client=10.200.0.2
pids=()
client_ns=""
cleanup() {
    for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
    [[ -n "$client_ns" ]] && kill "$client_ns" 2>/dev/null || true
}
trap cleanup EXIT

ip link set lo up
socat TCP-LISTEN:55432,bind=127.0.0.1,fork,reuseaddr UNIX-CONNECT:"$work/pg.sock" > /dev/null 2>&1 &
pids+=($!)

# The client's namespace waits for the link, backend, and initial 0s shaping before starting.
unshare --net --fork bash -c "
    ip link set lo up
    while [[ ! -e $work/ready ]]; do sleep 0.05; done
    port=\$(cat $work/port)
    socat TCP-LISTEN:\$port,bind=127.0.0.1,fork,reuseaddr UNIX-CONNECT:$work/api.sock \
        > /dev/null 2>&1 &
    relay=\$!
    for _ in \$(seq 100); do ip -br link show vcli | grep -q ' UP ' && break; sleep 0.05; done
    touch $work/client_started
    status=0
    PAPO_CALL_PROOF_ADDRESS=http://127.0.0.1:\$port PAPO_CALL_PROOF_CODEC=$codec \
        $root/target/debug/papo-call-proof || status=\$?
    touch $work/client_done
    tc -s qdisc show dev vcli | sed 's/^/up (final): /' >&2 || true
    for _ in \$(seq 40); do [[ -e $work/parent_dumped ]] && break; sleep 0.05; done
    kill \$relay
    exit \$status
" &
client_ns=$!
sleep 0.2
ip link add vsfu type veth peer name vcli netns "$client_ns"
ip addr add "$server/24" dev vsfu
ip link set vsfu up
nsenter --target "$client_ns" --net ip addr add "$client/24" dev vcli
nsenter --target "$client_ns" --net ip link set vcli up

(
    cd "$backend/backend"
    DATABASE_URL="postgres://postgres:proof@127.0.0.1:55432/$database?sslmode=disable" \
        PAPO_PROOF_ADDRESS_FILE="$work/address" AUTH_RATE_BURST=256 VOICE_VIDEO_CODEC="$codec" \
        exec "$root/target/papo-backend-proof"
) > "$log" 2>&1 &
pids+=($!)
for _ in $(seq 300); do
    [[ -s "$work/address" ]] && curl -fs "$(cat "$work/address")/health" > /dev/null 2>&1 && break
    sleep 0.1
done
port=$(sed 's/.*://' "$work/address")
echo "$port" > "$work/port"
socat UNIX-LISTEN:"$work/api.sock",fork TCP:127.0.0.1:"$port" > /dev/null 2>&1 &
pids+=($!)

# Applies shaping on the requested end of the veth: `up` is the client's end (`vcli`), `down` is
# the backend's end (`vsfu`, shared across all clients in the client namespace).
shape() {
    local direction=$1
    shift
    if [[ "$direction" == up ]]; then
        nsenter --target "$client_ns" --net tc qdisc "$@"
    elif [[ "$direction" == down ]]; then
        tc qdisc "$@"
    else
        echo "invalid shaping direction: $direction" >&2
        return 1
    fi
}
dump_qdisc() {
    local label=$1 direction=$2 device=$3
    if [[ "$direction" == up ]]; then
        nsenter --target "$client_ns" --net tc -s qdisc show dev "$device" | sed "s/^/up ($label): /" >&2
    else
        tc -s qdisc show dev "$device" | sed "s/^/down ($label): /" >&2
    fi
}
apply_step() {
    local at=$1 direction=$2 args=$3
    local device=vsfu
    [[ "$direction" == up ]] && device=vcli
    if awk -v at="$at" 'BEGIN { exit !(at + 0 > 0) }'; then
        dump_qdisc "before ${at}s" "$direction" "$device"
    fi
    if [[ "$args" == none ]]; then
        if shape "$direction" show dev "$device" | grep -qvE '^qdisc (noqueue|pfifo_fast|fq_codel) '; then
            shape "$direction" del dev "$device" root
        fi
    else
        # shellcheck disable=SC2086
        shape "$direction" replace dev "$device" root $args
    fi
    echo "shaping at ${at}s: $direction $args" >&2
    dump_qdisc "at ${at}s" "$direction" "$device"
}

# Apply all initial (0s) profiles synchronously before starting the client so shaping errors fail
# immediately and the client never starts unshaped.
while read -r at direction args; do
    [[ -z "$at" || "$at" == \#* ]] && continue
    awk -v at="$at" 'BEGIN { exit !(at + 0 == 0) }' || continue
    apply_step "$at" "$direction" "$args"
done <<< "$schedule"

touch "$work/ready"
for _ in $(seq 200); do
    [[ -e "$work/client_started" ]] && break
    sleep 0.05
done

# Apply later (>0s) profile transitions while the client runs; any shaping error fails the run.
(
    set -euo pipefail
    trap 'if [[ ! -e "$work/client_done" ]]; then echo "shaping failed" > "$work/shape.err"; kill "$client_ns" 2>/dev/null || true; fi' ERR
    started=$(date +%s.%N)
    while read -r at direction args; do
        [[ -z "$at" || "$at" == \#* ]] && continue
        awk -v at="$at" 'BEGIN { exit !(at + 0 > 0) }' || continue
        sleep "$(awk -v at="$at" -v started="$started" -v now="$(date +%s.%N)" \
            'BEGIN { wait = at - (now - started); print (wait > 0 ? wait : 0) }')"
        [[ -e "$work/client_done" ]] && break
        apply_step "$at" "$direction" "$args"
    done <<< "$schedule"
) &
shape_pid=$!
pids+=("$shape_pid")

while kill -0 "$client_ns" 2>/dev/null && [[ ! -e "$work/client_done" ]]; do
    sleep 0.05
done
kill "$shape_pid" 2>/dev/null || true
wait "$shape_pid" 2>/dev/null || true
tc -s qdisc show dev vsfu | sed 's/^/down (final): /' >&2 || true
ip -s link show vsfu | sed 's/^/veth: /' >&2 || true
touch "$work/parent_dumped"
status=0
wait "$client_ns" || status=$?
client_ns=""
if [[ -e "$work/shape.err" ]]; then
    echo "impaired-backend.sh: shaping failed during run" >&2
    exit 1
fi
exit "$status"
