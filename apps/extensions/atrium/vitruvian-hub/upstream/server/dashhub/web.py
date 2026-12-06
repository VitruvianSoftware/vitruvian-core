import asyncio
import copy
import hashlib
import hmac
import ipaddress
import json
import os
import re
import sys
import threading
import time
from urllib.parse import quote, urlencode

import aiohttp
import psutil
from aiohttp import web
from yarl import URL

from . import deck, focus, i18n, linuxdeps, market, power, profiles, starters
from .api import Plugin
from .automations import Automations
from .builtin.sound import SOUNDS, wav
from .cast import CastKeeper, cast_url, discover, reachable, shown
from .host import Host
from .updates import ACTIONS, Updates
from .paths import (
    ICONS,
    KEYBOARDS,
    LOG,
    PLUGINS,
    USER_PLUGINS,
    WEB,
    free_port,
    load_settings,
    local_ip,
    port_free,
    raw_settings,
    save_settings,
)

if sys.platform == "win32":
    from .builtin.windows import (
        app_icon,
        browse_program,
        installed_apps,
        process_list,
        running_apps,
    )

    def process_for(path):
        return os.path.basename(path) if path and path.lower().endswith(".exe") else ""
elif sys.platform.startswith("linux"):
    from .builtin.linux import (
        app_icon,
        browse_program,
        installed_apps,
        process_list,
        process_of,
        running_apps,
    )

    def process_for(path):
        return process_of(path) if path else ""
else:

    def process_for(_):
        return ""

    def app_icon(*_):
        return None

    def browse_program():
        return ""

    def installed_apps():
        return []

    def running_apps():
        return []

    def process_list():
        # No app picker here yet, but profiles can follow an app: list what runs, by name.
        import psutil

        names = sorted(
            {p.info["name"] for p in psutil.process_iter(["name"]) if p.info["name"]},
            key=str.lower,
        )
        return [{"name": n, "count": 1, "exe": ""} for n in names]


LOCAL = {"127.0.0.1", "::1"}
PC_ONLY = {"/edit", "/setup", "/app"}
READ_ONLY = {"GET", "HEAD"}
ROLES = ("none", "view", "control")
RESTART = "restart"
VIRTUAL = re.compile(
    r"vEthernet|WSL|Hyper-V|VirtualBox|VMware|Loopback|docker|veth|virbr", re.I
)
ICON_TYPES = {".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg"}
EXT_TYPES = {".js", ".css", ".svg", ".png", ".webp"}
NO_CACHE = {"Cache-Control": "no-cache"}
CLOCK_SYNC_INTERVAL = 20

routes = web.RouteTableDef()


def _private(ip):
    try:
        address = ipaddress.ip_address(ip)
    except ValueError:
        return False
    return (
        isinstance(address, ipaddress.IPv4Address)
        and address.is_private
        and not address.is_loopback
    )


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


def _refused(app, ip):
    if not _private(ip):
        return
    refused = app["refused"]
    refused.pop(ip, None)
    refused[ip] = time.time()
    while len(refused) > 16:
        refused.pop(next(iter(refused)))


def guard(settings):
    hosts = {
        f"{h}:{settings['port']}" for h in ("127.0.0.1", "localhost", settings["pc_ip"])
    }

    @web.middleware
    async def middleware(req, handler):
        role = access(settings, req.remote)
        # Speakers on the network fetch the built-in sounds without being allowed as screens.
        if role == "none" and not (
            req.method == "GET"
            and req.path.startswith("/sounds/")
            and _private(req.remote)
        ):
            _refused(req.app, req.remote)
            if req.method == "GET" and req.path == "/":
                raise web.HTTPForbidden(
                    text=i18n.t("core.this_device_ip_doesnt_have_access", ip=req.remote)
                )
            raise web.HTTPForbidden()
        if req.host not in hosts:
            raise web.HTTPForbidden()
        origin = req.headers.get("Origin")
        if origin and origin.removeprefix("http://") not in hosts:
            raise web.HTTPForbidden()
        if (
            req.method != "GET"
            and not origin
            and req.headers.get("Sec-Fetch-Site", "same-origin")
            not in ("same-origin", "none")
        ):
            raise web.HTTPForbidden()
        if role != "admin" and (
            req.path in PC_ONLY or req.path.startswith("/api/admin/")
        ):
            raise web.HTTPForbidden()
        admin_token = os.environ.get("VITRUVIAN_HUB_ADMIN_TOKEN", "")
        if admin_token and (req.path in PC_ONLY or req.path.startswith("/api/admin/")):
            auth = req.headers.get("Authorization", "")
            bearer = auth[7:] if auth.startswith("Bearer ") else ""
            cookie = req.cookies.get("vhub_admin", "")
            query_token = (
                req.query.get("token", "")
                if req.method == "GET" and req.path in PC_ONLY
                else ""
            )
            if hmac.compare_digest(bearer, admin_token) or hmac.compare_digest(
                cookie, admin_token
            ):
                pass
            elif query_token and hmac.compare_digest(query_token, admin_token):
                kept = [(k, v) for k, v in req.query.items() if k != "token"]
                target = req.path + (f"?{urlencode(kept)}" if kept else "")
                resp = web.HTTPFound(target)
                resp.set_cookie(
                    "vhub_admin",
                    admin_token,
                    httponly=True,
                    samesite="Strict",
                    path="/",
                )
                return resp
            else:
                raise web.HTTPForbidden()
        if role == "view" and req.method not in READ_ONLY:
            raise web.HTTPForbidden()
        req["role"] = role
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


@routes.get("/")
async def hub_page(_):
    return web.FileResponse(WEB / "index.html", headers=NO_CACHE)


