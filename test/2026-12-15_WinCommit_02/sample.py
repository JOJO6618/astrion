"""Read only aggregate Windows memory/section metadata for Astrion and test renderers."""
import ctypes as c
import json
import sys
import time
from collections import Counter
from ctypes import wintypes as w

nt = c.WinDLL('ntdll')
k = c.WinDLL('kernel32', use_last_error=True)
p = c.WinDLL('psapi')
size = c.c_size_t
ptr = c.c_void_p

def signature(fn, ret, *args):
    fn.argtypes, fn.restype = args, ret
    return fn

open_process = signature(k.OpenProcess, ptr, w.DWORD, w.BOOL, w.DWORD)
close = signature(k.CloseHandle, w.BOOL, ptr)
duplicate = signature(k.DuplicateHandle, w.BOOL, ptr, ptr, ptr, ptr, w.DWORD, w.BOOL, w.DWORD)
info = signature(nt.NtQueryInformationProcess, c.c_long, ptr, w.ULONG, ptr, w.ULONG, ptr)
section = signature(nt.NtQuerySection, c.c_long, ptr, w.ULONG, ptr, size, ptr)
sysinfo = signature(nt.NtQuerySystemInformation, c.c_long, w.ULONG, ptr, w.ULONG, ptr)
path_of = signature(k.QueryFullProcessImageNameW, w.BOOL, ptr, w.DWORD, ptr, ptr)
get_memory = signature(p.GetProcessMemoryInfo, w.BOOL, ptr, ptr, w.DWORD)
create_marker = signature(k.CreateFileMappingW, ptr, ptr, ptr, w.DWORD, w.DWORD, w.DWORD, ptr)

class Entry(c.Structure):
    _fields_ = [('handle', ptr), ('count', size), ('refs', size), ('access', w.ULONG), ('kind', w.ULONG), ('attrs', w.ULONG), ('reserved', w.ULONG)]

class Section(c.Structure):
    _fields_ = [('address', ptr), ('attrs', w.ULONG), ('length', c.c_longlong)]

class Memory(c.Structure):
    _fields_ = [('cb', w.DWORD), ('faults', w.DWORD)] + [(x, size) for x in 'peak ram pq q pn n page peak_page private'.split()]


def table(proc):
    length = w.ULONG()
    buf = c.create_string_buffer(1024 * 1024)
    status = info(proc, 51, buf, len(buf), c.byref(length))
    if status or length.value < 16:
        raise RuntimeError(hex(status & 0xffffffff))
    count = size.from_buffer(buf).value
    assert 16 + count * c.sizeof(Entry) <= len(buf)
    return (Entry * count).from_buffer(buf, 16)


def section_index():
    marker = create_marker(-1, None, 4, 0, 4096, None)
    try:
        return next(e.kind for e in table(-1) if e.handle == marker)
    finally:
        close(marker)


def process(pid, kind):
    proc = open_process(0x400 | 0x40, False, pid)
    if not proc:
        return {'pid': pid, 'open_error': c.get_last_error()}
    try:
        name = c.create_unicode_buffer(2048)
        if not path_of(proc, 0, name, c.byref(w.DWORD(len(name)))) or name.value.split('\\')[-1].lower() not in ('astrion-desktop.exe', 'electron.exe', 'astrion-headless.exe'):
            return {'pid': pid, 'skipped': True}
        items = table(proc)
        mem = Memory()
        mem.cb = c.sizeof(mem)
        assert get_memory(proc, c.byref(mem), mem.cb)
        sizes = Counter()
        failed = total = 0
        for e in items:
            if e.kind != kind:
                continue
            total += 1
            h = ptr()
            if not e.access & 1 or not duplicate(proc, e.handle, -1, c.byref(h), 1, False, 0):
                failed += 1
                continue
            try:
                s = Section()
                if section(h, 0, c.byref(s), c.sizeof(s), None):
                    failed += 1
                elif s.attrs & 0x8000000 and not (s.attrs & 0x5800000):
                    sizes[s.length] += 1
            finally:
                close(h)
        return dict(pid=pid, handles=len(items), privateMiB=round(mem.private / 2**20, 1), ramMiB=round(mem.ram / 2**20, 1), sections=total, skipped=failed, count2MiB=sizes[2**21], common=sizes.most_common(3))
    finally:
        close(proc)


def snapshot(pids):
    buf = c.create_string_buffer(4096)
    length = w.ULONG()
    assert sysinfo(2, buf, len(buf), c.byref(length)) == 0 and length.value >= 344
    def gib(offset, dtype=w.ULONG):
        return round(dtype.from_buffer(buf, offset).value / 262144, 4)
    kind = section_index()
    return dict(at=time.strftime('%H:%M:%S'), commit=gib(48), limit=gib(52), shared=gib(336, c.c_ulonglong), available=gib(44), processes=[process(pid, kind) for pid in pids])

if __name__ == '__main__':
    print(json.dumps(snapshot([int(x) for x in sys.argv[1:]])), flush=True)
