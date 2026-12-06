const { html, state, registerWidget, Empty, t } = window.DashHub;

const STATUS = {
  up: "network.status_up",
  down: "network.status_down",
  unknown: "network.status_unknown",
};

function spark(history) {
  const max = Math.max(1, ...history.filter((v) => v != null));
  const step = 100 / Math.max(1, history.length - 1);
  let d = "";
  let pen = false;
  history.forEach((v, i) => {
    if (v == null) return void (pen = false);
    d += `${pen ? "L" : "M"}${(i * step).toFixed(1)} ${(19 - (v / max) * 18).toFixed(1)}`;
    pen = true;
  });
  return d;
}

function Monitor() {
  const targets = Object.values(state.value.network?.targets ?? {});
  if (!targets.length) {
    return html`<${Empty}
      icon="wifi"
      title=${t("network.no_targets")}
      hint=${t("network.no_targets_hint")}
    />`;
  }
  return html` <ul class="net">
    ${targets.map(
      (x) =>
        html` <li key=${x.name} class=${`net-row ${x.status}`}>
          <span class="net-dot" role="img" aria-label=${t(STATUS[x.status])} />
          <span class="net-name">${x.name}</span>
          <span class="net-ms"
            >${x.latency == null ? "-" : t("network.ms", { ms: Math.round(x.latency) })}</span
          >
          <span class="net-loss"
            >${
              x.kind === "icmp"
                ? t("network.loss", { loss: Math.round(x.loss ?? 0) })
                : t("network.failed", { count: x.failed })
            }</span
          >
          <svg
            class="net-spark"
            viewBox="0 0 100 20"
            preserveAspectRatio="none"
            aria-hidden="true"
          >
            <path d=${spark(x.history)} />
          </svg>
        </li>`,
    )}
  </ul>`;
}

registerWidget("network.monitor", Monitor);
