import asyncio
import hmac
import ipaddress
import json
import os
import re
import sys
import time
from urllib.parse import urlencode

from aiohttp import web

from .. import deck, i18n
from ..host import Host
from ..paths import raw_settings
from ..apps import installed_apps

LOCAL = {"127.0.0.1", "::1"}
PC_ONLY = {"/edit", "/setup", "/app"}
READ_ONLY = {"GET", "HEAD"}
ROLES = ("none", "view", "control")
RESTART = "restart"
VIRTUAL = re.compile(r"vEthernet|WSL|Hyper-V|VirtualBox|VMware|Loopback|docker|veth|virbr", re.I)
ICON_TYPES = {".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg"}
EXT_TYPES = {".js", ".css", ".svg", ".png", ".webp"}
NO_CACHE = {"Cache-Control": "no-cache"}
CLOCK_SYNC_INTERVAL = 20


def _private(ip):
    try:
        address = ipaddress.ip_address(ip)
    except ValueError:
        return False
    return isinstance(address, ipaddress.IPv4Address) and address.is_private and not address.is_loopback


def access(settings, ip):
    if ip in LOCAL:
        return "admin"
    if ip and any(cast["ip"] == ip for cast in settings["casts"]):
        return "control"
    for client in settings["clients"]:
        if isinstance(client, dict) and client.get("ip") == ip:
            return client["can"] if client.get("can") in ROLES else "none"
    if settings["others"] != "none" and _private(ip):
        return settings["others"]
    return "none"


def lens(settings, ip):
    """How a client is shown the PC: the role its data is filtered for, and whether it gets the agents' commands.
    A device the owner never added gets view-style data and no commands, even when `others` lets it in."""
    role = access(settings, ip)
    if ip in LOCAL:
        return role, True
    screen = next((s for s in (*settings["casts"], *settings["clients"]) if isinstance(s, dict) and s.get("ip") == ip), None)
    if screen is None:
        return ("view" if role != "none" else role), False
    return role, screen.get("commands") is not False


def _refused(app, ip):
    if not _private(ip):
        return
    refused = app["refused"]
    refused.pop(ip, None)
    refused[ip] = time.time()
    while len(refused) > 16:
        refused.pop(next(iter(refused)))


def guard(settings):
    hosts = {f"{h}:{settings['port']}" for h in ("127.0.0.1", "localhost", settings["pc_ip"])}

    @web.middleware
    async def middleware(req, handler):
        role = access(settings, req.remote)
        client_token = os.environ.get("VITRUVIAN_HUB_CLIENT_TOKEN", "")
        client_hdr = req.headers.get("X-Vitruvian-Hub-Client", "")
        if client_token and client_hdr:
            if not hmac.compare_digest(client_hdr, client_token):
                raise web.HTTPForbidden()
            role = "control"
            req["phone_client"] = True
        # Speakers on the network fetch the built-in sounds without being allowed as screens.
        if role == "none" and not (req.method == "GET" and req.path.startswith("/sounds/") and _private(req.remote)):
            _refused(req.app, req.remote)
            if req.method == "GET" and req.path == "/":
                raise web.HTTPForbidden(text=i18n.t("core.this_device_ip_doesnt_have_access", ip=req.remote))
            raise web.HTTPForbidden()
        if req.host not in hosts:
            raise web.HTTPForbidden()
        origin = req.headers.get("Origin")
        if origin and origin.removeprefix("http://") not in hosts:
            raise web.HTTPForbidden()
        if req.method != "GET" and not origin and req.headers.get("Sec-Fetch-Site", "same-origin") not in ("same-origin", "none"):
            raise web.HTTPForbidden()
        if role != "admin" and (req.path in PC_ONLY or req.path.startswith("/api/admin/")):
            raise web.HTTPForbidden()
        admin_token = os.environ.get("VITRUVIAN_HUB_ADMIN_TOKEN", "")
        if admin_token and (req.path in PC_ONLY or req.path.startswith("/api/admin/")):
            auth = req.headers.get("Authorization", "")
            bearer = auth[7:] if auth.startswith("Bearer ") else ""
            cookie = req.cookies.get("vhub_admin", "")
            query_token = req.query.get("token", "") if req.method == "GET" and req.path in PC_ONLY else ""
            if hmac.compare_digest(bearer, admin_token) or hmac.compare_digest(cookie, admin_token):
                pass
            elif query_token and hmac.compare_digest(query_token, admin_token):
                kept = [(k, v) for k, v in req.query.items() if k != "token"]
                target = req.path + (f"?{urlencode(kept)}" if kept else "")
                resp = web.HTTPFound(target)
                resp.set_cookie("vhub_admin", admin_token, httponly=True, samesite="Strict", path="/")
                return resp
            else:
                raise web.HTTPForbidden()
        if role == "view" and req.method not in READ_ONLY:
            raise web.HTTPForbidden()
        req["role"] = role
        req["see"], req["commands"] = ("control", True) if req.get("phone_client") else lens(settings, req.remote)
        return await handler(req)

    return middleware


def _host(req) -> Host:
    return req.app["host"]


def _widget(req):
    widget = deck.find(_host(req).deck, req.match_info["wid"])
    if not widget:
        raise web.HTTPNotFound()
    return widget


def _sse(event, data):
    return f"event: {event}\ndata: {json.dumps(data, ensure_ascii=False)}\n\n".encode()


async def _installed(app):
    if "apps" not in app:
        try:
            app["apps"] = await asyncio.to_thread(installed_apps)
        except (OSError, RuntimeError) as e:
            print(f"Installed apps unavailable: {e}", flush=True)
            return []
    return app["apps"]


def _managed_event(event, **details):
    print("DASHHUB " + json.dumps({"event": event, **details}), file=sys.__stdout__, flush=True)


def _announce(app, event):
    if not app["managed"]:
        return
    running = app["settings"]
    line = {"event": event, "port": running["port"], "url": f"http://127.0.0.1:{running['port']}/app",
            "hub_url": running["hub_url"], "lang": i18n.current(), "autostart": raw_settings()["autostart"]}
    _managed_event(**line)
