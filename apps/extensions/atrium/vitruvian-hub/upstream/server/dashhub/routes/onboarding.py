import asyncio
import sys

from aiohttp import web

from .. import deck, focus, starters
from ..linux import deps as linuxdeps
from ..apps import app_icon
from .base import NO_CACHE, _host, _installed
from .editor import _save_program_icon

routes = web.RouteTableDef()


async def _network_apps():
    from zeroconf import IPVersion, ServiceStateChange
    from zeroconf.asyncio import AsyncServiceBrowser, AsyncZeroconf

    services = {"_home-assistant._tcp.local.": "homeassistant", "_elg._tcp.local.": "elgato"}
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
            if device.state == DEVICE_STATE.ACTIVE and "sonar" not in name and ("steelseries" in name or "arctis" in name):
                return True
        return False
    except (COMError, OSError, RuntimeError):
        return False
    finally:
        pythoncom.CoUninitialize()


def _sonar_detected(host, physical):
    audio = host.state.get("sonar") or {}
    batteries = (host.state.get("battery") or {}).get("devices") or {}
    return physical or bool(audio.get("via") in ("asm", "direct") or any(
        "steelseries" in item.get("source", "").lower() or "arctis" in item.get("name", "").lower()
        for item in batteries.values()
    ))


def _linux_status():
    if not sys.platform.startswith("linux"):
        return {"linux": False, "missing": []}
    out = linuxdeps.status()
    del out["script"]
    return out


@routes.get("/api/admin/linux")
async def linux_status(_):
    return web.json_response(await asyncio.to_thread(_linux_status), headers={"Cache-Control": "no-store"})


@routes.post("/api/admin/linux/install")
async def linux_install(_):
    result = await linuxdeps.install()
    return web.json_response({**await asyncio.to_thread(_linux_status), **result})


@routes.get("/api/admin/macos/permissions")
async def mac_permissions(_):
    from ..macos import permissions as macpermissions
    return web.json_response(await asyncio.to_thread(macpermissions.status), headers=NO_CACHE)


@routes.post("/api/admin/macos/permissions")
async def mac_permission_action(req):
    if sys.platform != "darwin":
        raise web.HTTPNotFound()
    # Existing guard restricts /api/admin/ to the local computer. Require
    # a same-origin browser request as well before triggering OS dialogs.
    if req.headers.get("Origin") != f"http://{req.host}":
        raise web.HTTPForbidden()
    from ..macos import permissions as macpermissions
    try:
        body = await req.json()
        action = body.get("action")
        target = body.get("target")
        if action == "open" and target in macpermissions.PANES:
            await asyncio.to_thread(macpermissions.open_pane, target)
            result = await asyncio.to_thread(macpermissions.status)
        elif action == "accessibility":
            result = await asyncio.to_thread(macpermissions.request_accessibility)
        elif action == "automation" and target in ("music", "spotify"):
            result = await asyncio.to_thread(macpermissions.request_automation, target)
        else:
            raise web.HTTPBadRequest()
    except (ValueError, TypeError, AttributeError):
        raise web.HTTPBadRequest() from None
    return web.json_response(result, headers=NO_CACHE)


@routes.get("/api/admin/setup/apps")
async def setup_apps(req):
    host = _host(req)
    installed, network_apps, physical = await asyncio.gather(
        _installed(req.app), _network_apps(), asyncio.to_thread(_steelseries_audio),
    )
    running = await asyncio.to_thread(focus.running_names)
    detected = network_apps | ({"sonar"} if _sonar_detected(host, physical) else set())
    available = starters.available(host)
    out = {}
    app_types = dict(starters.APPS)
    if sys.platform == "darwin":
        app_types["media"] = ("com.apple.music", "com.spotify.client", "Music", "Spotify")
    for pid, aliases in app_types.items():
        patterns = {focus.app_name(alias) for alias in aliases}
        plugin = host.plugins.get(pid)
        if not plugin:
            continue
        match = next((a for a in installed if patterns and
                      (focus.app_name(a.get("process")) in patterns or focus.app_name(a.get("name")) in patterns)), None)
        usable = pid in available and (bool(starters.NEEDS_CONFIG.get(pid)) or plugin.opt_in)
        out[pid] = {"detected": bool(match or running.intersection(patterns) or pid in detected),
                    "configured": usable, "app": match and {"path": match["path"], "process": match.get("process", "")}}
    return web.json_response(out, headers={"Cache-Control": "no-store"})


async def _starter(req, landing="general", *, save_icons=False):
    host = _host(req)
    installed, physical = await asyncio.gather(_installed(req.app), asyncio.to_thread(_steelseries_audio))
    available = starters.available(host)
    if not _sonar_detected(host, physical):
        available.discard("sonar")
    cfg = starters.build(available, host.state, landing, installed)
    if save_icons:
        programs = {app["path"]: app for app in installed}
        for page in cfg["pages"]:
            for widget in page["widgets"]:
                action = next((a for a in widget.get("actions", []) if a["do"] == "windows.app"), None)
                program = programs.get(action["path"]) if action else None
                if not program:
                    continue
                try:
                    data = await asyncio.to_thread(app_icon, program.get("exe") or program["path"], program["process"])
                    if data:
                        widget["icon"] = f"img:{_save_program_icon(data, program['name'])}"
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
    if kind not in ("blank", "default") or not isinstance(landing, str) or landing not in starters.PROFILES:
        raise web.HTTPBadRequest()
    cfg = deck.empty() if kind == "blank" else await _starter(req, landing, save_icons=True)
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
