import sys
import threading

WM_POWERBROADCAST = 0x0218
WM_QUERYENDSESSION = 0x0011
PBT_APMSUSPEND = 0x0004
PBT_APMRESUMESUSPEND = 0x0007
PBT_APMRESUMEAUTOMATIC = 0x0012

IOKIT_FRAMEWORK = "/System/Library/Frameworks/IOKit.framework/IOKit"
COREFOUNDATION_FRAMEWORK = "/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation"

# <IOKit/IOMessage.h>: iokit_common_msg(msg) = 0xe0000000 | msg
K_IO_MESSAGE_CAN_SYSTEM_SLEEP = 0xE0000270
K_IO_MESSAGE_SYSTEM_WILL_SLEEP = 0xE0000280
K_IO_MESSAGE_SYSTEM_WILL_NOT_SLEEP = 0xE0000290
K_IO_MESSAGE_SYSTEM_HAS_POWERED_ON = 0xE0000300
K_IO_MESSAGE_SYSTEM_WILL_POWER_ON = 0xE0000320


_listener = None


def watch(on_event):
    global _listener
    started = _listener is not None
    _listener = on_event
    if sys.platform == "win32" and not started:
        threading.Thread(target=_pump, daemon=True, name="power").start()
    elif sys.platform == "darwin" and not started:
        threading.Thread(target=_darwin_pump, daemon=True, name="power").start()
    elif sys.platform.startswith("linux"):
        import asyncio

        asyncio.get_running_loop().create_task(_logind())


async def _logind():
    from . import dbus

    def signal(member, body):
        if member in ("PrepareForSleep", "PrepareForShutdown") and body:
            _emit("sleep" if body[0] else "wake")

    try:
        await dbus.on_signal("type='signal',sender='org.freedesktop.login1',interface='org.freedesktop.login1.Manager'", signal, system=True)
    except Exception as e:
        print(f"logind unavailable: {e!r}", flush=True)


def _emit(event):
    try:
        _listener(event)
    except Exception:
        pass


def _pump():
    import win32api
    import win32gui

    def proc(hwnd, msg, wparam, lparam):
        if msg == WM_POWERBROADCAST:
            if wparam == PBT_APMSUSPEND:
                _emit("sleep")
            elif wparam in (PBT_APMRESUMESUSPEND, PBT_APMRESUMEAUTOMATIC):
                _emit("wake")
            return True
        if msg == WM_QUERYENDSESSION:
            _emit("sleep")
            return True
        return win32gui.DefWindowProc(hwnd, msg, wparam, lparam)

    wc = win32gui.WNDCLASS()
    wc.lpfnWndProc = proc
    wc.lpszClassName = "DashHubPower"
    wc.hInstance = win32api.GetModuleHandle(None)
    win32gui.RegisterClass(wc)
    win32gui.CreateWindow(wc.lpszClassName, "DashHub", 0, 0, 0, 0, 0, 0, 0, wc.hInstance, None)
    win32gui.PumpMessages()


def _darwin_handle_message(message_type, message_arg, root_port, allow_power_change):
    if message_type == K_IO_MESSAGE_CAN_SYSTEM_SLEEP:
        if root_port:
            allow_power_change(root_port, message_arg)
    elif message_type == K_IO_MESSAGE_SYSTEM_WILL_SLEEP:
        try:
            _emit("sleep")
        finally:
            if root_port:
                allow_power_change(root_port, message_arg)
    elif message_type == K_IO_MESSAGE_SYSTEM_HAS_POWERED_ON:
        _emit("wake")


def _load_darwin_frameworks():
    import ctypes

    iokit = ctypes.CDLL(IOKIT_FRAMEWORK)
    cf = ctypes.CDLL(COREFOUNDATION_FRAMEWORK)

    callback_type = ctypes.CFUNCTYPE(
        None,
        ctypes.c_void_p,
        ctypes.c_uint32,
        ctypes.c_uint32,
        ctypes.c_void_p,
    )

    iokit.IORegisterForSystemPower.argtypes = [
        ctypes.c_void_p,
        ctypes.POINTER(ctypes.c_void_p),
        callback_type,
        ctypes.POINTER(ctypes.c_uint32),
    ]
    iokit.IORegisterForSystemPower.restype = ctypes.c_uint32

    iokit.IOAllowPowerChange.argtypes = [ctypes.c_uint32, ctypes.c_void_p]
    iokit.IOAllowPowerChange.restype = ctypes.c_int32

    iokit.IONotificationPortGetRunLoopSource.argtypes = [ctypes.c_void_p]
    iokit.IONotificationPortGetRunLoopSource.restype = ctypes.c_void_p

    iokit.IODeregisterForSystemPower.argtypes = [ctypes.POINTER(ctypes.c_uint32)]
    iokit.IODeregisterForSystemPower.restype = ctypes.c_int32

    iokit.IONotificationPortDestroy.argtypes = [ctypes.c_void_p]
    iokit.IONotificationPortDestroy.restype = None

    iokit.IOServiceClose.argtypes = [ctypes.c_uint32]
    iokit.IOServiceClose.restype = ctypes.c_int32

    cf.CFRunLoopGetCurrent.argtypes = []
    cf.CFRunLoopGetCurrent.restype = ctypes.c_void_p

    cf.CFRunLoopAddSource.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p]
    cf.CFRunLoopAddSource.restype = None

    cf.CFRunLoopRemoveSource.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p]
    cf.CFRunLoopRemoveSource.restype = None

    cf.CFRunLoopRun.argtypes = []
    cf.CFRunLoopRun.restype = None

    cf.CFRunLoopRunInMode.argtypes = [ctypes.c_void_p, ctypes.c_double, ctypes.c_bool]
    cf.CFRunLoopRunInMode.restype = ctypes.c_int32

    cf.CFRunLoopStop.argtypes = [ctypes.c_void_p]
    cf.CFRunLoopStop.restype = None

    default_mode = ctypes.c_void_p.in_dll(cf, "kCFRunLoopDefaultMode")
    return iokit, cf, callback_type, default_mode


def _darwin_pump(stop_event=None, ready_event=None):
    import ctypes

    try:
        iokit, cf, callback_type, default_mode = _load_darwin_frameworks()
    except Exception as e:
        print(f"power: darwin unavailable: {e!r}", flush=True)
        return

    notify_port = ctypes.c_void_p(0)
    notifier = ctypes.c_uint32(0)
    root = [0]

    @callback_type
    def callback(_refcon, _service, message_type, message_arg):
        _darwin_handle_message(message_type, message_arg, root[0], iokit.IOAllowPowerChange)

    root_port = iokit.IORegisterForSystemPower(
        None, ctypes.byref(notify_port), callback, ctypes.byref(notifier)
    )
    if not root_port:
        print("power: IORegisterForSystemPower failed", flush=True)
        return
    root[0] = root_port

    source = iokit.IONotificationPortGetRunLoopSource(notify_port)
    run_loop = cf.CFRunLoopGetCurrent()
    try:
        if source and run_loop:
            cf.CFRunLoopAddSource(run_loop, source, default_mode)
            if ready_event is not None:
                ready_event.set()
            if stop_event is None:
                cf.CFRunLoopRun()
            else:
                while not stop_event.is_set():
                    cf.CFRunLoopRunInMode(default_mode, 0.05, False)
    finally:
        if source and run_loop:
            cf.CFRunLoopRemoveSource(run_loop, source, default_mode)
        iokit.IODeregisterForSystemPower(ctypes.byref(notifier))
        if notify_port.value:
            iokit.IONotificationPortDestroy(notify_port)
        iokit.IOServiceClose(root_port)
