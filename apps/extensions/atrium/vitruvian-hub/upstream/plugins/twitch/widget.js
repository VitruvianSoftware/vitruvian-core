const { html, state, registerWidget, t, Empty, Feed } = window.DashHub;

function idle(twitch, icon, title, hint) {
  if (!twitch?.connected)
    return {
      icon,
      title: t("twitch.not_connected"),
      hint: t("twitch.sign_in_from_extensions"),
    };
  if (!twitch.events) return { icon, title: t("twitch.connecting_to_events") };
  return { icon, title: t(title), hint: t(hint) };
}

function Events() {
  const s = state.value;
  return html`<${Feed}
    items=${s.twitch_feed}
    empty=${idle(s.twitch, "bell", "twitch.no_events_yet", "twitch.follows_subs_cheers_and_raids_show")}
  />`;
}

function Chat() {
  const s = state.value;
  const lines = s.twitch_chat ?? [];
  if (!lines.length)
    return html`<${Empty}
      ...${idle(s.twitch, "chat", "twitch.no_messages_yet", "twitch.chat_messages_show_up_here")}
    />`;
  return html` <div class="twc" role="log" aria-label=${t("twitch.live_chat")}>
    <ul class="twc-list">
      ${lines.map(
        (m) =>
          html` <li key=${m.id} class="twc-line">
            <span
              class="twc-name"
              style=${m.color ? { "--c": m.color } : undefined}
              >${m.name}</span
            >${" "}
            <span class="twc-text">${m.text}</span>
          </li>`,
      )}
    </ul>
  </div>`;
}

registerWidget("twitch.events", Events);
registerWidget("twitch.chat", Chat);
