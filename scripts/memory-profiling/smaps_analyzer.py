#!/usr/bin/env python3
"""Analyze Linux /proc/<pid>/smaps and glibc malloc_info XML dumps."""
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

MAP_RE = re.compile(
    r"^([0-9a-f]+)-([0-9a-f]+)\s+([rwxps-]+)\s+([0-9a-f]+)\s+(\S+)\s+(\d+)\s*(.*)$"
)

def parse_smaps(path: Path):
    maps = []
    cur = None
    with open(path) as f:
        for line in f:
            m = MAP_RE.match(line)
            if m:
                if cur:
                    maps.append(cur)
                start = int(m.group(1), 16)
                end = int(m.group(2), 16)
                cur = {
                    "start": start,
                    "end": end,
                    "size_kb": (end - start) // 1024,
                    "perms": m.group(3),
                    "inode": int(m.group(6)),
                    "name": m.group(7).strip(),
                    "rss": 0,
                    "pss": 0,
                    "anon": 0,
                    "pdirty": 0,
                }
            elif cur is not None:
                if line.startswith("Rss:"):
                    cur["rss"] = int(line.split()[1])
                elif line.startswith("Pss:"):
                    cur["pss"] = int(line.split()[1])
                elif line.startswith("Anonymous:"):
                    cur["anon"] = int(line.split()[1])
                elif line.startswith("Private_Dirty:"):
                    cur["pdirty"] = int(line.split()[1])
        if cur:
            maps.append(cur)

    # Identify glibc 64 MiB-aligned secondary heaps:
    # rw-p unnamed mapping starting on 64 MiB boundary (0x4000000), often followed immediately by ---p tail to next 64 MiB boundary
    total_rss = sum(x["rss"] for x in maps)
    total_pss = sum(x["pss"] for x in maps)
    total_anon = sum(x["anon"] for x in maps)
    main_heap_rss = sum(x["rss"] for x in maps if x["name"] == "[heap]")
    unnamed_anon_maps = [x for x in maps if x["name"] == "" and x["rss"] > 0]
    unnamed_anon_rss = sum(x["rss"] for x in unnamed_anon_maps)

    sec_heaps = []
    other_anon = []
    for i, x in enumerate(maps):
        if x["name"] == "" and x["perms"] == "rw-p" and x["rss"] > 0:
            aligned_64m = (x["start"] % (64 * 1024 * 1024)) == 0
            has_guard_tail = (
                i + 1 < len(maps)
                and maps[i + 1]["start"] == x["end"]
                and maps[i + 1]["perms"] == "---p"
                and (maps[i + 1]["end"] - x["start"]) % (64 * 1024 * 1024) == 0
            )
            if aligned_64m and (has_guard_tail or x["size_kb"] == 65536):
                sec_heaps.append(x)
            else:
                other_anon.append(x)

    file_rss = sum(x["rss"] for x in maps if x["name"] and not x["name"].startswith("["))
    memfd_rss = sum(x["rss"] for x in maps if "memfd" in x["name"] or "dmabuf" in x["name"] or "/dev/" in x["name"])

    print(f"=== SMAPS: {path.name} ===")
    print(f"  Total RSS:           {total_rss/1024:8.2f} MiB  (PSS: {total_pss/1024:.2f} MiB)")
    print(f"  Total Anonymous:     {total_anon/1024:8.2f} MiB")
    print(f"  Main [heap] RSS:     {main_heap_rss/1024:8.2f} MiB")
    print(f"  Unnamed anon RSS:    {unnamed_anon_rss/1024:8.2f} MiB ({len(unnamed_anon_maps)} mappings)")
    print(f"    -> 64MiB sec heaps:{sum(x['rss'] for x in sec_heaps)/1024:8.2f} MiB ({len(sec_heaps)} mappings)")
    print(f"    -> Other unnamed:  {sum(x['rss'] for x in other_anon)/1024:8.2f} MiB ({len(other_anon)} mappings)")
    print(f"  Probable malloc tot: {(main_heap_rss + sum(x['rss'] for x in sec_heaps))/1024:8.2f} MiB")
    print(f"  File/lib RSS:        {file_rss/1024:8.2f} MiB  (memfd/dev: {memfd_rss/1024:.2f} MiB)")

    if sec_heaps:
        top_h = sorted(sec_heaps, key=lambda x: x["rss"], reverse=True)[:10]
        print("  Top secondary heaps:")
        for h in top_h:
            print(f"    {h['start']:012x}-{h['end']:012x} size={h['size_kb']/1024:6.2f}MiB rss={h['rss']/1024:6.2f}MiB")

    if other_anon:
        top_o = sorted(other_anon, key=lambda x: x["rss"], reverse=True)[:8]
        print("  Top other unnamed anon:")
        for o in top_o:
            print(f"    {o['start']:012x}-{o['end']:012x} size={o['size_kb']/1024:6.2f}MiB rss={o['rss']/1024:6.2f}MiB")