@routes.get("/api/events")
async def events(req):
    host, settings, viewers = _host(req), req.app["settings"], req.app["viewers"]
    resp = web.StreamResponse(headers={"Content-Type": "text/event-stream", **NO_CACHE})
    await resp.prepare(req)
    queue = asyncio.Queue()
    queue.ip = req.remote
    host.clients.add(queue)
    viewers[req.remote] = viewers.get(req.remote, 0) + 1
    req.app["shown"][req.remote] = shown(req.query)
    host.kick()
    try:
        await resp.write(_sse("time", time.time()))
        loop = asyncio.get_running_loop()
        next_sync = loop.time() + CLOCK_SYNC_INTERVAL
        index = WEB / "index.html"
        await resp.write(_sse("build", index.stat().st_mtime if index.exists() else 0))
        await resp.write(
            _sse("deck", host.deck)
            + _sse("state", host.visible(host.state, req["role"]))
        )
        while True:
            delay = next_sync - loop.time()
            if delay > 0:
                try:
                    event, data = await asyncio.wait_for(queue.get(), delay)
                except asyncio.TimeoutError:
                    continue
            else:
                event, data = "time", time.time()
                next_sync = loop.time() + CLOCK_SYNC_INTERVAL
            role = access(settings, req.remote)
            if event is None or role == "none":
                break
            await resp.write(
                _sse(event, host.visible(data, role) if event == "state" else data)
            )
    except (ConnectionResetError, asyncio.CancelledError):
        pass
    finally:
        host.clients.discard(queue)
        viewers[req.remote] -= 1
        if not viewers[req.remote]:
            del viewers[req.remote]
            req.app["shown"].pop(req.remote, None)
    return resp


@routes.get("/api/ping")
async def ping(_):
    return web.Response(text="ok", headers=NO_CACHE)


@routes.get("/api/manifest")
async def manifest(req):
    role = access(req.app["settings"], req.remote)
    return web.json_response(
        {**_host(req).manifest(admin=role == "admin"), "access": role}
    )


@routes.post("/api/press/{wid}")
async def press(req):
    host, widget = _host(req), _widget(req)
    gesture = req.query.get("gesture") or ("hold" if req.query.get("hold") else "tap")
    if gesture == "tap" and widget.get("cycle"):
        host.advance(widget)
    chosen = widget.get(
        {"hold": "holdActions", "double": "doubleActions"}.get(gesture, "actions")
    )
    return web.json_response(await host.run(chosen or widget.get("actions")))


@routes.post("/api/control/{wid}")
async def control(req):
    host, widget = _host(req), _widget(req)
    if widget.get("control") not in host.controls:
        raise web.HTTPNotFound()
    if widget.get("review"):
        raise web.HTTPForbidden()
    await host.set_control(widget, (await req.json())["value"])
    return web.json_response({"ok": True})


@routes.post("/api/tap/{wid}")
async def tap(req):
    host, widget = _host(req), _widget(req)
    entry = host.controls.get(widget.get("control"))
    if not entry or not entry[0].get("tap"):
        raise web.HTTPNotFound()
    if widget.get("review"):
        raise web.HTTPForbidden()
    return web.json_response(await host.run([{**widget, "do": entry[0]["tap"]}]))


@routes.post("/api/do/{wid}")
async def widget_do(req):
    host, widget = _host(req), _widget(req)
    body = await req.json()
    if not host.widget_may(widget, body.get("do", "")):
        raise web.HTTPForbidden()
    return web.json_response(await host.run([body]))


@routes.post("/api/tap/{nid}")
async def notification_tap(req):
    host = _host(req)
    actions = host.taps.get(req.match_info["nid"])
    if not actions:
        raise web.HTTPNotFound()
    return web.json_response(await host.run(actions))


@routes.get("/ext/{pid}/{file}")
async def extension_file(req):
    host = _host(req)
    pid, name = req.match_info["pid"], os.path.basename(req.match_info["file"])
    plugin = host.plugins.get(pid)
    folder = (
        PLUGINS / "_shared"
        if pid == "_shared"
        else plugin.folder
        if plugin and host.enabled(plugin)
        else None
    )
    if not folder or os.path.splitext(name)[1] not in EXT_TYPES:
        raise web.HTTPNotFound()
    path = folder / name
    if not path.is_file():
        raise web.HTTPNotFound()
    return web.FileResponse(path, headers=NO_CACHE)


@routes.route("*", "/p/{pid}/{name}")
async def extension_route(req):
    host = _host(req)
    plugin = host.plugins.get(req.match_info["pid"])
    if plugin and host.enabled(plugin):
        for method, name, handler in plugin.routes():
            if method == req.method and name == req.match_info["name"]:
                return await handler(req)
    raise web.HTTPNotFound()


@routes.get("/app")
async def app_entry(_):
    raise web.HTTPFound("/edit" if raw_settings()["onboarded"] else "/setup")


@routes.get("/edit")
async def edit_page(_):
    return web.FileResponse(WEB / "edit.html", headers=NO_CACHE)


@routes.get("/setup")
async def setup_page(_):
    return web.FileResponse(WEB / "setup.html", headers=NO_CACHE)


def _ipv4(value):
    try:
        return isinstance(ipaddress.ip_address(value), ipaddress.IPv4Address)
    except ValueError:
        return False


def _clients(value, errors):
    out = {}
    for client in value if isinstance(value, list) else [None]:
        ip = str(client.get("ip", "")).strip() if isinstance(client, dict) else ""
        can = client.get("can") if isinstance(client, dict) else None
        if (
            not _ipv4(ip)
            or ip.startswith("127.")
            or ip == "0.0.0.0"
            or can not in ROLES[1:]
        ):
            errors.append(i18n.t("core.invalid_device_address_ip", ip=ip or "?"))
            continue
        out[ip] = can
    if len(out) > 64:
        errors.append(i18n.t("core.too_many_devices"))
    return [{"ip": ip, "can": can} for ip, can in out.items()]


SHOW = re.compile(r"profile:[\w-]{1,64}|pages:[\w-]{1,64}(,[\w-]{1,64}){0,99}")


def _casts(value, errors):
    out = {}
    for cast in value if isinstance(value, list) else [None]:
        ip = str(cast.get("ip", "")).strip() if isinstance(cast, dict) else ""
        if not _ipv4(ip) or ip.startswith("127.") or ip == "0.0.0.0":
            errors.append(i18n.t("core.invalid_cast_device_address"))
            continue
        show = cast.get("show")
        out[ip] = {
            "ip": ip,
            "name": str(cast.get("name") or "")[:80],
            "show": show if isinstance(show, str) and SHOW.fullmatch(show) else "",
            "patient": cast.get("patient") is True,
        }
    if len(out) > 16:
        errors.append(i18n.t("core.too_many_devices"))
    return list(out.values())


def _keepers(app):
    settings, page = app["settings"], app["shown"].get
    return {
        cast["ip"]: CastKeeper(
            cast["ip"],
            cast_url(settings["hub_url"], cast["show"]),
            cast["show"],
            cast.get("patient", False),
            page,
        )
        for cast in settings["casts"]
    }


