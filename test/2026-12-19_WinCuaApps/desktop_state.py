"""Windows 11 x64 WTS session state. Never change or unlock a session."""
import ctypes as c
from ctypes import wintypes as w


def state():
    wts=c.windll.wtsapi32
    ptr=c.c_void_p()
    size=w.DWORD()
    if not wts.WTSQuerySessionInformationW(0,-1,25,c.byref(ptr),c.byref(size)):
        return 'unknown'
    try:
        if size.value<20 or c.sizeof(c.c_void_p)!=8:
            return 'unknown'
        header=(c.c_uint32*5).from_address(ptr.value)
        if header[0]!=1 or header[3]!=0:
            return 'unknown'
        return {0:'locked',1:'unlocked'}.get(header[4],'unknown')
    finally:
        wts.WTSFreeMemory(ptr)


if __name__=='__main__':
    print(state())
