# Copyright (c) 2026 VitruvianSoftware
#
# Permission is hereby granted, free of charge, to any person obtaining a copy
# of this software and associated documentation files (the "Software"), to deal
# in the Software without restriction, including without limitation the rights
# to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
# copies of the Software, and to permit persons to whom the Software is
# furnished to do so, subject to the following conditions:
#
# The above copyright notice and this permission notice shall be included in
# all copies or substantial portions of the Software.
#
# THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
# IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
# FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
# AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
# LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
# OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
# SOFTWARE.

"""Vitruvian cluster health widget: nodes, Argo CD apps, failing pods and Alertmanager alerts.

Everything is read-only. `kubectl` is run with an argv list (never a shell) and the
optional Alertmanager query is a plain GET to a validated URL.
"""

import asyncio
import ipaddress
import json
import os
import re
import shutil
import socket
import time
from urllib.parse import urlsplit

import aiohttp
from aiohttp import web

from dashhub.api import Plugin, field

KUBECTL_TIMEOUT = 20
REQUEST_TIMEOUT = "10s"
ALERT_TIMEOUT = 8
MAX_ALERT_BYTES = 2_000_000
MAX_ITEMS = 25
MIN_INTERVAL = 10
DEFAULT_INTERVAL = 30
DEFAULT_NAMESPACE = "argocd"
ALERTS_PATH = "/api/v2/alerts"
KUBECTL_FALLBACKS = ("/usr/local/bin/kubectl", "/opt/homebrew/bin/kubectl")
# kubectl context names may hold ":", "@" and "/" (EKS and GKE style) but never lead with "-".
CONTEXT = re.compile(r"[A-Za-z0-9_.:@/+=,-]{1,253}")
NAMESPACE = re.compile(r"[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?")
BAD_WAITING = {
    "CrashLoopBackOff", "ImagePullBackOff", "ErrImagePull", "CreateContainerConfigError",
    "CreateContainerError", "InvalidImageName", "RunContainerError",
}


def _int(value, default, low=None):
    try:
        n = int(float(value))
    except (TypeError, ValueError):
        return default
    return max(low, n) if low is not None else n


def kubectl_binary(configured=None, environ=None):
    """The kubectl to run: KUBECTL_BIN, the setting, the usual install paths, then PATH."""
    env = os.environ if environ is None else environ
    candidates = [env.get("KUBECTL_BIN", "").strip(), str(configured or "").strip(), *KUBECTL_FALLBACKS]
    for path in candidates:
        if path and os.path.isabs(path) and os.path.isfile(path) and os.access(path, os.X_OK):
            return path
    return shutil.which("kubectl", path=env.get("PATH"))


def kubectl_args(exe, resource, context=None, namespace=None, all_namespaces=False):
    """argv for one read-only `kubectl get`. Raises ValueError on a context or namespace that is not safe to pass."""
    args = [exe, f"--request-timeout={REQUEST_TIMEOUT}"]
    if context:
        if not CONTEXT.fullmatch(context) or context.startswith("-"):
            raise ValueError("context")
        args += ["--context", context]
    args += ["get", resource]
    if all_namespaces:
        args.append("-A")
    elif namespace:
        if not NAMESPACE.fullmatch(namespace):
            raise ValueError("namespace")
        args += ["-n", namespace]
    return args + ["-o", "json"]


def _forbidden_ip(ip):
    """Addresses the Alertmanager query must never reach: this host's own metadata and link-local space."""
    if isinstance(ip, ipaddress.IPv6Address) and ip.ipv4_mapped:
        ip = ip.ipv4_mapped
    return ip.is_link_local or ip.is_unspecified or ip.is_multicast or ip.is_reserved


def validate_alertmanager_url(url):
    """The Alertmanager alerts URL for a configured base URL, or None if it is not safe to fetch.

    Only http(s) to a named host or address; no credentials, query or fragment; the path must be
    empty or the alerts endpoint. Link-local (cloud metadata), unspecified, multicast and reserved
    addresses are refused. Private and loopback addresses are allowed: Alertmanager lives on the LAN.
    """
    if not isinstance(url, str) or not url.strip():
        return None
    try:
        parts = urlsplit(url.strip())
        host = parts.hostname
        port = parts.port
    except ValueError:
        return None
    if parts.scheme not in ("http", "https") or not host:
        return None
    if parts.username is not None or parts.password is not None or parts.query or parts.fragment:
        return None
    if parts.path.rstrip("/") not in ("", ALERTS_PATH):
        return None
    try:
        if _forbidden_ip(ipaddress.ip_address(host)):
            return None
    except ValueError:
        if not re.fullmatch(r"[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?", host):
            return None
    shown = f"[{host}]" if ":" in host else host
    netloc = f"{shown}:{port}" if port else shown
    return f"{parts.scheme}://{netloc}{ALERTS_PATH}"


