"""What a Windows process's private memory is made of, from the system's own map
of it: `python scripts/memory-map.py <pid>`. Reads only, needs no debugger.

The total is what Task Manager calls the commit size (PrivateUsage). It's split
by the reservation each page belongs to: write-combined pages are buffers the
graphics card reads (uploads on their way to it), the rest is heaps, stacks and
the graphics driver's own. The largest groups of equal reservations say who
asked: egui's thumbnails are 480 pixels wide (~0.5 MB each), wgpu's upload
blocks 4 to 32 MB. Address space the driver commits without a map entry of its
own (its video memory's page tables, say) is the line "not in the map".
"""

import ctypes as C
import sys
from collections import defaultdict
from ctypes import wintypes as W

COMMIT, PRIVATE, IMAGE = 0x1000, 0x20000, 0x1000000
WRITECOPY, GUARD, WRITECOMBINE = 0x88, 0x100, 0x400
MB = 1 << 20


class Region(C.Structure):
    _fields_ = [("base", C.c_size_t), ("reservation", C.c_size_t), ("asked", W.DWORD), ("partition", W.WORD), ("size", C.c_size_t),
                ("state", W.DWORD), ("protect", W.DWORD), ("type", W.DWORD)]


class Counters(C.Structure):
    _fields_ = [("cb", W.DWORD), ("faults", W.DWORD)] + [(n, C.c_size_t) for n in "peak_ws ws a b c d pagefile peak_pagefile private".split()]


def main() -> None:
    if len(sys.argv) != 2 or not sys.argv[1].isdigit():
        sys.exit(__doc__)
    kernel = C.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.restype = W.HANDLE
    kernel.VirtualQueryEx.argtypes = [W.HANDLE, C.c_void_p, C.c_void_p, C.c_size_t]
    kernel.VirtualQueryEx.restype = C.c_size_t
    process = kernel.OpenProcess(0x0400 | 0x0010, False, int(sys.argv[1]))  # query, read
    if not process:
        raise C.WinError(C.get_last_error())
    counters = Counters(cb=C.sizeof(Counters))
    if not kernel.K32GetProcessMemoryInfo(W.HANDLE(process), C.byref(counters), counters.cb):
        raise C.WinError(C.get_last_error())

    groups: dict[tuple[int, str], int] = defaultdict(int)  # (reservation, kind) -> committed bytes
    region, at = Region(), 0
    while kernel.VirtualQueryEx(process, at, C.byref(region), C.sizeof(region)):
        if region.state == COMMIT:
            if region.type == PRIVATE:
                kind = "write-combined (uploads)" if region.protect & WRITECOMBINE else "ordinary"
                groups[region.reservation, kind] += region.size
            elif region.type == IMAGE and region.protect & 0xCC and not region.protect & WRITECOPY:
                groups[region.reservation, "programs' own data"] += region.size
        at = region.base + region.size
    kernel.CloseHandle(W.HANDLE(process))

    total = sum(groups.values())
    print(f"private {counters.private / MB:.1f} MB (working set {counters.ws / MB:.1f} MB); in the map {total / MB:.1f} MB, not in the map {(counters.private - total) / MB:.1f} MB")
    kinds: dict[str, list[int]] = defaultdict(list)
    for (_, kind), size in groups.items():
        kinds[kind].append(size)
    for kind, sizes in sorted(kinds.items(), key=lambda k: -sum(k[1])):
        print(f"\n{kind}: {sum(sizes) / MB:.1f} MB in {len(sizes)} reservations")
        same: dict[int, int] = defaultdict(int)
        for size in sizes:
            same[size] += 1
        for size, count in sorted(same.items(), key=lambda s: -s[0] * s[1])[:12]:
            print(f"  {size * count / MB:8.1f} MB  {count:5} x {size / MB:.3f} MB")


if __name__ == "__main__":
    main()