def _retire(keeper):
    keeper.uncast()
    keeper.stop()


def _sync_casts(app):
    """Keep a screen's keeper while its page stays the same, recast the screens whose page changed, take the page off removed screens."""
    old, app["casts"] = app["casts"], _keepers(app)
    for ip, keeper in app["casts"].items():
        previous = old.pop(ip, None)
        if previous and previous.hub_url == keeper.hub_url:
            previous.patient = keeper.patient
            app["casts"][ip] = previous
            continue
        if previous:
            previous.stop()
        keeper.start(force=previous is not None)
    for keeper in old.values():
        threading.Thread(
            target=_retire, args=(keeper,), daemon=True, name="uncast"
        ).start()


def _interfaces():
    out = []
    for name, addrs in psutil.net_if_addrs().items():
        for a in addrs:
            if (
                a.family.name == "AF_INET"
                and not a.address.startswith(("127.", "169.254."))
                and not VIRTUAL.search(name)
            ):
                out.append({"name": name, "ip": a.address})
    return out


def _settings_view(app):
    running = app["settings"]
    return {
        "settings": raw_settings(),
        "running": {
            "port": running["port"],
            "pc_ip": running["pc_ip"],
            "hub_ip": running["hub_ip"],
        },
        "language": i18n.current(),
        "languages": i18n.LANGUAGES,
        "system_language": i18n.system_language(),
        "managed": app["managed"],
        "log": str(LOG),
    }


@routes.get("/api/admin/updates")
async def get_updates(req):
    return web.json_response(
        req.app["updates"].snapshot(), headers={"Cache-Control": "no-store"}
    )


@routes.post("/api/admin/updates")
async def post_updates(req):
    try:
        body = await req.json()
    except ValueError:
        raise web.HTTPBadRequest() from None
    if not isinstance(body, dict) or body.get("action") not in ACTIONS:
        raise web.HTTPBadRequest()
    if body["action"] == "automatic" and type(body.get("value")) is not bool:
        raise web.HTTPBadRequest()
    if not req.app["updates"].request(body["action"], body.get("value")):
        raise web.HTTPConflict()
    return web.json_response(
        req.app["updates"].snapshot(), headers={"Cache-Control": "no-store"}
    )


@routes.get("/api/admin/settings")
async def get_settings(req):
    return web.json_response(_settings_view(req.app))


@routes.put("/api/admin/settings")
async def put_settings(req):
    body = await req.json()
    app, running = req.app, req.app["settings"]
    patch, errors = {}, []
    if "casts" in body:
        patch["casts"] = _casts(body["casts"], errors)
    elif "hub_ip" in body:
        # The setup wizard picks one screen: it goes first, the others stay.
        ip = body["hub_ip"] or ""
        if ip and not _ipv4(ip):
            errors.append(i18n.t("core.invalid_cast_device_address"))
        first = next(
            (c for c in running["casts"] if c["ip"] == ip),
            {"ip": ip, "name": "", "show": ""},
        )
        patch["casts"] = (
            [first, *(c for c in running["casts"] if c["ip"] != ip)] if ip else []
        )
    if "casts" in patch:
        patch["hub_ip"] = patch["casts"][0]["ip"] if patch["casts"] else ""
    if "pc_ip" in body:
        if body["pc_ip"] not in ("", "auto") and not _ipv4(body["pc_ip"]):
            errors.append(i18n.t("core.invalid_pc_address"))
        patch["pc_ip"] = body["pc_ip"] or "auto"
    if "port" in body:
        port = int(body["port"]) if str(body["port"]).isdigit() else 0
        if not 1024 <= port <= 65535:
            errors.append(i18n.t("core.the_port_must_be_a_number"))
        elif port != running["port"] and not port_free(port):
            errors.append(i18n.t("core.port_port_is_already_used_by", port=port))
        patch["port"] = port
    if "language" in body:
        if body["language"] not in ("auto", *i18n.LANGUAGES):
            errors.append(i18n.t("core.unknown_language"))
        patch["language"] = body["language"]
    if "keyboard" in body:
        if body["keyboard"] not in KEYBOARDS:
            errors.append(i18n.t("core.unknown_keyboard_layout"))
        patch["keyboard"] = body["keyboard"]
    for key in ("onboarded", "autostart"):
        if key in body:
            patch[key] = bool(body[key])
    if "clients" in body:
        patch["clients"] = _clients(body["clients"], errors)
    if "others" in body:
        if body["others"] not in ROLES:
            errors.append(i18n.t("core.unknown_access_level"))
        patch["others"] = body["others"]
    if errors:
        return web.json_response({"errors": errors}, status=400)
    saved = save_settings(patch)
    host = _host(req)
    if "language" in patch:
        i18n.set_language(saved["language"])
    if "language" in patch or "keyboard" in patch:
        host.publish("manifest", {})
    running["clients"], running["others"] = saved["clients"], saved["others"]
    if "casts" in patch and patch["casts"] != running["casts"]:
        running["hub_ip"], running["casts"] = saved["hub_ip"], saved["casts"]
        _sync_casts(app)
    _announce(app, "settings")
    resolved_pc = (
        saved["pc_ip"]
        if saved["pc_ip"] != "auto"
        else local_ip(saved["hub_ip"] or "192.168.0.1")
    )
    restart = saved["port"] != running["port"] or resolved_pc != running["pc_ip"]
    return web.json_response({**_settings_view(app), "restart": restart})


@routes.get("/api/admin/access")
async def access_route(req):
    settings, now = req.app["settings"], time.time()
    refused = [
        ip
        for ip, at in reversed(req.app["refused"].items())
        if now - at < 900 and access(settings, ip) == "none"
    ]
    return web.json_response(
        {
            "refused": refused,
            "connected": sorted(ip for ip in req.app["viewers"] if ip not in LOCAL),
        },
        headers={"Cache-Control": "no-store"},
    )


@routes.post("/api/admin/restart")
async def restart_route(req):
    req.app["exit"] = RESTART
    asyncio.get_running_loop().call_later(0.3, req.app["stop"].set)
    return web.json_response({"ok": True, "port": raw_settings()["port"]})