def _resolved_ok(host, port):
    """True when every address `host` resolves to is allowed (blocks DNS names that point at link-local space)."""
    try:
        infos = socket.getaddrinfo(host, port, type=socket.SOCK_STREAM)
    except OSError:
        return False
    for info in infos:
        try:
            if _forbidden_ip(ipaddress.ip_address(info[4][0].split("%")[0])):
                return False
        except ValueError:
            return False
    return bool(infos)


def _items(raw):
    items = raw.get("items") if isinstance(raw, dict) else None
    return [i for i in items if isinstance(i, dict)] if isinstance(items, list) else []


def parse_nodes(raw):
    nodes = []
    for item in _items(raw):
        meta, status = item.get("metadata") or {}, item.get("status") or {}
        conditions = {c.get("type"): c.get("status") for c in status.get("conditions") or [] if isinstance(c, dict)}
        labels = meta.get("labels") or {}
        roles = sorted(k.split("/", 1)[1] for k in labels if k.startswith("node-role.kubernetes.io/") and k.split("/", 1)[1])
        address = next((a.get("address") for a in status.get("addresses") or []
                        if isinstance(a, dict) and a.get("type") == "InternalIP"), None)
        pressure = [k for k in ("MemoryPressure", "DiskPressure", "PIDPressure") if conditions.get(k) == "True"]
        nodes.append({
            "name": str(meta.get("name") or ""),
            "ready": conditions.get("Ready") == "True",
            "roles": roles,
            "version": str((status.get("nodeInfo") or {}).get("kubeletVersion") or ""),
            "address": address,
            "pressure": pressure,
            "unschedulable": bool((item.get("spec") or {}).get("unschedulable")),
        })
    nodes.sort(key=lambda n: (n["ready"], n["name"]))
    return {"total": len(nodes), "ready": sum(1 for n in nodes if n["ready"]), "items": nodes[:MAX_ITEMS]}


def parse_pods(raw):
    """Pods that are not running well: pending/failed, or a container stuck waiting on a bad reason."""
    pods, bad = 0, []
    for item in _items(raw):
        pods += 1
        meta, status = item.get("metadata") or {}, item.get("status") or {}
        phase = status.get("phase")
        if phase == "Succeeded":
            continue
        reason = None
        for cs in (status.get("containerStatuses") or []) + (status.get("initContainerStatuses") or []):
            waiting = (cs.get("state") or {}).get("waiting") or {}
            if waiting.get("reason") in BAD_WAITING:
                reason = waiting["reason"]
                break
            term = (cs.get("state") or {}).get("terminated") or {}
            if term.get("exitCode") not in (None, 0) and phase != "Running":
                reason = term.get("reason") or "Error"
                break
        if reason is None and phase in ("Failed", "Unknown"):
            reason = status.get("reason") or phase
        if reason is None and phase == "Pending":
            reason = "Pending"
        if reason is None:
            continue
        restarts = sum(_int(cs.get("restartCount"), 0, 0) for cs in status.get("containerStatuses") or [])
        bad.append({"namespace": str(meta.get("namespace") or ""), "name": str(meta.get("name") or ""),
                    "reason": str(reason), "restarts": restarts})
    bad.sort(key=lambda p: (p["namespace"], p["name"]))
    return {"total": pods, "unhealthy": len(bad), "items": bad[:MAX_ITEMS]}


def parse_apps(raw):
    apps = []
    for item in _items(raw):
        meta, status = item.get("metadata") or {}, item.get("status") or {}
        dest = (item.get("spec") or {}).get("destination") or {}
        apps.append({
            "name": str(meta.get("name") or ""),
            "namespace": str(dest.get("namespace") or ""),
            "sync": str((status.get("sync") or {}).get("status") or "Unknown"),
            "health": str((status.get("health") or {}).get("status") or "Unknown"),
        })
    apps.sort(key=lambda a: (a["health"] == "Healthy" and a["sync"] == "Synced", a["name"]))
    healthy = sum(1 for a in apps if a["health"] == "Healthy" and a["sync"] == "Synced")
    return {"total": len(apps), "healthy": healthy, "items": [a for a in apps if not (a["health"] == "Healthy" and a["sync"] == "Synced")][:MAX_ITEMS]}


