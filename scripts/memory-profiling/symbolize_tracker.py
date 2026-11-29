#!/usr/bin/env python3
"""Symbolize alloc_tracker dumps using /proc/<pid>/maps and addr2line."""
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

MAP_RE = re.compile(r"^([0-9a-f]+)-([0-9a-f]+)\s+([rwxps-]+)\s+([0-9a-f]+)\s+\S+\s+\d+\s*(.*)$")

def load_maps(maps_path: Path):
    segs = []
    file_base = {}
    with open(maps_path) as f:
        for line in f:
            m = MAP_RE.match(line)
            if not m:
                continue
            start = int(m.group(1), 16)
            end = int(m.group(2), 16)
            perms = m.group(3)
            off = int(m.group(4), 16)
            name = m.group(5).strip()
            if name and not name.startswith("["):
                if name not in file_base or start - off < file_base[name]:
                    file_base[name] = start - off
            if "x" in perms:
                segs.append((start, end, off, name))
    return segs, file_base

def addr_to_file_off(addr: int, segs, file_base):
    for start, end, off, name in segs:
        if start <= addr < end:
            if not name or name.startswith("["):
                return (name or "[anon]", addr)
            base = file_base.get(name, start - off)
            return (name, addr - base)
    return ("[unknown]", addr)

def batch_symbolize(queries):
    """queries: dict[bin_path -> set[offset]] -> dict[(bin_path, offset) -> str]"""
    out = {}
    for path, offs in queries.items():
        if not path or path.startswith("[") or not Path(path).exists():
            for o in offs:
                out[(path, o)] = f"{path}+0x{o:x}"
            continue
        sorted_offs = sorted(offs)
        inp = "\n".join(f"0x{o:x}" for o in sorted_offs) + "\n"
        try:
            res = subprocess.run(
                ["addr2line", "-C", "-f", "-e", path],
                input=inp, text=True, capture_output=True, timeout=30
            )
            lines = res.stdout.splitlines()
            base_name = Path(path).name
            for i, o in enumerate(sorted_offs):
                fn = lines[2*i] if 2*i < len(lines) else "??"
                loc = lines[2*i + 1] if 2*i + 1 < len(lines) else "??:0"
                if fn == "??":
                    out[(path, o)] = f"{base_name}+0x{o:x}"
                else:
                    # Trim long paths
                    if "/" in loc:
                        loc = "/".join(loc.split("/")[-2:])
                    out[(path, o)] = f"{fn} ({base_name} {loc})"
        except Exception:
            for o in sorted_offs:
                out[(path, o)] = f"{Path(path).name}+0x{o:x}"
    return out