@routes.get("/api/admin/market")
async def market_list(req):
    try:
        found = await _market_get(
            req.app, URL(f"{market.MARKET}/api/v1/extensions"), 300
        )
        found = found.get("extensions")
    except (aiohttp.ClientError, asyncio.TimeoutError, ValueError, AttributeError):
        raise web.HTTPBadGateway() from None
    plugins = _host(req).plugins
    items = (
        [
            {**e, "installed": e.get("slug") in plugins}
            for e in found
            if isinstance(e, dict)
        ]
        if isinstance(found, list)
        else []
    )
    return web.json_response(
        {"extensions": items}, headers={"Cache-Control": "no-store"}
    )


@routes.get("/api/admin/market/{slug}")
async def market_info(req):
    slug = req.match_info["slug"]
    if not market.SLUG.match(slug):
        raise web.HTTPNotFound()
    version = market.app_version(req.app["updates"].snapshot())
    url = URL(f"{market.MARKET}/api/v1/extensions/{slug}").with_query(
        {"dashhub": version} if version else {}
    )
    try:
        info = await _market_get(req.app, url, 60)
    except aiohttp.ClientResponseError as e:
        raise (
            web.HTTPNotFound() if e.status == 404 else web.HTTPBadGateway()
        ) from None
    except (aiohttp.ClientError, asyncio.TimeoutError, ValueError):
        raise web.HTTPBadGateway() from None
    if not isinstance(info, dict):
        raise web.HTTPBadGateway()
    info = copy.deepcopy(info)
    builtin = (PLUGINS / slug).exists()
    plugins = _host(req).plugins
    for dep in info.get("dependencies") or []:
        if dep.get("kind") == "extension":
            dep["installed"] = (
                isinstance(dep.get("slug"), str) and dep["slug"] in plugins
            )
    installed_tag = (await asyncio.to_thread(market.installed_tags)).get(slug)
    return web.json_response(
        {
            **info,
            "app_version": version,
            "builtin": builtin,
            "installed": slug in plugins,
            "installed_tag": installed_tag,
        },
        headers={"Cache-Control": "no-store"},
    )


async def _market_get(app, url, ttl):
    cache, now = app.setdefault("market_cache", {}), time.monotonic()
    hit = cache.get(str(url))
    if hit and now - hit[0] < ttl:
        return hit[1]
    async with app["host"].http.get(url) as res:
        res.raise_for_status()
        data = await res.json()
    if len(cache) > 200:
        cache.clear()
    cache[str(url)] = (now, data)
    return data


async def _check_extension_updates(app, only=None):
    host = app["host"]
    have = await asyncio.to_thread(market.installed_tags)
    asked = {only: have[only]} if only in have else {} if only else have
    if asked:
        version = market.app_version(app["updates"].snapshot())
        query = {
            "have": ",".join(f"{slug}@{tag}" for slug, tag in asked.items()),
            **({"dashhub": version} if version else {}),
        }
        async with host.http.get(
            URL(f"{market.MARKET}/api/v1/updates").with_query(query)
        ) as res:
            res.raise_for_status()
            found = (await res.json()).get("updates")
        if not isinstance(found, list):
            raise ValueError("updates")
        fresh = [
            u
            for u in found
            if isinstance(u, dict)
            and u.get("slug") in asked
            and isinstance(u.get("to"), dict)
            and isinstance(u["to"].get("tag"), str)
        ]
        kept = [
            u
            for u in host.state.get("extension_updates") or []
            if u["slug"] in have and u["slug"] not in asked
        ]
        host.set_state("extension_updates", kept + fresh)
    return [
        u
        for u in host.state.get("extension_updates") or []
        if not only or u["slug"] == only
    ]


async def _extension_updates(app):
    await asyncio.sleep(10)
    while True:
        try:
            await _check_extension_updates(app)
        except (aiohttp.ClientError, asyncio.TimeoutError, ValueError, AttributeError):
            pass
        await asyncio.sleep(15 * 60)


@routes.post("/api/admin/market/updates")
async def market_updates(req):
    try:
        body = await req.json() if req.can_read_body else {}
    except ValueError:
        raise web.HTTPBadRequest() from None
    only = body.get("slug") if isinstance(body, dict) else None
    if only is not None and not (isinstance(only, str) and market.SLUG.match(only)):
        raise web.HTTPBadRequest()
    checked, now = req.app.setdefault("updates_checked", {}), time.monotonic()
    if now - checked.get(only, 0) < 30 or now - checked.get(None, 0) < 30:
        return web.json_response(
            {
                "updates": [
                    u
                    for u in _host(req).state.get("extension_updates") or []
                    if not only or u["slug"] == only
                ]
            }
        )
    checked[only] = now
    try:
        found = await _check_extension_updates(req.app, only)
    except (aiohttp.ClientError, asyncio.TimeoutError, ValueError, AttributeError):
        checked.pop(only, None)
        return web.json_response({"error": "check_failed"}, status=502)
    return web.json_response({"updates": found})


async def _download(url, anywhere=False):
    allowed = {URL(market.MARKET).host} | market.HOSTS
    async with aiohttp.ClientSession(timeout=aiohttp.ClientTimeout(total=120)) as http:
        for _ in range(6):
            if url.scheme != "https" or not (anywhere or url.host in allowed):
                raise market.Refused("bad_source")
            async with http.get(url, allow_redirects=False) as res:
                if res.status in (301, 302, 303, 307, 308):
                    url = url.join(URL(res.headers.get("Location", "")))
                    allowed = market.HOSTS
                    continue
                if res.status == 403 and not anywhere:
                    raise market.Refused("blocked")
                if res.status != 200 or not (anywhere or url.host in market.HOSTS):
                    raise market.Refused("download_failed")
                data = bytearray()
                async for chunk in res.content.iter_chunked(65536):
                    data += chunk
                    if len(data) > market.MAX_ZIP:
                        raise market.Refused("too_big")
                return bytes(data)
    raise market.Refused("download_failed")


@routes.post("/api/admin/market/install")
async def market_install(req):
    if os.environ.get("VITRUVIAN_HUB_MARKETPLACE") != "1":
        return web.json_response(
            {
                "error": "Marketplace plugin installation is disabled in Vitruvian Hub settings."
            },
            status=403,
        )
    try:
        body = await req.json()
        slug, tag = market.check_slug(body.get("slug")), body.get("tag")
        if not isinstance(tag, str) or not market.TAG.match(tag):
            raise market.Refused("bad_release")
        url = URL(
            f"{market.MARKET}/api/v1/extensions/{slug}/download/{quote(tag, safe='')}",
            encoded=True,
        )
        files = market.unpack(await _download(url), slug)
        fresh = not (USER_PLUGINS / slug).exists()
        await asyncio.to_thread(market.install, files, slug, tag=tag)
        host = _host(req)
        if fresh:
            host.enable_on_start(slug)
        host.set_state(
            "extension_updates",
            [u for u in host.state.get("extension_updates") or [] if u["slug"] != slug],
        )
    except market.Refused as e:
        return web.json_response({"error": str(e)}, status=400)
    except (ValueError, AttributeError):
        raise web.HTTPBadRequest() from None
    except (aiohttp.ClientError, asyncio.TimeoutError, OSError):
        return web.json_response({"error": "download_failed"}, status=502)
    return web.json_response({"ok": True, "restart": True})