def parse_alerts(raw):
    """Firing, un-silenced alerts from an Alertmanager API v2 `/alerts` response."""
    firing = []
    for item in raw if isinstance(raw, list) else []:
        if not isinstance(item, dict):
            continue
        state = (item.get("status") or {}).get("state")
        if state not in (None, "active"):
            continue
        labels, notes = item.get("labels") or {}, item.get("annotations") or {}
        firing.append({
            "name": str(labels.get("alertname") or "alert"),
            "severity": str(labels.get("severity") or "none"),
            "summary": str(notes.get("summary") or notes.get("description") or ""),
        })
    order = {"critical": 0, "warning": 1}
    firing.sort(key=lambda a: (order.get(a["severity"], 2), a["name"]))
    return {"configured": True, "firing": len(firing), "items": firing[:MAX_ITEMS], "error": None}


def overall(state):
    """ok / degraded / down / offline for the headline dot."""
    if not state.get("reachable"):
        return "offline"
    nodes = state.get("nodes") or {}
    if nodes.get("total") and nodes.get("ready") == 0:
        return "down"
    alerts = state.get("alerts") or {}
    crit = any(a.get("severity") == "critical" for a in alerts.get("items") or [])
    unhealthy = (nodes.get("total", 0) - nodes.get("ready", 0)) or (state.get("pods") or {}).get("unhealthy") \
        or ((state.get("apps") or {}).get("total", 0) - (state.get("apps") or {}).get("healthy", 0)) \
        or alerts.get("firing")
    return "down" if crit else "degraded" if unhealthy else "ok"


