import html
import os
import re
import subprocess
import sys
import time
from collections import OrderedDict

from dashhub.api import Plugin, action, field

if sys.platform == "win32":
    from winsdk.windows.ui.notifications import KnownNotificationBindings, NotificationKinds
    from winsdk.windows.ui.notifications.management import UserNotificationListener

    STORE = [os.path.join(os.environ.get("LOCALAPPDATA", ""), "Microsoft", "Windows", "Notifications", name)
             for name in ("wpndatabase.db", "wpndatabase.db-wal")]
else:
    from dashhub import dbus

    RULE = "type='method_call',interface='org.freedesktop.Notifications',member='Notify'"
    TAGS = re.compile(r"<[^>]+>")


APP_ID = re.compile(r"[\w.!{}\\ :-]{1,300}")
RECHECK = 60


def _stamp():
    marks = []
    for path in STORE:
        try:
            info = os.stat(path)
            marks.append((info.st_mtime_ns, info.st_size))
        except OSError:
            marks.append(None)
    return tuple(marks) if marks[0] else None


class Notifications(Plugin):
    id = "notifications"
    name = "notifications.notifications"
    icon = "bell"
    description = ("notifications.mac_extension_only" if sys.platform == "darwin"
                   else "notifications.shows_windows_and_extension_notifications_as")
    interval = 1 if sys.platform == "win32" else 2
    always = True
    settings = [
        field("banner", "notifications.show_a_banner_when_one_arrives", kind="bool", default=True, quick=True),
        field("seconds", "notifications.banner_duration_in_seconds", kind="number", default=6, quick=True),
        *([field("open_app", "notifications.tap_opens_the_app_on_the_pc", kind="bool", default=False,
                 help="notifications.tap_opens_the_app_hint")] if sys.platform == "win32" else []),
        field("mode", "notifications.apps_text", kind="select", default="all", quick=True,
              choices=[["all", "notifications.all"], ["only", "notifications.only_those_in_the_list"], ["except", "notifications.all_except_those_in_the_list"]]),
        field("apps", "notifications.app_list", kind="list", default=[], source="notifications.apps", quick=True),
    ]
    widgets = [dict(type="notifications.list", may=["notifications.dismiss"], label="notifications.notifications", icon="bell", w=6, h=4, fields=[])]

    async def start(self):
        self.seen = None
        self.stamp, self.read_at = None, 0.0
        self.history = []
        self.apps = set()
        self.monitor = None
        self.count = 0
        self.app_ids = OrderedDict()
        self.host.notify_sink = self.push

    async def stop(self):
        self.host.notify_sink = None
        if self.monitor is not None:
            self.monitor.disconnect()
            self.monitor = None

    async def configure(self):
        self.publish(self._state())

    def _allowed(self, item):
        mode, apps = self.config.get("mode", "all"), self.config.get("apps") or []
        return mode == "all" or (item["app"] in apps) == (mode == "only")

    def _state(self):
        return {"list": [n for n in self.history if self._allowed(n)][-15:], "apps": sorted(self.apps),
                "seconds": self.config.get("seconds", 6)}

    def _arrive(self, item):
        if self.config.get("open_app") and self.app_ids.get(str(item["id"])):
            self.host.tap(item, [{"do": "notifications.open_app", "id": str(item["id"])}])
        self.apps.add(item["app"])
        self.history = (self.history + [item])[-40:]
        if self._allowed(item) and self.config.get("banner", True):
            self.host.publish("notify", item)

    def push(self, item):
        self._arrive(item)
        self.publish(self._state())

    @action("dismiss", "notifications.dismiss_a_notification", hidden=True, fields=[field("id", "notifications.notification")])
    def dismiss(self, id=""):
        self.history = [n for n in self.history if str(n["id"]) != str(id)]
        self.publish(self._state())

    @action("open_app", "notifications.open_its_app_on_the_pc", hidden=True, fields=[field("id", "notifications.notification")])
    def open_app(self, id=""):
        app_id = self.app_ids.get(str(id))
        if sys.platform == "win32" and self.config.get("open_app") and app_id and APP_ID.fullmatch(app_id):
            subprocess.Popen(["explorer.exe", f"shell:AppsFolder\\{app_id}"])

    async def poll(self):
        if sys.platform == "darwin":
            # macOS has no public API for reading other apps\x27 notifications.
            # Keep DashHub\x27s own extension banners/history working without D-Bus.
            return self._state()
        if sys.platform != "win32":
            return await self._poll_dbus()
        # Reading the action center costs about 1 ms of CPU per toast, while Windows writes its store on disk when one arrives.
        stamp, now = _stamp(), time.monotonic()
        if self.seen is not None and stamp is not None and stamp == self.stamp and now - self.read_at < RECHECK:
            return self._state()
        listener = UserNotificationListener.current
        if self.seen is None:
            await listener.request_access_async()
        toasts = {n.id: n for n in await listener.get_notifications_async(NotificationKinds.TOAST)}
        if self.seen is None:
            items = [self._read(n) for n in toasts.values()]
            items.sort(key=lambda i: i["time"])
            self.apps.update(i["app"] for i in items)
            self.history = sorted(items + self.history, key=lambda item: item["time"])[-40:]
        else:
            for item in sorted((self._read(n) for i, n in toasts.items() if i not in self.seen), key=lambda i: i["time"]):
                self._arrive(item)
        self.seen = set(toasts)
        self.stamp, self.read_at = stamp, now
        while len(self.app_ids) > 200:
            self.app_ids.popitem(last=False)
        return self._state()

    def _read(self, n):
        try:
            info = n.app_info
            app = info.display_info.display_name
        except Exception:
            info, app = None, "Windows"
        binding = n.notification.visual.get_binding(KnownNotificationBindings.toast_generic)
        texts = [t.text.strip() for t in binding.get_text_elements() if t.text and t.text.strip()] if binding else []
        try:
            self.app_ids[str(n.id)] = info.app_user_model_id
        except Exception:
            pass
        return {"id": n.id, "app": app, "title": texts[0] if texts else app,
                "body": " ".join(texts[1:]), "time": n.creation_time.timestamp()}

    async def _poll_dbus(self):
        if self.monitor is None or not self.monitor.connected:
            self.monitor = await dbus.monitor([RULE], self._on_dbus)
        return self._state()

    def _on_dbus(self, member, body):
        if member != "Notify" or len(body) < 7:
            return
        app, _, _, summary, text, _, hints = body[:7]
        app = app or (hints or {}).get("desktop-entry") or "Linux"
        summary = html.unescape(TAGS.sub("", summary or "")).strip()
        text = " ".join(html.unescape(TAGS.sub("", text or "")).split())
        if not summary and not text:
            return
        self.count += 1
        self._arrive({"id": f"n{self.count}-{time.time():.3f}", "app": app, "title": summary or app, "body": text, "time": time.time()})
        self.publish(self._state())
