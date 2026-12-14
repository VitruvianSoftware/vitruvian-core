import asyncio
import html
import json
import sys
import time

SPOTS = ["top-right", "top-left", "center", "bottom-right", "bottom-left"]
POWERSHELL = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe"

PAGE = """<!doctype html><meta charset="utf-8"><title>DashHub</title><style>
html{overflow:hidden;background:#141011}
body{margin:0;color:#d8d0cd;font:13px/1.4 "Segoe UI Variable Text","Segoe UI",system-ui,sans-serif}
body{display:flex;flex-direction:column;gap:3px;padding:14px 18px 16px;overflow-wrap:anywhere;animation:in 280ms cubic-bezier(.16,1,.3,1)}
header{display:flex;align-items:center;gap:7px;margin-bottom:5px;color:#a0978f;font-size:12px;font-weight:600}
b{font-size:15px;font-weight:600;white-space:pre-line}
p{margin:0;color:#a0978f;white-space:pre-line}
p:empty{display:none}
@keyframes in{from{opacity:0;transform:translateY(6px)}}
@media (prefers-reduced-motion:reduce){body{animation:none}}
</style><header><svg width="18" height="18" viewBox="0 0 320 320" aria-hidden="true"><rect x="8" y="8" width="304" height="304" rx="65" fill="#33363d"/>
<rect x="52" y="55" width="102" height="102" rx="26" fill="#d52b3e"/><rect x="166" y="55" width="102" height="102" rx="26" fill="#90939f"/>
<rect x="166" y="169" width="102" height="102" rx="26" fill="#f64f4d"/><rect x="52" y="169" width="102" height="102" rx="26" fill="#90939f"/></svg>DashHub</header>
<b>TITLE</b><p>BODY</p>
<script>addEventListener("load",()=>{document.title="h"+Math.ceil(document.body.getBoundingClientRect().height)})</script>"""


MESSAGES = {}


def page(key):
    title, body = MESSAGES.get(key, ("DashHub", ""))
    return PAGE.replace("TITLE", html.escape(title)).replace("BODY", html.escape(body))


def show(port, title, body, position, seconds):
    try:
        seconds = min(max(float(seconds), 1), 60)
    except (TypeError, ValueError):
        seconds = 5
    key = str(time.time_ns())
    # The text waits here for the window to ask for it: a long message does not fit in an address.
    MESSAGES[key] = (title or body, body if title else "")
    for old in list(MESSAGES)[:-8]:
        del MESSAGES[old]
    url = f"http://127.0.0.1:{port}/overlay?id={key}"
    event = {"event": "overlay", "url": url, "position": position if position in SPOTS else SPOTS[0], "seconds": seconds}
    print("DASHHUB " + json.dumps(event), file=sys.__stdout__, flush=True)


def _toast(title, body):
    from winsdk.windows.data.xml.dom import XmlDocument
    from winsdk.windows.ui.notifications import ToastNotification, ToastNotificationManager

    doc = XmlDocument()
    doc.load_xml(f"<toast><visual><binding template=\"ToastGeneric\"><text>{html.escape(title)}</text><text>{html.escape(body)}</text></binding></visual></toast>")
    # Windows only shows toasts from an app it knows: the installed DashHub, or PowerShell when run from the sources.
    app = "com.dashhub.desktop" if getattr(sys, "frozen", False) else POWERSHELL
    ToastNotificationManager.create_toast_notifier(app).show(ToastNotification(doc))


async def notify(title, body):
    if sys.platform == "win32":
        return await asyncio.to_thread(_toast, title, body)
    if sys.platform == "darwin":
        script = f"display notification {json.dumps(body, ensure_ascii=False)} with title {json.dumps(title, ensure_ascii=False)}"
        process = await asyncio.create_subprocess_exec("osascript", "-e", script)
        await process.wait()
        return
    from . import dbus

    await dbus.call("org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "Notify",
                    "susssasa{sv}i", ["DashHub", 0, "", title, body, [], {}, -1])