@routes.post("/api/admin/market/manual")
async def market_manual(req):
    if os.environ.get("VITRUVIAN_HUB_MARKETPLACE") != "1":
        return web.json_response(
            {
                "error": "Marketplace plugin installation is disabled in Vitruvian Hub settings."
            },
            status=403,
        )
    try:
        if req.content_type == "application/json":
            url = URL((await req.json()).get("url", "").strip())
            data = await _download(url, anywhere=True)
        else:
            data = bytearray()
            async for chunk in req.content.iter_chunked(65536):
                data += chunk
                if len(data) > market.MAX_ZIP:
                    raise market.Refused("too_big")
            data = bytes(data)
        files = market.unpack(data)
        manifest = json.loads(files["dashhub.json"])
        fresh = not (USER_PLUGINS / manifest["id"]).exists()
        await asyncio.to_thread(market.install, files, manifest["id"])
        if fresh:
            _host(req).enable_on_start(manifest["id"])
    except market.Refused as e:
        return web.json_response({"error": str(e)}, status=400)
    except (ValueError, AttributeError, TypeError):
        raise web.HTTPBadRequest() from None
    except (aiohttp.ClientError, asyncio.TimeoutError, OSError):
        return web.json_response({"error": "download_failed"}, status=502)
    return web.json_response({"ok": True, "restart": True, "name": manifest["id"]})


@routes.get("/api/admin/network")
async def network(req):
    hub = req.app["settings"]["hub_ip"]
    return web.json_response(
        {"detected": local_ip(hub or "192.168.0.1"), "interfaces": _interfaces()}
    )


@routes.get("/api/admin/port")
async def port_check(req):
    value = req.query.get("port", "")
    if value == "random":
        return web.json_response({"port": free_port(), "free": True})
    port = int(value) if value.isdigit() else 0
    current = port == req.app["settings"]["port"]
    return web.json_response(
        {
            "port": port,
            "free": 1024 <= port <= 65535 and (current or port_free(port)),
            "current": current,
        }
    )


@routes.get("/api/admin/discover")
async def discover_route(_):
    try:
        return web.json_response({"devices": await asyncio.to_thread(discover, 5)})
    except Exception as e:
        return web.json_response({"devices": [], "error": str(e) or type(e).__name__})


@routes.post("/api/admin/cast")
async def cast_route(req):
    body = await req.json()
    app = req.app
    ip = body.get("ip") or body.get("hub_ip")
    if ip and ip not in app["casts"]:
        if not _ipv4(ip):
            raise web.HTTPBadRequest(text=i18n.t("core.invalid_cast_device_address"))
        trial = CastKeeper(ip, app["settings"]["hub_url"], page=app["shown"].get)
        ok = await asyncio.to_thread(trial.recast)
        trial.stop()
        return web.json_response({"ok": ok, "error": trial.last_error})
    keepers = [app["casts"][ip]] if ip else list(app["casts"].values())
    action = "uncast" if body.get("action") == "uncast" else "recast"
    done = await asyncio.gather(
        *(asyncio.to_thread(getattr(k, action)) for k in keepers)
    )
    return web.json_response(
        {
            "ok": bool(done) and all(done),
            "error": next((k.last_error for k in keepers if k.last_error), None),
        }
    )


@routes.get("/api/admin/cast")
async def cast_status(req):
    app = req.app
    check = bool(req.query.get("check"))

    async def screen(cast):
        keeper = app["casts"][cast["ip"]]
        out = {
            **keeper.snapshot(),
            **cast,
            "url": keeper.hub_url,
            "page": cast["ip"] in app["viewers"],
            "confirmed": app["shown"].get(cast["ip"]) == cast["show"],
            "can": access(app["settings"], cast["ip"]),
        }
        if check:
            out["reachable"] = await asyncio.to_thread(reachable, cast["ip"])
        return out

    casts = await asyncio.gather(
        *(screen(c) for c in app["settings"]["casts"] if c["ip"] in app["casts"])
    )
    return web.json_response(
        {"url": app["settings"]["hub_url"], "casts": casts},
        headers={"Cache-Control": "no-store"},
    )


@routes.get("/api/admin/qr")
async def qr_code(req):
    # The plain page address: no token, and scanning it grants nothing. The device still needs to be allowed.
    import io

    import segno

    # A standalone SVG file (with its namespace): the editor shows it in an <img>, where inline SVG doesn't render.
    out = io.BytesIO()
    segno.make(req.app["settings"]["hub_url"], error="m").save(
        out,
        kind="svg",
        scale=4,
        border=2,
        dark="#141012",
        light="#d8d0cd",
        xmldecl=False,
    )
    return web.Response(
        body=out.getvalue(),
        content_type="image/svg+xml",
        headers={"Cache-Control": "no-store"},
    )


async def _installed(app):
    if "apps" not in app:
        try:
            app["apps"] = await asyncio.to_thread(installed_apps)
        except (OSError, RuntimeError) as e:
            print(f"Installed apps unavailable: {e}", flush=True)
            return []
    return app["apps"]


async def _network_apps():
    from zeroconf import IPVersion, ServiceStateChange
    from zeroconf.asyncio import AsyncServiceBrowser, AsyncZeroconf

    services = {
        "_home-assistant._tcp.local.": "homeassistant",
        "_elg._tcp.local.": "elgato",
    }
    found = set()

    def seen(zeroconf, service_type, name, state_change):
        if state_change is not ServiceStateChange.Removed:
            found.add(services[service_type])

    try:
        async with AsyncZeroconf(ip_version=IPVersion.V4Only) as zc:
            browser = AsyncServiceBrowser(zc.zeroconf, list(services), handlers=[seen])
            try:
                await asyncio.sleep(2)
            finally:
                await browser.async_cancel()
    except OSError:
        pass
    return found


