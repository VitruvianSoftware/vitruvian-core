/**
 * Copyright (c) 2026 VitruvianSoftware
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy
 * of this software and associated documentation files (the "Software"), to deal
 * in the Software without restriction, including without limitation the rights
 * to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 * copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in
 * all copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 * OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 * SOFTWARE.
 */

/* global document, fetch */

const $ = (id) => document.getElementById(id);

let currentVIN = "";
let pendingSensitive = null;
let busy = false;

function showError(msg) {
  const el = $("error-banner");
  el.textContent = msg || "";
  el.hidden = !msg;
}

function showNotice(msg) {
  const el = $("notice");
  el.textContent = msg || "";
  el.hidden = !msg;
}

function setBusy(next) {
  busy = next;
  for (const btn of document.querySelectorAll("button")) {
    btn.disabled = next;
  }
}

function renderStatus(data) {
  const { setup, status } = data;
  if (!setup?.configured || !setup?.logged_in || !setup?.key_created) {
    $("setup-card").hidden = false;
    $("controls").hidden = true;
    $("car-name").textContent = "Tesla";
    $("car-subtitle").textContent = "Setup incomplete";
    $("state-badge").hidden = true;
    const ul = $("setup-steps");
    ul.innerHTML = "";
    for (const step of setup?.next_steps || [
      "Run `teslactl doctor` in a terminal.",
    ]) {
      const li = document.createElement("li");
      li.textContent = step;
      ul.appendChild(li);
    }
    return;
  }

  $("setup-card").hidden = true;
  $("controls").hidden = false;
  if (!status) {
    $("car-subtitle").textContent = "No status loaded yet.";
    return;
  }

  currentVIN = status.vin || "";
  $("car-name").textContent = status.name || "Tesla";
  const sub = [status.vin];
  if (status.software_version) sub.push(`v${status.software_version}`);
  if (typeof status.odometer_miles === "number") {
    sub.push(`${status.odometer_miles.toLocaleString()} mi`);
  }
  $("car-subtitle").textContent = sub.filter(Boolean).join(" · ");

  const badge = $("state-badge");
  badge.textContent = status.state || "unknown";
  badge.className =
    "badge " +
    (status.state === "online"
      ? "good"
      : status.state === "asleep"
        ? "wait"
        : "bad");
  badge.hidden = false;

  if (status.note) {
    showNotice(status.note);
  }

  const b = status.battery;
  if (b) {
    $("battery-pct").textContent = `${b.level_percent}% · ${b.range_miles} mi`;
    $("battery-bar").style.width =
      `${Math.max(0, Math.min(100, b.level_percent))}%`;
    const parts = [b.charging_state || "Unknown"];
    if (b.charger_power_kw) parts.push(`${b.charger_power_kw} kW`);
    if (b.requested_amps) parts.push(`${b.requested_amps} A`);
    if (b.minutes_to_full > 0) parts.push(`${b.minutes_to_full} min left`);
    parts.push(`Limit ${b.charge_limit_percent}%`);
    $("battery-detail").textContent = parts.join(" · ");
    if (b.charge_limit_percent >= 50)
      $("charge-limit").value = String(b.charge_limit_percent);
    if (b.requested_amps >= 1)
      $("charge-amps").value = String(b.requested_amps);
  } else {
    $("battery-pct").textContent = "Cached unavailable";
    $("battery-bar").style.width = "0%";
    $("battery-detail").textContent = "Click Wake to read live battery state.";
  }

  const c = status.climate;
  if (c) {
    $("climate-state").textContent = c.on
      ? `On · Target ${Math.round(c.target_f)}°F`
      : "Off";
    const parts = [];
    if (typeof c.inside_f === "number") parts.push(`Inside ${c.inside_f}°F`);
    if (typeof c.outside_f === "number") parts.push(`Outside ${c.outside_f}°F`);
    if (c.preconditioning) parts.push("Preconditioning");
    $("climate-detail").textContent = parts.join(" · ") || "Climate ready";
    if (c.target_f >= 59 && c.target_f <= 82) {
      $("cabin-temp").value = String(Math.round(c.target_f));
    }
  } else {
    $("climate-state").textContent = "—";
    $("climate-detail").textContent =
      "Wake the car to read cabin temperatures.";
  }

  const s = status.security;
  if (s) {
    $("lock-state").textContent = s.locked ? "Locked" : "Unlocked";
    const notes = [s.sentry_mode ? "Sentry On" : "Sentry Off"];
    if (s.frunk_open) notes.push("Frunk Open");
    if (s.trunk_open) notes.push("Trunk Open");
    if (s.open_doors?.length) notes.push(`Doors: ${s.open_doors.join(", ")}`);
    if (s.open_windows?.length)
      notes.push(`Windows: ${s.open_windows.join(", ")}`);
    $("security-detail").textContent = notes.join(" · ");
  } else {
    $("lock-state").textContent = "—";
    $("security-detail").textContent =
      "Wake the car to read lock and opening state.";
  }
}

