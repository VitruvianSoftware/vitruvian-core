"""Resolve logical shortcut keys with the public Text Input Source/Unicode layout API.

No keyboard monitoring, input-source switching, or private frameworks.
"""
import ctypes as C
from functools import lru_cache


@lru_cache(maxsize=1)
def _apis():
    carbon = C.CDLL("/System/Library/Frameworks/Carbon.framework/Carbon")
    cf = C.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
    carbon.TISCopyCurrentKeyboardLayoutInputSource.restype = C.c_void_p
    carbon.TISGetInputSourceProperty.argtypes = [C.c_void_p, C.c_void_p]
    carbon.TISGetInputSourceProperty.restype = C.c_void_p
    carbon.LMGetKbdType.restype = C.c_uint8
    carbon.UCKeyTranslate.argtypes = [C.c_void_p, C.c_uint16, C.c_uint16, C.c_uint32, C.c_uint32,
                                      C.c_uint32, C.POINTER(C.c_uint32), C.c_uint32,
                                      C.POINTER(C.c_uint32), C.POINTER(C.c_uint16)]
    carbon.UCKeyTranslate.restype = C.c_int32
    cf.CFDataGetBytePtr.argtypes = [C.c_void_p]
    cf.CFDataGetBytePtr.restype = C.c_void_p
    cf.CFRelease.argtypes = [C.c_void_p]
    cf.CFRelease.restype = None
    return carbon, cf


def mapping():
    """Return characters mapped by the current layout, with required Shift/Option.

    Prefer unmodified characters; digits on AZERTY may require Shift.
    """
    carbon, cf = _apis()
    source = carbon.TISCopyCurrentKeyboardLayoutInputSource()
    if not source:
        return {}
    try:
        prop = C.c_void_p.in_dll(carbon, "kTISPropertyUnicodeKeyLayoutData")
        data = carbon.TISGetInputSourceProperty(source, prop)
        if not data:
            return {}
        layout = cf.CFDataGetBytePtr(data)
        if not layout:
            return {}
        found = {}
        # Carbon modifier state is the high byte of the classic modifier mask.
        for modifiers, names in ((0, ()), (2, ("shift",)), (8, ("option",)), (10, ("shift", "option"))):
            for code in range(128):
                dead, length = C.c_uint32(), C.c_uint32()
                chars = (C.c_uint16 * 8)()
                status = carbon.UCKeyTranslate(layout, code, 0, modifiers, carbon.LMGetKbdType(),
                                               1, C.byref(dead), len(chars), C.byref(length), chars)
                if status or length.value != 1 or dead.value:
                    continue
                char = chr(chars[0]).lower()
                if len(char) == 1 and char.isprintable():
                    found.setdefault(char, (code, names))
        return found
    finally:
        cf.CFRelease(source)