def _steelseries_audio():
    if sys.platform != "win32":
        return False
    from _ctypes import COMError

    import pythoncom
    from pycaw.constants import DEVICE_STATE
    from pycaw.pycaw import AudioUtilities

    pythoncom.CoInitialize()
    try:
        for device in AudioUtilities.GetAllDevices():
            name = (device.FriendlyName or "").lower()
            if (
                device.state == DEVICE_STATE.ACTIVE
                and "sonar" not in name
                and ("steelseries" in name or "arctis" in name)
            ):
                return True
        return False
    except (COMError, OSError, RuntimeError):
        return False
    finally:
        pythoncom.CoUninitialize()


def _sonar_detected(host, physical):
    audio = host.state.get("sonar") or {}
    batteries = (host.state.get("battery") or {}).get("devices") or {}
    return physical or bool(
        audio.get("via") in ("asm", "direct")
        or any(
            "steelseries" in item.get("source", "").lower()
            or "arctis" in item.get("name", "").lower()
            for item in batteries.values()
        )
    )


def _linux_status():
    if not sys.platform.startswith("linux"):
        return {"linux": False, "missing": []}
    out = linuxdeps.status()
    del out["script"]
    return out


@routes.get("/api/admin/linux")
async def linux_status(_):
    return web.json_response(
        await asyncio.to_thread(_linux_status), headers={"Cache-Control": "no-store"}
    )


@routes.post("/api/admin/linux/install")
async def linux_install(_):
    result = await linuxdeps.install()
    return web.json_response({**await asyncio.to_thread(_linux_status), **result})


@routes.get("/api/admin/setup/apps")
async def setup_apps(req):
    host = _host(req)
    installed, network_apps, physical = await asyncio.gather(
        _installed(req.app),
        _network_apps(),
        asyncio.to_thread(_steelseries_audio),
    )
    running = await asyncio.to_thread(focus.running_names)
    detected = network_apps | ({"sonar"} if _sonar_detected(host, physical) else set())
    available = starters.available(host)
    out = {}
    for pid, aliases in starters.APPS.items():
        patterns = {focus.app_name(alias) for alias in aliases}
        plugin = host.plugins.get(pid)
        if not plugin:
            continue
        match = next(
            (
                a
                for a in installed
                if patterns
                and (
                    focus.app_name(a.get("process")) in patterns
                    or focus.app_name(a.get("name")) in patterns
                )
            ),
            None,
        )
        usable = pid in available and (
            bool(starters.NEEDS_CONFIG.get(pid)) or plugin.opt_in
        )
        out[pid] = {
            "detected": bool(
                match or running.intersection(patterns) or pid in detected
            ),
            "configured": usable,
            "app": match
            and {"path": match["path"], "process": match.get("process", "")},
        }
    return web.json_response(out, headers={"Cache-Control": "no-store"})


async def _starter(req, landing="general", *, save_icons=False):
    host = _host(req)
    installed, physical = await asyncio.gather(
        _installed(req.app), asyncio.to_thread(_steelseries_audio)
    )
    available = starters.available(host)
    if not _sonar_detected(host, physical):
        available.discard("sonar")
    cfg = starters.build(available, host.state, landing, installed)
    if save_icons:
        programs = {app["path"]: app for app in installed}
        for page in cfg["pages"]:
            for widget in page["widgets"]:
                action = next(
                    (a for a in widget.get("actions", []) if a["do"] == "windows.app"),
                    None,
                )
                program = programs.get(action["path"]) if action else None
                if not program:
                    continue
                try:
                    data = await asyncio.to_thread(
                        app_icon,
                        program.get("exe") or program["path"],
                        program["process"],
                    )
                    if data:
                        widget["icon"] = (
                            f"img:{_save_program_icon(data, program['name'])}"
                        )
                except (OSError, web.HTTPException):
                    pass
    return cfg


@routes.get("/api/admin/starters")
async def preview_starter(req):
    return web.json_response(await _starter(req))


@routes.post("/api/admin/starter")
async def use_starter(req):
    try:
        body = await req.json()
    except ValueError:
        raise web.HTTPBadRequest() from None
    kind = body.get("kind") if isinstance(body, dict) else None
    landing = body.get("landing", "general") if isinstance(body, dict) else None
    if (
        kind not in ("blank", "default")
        or not isinstance(landing, str)
        or landing not in starters.PROFILES
    ):
        raise web.HTTPBadRequest()
    cfg = (
        deck.empty()
        if kind == "blank"
        else await _starter(req, landing, save_icons=True)
    )
    host = _host(req)
    deck.backup(host.deck)
    host.set_deck(starters.restore(host.deck, cfg))
    return web.json_response({"deck": host.deck})


@routes.post("/api/admin/deck/restore")
async def restore_starter(req):
    defaults = await _starter(req, save_icons=True)
    host = _host(req)
    deck.backup(host.deck)
    host.set_deck(starters.restore(host.deck, defaults))
    return web.json_response({"deck": host.deck})


def _agents_plugin(req):
    plugin = _host(req).plugins.get("agents")
    if not plugin or not hasattr(plugin, "hook_status"):
        raise web.HTTPNotFound()
    return plugin


@routes.get("/api/admin/agents/hooks")
async def agents_hooks(req):
    plugin = _agents_plugin(req)
    return web.json_response(
        await asyncio.to_thread(plugin.hook_status, raw_settings()["port"])
    )


@routes.post("/api/admin/agents/install")
async def agents_install(req):
    plugin = _agents_plugin(req)
    try:
        body = await req.json()
    except ValueError:
        raise web.HTTPBadRequest()
    if not isinstance(body, dict):
        raise web.HTTPBadRequest()
    agents = body.get("agents", list(plugin.hook_agents))
    remove, statusline = body.get("remove", False), body.get("statusline")
    if (
        not isinstance(agents, list)
        or not agents
        or len(agents) > len(plugin.hook_agents)
        or any(agent not in plugin.hook_agents for agent in agents)
        or not isinstance(remove, bool)
        or (statusline is not None and not isinstance(statusline, bool))
    ):
        raise web.HTTPBadRequest()
    port = raw_settings()["port"]
    errors = await asyncio.to_thread(
        plugin.change_hooks,
        dict.fromkeys(agents),
        port,
        remove=remove,
        statusline=statusline,
    )
    hooks = await asyncio.to_thread(plugin.hook_status, port)
    return web.json_response({"ok": not errors, "hooks": hooks, "errors": errors})


