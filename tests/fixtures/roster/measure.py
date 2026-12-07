"""Measure baseline and corrected Rust test binaries on Linux with glibc libmemusage.

Pass four executables emitted by cargo test --locked -p papo-sdk -p papo-sdk-ui
--lib --no-run (baseline core, baseline UI, corrected core, corrected UI).
Each output line is a JSON record containing raw timing and allocation controls.
"""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import time

CASES = {
    "scaling_presence_snapshot": "core",
    "scaling_typing_snapshot": "core",
    "scaling_member_join": "core",
    "scaling_member_presence_projection": "ui",
    "scaling_member_typing_projection": "ui",
}
COLOR = re.compile(r"\x1b\[[\d;]*m")


def run(binary, case, size, samples, count_allocations):
    env = dict(os.environ, PAPO_ROSTER_SIZE=str(size), PAPO_ROSTER_SAMPLES=str(samples))
    if count_allocations:
        env["LD_PRELOAD"] = "libmemusage.so"
    started = time.perf_counter_ns()
    result = subprocess.run(
        [binary, case, "--ignored", "--nocapture", "--test-threads=1"],
        env=env,
        capture_output=True,
        text=True,
    )
    fields = {"process_ns": time.perf_counter_ns() - started}
    output = COLOR.sub("", result.stdout + result.stderr)
    if result.returncode or "1 passed" not in output:
        raise RuntimeError(output)
    if samples:
        for field in ("first_ns", "p50_ns", "p95_ns"):
            match = re.search(rf"{field}=(\d+)", output)
            if not match:
                raise ValueError(output)
            fields[field] = int(match[1])
    if count_allocations:
        rows = re.findall(r"^\s*(?:malloc|realloc|calloc)\|\s+(\d+)\s+(\d+)", output, re.M)
        if len(rows) != 3:
            raise RuntimeError("Expected a libmemusage summary.\n" + output)
        fields["calls"] = sum(int(calls) for calls, _ in rows)
        fields["bytes"] = sum(int(size) for _, size in rows)
    return fields


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline_core", type=Path)
    parser.add_argument("baseline_ui", type=Path)
    parser.add_argument("corrected_core", type=Path)
    parser.add_argument("corrected_ui", type=Path)
    parser.add_argument("--cpu", type=int, default=min(os.sched_getaffinity(0)))
    args = parser.parse_args()
    os.sched_setaffinity(0, {args.cpu})
    for size in (250, 50_000):
        for case, crate in CASES.items():
            for trial in range(3):
                sides = ("baseline", "corrected") if trial % 2 == 0 else ("corrected", "baseline")
                for label in sides:
                    binary = getattr(args, f"{label}_{crate}").resolve(strict=True)
                    timed = run(binary, case, size, 31, False)
                    setup = run(binary, case, size, 0, True)
                    work = run(binary, case, size, 101, True)
                    print(json.dumps({
                        "label": label, "case": case, "size": size, "trial": trial + 1,
                        **timed, "setup": setup, "work": work,
                        "allocations_per_update": (work["calls"] - setup["calls"]) / 101,
                        "requested_bytes_per_update": (work["bytes"] - setup["bytes"]) / 101,
                    }), flush=True)


if __name__ == "__main__":
    main()
