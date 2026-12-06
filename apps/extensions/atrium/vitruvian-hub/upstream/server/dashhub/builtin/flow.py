import asyncio

from .. import i18n
from ..api import Plugin, action, button, field
from ..logic import convert, render, test_all

OP_LABELS = [
    ["true", "core.is_true"],
    ["false", "core.is_false"],
    ["==", "core.equals"],
    ["!=", "core.is_not_equal_to"],
    [">", "core.is_greater_than"],
    ["<", "core.is_less_than"],
    [">=", "core.is_at_least"],
    ["<=", "core.is_at_most"],
    ["contains", "core.contains"],
]


class Flow(Plugin):
    id = "flow"
    name = "core.flow"
    icon = "branch"
    description = "core.conditions_delays_loops_variables_and_page"
    presets = [
        button("core.next_page", "chevron-right", "flow.page", page="next"),
        button("core.previous_page", "chevron-left", "flow.page", page="prev"),
        button("core.go_to_page", "layers", "flow.page", page=""),
    ]

    @action(
        "if",
        "core.if_else",
        icon="branch",
        fields=[
            field(
                "branches",
                "core.if_else_if",
                kind="branches",
                choices=OP_LABELS,
                default=[{"join": "and", "conds": [], "then": []}],
            ),
            field("else", "core.else", kind="actions"),
        ],
    )
    async def if_(
        self, branches=None, path="", op="true", value=None, then=None, **rest
    ):
        if branches is None:
            branches = [
                {"conds": [{"path": path, "op": op, "value": value}], "then": then}
            ]
        state = self.host.state
        chosen = next(
            (
                b.get("then")
                for b in branches
                if isinstance(b, dict)
                and test_all(state, b.get("conds"), b.get("join"))
            ),
            rest.get("else"),
        )
        return await self.host.run(chosen or [])

    if_._dh["legacy"] = ["path", "op", "value", "then"]

    @action(
        "repeat",
        "core.repeat",
        icon="repeat",
        fields=[
            field("times", "core.number_of_times", kind="number", default=2),
            field("actions", "core.actions", kind="actions"),
        ],
    )
    async def repeat(self, times=2, actions=None):
        out = {"client": [], "errors": []}
        for _ in range(min(max(int(float(times or 1)), 1), 50)):
            result = await self.host.run(actions or [])
            out["client"] += result["client"]
            out["errors"] += result["errors"]
        return out

    @action(
        "set",
        "core.set_a_variable",
        icon="variable",
        fields=[
            field("name", "core.variable"),
            field(
                "op",
                "core.operation",
                kind="select",
                default="set",
                choices=[
                    ["set", "core.set_to_value"],
                    ["toggle", "core.toggle_true_or_false"],
                    ["add", "core.add"],
                ],
            ),
            field("value", "core.value", help="core.not_needed_for_toggle_use_a"),
        ],
    )
    def set_(self, name="", op="set", value=""):
        name = str(name).strip()
        if not name:
            raise ValueError(i18n.t("core.missing_variable_name"))
        current = self.host.state["vars"].get(name)
        if op == "toggle":
            new = not current
        elif op == "add":
            step = convert(value if value not in (None, "") else "1")
            if isinstance(step, bool) or not isinstance(step, (int, float)):
                raise ValueError(i18n.t("core.the_value_to_add_must_be"))
            new = (
                current
                if isinstance(current, (int, float)) and not isinstance(current, bool)
                else 0
            ) + step
        else:
            new = (
                convert(render(value, self.host.state))
                if isinstance(value, str)
                else convert(value)
            )
        self.host.set_var(name, new)

    @action(
        "delay",
        "core.wait",
        icon="clock",
        fields=[
            field("ms", "core.duration_in_milliseconds", kind="number", default=500)
        ],
    )
    async def delay(self, ms=500):
        await asyncio.sleep(min(max(float(ms), 0), 10000) / 1000)

    @action(
        "notify",
        "core.show_a_notification_on_the_hub",
        icon="bell",
        fields=[
            field("title", "core.title", default=""),
            field(
                "body",
                "core.message",
                kind="textarea",
                help="core.use_a_value_in_braces",
            ),
        ],
    )
    def notify(self, title="", body=""):
        state = self.host.state
        self.host.notify(
            "DashHub", render(title, state) or "DashHub", render(body, state)
        )

    @action(
        "page",
        "core.go_to_page",
        icon="layers",
        fields=[field("page", "core.page", kind="page")],
    )
    def page(self, page=None):
        return {"client": [{"do": "flow.page", "page": page}]}

    @action(
        "call",
        "core.run_a_sequence",
        icon="play",
        fields=[
            field(
                "sequence", "core.sequence", kind="remote", url="/api/admin/sequences"
            ),
        ],
    )
    async def call(self, sequence=""):
        found = next(
            (s for s in self.host.deck.get("sequences", []) if s["id"] == sequence),
            None,
        )
        if not found:
            raise ValueError(i18n.t("core.this_sequence_no_longer_exists"))
        return await self.host.run(found["actions"])

    # Starts it as its own trigger would, without waiting: its Only if and cooldown apply, and an automation that is already running is left alone, so two automations starting each other can't loop.
    @action(
        "automation",
        "core.run_an_automation",
        icon="bolt",
        fields=[
            field(
                "automation",
                "core.automation",
                kind="remote",
                url="/api/admin/automation-choices",
            ),
        ],
    )
    def automation(self, automation=""):
        autos = getattr(self.host, "automations", None)
        found = autos and autos.find(automation)
        if not found:
            raise ValueError(i18n.t("core.this_automation_no_longer_exists"))
        autos.launch(found)
