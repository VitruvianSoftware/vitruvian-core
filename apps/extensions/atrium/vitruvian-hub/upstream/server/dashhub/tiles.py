"""A stack holds widgets of its own in one slot of a page. Whatever reaches a page's widgets reaches these through here."""

STACK = "stack"


def of(page):
    for widget in (page.get("widgets") or ()) if isinstance(page, dict) else ():
        if isinstance(widget, dict):
            yield widget
            if widget.get("type") == STACK and isinstance(widget.get("children"), list):
                yield from (child for child in widget["children"] if isinstance(child, dict))


def every(cfg):
    pages = cfg.get("pages") if isinstance(cfg, dict) else None
    for page in pages if isinstance(pages, list) else ():
        yield from of(page)