def main():
    if len(sys.argv) < 2:
        print("Usage: symbolize_tracker.py <prefix_before_.trace.txt> [top_n]")
        sys.exit(1)
    prefix = sys.argv[1]
    top_n = int(sys.argv[2]) if len(sys.argv) > 2 else 25
    trace_path = Path(prefix + ".trace.txt")
    maps_path = Path(prefix + ".maps.txt")
    segs, file_base = load_maps(maps_path)

    stacks = []
    mmap_stacks = {}
    mmap_events = []
    regions = []
    header = []

    with open(trace_path) as f:
        for line in f:
            line = line.strip()
            if line.startswith("#"):
                header.append(line)
            elif line.startswith("REGION "):
                parts = line.split()
                regions.append((int(parts[1], 16), int(parts[2]), int(parts[3])))
            elif line.startswith("STACK "):
                parts = line.split()
                sid = int(parts[1])
                kv = {}
                frames = []
                for p in parts[2:]:
                    if "=" in p:
                        k, v = p.split("=", 1)
                        kv[k] = int(v)
                    else:
                        frames.append(int(p, 16))
                stacks.append((sid, kv, frames))
            elif line.startswith("MMAP_STACK "):
                parts = line.split()
                mmap_stacks[int(parts[1])] = [int(x, 16) for x in parts[2:]]
            elif line.startswith("MMAP "):
                parts = line.split()
                kv = {}
                for p in parts[1:]:
                    k, v = p.split("=", 1)
                    kv[k] = int(v, 16) if k == "addr" else int(v)
                mmap_events.append(kv)

    for h in header:
        print(h)

    print("\n=== TOP 64MiB REGIONS BY LIVE TRACKED MALLOC BYTES ===")
    for reg, b, c in sorted(regions, key=lambda x: x[1], reverse=True)[:25]:
        print(f"  region 0x{reg:012x}: {b/1048576:7.2f} MiB  ({c} live allocs)")

    # Collect addresses to symbolize from top live, top peak, top total, and mmap stacks
    top_live = sorted(stacks, key=lambda x: x[1]["live"], reverse=True)[:top_n]
    top_peak = sorted(stacks, key=lambda x: x[1]["peak"], reverse=True)[:15]
    top_tot = sorted(stacks, key=lambda x: x[1]["tot"], reverse=True)[:15]

    stack_by_id = {sid: frames for sid, _, frames in stacks}
    stack_by_id.update(mmap_stacks)

    queries = defaultdict(set)
    def collect(frames):
        for a in frames:
            p, o = addr_to_file_off(a, segs, file_base)
            queries[p].add(o)

    for _, _, fr in top_live + top_peak + top_tot:
        collect(fr)
    for ev in mmap_events[:50]:
        collect(stack_by_id.get(ev["sid"], []))

    syms = batch_symbolize(queries)

    def fmt_frames(frames):
        out = []
        for a in frames[:12]:
            p, o = addr_to_file_off(a, segs, file_base)
            out.append("    " + syms.get((p, o), f"{p}+0x{o:x}"))
        return "\n".join(out)

    print(f"\n=== TOP {len(top_live)} LIVE ALLOCATION STACKS ===")
    for sid, kv, fr in top_live:
        if kv["live"] <= 0:
            continue
        print(f"  [sid={sid}] live={kv['live']/1048576:7.2f} MiB (cnt={kv['cnt']}) peak={kv['peak']/1048576:.2f} MiB tot={kv['tot']/1048576:.2f} MiB")
        print(fmt_frames(fr))

    print(f"\n=== TOP {len(top_tot)} CHURN (TOTAL ALLOCATED) STACKS ===")
    for sid, kv, fr in top_tot:
        print(f"  [sid={sid}] tot={kv['tot']/1048576:8.2f} MiB (totcnt={kv['totcnt']}) live={kv['live']/1048576:.2f} MiB peak={kv['peak']/1048576:.2f} MiB")
        print(fmt_frames(fr))

    # Aggregate live bytes by top owning shared library (first non-allocator frame)
    lib_live = defaultdict(int)
    lib_tot = defaultdict(int)
    for sid, kv, fr in stacks:
        owner = "[untracked/no-stack]"
        for a in fr:
            p, _ = addr_to_file_off(a, segs, file_base)
            bn = Path(p).name if p and not p.startswith("[") else p
            if bn not in ("alloc_tracker.so", "libc.so.6", "libstdc++.so.6"):
                owner = bn
                break
        lib_live[owner] += max(0, kv["live"])
        lib_tot[owner] += kv["tot"]

    print("\n=== LIVE BYTES BY FIRST NON-LIBC LIBRARY FRAME ===")
    for lib, b in sorted(lib_live.items(), key=lambda x: x[1], reverse=True)[:20]:
        print(f"  {lib:40s}: live={b/1048576:7.2f} MiB  tot={lib_tot[lib]/1048576:8.2f} MiB")

    if mmap_events:
        print(f"\n=== EXTERNAL MMAP/MUNMAP/MADVISE EVENTS (>= 64 KiB): {len(mmap_events)} total ===")
        # Group anonymous mmaps by stack
        op_names = {1: "mmap", 2: "munmap", 3: "madvise"}
        by_op = defaultdict(int)
        for ev in mmap_events:
            by_op[ev["op"]] += ev["len"]
        for op, tot in sorted(by_op.items()):
            print(f"  {op_names.get(op, op)}: {tot/1048576:.2f} MiB total across events")
        for ev in mmap_events[:15]:
            print(f"  {op_names.get(ev['op'], ev['op']):7s} addr=0x{ev['addr']:012x} len={ev['len']/1048576:6.2f}MiB prot={ev['prot']} flags=0x{ev['flags']:x} fd={ev['fd']} adv={ev['adv']} tid={ev['tid']}")
            fr = stack_by_id.get(ev["sid"], [])
            if fr:
                print(fmt_frames(fr[:5]))

if __name__ == "__main__":
    main()