@routes.put("/api/admin/deck")
async def put_deck(req):
    try:
        _host(req).set_deck(await req.json())
    except ValueError as e:
        raise web.HTTPBadRequest(text=str(e))
    return web.json_response({"ok": True})


@routes.get("/api/admin/sequences")
async def sequences(req):
    return web.json_response(
        [
            {"value": s["id"], "label": s["name"], "icon": "play"}
            for s in _host(req).deck.get("sequences", [])
        ]
    )


@routes.get("/api/admin/speakers")
async def speakers(req):
    host, names = (
        _host(req),
        {cast["ip"]: cast["name"] for cast in req.app["settings"]["casts"]},
    )
    out = [
        {"value": "screens", "label": i18n.t("core.every_screen"), "icon": "monitor"}
    ]
    out += [
        {
            "value": f"screen:{ip}",
            "label": names.get(ip) or ip,
            "group": i18n.t("core.one_screen"),
            "icon": "tv",
        }
        for ip in sorted((set(names) | set(req.app["viewers"])) - LOCAL)
    ]
    for plugin in host.plugins.values():
        if not host.enabled(plugin) or type(plugin).speakers is Plugin.speakers:
            continue
        group = i18n.t(
            plugin.name, plugin.folder / "locales" if plugin.folder else None
        )
        try:
            out += [
                {
                    "icon": "speaker",
                    **s,
                    "value": f"{plugin.id}:{s['value']}",
                    "group": group,
                }
                for s in plugin.speakers()
            ]
        except Exception as e:
            print(f"{plugin.id}.speakers() failed: {e!r}", flush=True)
    return web.json_response(out)


@routes.get("/sounds/{name}.wav")
async def builtin_sound(req):
    name = req.match_info["name"]
    if name not in SOUNDS:
        raise web.HTTPNotFound()
    return web.Response(
        body=await asyncio.to_thread(wav, name),
        content_type="audio/wav",
        headers={"Cache-Control": "max-age=86400"},
    )


@routes.get("/api/admin/export")
async def export_profile(req):
    host = _host(req)
    try:
        data = profiles.export(host.deck, host, req.query.get("profile") or None)
    except KeyError:
        raise web.HTTPNotFound()
    name = (
        re.sub(r"[^\w-]+", "-", data["profile"]["name"]).strip("-").lower() or "profile"
    )
    return web.json_response(
        data,
        headers={
            "Content-Disposition": f'attachment; filename="dashhub-{name}.json"',
            "Cache-Control": "no-store",
        },
    )


async def _import_body(req):
    try:
        return await req.json()
    except ValueError:
        raise web.HTTPBadRequest(
            text=i18n.t("core.this_file_isnt_a_dashhub_profile")
        ) from None


@routes.post("/api/admin/import/preview")
async def import_preview(req):
    try:
        return web.json_response(profiles.preview(await _import_body(req), _host(req)))
    except ValueError as e:
        raise web.HTTPBadRequest(text=str(e)) from None


@routes.post("/api/admin/import")
async def import_profile(req):
    host = _host(req)
    cfg = copy.deepcopy(host.deck)
    try:
        pid = profiles.apply(cfg, await _import_body(req), host)
        host.set_deck(cfg)
    except ValueError as e:
        raise web.HTTPBadRequest(text=str(e)) from None
    return web.json_response({"ok": True, "profile": pid, "deck": host.deck})


@routes.post("/api/admin/run")
async def admin_run(req):
    return web.json_response(
        await _host(req).run((await req.json()).get("actions", []))
    )


@routes.get("/api/admin/automation-choices")
async def automation_choices(req):
    return web.json_response(
        [
            {"value": a["id"], "label": a.get("name") or a["id"], "icon": "bolt"}
            for a in _host(req).deck.get("automations", [])
        ]
    )


@routes.post("/api/admin/automation/{aid}/run")
async def automation_run(req):
    auto = req.app["automations"].find(req.match_info["aid"])
    if not auto:
        raise web.HTTPNotFound()
    return web.json_response(await req.app["automations"].run(auto, "manual"))


@routes.get("/api/admin/automations/activity")
async def automation_activity(req):
    return web.json_response(req.app["automations"].activity())


@routes.put("/api/admin/plugin/{pid}")
async def put_plugin(req):
    host, pid = _host(req), req.match_info["pid"]
    if pid not in host.plugins:
        raise web.HTTPNotFound()
    body = await req.json()
    if "config" in body:
        await host.set_config(pid, body["config"])
    if "enabled" in body:
        await host.set_enabled(pid, bool(body["enabled"]))
    return web.json_response({"ok": True})


@routes.get("/api/admin/apps")
async def apps(req):
    installed, running = await asyncio.gather(
        _installed(req.app), asyncio.to_thread(running_apps)
    )
    return web.json_response({"running": running, "installed": installed})


def _app_icon_kind(data):
    return (
        "image/svg+xml"
        if b"<svg" in data[:2048]
        else "image/jpeg"
        if data[:3] == b"\xff\xd8\xff"
        else "image/png"
    )


def _save_program_icon(data, label):
    if len(data) > 1_000_000:
        raise web.HTTPBadRequest(text=i18n.t("core.image_too_large_1_mb_max"))
    kind = _app_icon_kind(data)
    if kind == "image/png" and not data.startswith(b"\x89PNG\r\n\x1a\n"):
        raise web.HTTPUnsupportedMediaType(text=i18n.t("core.unsupported_image_format"))
    stem = re.sub(r"[^\w.-]", "_", label).strip("._-")[:48] or "app"
    suffix = {"image/svg+xml": "svg", "image/jpeg": "jpg", "image/png": "png"}[kind]
    name = f"{stem}-{hashlib.sha256(data).hexdigest()[:16]}.{suffix}"
    path = ICONS / name
    if not path.exists():
        path.write_bytes(data)
    return name


@routes.get("/api/admin/app-icon")
@routes.post("/api/admin/app-icon")
async def app_icon_route(req):
    data = await asyncio.to_thread(
        app_icon, req.query.get("path", ""), req.query.get("process", "")
    )
    if not data:
        raise web.HTTPNotFound()
    if req.method == "POST":
        return web.json_response(
            {"name": _save_program_icon(data, req.query.get("name", ""))}
        )
    return web.Response(
        body=data,
        content_type=_app_icon_kind(data),
        headers={"Cache-Control": "max-age=86400"},
    )