def parse_malloc_info(path: Path):
    tree = ET.parse(path)
    root = tree.getroot()
    heaps = root.findall("heap")
    tot_sys = 0
    tot_aspace = 0
    tot_fast = 0
    tot_rest = 0
    tot_mmap_cur = 0
    tot_mmap_cnt = 0
    arena_rows = []
    for h in heaps:
        hid = int(h.attrib.get("nr", -1))
        fast = 0
        rest = 0
        sys_b = 0
        aspace_b = 0
        for t in h.findall("total"):
            typ = t.attrib.get("type")
            sz = int(t.attrib.get("size", 0))
            if typ == "fast":
                fast += sz
            elif typ == "rest":
                rest += sz
            elif typ == "mmap":
                pass
        for s in h.findall("system"):
            if s.attrib.get("type") == "current":
                sys_b = int(s.attrib.get("size", 0))
        for a in h.findall("aspace"):
            if a.attrib.get("type") == "current":
                aspace_b = int(a.attrib.get("size", 0))
        free_b = fast + rest
        inuse_b = max(0, sys_b - free_b)
        tot_sys += sys_b
        tot_aspace += aspace_b
        tot_fast += fast
        tot_rest += rest
        arena_rows.append((hid, sys_b, free_b, inuse_b, fast, rest))

    for t in root.findall("total"):
        if t.attrib.get("type") == "mmap":
            tot_mmap_cur = int(t.attrib.get("size", 0))
            tot_mmap_cnt = int(t.attrib.get("count", 0))

    tot_free = tot_fast + tot_rest
    tot_inuse = max(0, tot_sys - tot_free)
    print(f"=== MALLOC_INFO: {path.name} ===")
    print(f"  Arenas:              {len(heaps)}")
    print(f"  Arenas system:       {tot_sys/1048576:8.2f} MiB  (aspace: {tot_aspace/1048576:.2f} MiB)")
    print(f"  Arenas FREE (bins):  {tot_free/1048576:8.2f} MiB  (fast={tot_fast/1048576:.2f}, rest={tot_rest/1048576:.2f})")
    print(f"  Arenas IN-USE*:      {tot_inuse/1048576:8.2f} MiB  (*includes live allocs + tcache + chunk hdrs)")
    print(f"  Direct mmap chunks:  {tot_mmap_cur/1048576:8.2f} MiB  (count={tot_mmap_cnt})")
    print(f"  Total sys + mmap:    {(tot_sys + tot_mmap_cur)/1048576:8.2f} MiB")
    top_a = sorted(arena_rows, key=lambda r: r[1], reverse=True)[:10]
    print("  Top arenas by system bytes:")
    for hid, sys_b, free_b, inuse_b, fast, rest in top_a:
        print(f"    arena {hid:3d}: sys={sys_b/1048576:6.2f}MiB  inuse*={inuse_b/1048576:6.2f}MiB  free={free_b/1048576:6.2f}MiB (fast={fast/1048576:.2f}, rest={rest/1048576:.2f})")

if __name__ == "__main__":
    for arg in sys.argv[1:]:
        p = Path(arg)
        if p.name.endswith(".xml"):
            parse_malloc_info(p)
        else:
            parse_smaps(p)