class VitruvianCluster(Plugin):
    id = "vitruvian_cluster"
    name = "vitruvian_cluster.name"
    icon = "server"
    description = "vitruvian_cluster.description"
    category = "network"
    interval = DEFAULT_INTERVAL
    # Off until the owner turns it on: it runs kubectl with this Mac's kubeconfig.
    opt_in = True
    settings = [
        field("kubeconfig_context", "vitruvian_cluster.context", default="", help="vitruvian_cluster.context_help"),
        field("argocd_namespace", "vitruvian_cluster.argocd_namespace", default=DEFAULT_NAMESPACE),
        field("alertmanager_url", "vitruvian_cluster.alertmanager_url", default="",
              help="vitruvian_cluster.alertmanager_url_help"),
        field("kubectl_bin", "vitruvian_cluster.kubectl_bin", default="", advanced=True,
              help="vitruvian_cluster.kubectl_bin_help"),
        field("interval", "vitruvian_cluster.interval", kind="number", default=DEFAULT_INTERVAL, advanced=True,
              help="vitruvian_cluster.interval_help"),
    ]
    widgets = [
        dict(type="vitruvian_cluster.health", may=[], label="vitruvian_cluster.widget", icon="server", w=4, h=4,
             fields=[]),
    ]

    async def start(self):
        self._last = None
        self._next = 0.0
        self.problem = None

    def status(self):
        return self.error or self.problem

    def routes(self):
        return [("POST", "refresh", self.refresh_route)]

    def redact(self, key, value):
        """A view-only screen sees counts and health, not node names, addresses, namespaces or alert text."""
        if key != self.id or not isinstance(value, dict):
            return value
        out = dict(value, context="")
        nodes = dict(value.get("nodes") or {})
        nodes["items"] = [{"name": f"node-{i}", "ready": n.get("ready"), "roles": n.get("roles", []),
                           "pressure": n.get("pressure", [])} for i, n in enumerate(nodes.get("items") or [], 1)]
        pods = dict(value.get("pods") or {})
        pods["items"] = [{"name": "", "namespace": "", "reason": p.get("reason"), "restarts": p.get("restarts", 0)}
                         for p in pods.get("items") or []]
        apps = dict(value.get("apps") or {})
        apps["items"] = [{"name": a.get("name"), "namespace": "", "sync": a.get("sync"), "health": a.get("health")}
                         for a in apps.get("items") or []]
        alerts = dict(value.get("alerts") or {})
        alerts["items"] = [{"name": a.get("name"), "severity": a.get("severity"), "summary": ""}
                           for a in alerts.get("items") or []]
        return {**out, "nodes": nodes, "pods": pods, "apps": apps, "alerts": alerts}

    async def _kubectl(self, exe, resource, **kw):
        """(json, None) or (None, error code). Never raises."""
        try:
            argv = kubectl_args(exe, resource, context=(self.config.get("kubeconfig_context") or "").strip() or None, **kw)
        except ValueError as e:
            return None, f"bad_{e.args[0]}"
        try:
            proc = await asyncio.create_subprocess_exec(
                *argv, stdin=asyncio.subprocess.DEVNULL, stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.PIPE)
        except (OSError, ValueError):
            return None, "kubectl_missing"
        try:
            out, _ = await asyncio.wait_for(proc.communicate(), timeout=KUBECTL_TIMEOUT)
        except asyncio.TimeoutError:
            try:
                proc.kill()
                await proc.wait()
            except ProcessLookupError:
                pass
            return None, "timeout"
        if proc.returncode != 0:
            return None, "unreachable"
        try:
            return json.loads(out.decode("utf-8", "replace")), None
        except ValueError:
            return None, "bad_output"

    async def _alerts(self):
        url = validate_alertmanager_url(self.config.get("alertmanager_url"))
        if url is None:
            return {"configured": True, "firing": 0, "items": [], "error": "bad_url"}
        parts = urlsplit(url)
        port = parts.port or (443 if parts.scheme == "https" else 80)
        if not await asyncio.to_thread(_resolved_ok, parts.hostname, port):
            return {"configured": True, "firing": 0, "items": [], "error": "bad_url"}
        try:
            async with self.http.get(url, allow_redirects=False, timeout=aiohttp.ClientTimeout(total=ALERT_TIMEOUT),
                                     headers={"Accept": "application/json"}) as resp:
                if resp.status != 200:
                    return {"configured": True, "firing": 0, "items": [], "error": "unreachable"}
                body = await resp.content.read(MAX_ALERT_BYTES + 1)
            if len(body) > MAX_ALERT_BYTES:
                return {"configured": True, "firing": 0, "items": [], "error": "bad_output"}
            return parse_alerts(json.loads(body.decode("utf-8", "replace")))
        except asyncio.TimeoutError:
            return {"configured": True, "firing": 0, "items": [], "error": "timeout"}
        except ValueError:
            return {"configured": True, "firing": 0, "items": [], "error": "bad_output"}
        except Exception:
            return {"configured": True, "firing": 0, "items": [], "error": "unreachable"}

    async def _fetch(self):
        """One snapshot of the cluster. Failures become an `offline` state, never an exception."""
        state = {"updated_at": int(time.time()), "reachable": False, "error": None,
                 "context": (self.config.get("kubeconfig_context") or "").strip(),
                 "nodes": {"total": 0, "ready": 0, "items": []},
                 "pods": {"total": 0, "unhealthy": 0, "items": []},
                 "apps": {"total": 0, "healthy": 0, "items": []},
                 "alerts": {"configured": False, "firing": 0, "items": [], "error": None}}
        exe = kubectl_binary(self.config.get("kubectl_bin"))
        if not exe:
            state["error"] = "kubectl_missing"
        else:
            namespace = (self.config.get("argocd_namespace") or DEFAULT_NAMESPACE).strip()
            nodes, error = await self._kubectl(exe, "nodes")
            if error:
                state["error"] = error
            else:
                state["reachable"] = True
                state["nodes"] = parse_nodes(nodes)
                pods, _ = await self._kubectl(exe, "pods", all_namespaces=True)
                if pods is not None:
                    state["pods"] = parse_pods(pods)
                apps, _ = await self._kubectl(exe, "applications.argoproj.io", namespace=namespace)
                if apps is not None:
                    state["apps"] = parse_apps(apps)
        if str(self.config.get("alertmanager_url") or "").strip():
            state["alerts"] = await self._alerts()
        state["status"] = overall(state)
        return state

    def _publish_state(self, state):
        self.problem = self.t(f"vitruvian_cluster.error_{state['error']}") if state.get("error") else None
        comparable = {k: v for k, v in state.items() if k != "updated_at"}
        if self._last is None or comparable != {k: v for k, v in self._last.items() if k != "updated_at"}:
            self._last = state
            self.publish(state)

    async def poll(self):
        every = max(MIN_INTERVAL, _int(self.config.get("interval"), DEFAULT_INTERVAL))
        now = time.monotonic()
        if now < self._next:
            return
        self._next = now + every
        self._publish_state(await self._fetch())

    async def refresh_route(self, req):
        origin = req.headers.get("Origin")
        if origin and origin != f"http://{req.host}":
            raise web.HTTPForbidden()
        if req.get("role") not in ("admin", "control"):
            raise web.HTTPForbidden()
        state = await self._fetch()
        self._next = time.monotonic() + max(MIN_INTERVAL, _int(self.config.get("interval"), DEFAULT_INTERVAL))
        self._publish_state(state)
        return web.json_response({"ok": bool(state.get("reachable"))})