@routes.get("/api/admin/processes")
async def processes(_):
    return web.json_response(await asyncio.to_thread(process_list))


@routes.post("/api/admin/browse")
async def browse(_):
    path = await asyncio.to_thread(browse_program)
    return web.json_response(
        {"path": path, "process": await asyncio.to_thread(process_for, path)}
    )


@routes.get("/api/admin/icons")
async def icons(_):
    return web.json_response(
        sorted(p.name for p in ICONS.glob("*") if p.suffix.lower() in ICON_TYPES)
    )


@routes.post("/api/admin/icon")
async def upload_icon(req):
    name = re.sub(r"[^\w.-]", "_", os.path.basename(req.query.get("name", "")))
    if os.path.splitext(name)[1].lower() not in ICON_TYPES:
        raise web.HTTPBadRequest(text=i18n.t("core.unsupported_image_format"))
    data = await req.read()
    if len(data) > 1_000_000:
        raise web.HTTPBadRequest(text=i18n.t("core.image_too_large_1_mb_max"))
    (ICONS / name).write_bytes(data)
    return web.json_response({"name": name})


def _managed_event(event, **details):
    print(
        "DASHHUB " + json.dumps({"event": event, **details}),
        file=sys.__stdout__,
        flush=True,
    )


def _announce(app, event):
    if not app["managed"]:
        return
    running = app["settings"]
    line = {
        "event": event,
        "port": running["port"],
        "url": f"http://127.0.0.1:{running['port']}/app",
        "hub_url": running["hub_url"],
        "lang": i18n.current(),
        "autostart": raw_settings()["autostart"],
    }
    _managed_event(**line)


def _listen_stdin(state):
    def handle(command):
        app = state["app"]
        if command in ("recast", "uncast"):
            for keeper in app["casts"].values():
                asyncio.get_running_loop().run_in_executor(
                    None, getattr(keeper, command)
                )
        elif command.startswith("update "):
            app["updates"].receive(command[7:])
        elif command == "quit":
            app["exit"] = "quit"
            app["stop"].set()

    def read():
        for line in sys.stdin:
            state["loop"].call_soon_threadsafe(handle, line.strip())
        state["closed"] = True
        state["loop"].call_soon_threadsafe(handle, "quit")

    threading.Thread(target=read, daemon=True, name="stdin").start()


async def _close_streams(app):
    # aiohttp stops accepting new work before this signal, but waits for existing
    # requests before plugin cleanup. Release long-lived agent prompts now.
    agents = app["host"].plugins.get("agents")
    if agents and hasattr(agents, "defer_pending_approvals"):
        agents.defer_pending_approvals()
    for queue in list(app["host"].clients):
        queue.put_nowait((None, None))


def _on_power(app, loop, event):
    if event == "sleep":
        loop.call_soon_threadsafe(app["host"].publish, "power", {"state": "sleep"})
    else:
        for keeper in app["casts"].values():
            keeper.wake.set()


async def _watch_address(app):
    while True:
        await asyncio.sleep(10)
        if raw_settings()["pc_ip"] not in ("", "auto"):
            continue
        current = await asyncio.to_thread(
            local_ip, app["settings"]["hub_ip"] or "192.168.0.1"
        )
        if current != app["settings"]["pc_ip"] and current != "127.0.0.1":
            print(
                f"PC address changed: {app['settings']['pc_ip']} -> {current}, restarting.",
                flush=True,
            )
            app["exit"] = RESTART
            app["stop"].set()
            return


async def _lifecycle(app):
    await app["host"].start()
    app["automations"].start()
    for keeper in app["casts"].values():
        keeper.start(force=app["recast"])
    power.watch(lambda event: _on_power(app, app["loop"], event))
    watcher = asyncio.create_task(_watch_address(app))
    checker = asyncio.create_task(_extension_updates(app))
    yield
    watcher.cancel()
    checker.cancel()
    await app["automations"].stop()
    for keeper in app["casts"].values():
        keeper.stop()
    await app["host"].stop()


def make_app(settings, managed=False):
    ICONS.mkdir(parents=True, exist_ok=True)
    settings["hub_url"] = f"http://{settings['pc_ip']}:{settings['port']}/"
    app = web.Application(middlewares=[guard(settings)], client_max_size=2_000_000)
    app["settings"] = settings
    app["refused"] = {}
    app["viewers"] = {}
    app["shown"] = {}
    app["managed"] = managed
    app["host"] = Host(settings)

    app["updates"] = Updates(
        managed,
        lambda version: app["host"].notify(
            "DashHub",
            i18n.t("core.dashhub_version_is_ready", version=version),
            i18n.t("core.restart_dashhub_to_install_it"),
        ),
    )
    app["automations"] = app["host"].automations = Automations(app["host"])
    app["casts"] = _keepers(app)
    app["stop"] = asyncio.Event()
    app["exit"] = None
    app.add_routes(routes)
    if (WEB / "assets").exists():
        app.router.add_static("/assets", WEB / "assets")
    app.router.add_static("/icons", ICONS)
    app.cleanup_ctx.append(_lifecycle)
    app.on_shutdown.append(_close_streams)
    return app


async def _run(state):
    settings = load_settings()
    i18n.set_language(settings["language"])
    app = make_app(settings, state["managed"])
    app["loop"] = asyncio.get_running_loop()
    app["recast"] = state.get("hub_url") not in (None, settings["hub_url"])
    state["hub_url"] = settings["hub_url"]
    runner = web.AppRunner(app, access_log=None)
    await runner.setup()
    try:
        await web.TCPSite(runner, "0.0.0.0", settings["port"]).start()
    except OSError:
        await runner.cleanup()
        port = free_port()
        print(f"Port {settings['port']} is busy, switching to port {port}.", flush=True)
        save_settings({"port": port})
        return RESTART
    state["app"], state["loop"] = app, asyncio.get_running_loop()
    if state["managed"] and not state.get("listening"):
        state["listening"] = True
        _listen_stdin(state)
    _announce(app, "ready")
    print(f"DashHub is listening on port {settings['port']}.", flush=True)
    try:
        await app["stop"].wait()
    finally:
        await runner.cleanup()
    return app["exit"]


def serve(managed=False):
    state = {"managed": managed}
    while True:
        try:
            result = asyncio.run(_run(state))
        except KeyboardInterrupt:
            return
        if result != RESTART or state.get("closed"):
            return