async function loadStatus(wake = false) {
  if (busy) return;
  showError("");
  if (wake) showNotice("Waking car (first wake can take up to a minute)…");
  setBusy(true);
  try {
    const qs = new URLSearchParams();
    if (wake) qs.set("wake", "true");
    if (currentVIN) qs.set("vin", currentVIN);
    const res = await fetch(`/api/status?${qs.toString()}`);
    const body = await res.json();
    if (!res.ok) throw new Error(body.error || "Failed to load status");
    if (!wake && !body.status?.note) showNotice("");
    renderStatus(body);
  } catch (err) {
    showError(err.message);
  } finally {
    setBusy(false);
  }
}

async function runCommand(tool, args = {}, confirmed = false) {
  if (busy) return;
  showError("");
  showNotice(`Sending ${tool}…`);
  setBusy(true);
  try {
    const res = await fetch("/api/command", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        tool,
        args,
        confirmed,
        vin: currentVIN || undefined,
      }),
    });
    const body = await res.json();
    if (!res.ok) throw new Error(body.error || "Command failed");
    showNotice(body.result?.message || "Done.");
    if (body.status) {
      renderStatus({
        setup: { configured: true, logged_in: true, key_created: true },
        status: body.status,
      });
    }
  } catch (err) {
    showError(err.message);
    showNotice("");
  } finally {
    setBusy(false);
  }
}

function clearConfirm() {
  pendingSensitive = null;
  $("confirm-bar").hidden = true;
}

$("refresh-btn").addEventListener("click", () => loadStatus(false));
$("wake-btn").addEventListener("click", () => loadStatus(true));

$("set-limit-btn").addEventListener("click", () =>
  runCommand("set_charge_limit", { percent: Number($("charge-limit").value) }),
);
$("set-amps-btn").addEventListener("click", () =>
  runCommand("set_charging_amps", { amps: Number($("charge-amps").value) }),
);
$("charge-start-btn").addEventListener("click", () =>
  runCommand("start_charging"),
);
$("charge-stop-btn").addEventListener("click", () =>
  runCommand("stop_charging"),
);
$("charge-port-close-btn").addEventListener("click", () =>
  runCommand("close_charge_port"),
);

$("set-temp-btn").addEventListener("click", () =>
  runCommand("set_cabin_temperature", {
    temperature: Number($("cabin-temp").value),
    unit: "F",
  }),
);
$("climate-start-btn").addEventListener("click", () =>
  runCommand("start_climate"),
);
$("climate-stop-btn").addEventListener("click", () =>
  runCommand("stop_climate"),
);

$("lock-btn").addEventListener("click", () => runCommand("lock_doors"));
$("sentry-on-btn").addEventListener("click", () =>
  runCommand("set_sentry_mode", { enabled: true }),
);
$("flash-btn").addEventListener("click", () => runCommand("flash_lights"));
$("honk-btn").addEventListener("click", () => runCommand("honk_horn"));
$("close-trunk-btn").addEventListener("click", () => runCommand("close_trunk"));
$("close-windows-btn").addEventListener("click", () =>
  runCommand("close_windows"),
);

for (const btn of document.querySelectorAll("[data-sensitive]")) {
  btn.addEventListener("click", () => {
    const tool = btn.dataset.sensitive;
    const args = btn.dataset.args ? JSON.parse(btn.dataset.args) : {};
    const label = btn.dataset.label || tool;
    pendingSensitive = { tool, args };
    $("confirm-text").textContent = `Confirm: ${label}?`;
    $("confirm-bar").hidden = false;
  });
}

$("confirm-yes").addEventListener("click", async () => {
  if (!pendingSensitive) return;
  const { tool, args } = pendingSensitive;
  clearConfirm();
  await runCommand(tool, args, true);
});
$("confirm-no").addEventListener("click", clearConfirm);

$("nav-form").addEventListener("submit", async (e) => {
  e.preventDefault();
  const dest = $("nav-dest").value.trim();
  if (!dest) return;
  await runCommand("send_navigation", { destination: dest });
});

void loadStatus(false);
