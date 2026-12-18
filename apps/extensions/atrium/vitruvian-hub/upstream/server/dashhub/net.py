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

"""Shared cached TLS contexts, env-only urllib proxy handling, and aiohttp sessions."""

import base64
import functools
import socket
import ssl
import urllib.parse
import urllib.request


@functools.lru_cache(maxsize=16)
def _ssl_context(cafile: str | None, alpn: tuple[str, ...] | None, insecure: bool) -> ssl.SSLContext:
    if insecure:
        if cafile or alpn:
            raise ValueError("insecure SSL context does not accept cafile or alpn")
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        ctx.check_hostname = False
        ctx.verify_mode = ssl.CERT_NONE
        return ctx
    ctx = ssl.create_default_context(cafile=cafile)
    if alpn:
        ctx.set_alpn_protocols(list(alpn))
    return ctx


def ssl_context(*, cafile=None, alpn=None, insecure=False) -> ssl.SSLContext:
    """Return a cached SSLContext. Callers must treat the returned context as immutable."""
    alpn_key = tuple(alpn) if alpn else None
    return _ssl_context(cafile, alpn_key, bool(insecure))


def _env_proxies() -> dict[str, str]:
    proxies = urllib.request.getproxies_environment()
    if "all" in proxies:
        proxies.setdefault("http", proxies["all"])
        proxies.setdefault("https", proxies["all"])
    return proxies


def _parse_proxy_url(proxy: str) -> tuple[str | None, str | None, str | None, str]:
    parsed = urllib.parse.urlsplit(proxy if "://" in proxy else f"//{proxy}", scheme="")
    hostport = parsed.netloc
    if "@" in hostport:
        hostport = hostport.rsplit("@", 1)[1]
    if not hostport:
        hostport = parsed.path
    return (parsed.scheme or None), parsed.username, parsed.password, hostport


class _EnvProxyHandler(urllib.request.ProxyHandler):
    """ProxyHandler that reads only env vars and never calls macOS _scproxy."""

    def proxy_open(self, req, proxy, type):
        orig_type = req.type
        proxy_type, user, password, hostport = _parse_proxy_url(proxy)
        if proxy_type is None:
            proxy_type = orig_type

        if req.host and urllib.request.proxy_bypass_environment(req.host, self.proxies):
            return None

        if user and password:
            creds = f"{urllib.parse.unquote(user)}:{urllib.parse.unquote(password)}"
            req.add_header("Proxy-authorization", "Basic " + base64.b64encode(creds.encode()).decode("ascii"))

        req.set_proxy(urllib.parse.unquote(hostport), proxy_type)
        if orig_type == proxy_type or orig_type == "https":
            return None
        return self.parent.open(req, timeout=req.timeout)


@functools.lru_cache(maxsize=8)
def _opener_for(proxies_items: tuple[tuple[str, str], ...], cafile: str | None) -> urllib.request.OpenerDirector:
    return urllib.request.build_opener(
        _EnvProxyHandler(dict(proxies_items)),
        urllib.request.HTTPSHandler(context=ssl_context(cafile=cafile)),
    )


def urlopen(url, data=None, timeout=socket._GLOBAL_DEFAULT_TIMEOUT, *, cafile=None):
    """Open URL using a cached SSLContext and env-only proxies (never macOS _scproxy)."""
    proxies_items = tuple(sorted(_env_proxies().items()))
    return _opener_for(proxies_items, cafile).open(url, data, timeout)


def client_session(**kwargs):
    """Create an aiohttp.ClientSession sharing the cached default SSLContext."""
    import aiohttp

    if "connector" not in kwargs and callable(getattr(aiohttp, "TCPConnector", None)):
        kwargs["connector"] = aiohttp.TCPConnector(ssl=ssl_context())
    return aiohttp.ClientSession(**kwargs)
