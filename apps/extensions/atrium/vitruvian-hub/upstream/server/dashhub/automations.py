import asyncio
import datetime
import time
import traceback
from collections import deque

from .deck import checks
from .logic import resolve, test_all

START_DELAY = 3
HISTORY = 60


def _at(text):
    hour, _, minute = str(text).partition(":")
    return (
        (int(hour), int(minute))
        if hour.strip().isdigit() and minute.strip().isdigit()
        else None
    )


def _number(value, default=0.0):
    try:
        return max(float(value), 0.0)
    except (TypeError, ValueError):
        return default


class Automations:
    def __init__(self, host):
        self.host = host
        self.task = None
        self.running = {}
        self.history = deque(maxlen=HISTORY)
        self.last = {}
        self.armed, self.since, self.seen, self.due, self.rang = {}, {}, {}, {}, {}

    def start(self):
        self.task = asyncio.create_task(self._loop())

    async def stop(self):
        for task in [self.task, *self.running.values()]:
            if task:
                task.cancel()

    def find(self, aid):
        return next(
            (a for a in self.host.deck.get("automations", []) if a.get("id") == aid),
            None,
        )

    def activity(self):
        return {"runs": list(reversed(self.history)), "running": list(self.running)}

    def launch(self, auto):
        aid = auto.get("id")
        if aid in self.running or not self._allowed(auto):
            return False
        task = asyncio.create_task(self.run(auto, "trigger"))
        self.running[aid] = task
        task.add_done_callback(lambda _: self.running.pop(aid, None))
        return True

    def _allowed(self, auto):
        only = auto.get("only") or {}
        if only.get("conds") and not test_all(
            self.host.state, only["conds"], only.get("join")
        ):
            return False
        last = self.last.get(auto.get("id"))
        return not last or time.time() - last >= _number(auto.get("cooldown"))

    async def run(self, auto, source):
        aid, name = auto.get("id"), auto.get("name") or auto.get("id")
        self.last[aid] = started = time.time()
        out = {"client": [], "errors": []}
        try:
            out = await self.host.run(auto.get("actions"))
        except Exception:
            out["errors"].append(traceback.format_exc(limit=2).strip().splitlines()[-1])
            print(f'Automation "{name}" failed:\n{traceback.format_exc()}', flush=True)
        for error in out["errors"]:
            print(f'Automation "{name}": {error}', flush=True)
        self.history.append(
            {
                "id": aid,
                "name": name,
                "at": started,
                "ms": round((time.time() - started) * 1000),
                "source": source,
                "errors": out["errors"][:5],
            }
        )
        return out

    async def _loop(self):
        await asyncio.sleep(START_DELAY)
        for auto in self.host.deck.get("automations", []):
            if (
                auto.get("enabled", True)
                and auto.get("trigger", {}).get("kind") == "start"
            ):
                self.launch(auto)
        minute = None
        while True:
            now = datetime.datetime.now()
            new_minute = now.strftime("%Y-%m-%d %H:%M") != minute
            minute = now.strftime("%Y-%m-%d %H:%M")
            for auto in list(self.host.deck.get("automations", [])):
                try:
                    self._check(auto, now, new_minute, time.monotonic())
                except Exception as e:
                    print(
                        f'Automation "{auto.get("name")}" is unreadable: {e!r}',
                        flush=True,
                    )
            await asyncio.sleep(checks(self.host.deck)["automations"])

    def _check(self, auto, now, new_minute, mono):
        trigger, on, aid = (
            auto.get("trigger", {}),
            auto.get("enabled", True),
            auto["id"],
        )
        kind = trigger.get("kind")
        if kind == "when":
            true = test_all(self.host.state, trigger.get("conds"), trigger.get("join"))
            if not true or not on:
                self.armed[aid] = not true
                self.since.pop(aid, None)
            elif self.armed.get(aid) and mono - self.since.setdefault(
                aid, mono
            ) >= _number(trigger.get("hold")):
                self.armed[aid] = False
                self.launch(auto)
        elif kind == "change":
            # shortcut: polled at the check speed (every 0.5 to 3 s), so a value that flips and flips back in between is missed. Hook set_state if that matters.
            value = (
                resolve(self.host.state, trigger.get("path", ""))
                if trigger.get("path")
                else None
            )
            key = (trigger.get("path"), value)
            before = self.seen.get(aid)
            self.seen[aid] = key
            if on and before and before[0] == key[0] and before[1] != value:
                self.launch(auto)
        elif kind == "interval":
            every = max(_number(trigger.get("every"), 15), 1) * 60
            plan = self.due.get(aid)
            if not on or not plan or plan[0] != every:
                self.due[aid] = (every, mono + every)
            elif mono >= plan[1]:
                self.due[aid] = (every, mono + every)
                self.launch(auto)
        elif kind == "timer":
            wanted, at = trigger.get("timer"), time.time() * 1000
            done = {
                (wid, run["ends"])
                for wid, run in (self.host.state.get("timer") or {}).items()
                if run.get("ends")
                and run.get("since") is not None
                and run["ends"] <= at
                and (not wanted or wid == wanted)
            }
            before = self.rang.get(aid)
            self.rang[aid] = done
            # The first look only remembers: a timer that ended while DashHub was off does not fire late.
            if on and before is not None and done - before:
                self.launch(auto)
        elif (
            kind == "time"
            and on
            and new_minute
            and _at(trigger.get("at")) == (now.hour, now.minute)
        ):
            days = {str(d) for d in trigger.get("days") or []}
            if not days or str(now.isoweekday()) in days:
                self.launch(auto)
