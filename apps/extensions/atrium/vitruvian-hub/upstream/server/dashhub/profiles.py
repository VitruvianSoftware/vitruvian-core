import copy
import re
import time
from urllib.parse import parse_qsl, urlencode, urlsplit, urlunsplit

from . import i18n
from .deck import new_id, profile_trigger, walk

FORMAT = "dashhub.profile"
VERSION = 1
MAX_PAGES = 30
MAX_WIDGETS = 400
SENSITIVE = {
    "windows.command",
    "windows.open",
    "windows.app",
    "windows.power",
    "windows.lock",
    "windows.sleep",
    "windows.close_window",
    "windows.recycle",
    "keyboard.text",
    "keyboard.hotkey",
    "http.request",
    "http.get_json",
    "network.wake",
    "youtube.chat",
    "twitch.chat",
    "twitch.announce",
    "twitch.raid",
    "twitch.ad",
    "twitch.shoutout",
    "twitch.title",
    "twitch.category",
}
SENSITIVE_PLUGINS = {"homeassistant", "googlehome"}
SECRET_KEY = re.compile(r"token|secret|pass|auth|key|sig|session|cookie", re.I)
GESTURES = ("actions", "holdActions", "doubleActions")


def _plugin_of(do):
    return str(do or "").split(".")[0]


def _widget_actions(widget):
    for key in GESTURES:
        yield from walk(widget.get(key))


def _scrub_url(url):
    if not isinstance(url, str) or "?" not in url:
        return url
    parts = urlsplit(url)
    query = [
        (k, "" if SECRET_KEY.search(k) else v)
        for k, v in parse_qsl(parts.query, keep_blank_values=True)
    ]
    return urlunsplit(
        parts._replace(query=urlencode(query), netloc=parts.netloc.rsplit("@", 1)[-1])
    )


def _scrub(action, secret_fields):
    for key in secret_fields.get(action.get("do"), ()):
        action.pop(key, None)
    if action.get("do") == "http.request":
        action.pop("headers", None)
        action["url"] = _scrub_url(action.get("url"))


def _secret_fields(host):
    out = {}
    for plugin in host.plugins.values():
        for key, (meta, _) in plugin.declared("action").items():
            secret = [f["key"] for f in meta["fields"] if f.get("kind") == "secret"]
            if secret:
                out[f"{plugin.id}.{key}"] = secret
    return out


def export(cfg, host, profile_id=None):
    profile = next((p for p in cfg.get("profiles", []) if p["id"] == profile_id), None)
    if profile_id and not profile:
        raise KeyError(profile_id)
    ids = set(profile["pages"]) if profile else {p["id"] for p in cfg["pages"]}
    pages = copy.deepcopy([p for p in cfg["pages"] if p["id"] in ids])
    secret = _secret_fields(host)
    sequences, wanted = {s["id"]: s for s in cfg.get("sequences", [])}, set()

    def calls(actions):
        for a in walk(actions):
            if (
                a.get("do") == "flow.call"
                and a.get("sequence") in sequences
                and a["sequence"] not in wanted
            ):
                wanted.add(a["sequence"])
                calls(sequences[a["sequence"]]["actions"])

    for page in pages:
        for widget in page["widgets"]:
            calls([a for key in GESTURES for a in widget.get(key) or []])
    chosen = copy.deepcopy([s for s in cfg.get("sequences", []) if s["id"] in wanted])
    needs = set()
    for page in pages:
        for widget in page["widgets"]:
            if "." in widget.get("type", ""):
                needs.add(_plugin_of(widget["type"]))
            if widget.get("control"):
                needs.add(_plugin_of(widget["control"]))
            for a in _widget_actions(widget):
                needs.add(_plugin_of(a.get("do")))
                _scrub(a, secret)
    for seq in chosen:
        for a in walk(seq["actions"]):
            needs.add(_plugin_of(a.get("do")))
            _scrub(a, secret)
    builtin = {p.id for p in host.plugins.values() if p.builtin}
    return {
        "format": FORMAT,
        "version": VERSION,
        "exported": time.strftime("%Y-%m-%dT%H:%M:%S"),
        "profile": {
            **{
                k: profile[k]
                for k in (
                    "name",
                    "icon",
                    "apps",
                    "exclude",
                    "anyFullscreen",
                    "immersive",
                )
            },
            "trigger": profile_trigger(profile),
            **({"only": profile["only"]} if profile.get("only") else {}),
            "defaultPage": profile.get("defaultPage"),
        }
        if profile
        else {
            "name": i18n.t("core.all_pages"),
            "icon": "layers",
            "apps": [],
            "trigger": "manual",
        },
        "pages": pages,
        "sequences": chosen,
        "requires": sorted(needs - builtin - {""}),
    }


def _read(data):
    if not isinstance(data, dict):
        raise ValueError(i18n.t("core.this_file_isnt_a_dashhub_profile"))
    if data.get("format") == FORMAT:
        if not isinstance(data.get("version"), int) or data["version"] > VERSION:
            raise ValueError(i18n.t("core.this_profile_comes_from_a_newer"))
        profile = data.get("profile") if isinstance(data.get("profile"), dict) else {}
        automations = []
    elif isinstance(data.get("pages"), list):
        profile, automations = (
            {},
            [a for a in data.get("automations") or [] if isinstance(a, dict)],
        )
    else:
        raise ValueError(i18n.t("core.this_file_isnt_a_dashhub_profile"))
    pages = [
        p
        for p in data.get("pages") or []
        if isinstance(p, dict) and isinstance(p.get("widgets", []), list)
    ]
    if not pages:
        raise ValueError(i18n.t("core.this_file_has_no_page"))
    if (
        len(pages) > MAX_PAGES
        or sum(len(p.get("widgets") or []) for p in pages) > MAX_WIDGETS
    ):
        raise ValueError(i18n.t("core.this_file_is_too_large"))
    sequences = [s for s in data.get("sequences") or [] if isinstance(s, dict)]
    return (
        profile,
        copy.deepcopy(pages),
        copy.deepcopy(sequences),
        copy.deepcopy(automations),
    )


