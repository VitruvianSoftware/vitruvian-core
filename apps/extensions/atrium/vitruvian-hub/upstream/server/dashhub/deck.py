import uuid

from . import i18n
from .paths import DATA, read_json, write_json

FILE = DATA / "deck.json"
DEFAULT_IDLE = {"seconds": 90, "level": 0.6, "wake_only": False}
CHECKS = {
    "light": {"automations": 3, "system": 5},
    "balanced": {"automations": 1, "system": 2},
    "fast": {"automations": 0.5, "system": 1},
}


def checks(cfg):
    return CHECKS.get(cfg.get("checks"), CHECKS["balanced"])


def poll_every(cfg, interval):
    return (
        max(interval, min(interval * 2, 60))
        if cfg.get("checks") == "light"
        else interval
    )


def new_id():
    return uuid.uuid4().hex[:8]


def load():
    cfg = read_json(FILE, None)
    if not cfg:
        cfg = empty()
        save(cfg)
    return clean(cfg)


def save(cfg):
    write_json(FILE, cfg)


SOUND_EVENTS = ("notify", "attention", "done", "error")


def backup(cfg):
    """Keep the deck that is about to be replaced, so a ready-made deck never loses the owner's own."""
    write_json(FILE.with_name("deck.backup.json"), cfg)


def clean(cfg):
    if (
        not isinstance(cfg, dict)
        or not isinstance(cfg.get("pages"), list)
        or not cfg["pages"]
    ):
        raise ValueError(i18n.t("core.you_need_at_least_one_page"))
    cfg.setdefault("theme", {}).setdefault("accent", "#6b1a22")
    idle = cfg.setdefault("idle", {})
    for key, value in DEFAULT_IDLE.items():
        idle.setdefault(key, value)
    if cfg.get("checks") not in CHECKS:
        cfg.pop("checks", None)
    sounds = cfg.get("sounds")
    cfg["sounds"] = {
        k: v
        for k, v in (sounds if isinstance(sounds, dict) else {}).items()
        if k in ("where", *SOUND_EVENTS) and isinstance(v, str) and len(v) <= 200
    }
    for page in cfg["pages"]:
        page.setdefault("id", new_id())
        page.setdefault("name", i18n.t("core.page"))
        page.setdefault("icon", "grid")
        page.setdefault("cols", 8)
        page.setdefault("rows", 5)
        for widget in page.setdefault("widgets", []):
            widget.setdefault("id", new_id())
    _profiles(cfg)
    if "defaultProfile" in cfg and cfg["defaultProfile"] not in [
        p["id"] for p in cfg["profiles"]
    ]:
        cfg.pop("defaultProfile")
    _sequences(cfg)
    autos = cfg.get("automations")
    cfg["automations"] = (
        [a for a in autos if isinstance(a, dict)] if isinstance(autos, list) else []
    )
    for auto in cfg["automations"]:
        auto.setdefault("id", new_id())
        auto.setdefault("name", i18n.t("core.automation"))
        auto.setdefault("enabled", True)
        if not isinstance(auto.get("trigger"), dict):
            auto["trigger"] = {}
        auto["trigger"].setdefault("kind", "time")
        auto.setdefault("actions", [])
    return cfg


def profile_trigger(profile):
    trigger = profile.get("trigger")
    return (
        trigger
        if trigger in ("foreground", "fullscreen", "launch", "manual")
        else "foreground"
    )


def _profiles(cfg):
    pages = {page["id"] for page in cfg["pages"]}
    raw = cfg.get("profiles")
    cfg["profiles"] = (
        [p for p in raw if isinstance(p, dict)] if isinstance(raw, list) else []
    )
    for profile in cfg["profiles"]:
        profile.setdefault("id", new_id())
        profile.setdefault("name", i18n.t("core.profile"))
        profile.setdefault("icon", "layers")
        shown = profile.get("pages")
        profile["pages"] = (
            [pid for pid in shown if pid in pages] if isinstance(shown, list) else []
        )
        if profile.get("defaultPage") not in profile["pages"]:
            profile.pop("defaultPage", None)
        for key in ("apps", "exclude"):
            apps = profile.get(key)
            profile[key] = (
                [str(a).strip().lower()[:120] for a in apps if str(a).strip()][:20]
                if isinstance(apps, list)
                else []
            )
        profile["anyFullscreen"] = profile.get("anyFullscreen") is True
        profile["immersive"] = profile.get("immersive") is True
        only = profile.get("only") if isinstance(profile.get("only"), dict) else {}
        conds = (
            [
                c
                for c in only.get("conds", [])
                if isinstance(c, dict) and isinstance(c.get("path"), str) and c["path"]
            ]
            if isinstance(only.get("conds"), list)
            else []
        )
        if conds:
            profile["only"] = {
                "conds": conds[:8],
                "join": "or" if only.get("join") == "or" else "and",
            }
        else:
            profile.pop("only", None)
        profile["trigger"] = profile_trigger(profile)


def _sequences(cfg):
    raw = cfg.get("sequences")
    cfg["sequences"] = (
        [s for s in raw if isinstance(s, dict)] if isinstance(raw, list) else []
    )
    for seq in cfg["sequences"]:
        seq.setdefault("id", new_id())
        seq.setdefault("name", i18n.t("core.sequence"))
        if not isinstance(seq.get("actions"), list):
            seq["actions"] = []
    cycle = sequence_cycle(cfg)
    if cycle:
        raise ValueError(i18n.t("core.sequence_calls_itself", name=cycle))


def walk(actions):
    """Every action in a list, nested ones included (If branches, Else, Repeat)."""
    for a in actions or []:
        if not isinstance(a, dict):
            continue
        yield a
        for key in ("then", "else", "actions"):
            yield from walk(a.get(key))
        for branch in a.get("branches") or []:
            if isinstance(branch, dict):
                yield from walk(branch.get("then"))


def sequence_cycle(cfg):
    """Name of a sequence that ends up calling itself, or None."""
    calls = {
        s["id"]: {
            a.get("sequence") for a in walk(s["actions"]) if a.get("do") == "flow.call"
        }
        for s in cfg["sequences"]
    }
    names = {s["id"]: s["name"] for s in cfg["sequences"]}
    done, path = set(), []

    def visit(sid):
        if sid in path:
            return names[sid]
        if sid in done or sid not in calls:
            return None
        path.append(sid)
        for nxt in calls[sid]:
            found = visit(nxt)
            if found:
                return found
        path.pop()
        done.add(sid)
        return None

    return next((found for sid in calls if (found := visit(sid))), None)


def find(cfg, wid):
    for page in cfg["pages"]:
        for widget in page["widgets"]:
            if widget["id"] == wid:
                return widget
    return None


def all_actions(cfg):
    for page in cfg["pages"]:
        for widget in page["widgets"]:
            for key in ("actions", "holdActions", "doubleActions"):
                yield from walk(widget.get(key))
    for auto in cfg.get("automations", []):
        yield from walk(auto.get("actions"))
    for seq in cfg.get("sequences", []):
        yield from walk(seq.get("actions"))


def page(name, icon, widgets=()):
    return {
        "id": new_id(),
        "name": i18n.t(name),
        "icon": icon,
        "cols": 8,
        "rows": 5,
        "widgets": [w for w in widgets if w is not None],
    }


def empty():
    return {
        "theme": {"accent": "#6b1a22"},
        "idle": DEFAULT_IDLE.copy(),
        "pages": [page("core.page", "grid")],
        "profiles": [],
        "sequences": [],
        "automations": [],
    }
