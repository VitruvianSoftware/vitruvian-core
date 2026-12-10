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

const { html, hooks, state, editing, registerWidget, Icon, Empty, t } = window.DashHub;

const ID = "vitruvian_dev_focus";

async function post(route, body) {
  try {
    const r = await fetch(`/p/${ID}/${route}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body ?? {}),
    });
    return r.ok;
  } catch {
    return false;
  }
}

function useBusy() {
  const [busy, setBusy] = hooks.useState("");
  const [failed, setFailed] = hooks.useState("");
  async function go(key, route, body) {
    if (busy || editing.value) return;
    setBusy(key);
    setFailed("");
    const ok = await post(route, body);
    if (!ok) setFailed(key);
    setBusy("");
  }
  return { busy, failed, go };
}

function Toggle({ id, on, icon, label, disabled, busy, failed, onPress }) {
  return html`
    <button class=${`vdf-toggle${on ? " on" : ""}${failed ? " failed" : ""}`} aria-pressed=${on ? "true" : "false"}
      disabled=${disabled || busy} onClick=${onPress} data-id=${id}>
      <${Icon} name=${icon} size=${18} />
      <span>${label}</span>
    </button>`;
}

function phoneLine(remote) {
  const phone = remote?.phone;
  if (!remote?.available) return t("vitruvian_dev_focus.remote_offline");
  if (!phone?.connected) return t("vitruvian_dev_focus.phone_not_connected");
  const parts = [];
  if (typeof phone.battery === "number") {
    parts.push(phone.charging
      ? t("vitruvian_dev_focus.battery_charging", { pct: phone.battery })
      : t("vitruvian_dev_focus.battery", { pct: phone.battery }));
  }
  if (phone.in_call) {
    const who = phone.caller || phone.number;
    parts.push(who ? t("vitruvian_dev_focus.call_from", { who }) : t("vitruvian_dev_focus.call_active"));
  }
  return parts.join(" · ") || (phone.name || t("vitruvian_dev_focus.phone_connected"));
}

function courierLine(courier) {
  if (!courier?.available) {
    return courier?.reason === "no_token" ? t("vitruvian_dev_focus.courier_no_token") : t("vitruvian_dev_focus.courier_offline");
  }
  if (!courier.unread) return t("vitruvian_dev_focus.inbox_clear");
  return t("vitruvian_dev_focus.unread_in_chats", { n: courier.unread, chats: courier.chats });
}

function DevFocusWidget({ w }) {
  const data = state.value[ID];
  const { busy, failed, go } = useBusy();
  if (!data) {
    return html`<${Empty} icon="target" title=${t("vitruvian_dev_focus.loading")} hint=${t("vitruvian_dev_focus.loading_hint")} />`;
  }
  const { courier, remote, speaker } = data;
  const awake = !!data.keep_awake;
  const speakerOn = !!data.speaker_on;
  const inCall = !!remote?.phone?.in_call;
  const previews = w.previews !== false ? (courier?.top ?? []).filter((c) => c.title || c.preview) : [];

  return html`
    <div class="vdf">
      <div class="vdf-status">
        <div class=${`vdf-line${courier?.unread ? " hot" : ""}`}>
          <${Icon} name="message-circle" size=${16} />
          <span>${courierLine(courier)}</span>
        </div>
        ${previews.length > 0 && html`
          <ul class="vdf-previews">
            ${previews.map((c) => html`
              <li key=${c.id}>
                <b>${c.title}</b>
                <span>${c.preview}</span>
              </li>`)}
          </ul>`}
        <div class=${`vdf-line${remote?.phone?.low ? " warn" : ""}${inCall ? " hot" : ""}`}>
          <${Icon} name="smartphone" size=${16} />
          <span>${phoneLine(remote)}</span>
        </div>
      </div>
      <div class="vdf-toggles">
        <${Toggle} id="awake" on=${awake} icon="coffee" label=${t("vitruvian_dev_focus.keep_awake")}
          disabled=${!remote?.available} busy=${busy === "awake"} failed=${failed === "awake"}
          onPress=${() => go("awake", "inhibit", { enabled: !awake })} />
        <${Toggle} id="speaker" on=${speakerOn} icon=${speakerOn ? "volume-2" : "volume-x"} label=${t("vitruvian_dev_focus.speaker")}
          disabled=${!speaker?.available} busy=${busy === "speaker"} failed=${failed === "speaker"}
          onPress=${() => go("speaker", "speaker", { enabled: !speakerOn })} />
        ${inCall && html`
          <${Toggle} id="call" on=${false} icon="phone-off" label=${t("vitruvian_dev_focus.silence_call")}
            busy=${busy === "call"} failed=${failed === "call"}
            onPress=${() => go("call", "call", { action: "silence" })} />`}
      </div>
      <div class="vdf-presets">
        <button class="vdf-preset" disabled=${!!busy} onClick=${() => go("deep", "preset", { name: "deep_focus" })}>
          <${Icon} name="moon" size=${16} /><span>${t("vitruvian_dev_focus.deep_focus")}</span>
        </button>
        <button class="vdf-preset" disabled=${!!busy} onClick=${() => go("desk", "preset", { name: "desk_ready" })}>
          <${Icon} name="sun" size=${16} /><span>${t("vitruvian_dev_focus.desk_ready")}</span>
        </button>
      </div>
      ${failed && html`<p class="vdf-error" role="status">${t("vitruvian_dev_focus.action_failed")}</p>`}
    </div>`;
}

registerWidget("vitruvian_dev_focus.controls", DevFocusWidget);