def _available(host):
    return {p.id for p in host.plugins.values() if host.enabled(p)}


def _sensitive(do):
    return do in SENSITIVE or _plugin_of(do) in SENSITIVE_PLUGINS


def _review(action, have):
    do = action.get("do")
    return _sensitive(do) or (_plugin_of(do) not in have and do != "flow.call")


def _review_widget(widget, host):
    """True when a widget calls sensitive actions by itself (not through its own action lists), or comes from a missing extension."""
    wtype = str(widget.get("type", ""))
    if widget.get("control") and _sensitive(widget["control"]):
        return True
    if "." not in wtype:
        return False
    meta = host.widget_meta(wtype)
    if meta is None:
        return True
    may = (
        meta["may"]
        if "may" in meta
        else [
            f"{_plugin_of(wtype)}.{k}"
            for k in host.plugins[_plugin_of(wtype)].declared("action")
        ]
    )
    return any(_sensitive(do) for do in may)


def preview(data, host):
    profile, pages, sequences, automations = _read(data)
    have = _available(host)
    needs, review = set(), []
    lists = [
        (
            page.get("name") or "",
            w.get("label") or w.get("type", ""),
            list(_widget_actions(w)),
        )
        for page in pages
        for w in page.get("widgets") or []
        if isinstance(w, dict)
    ]
    lists += [
        ("", s.get("name") or "", list(walk(s.get("actions")))) for s in sequences
    ]
    for page in pages:
        for w in page.get("widgets") or []:
            if isinstance(w, dict) and "." in str(w.get("type", "")):
                needs.add(_plugin_of(w["type"]))
            if isinstance(w, dict) and w.get("control"):
                needs.add(_plugin_of(w["control"]))
    for where, what, actions in lists:
        for a in actions:
            needs.add(_plugin_of(a.get("do")))
            if _review(a, have):
                review.append(
                    {"page": where, "item": what, "action": str(a.get("do") or "")}
                )
    review += [
        {
            "page": page.get("name") or "",
            "item": w.get("label") or w.get("type", ""),
            "action": str(w.get("type", "")),
        }
        for page in pages
        for w in page.get("widgets") or []
        if isinstance(w, dict) and _review_widget(w, host)
    ]
    builtin = {p.id for p in host.plugins.values() if p.builtin}
    needs -= builtin | {""}
    return {
        "name": str(profile.get("name") or i18n.t("core.imported_profile"))[:60],
        "pages": [
            {"name": str(p.get("name") or ""), "widgets": len(p.get("widgets") or [])}
            for p in pages
        ],
        "sequences": [str(s.get("name") or "") for s in sequences],
        "automations": len(automations),
        "requires": sorted(needs),
        "missing": sorted(needs - have),
        "review": review[:100],
        "legacy": data.get("format") != FORMAT,
    }


def apply(cfg, data, host):
    profile, pages, sequences, automations = _read(data)
    have = _available(host)
    seq_ids = {}
    for seq in sequences:
        seq_ids[seq.get("id")] = new_id()
    for seq in sequences:
        seq["id"] = seq_ids[seq.get("id")]
        seq["actions"] = (
            seq.get("actions") if isinstance(seq.get("actions"), list) else []
        )

    marked = []

    def mark(actions):
        for a in walk(actions):
            if a.get("do") == "flow.call":
                a["sequence"] = seq_ids.get(a.get("sequence"), a.get("sequence"))
            if _review(a, have):
                a["off"] = True
                a["review"] = True
                marked.append(a)

    old_ids = [page.get("id") for page in pages]
    page_ids = []
    for page in pages:
        page["id"] = new_id()
        page_ids.append(page["id"])
        page["widgets"] = [w for w in page.get("widgets") or [] if isinstance(w, dict)]
        for w in page["widgets"]:
            w["id"] = new_id()
            w.pop("review", None)
            if _review_widget(w, host):
                w["review"] = True
                marked.append(w)
            for key in GESTURES:
                mark(w.get(key))
    for seq in sequences:
        mark(seq["actions"])
    for auto in automations:
        auto["id"] = new_id()
        auto["enabled"] = False
        auto["review"] = True
        mark(auto.get("actions"))
    new = {
        "id": new_id(),
        "name": str(profile.get("name") or i18n.t("core.imported_profile"))[:60],
        "icon": str(profile.get("icon") or "layers")[:40],
        "pages": page_ids,
        **{
            k: [
                str(a).lower()[:120] for a in profile.get(k) or [] if isinstance(a, str)
            ][:20]
            for k in ("apps", "exclude")
        },
        "anyFullscreen": profile.get("anyFullscreen") is True,
        "immersive": profile.get("immersive") is True,
        "trigger": profile_trigger(profile),
        **({"only": profile["only"]} if isinstance(profile.get("only"), dict) else {}),
        **({"review": True} if marked else {}),
    }
    default = profile.get("defaultPage")
    if default and default in old_ids:
        new["defaultPage"] = page_ids[old_ids.index(default)]
    cfg["pages"] += pages
    cfg.setdefault("sequences", []).extend(sequences)
    cfg.setdefault("automations", []).extend(automations)
    cfg.setdefault("profiles", []).append(new)
    return new["id"]
