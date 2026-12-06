import json
import sys

ACTIONS = ("check", "install", "automatic")


class Updates:
    def __init__(self, managed, notify, write=None):
        self.managed = managed
        self.notify = notify
        self.write = write or (
            lambda line: print(line, file=sys.__stdout__, flush=True)
        )
        self.state = {
            "supported": False,
            "status": "unsupported",
            "reason": "starting" if managed else "unmanaged",
        }

    def snapshot(self):
        return self.state

    def receive(self, raw):
        try:
            state = json.loads(raw)
        except ValueError:
            return
        if not isinstance(state, dict) or not isinstance(state.get("status"), str):
            return
        before = self.state.get("status")
        self.state = state
        if state["status"] == "ready" and before != "ready" and state.get("latest"):
            self.notify(str(state["latest"]))

    def request(self, action, value=None):
        if not self.managed or action not in ACTIONS:
            return False
        line = {"event": "update", "action": action}
        if action == "automatic":
            line["value"] = bool(value)
        self.write("DASHHUB " + json.dumps(line))
        return True
