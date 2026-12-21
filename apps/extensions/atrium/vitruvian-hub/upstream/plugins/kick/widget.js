const { html, state, registerWidget, t, Empty, Feed } = window.DashHub;

function idle(kick, icon, title, hint) {
  if (!kick?.connected) return { icon, title: t("kick.not_connected"), hint: t("kick.sign_in_from_extensions") };
  if (!kick.events) return { icon, title: t("kick.connecting_to_events") };
  return { icon, title: t(title), hint: t(hint) };
}

function Events() {
  const s = state.value;
  return html`<${Feed} items=${s.kick_feed} empty=${idle(s.kick, "bell", "kick.no_events_yet", "kick.follows_subs_and_gifts_show")} />`;
}

function Chat() {
  const s = state.value;
  const lines = s.kick_chat ?? [];
  if (!lines.length) return html`<${Empty} ...${idle(s.kick, "chat", "kick.no_messages_yet", "kick.chat_messages_show_up_here")} />`;
  return html`
    <div class="kkc" role="log" aria-label=${t("kick.live_chat")}>
      <ul class="kkc-list">
        ${lines.map((m) => html`
          <li key=${m.id} class="kkc-line">
            <span class="kkc-name" style=${m.color ? { "--c": m.color } : undefined}>${m.name}</span>${" "}
            <span class="kkc-text">${m.text}</span>
          </li>`)}
      </ul>
    </div>`;
}

registerWidget("kick.events", Events);
registerWidget("kick.chat", Chat);
