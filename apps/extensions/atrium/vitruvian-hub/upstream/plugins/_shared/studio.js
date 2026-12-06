const { html, hooks, state, editing, registerWidget, run, t, locale } =
  window.DashHub;

const shown = (el) =>
  Boolean(el) &&
  !document.hidden &&
  el.closest(".page")?.getAttribute("aria-hidden") !== "true";
const number = (n, digits = 0) =>
  Number(n || 0).toLocaleString(locale(), { maximumFractionDigits: digits });

function register(id, about) {
  const { Key, Icon, Empty, Feed } = window.DashHub;
  const off = (s, icon) => html`<${Empty} icon=${icon} ...${about.off(s)} />`;

  function Scenes({ w }) {
    const s = state.value[id];
    if (!s?.connected) return off(s, "video");
    if (!s.scenes.length)
      return html`<${Empty}
        icon="video"
        title=${t("shared.studio_no_scene")}
      />`;
    return html` <div class="studio-w">
      <div class="studio-scenes" data-noswipe>
        ${s.scenes.map(
          (name) =>
            html` <${Key}
              key=${name}
              label=${name}
              active=${name === s.scene}
              class="studio-scene"
              onPress=${() => run(w, `${id}.scene`, { scene: name })}
            >
              <span class="studio-name">${name}</span>
            <//>`,
        )}
      </div>
      <div class="studio-marks">
        <span class=${`studio-mark${s.streaming ? " on" : ""}`}
          >${t(s.streaming ? "shared.studio_live" : "shared.studio_not_live")}</span
        >
        <span class=${`studio-mark${s.recording ? " on" : ""}`}>
          ${t(s.recording ? (s.paused ? "shared.studio_paused" : "shared.studio_recording") : "shared.studio_not_recording")}
        </span>
      </div>
    </div>`;
  }

  function Status() {
    const s = state.value[id];
    const st = state.value[`${id}_stats`] ?? {};
    const time = state.value[`${id}_time`] ?? {};
    if (!s?.connected) return off(s, "pulse");
    const warn = s.reconnecting
      ? t("shared.studio_reconnecting")
      : st.dropping_now
        ? t("shared.studio_dropping_frames", { n: number(st.dropping, 1) })
        : st.low_disk
          ? t("shared.studio_disk_almost_full")
          : "";
    const output = (on, icon, label, clock) =>
      html` <div class=${`studio-out${on ? " on" : ""}`}>
        <span class="studio-out-label"
          ><${Icon} name=${icon} size=${14} /><span>${label}</span></span
        >
        <span class="studio-out-time">${clock || "00:00"}</span>
      </div>`;
    const stat = (label, value, high) =>
      html` <div class=${`studio-stat${high ? " high" : ""}`}>
        <dt>${label}</dt>
        <dd>${value}</dd>
      </div>`;
    const percent = (n) => t("shared.studio_percent", { n: number(n, 1) });
    return html` <div class="studio-card">
      <div class="studio-outs">
        ${output(s.streaming, "broadcast", t(s.streaming ? "shared.studio_live" : "shared.studio_not_live"), time.stream)}
        ${output(
          s.recording,
          "record",
          t(
            s.recording
              ? s.paused
                ? "shared.studio_paused"
                : "shared.studio_recording"
              : "shared.studio_not_recording",
          ),
          time.record,
        )}
      </div>
      ${warn && html`<div class="studio-warn" role="status"><${Icon} name="alert" size=${16} /><span>${warn}</span></div>`}
      <dl class="studio-stats">
        ${
          st.dropped_pct !== undefined &&
          stat(
            t("shared.studio_dropped_frames"),
            t("shared.studio_percent_of", {
              n: number(st.dropped_pct, 1),
              count: number(st.dropped),
            }),
            st.dropping_now,
          )
        }
        ${st.bitrate !== undefined && stat(t("shared.studio_bitrate"), t("shared.studio_kbps", { n: number(st.bitrate) }))}
        ${st.cpu !== undefined && stat(t("shared.studio_cpu"), percent(st.cpu))}
        ${st.fps !== undefined && stat(t("shared.studio_fps"), number(st.fps))}
        ${st.disk !== undefined && stat(t("shared.studio_disk_space"), t("shared.studio_gb", { n: number(st.disk, 1) }), st.low_disk)}
        ${st.render_pct !== undefined && stat(t("shared.studio_render_lag"), percent(st.render_pct))}
        ${st.encode_pct !== undefined && stat(t("shared.studio_encoding_lag"), percent(st.encode_pct))}
        ${st.memory !== undefined && stat(t("shared.studio_memory"), t("shared.studio_mb", { n: number(st.memory) }))}
      </dl>
    </div>`;
  }

  function useLevels(on, box) {
    const [levels, setLevels] = hooks.useState({});
    hooks.useEffect(() => {
      if (!on) return setLevels({});
      let alive = true;
      let timer = 0;
      const read = async () => {
        if (shown(box.current)) {
          try {
            const answer = await fetch(`/p/${id}/levels`);
            if (alive && answer.ok) setLevels(await answer.json());
          } catch {
            if (alive) setLevels({});
          }
        }
        if (alive) timer = setTimeout(read, 200);
      };
      read();
      return () => {
        alive = false;
        clearTimeout(timer);
      };
    }, [on]);
    return levels;
  }

  function Strip({ w, name, value, muted, level }) {
    const [local, setLocal] = hooks.useState(null);
    const drag = hooks.useRef(null);
    const hold = hooks.useRef(0);
    hooks.useEffect(() => () => clearTimeout(hold.current), []);
    const at = local ?? value;
    const set = (v, final) => {
      const next = Math.min(1, Math.max(0, v));
      setLocal(next);
      const d = drag.current;
      if (final || !d || Date.now() - d.sent > 90) {
        if (d) d.sent = Date.now();
        run(w, `${id}.set_volume`, {
          input: name,
          level: Math.round(next * 1000) / 10,
        });
      }
      clearTimeout(hold.current);
      if (final) hold.current = setTimeout(() => setLocal(null), 1200);
    };
    const moved = (e) =>
      drag.current.value +
      (e.clientX - drag.current.from) /
        Math.max(40, e.currentTarget.clientWidth);
    return html` <div class=${`studio-strip${muted ? " muted" : ""}`}>
      <button
        class="studio-mute"
        aria-pressed=${muted}
        aria-label=${t(muted ? "shared.studio_unmute_name" : "shared.studio_mute_name", { name })}
        onClick=${() => !editing.value && run(w, `${id}.mute`, { input: name })}
      >
        <${Icon} name=${muted ? "volume-off" : "volume"} size=${20} />
      </button>
      <div
        class="studio-fader"
        data-noswipe
        role="slider"
        tabindex="0"
        aria-label=${t("shared.studio_volume_of_name", { name })}
        aria-valuemin="0"
        aria-valuemax="100"
        aria-valuenow=${Math.round(at * 100)}
        style=${{ "--v": `${at * 100}%`, "--l": `${(level ?? 0) * 100}%` }}
        onPointerDown=${(e) => {
          if (editing.value) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          drag.current = { from: e.clientX, value: at, sent: 0 };
        }}
        onPointerMove=${(e) => drag.current && set(moved(e), false)}
        onPointerUp=${(e) => {
          if (!drag.current) return;
          if (Math.abs(e.clientX - drag.current.from) > 3) set(moved(e), true);
          drag.current = null;
        }}
        onPointerCancel=${() => (drag.current = null)}
        onKeyDown=${(e) => {
          const step = {
            ArrowRight: 0.05,
            ArrowUp: 0.05,
            ArrowLeft: -0.05,
            ArrowDown: -0.05,
          }[e.key];
          if (step && !editing.value) set(at + step, true);
        }}
      >
        <span class="studio-fill" />
        <span class="studio-level" />
        <span class="studio-fader-name">${name}</span>
        <span class="studio-fader-pct"
          >${t(muted ? "shared.studio_muted" : "shared.studio_percent", { n: Math.round(at * 100) })}</span
        >
      </div>
    </div>`;
  }

  function Mixer({ w }) {
    const s = state.value[id];
    const box = hooks.useRef(null);
    const levels = useLevels(
      Boolean(s?.connected && s.meters) && !editing.value,
      box,
    );
    if (!s?.connected) return off(s, "sliders");
    const picked = (w.inputs ?? [])
      .map((x) => x?.value ?? x)
      .filter((name) => name in s.volume);
    const names = picked.length
      ? picked
      : (s.mixer ?? []).filter((name) => name in s.volume);
    if (!names.length)
      return html`<${Empty}
        icon="sliders"
        title=${t("shared.studio_no_audio_source")}
      />`;
    return html` <div class="studio-mixer" ref=${box}>
      ${names.map(
        (name) =>
          html` <${Strip}
            key=${name}
            w=${w}
            name=${name}
            value=${s.volume[name] ?? 0}
            muted=${Boolean(s.muted[name])}
            level=${levels[name]}
          />`,
      )}
    </div>`;
  }

  function Monitor({ w }) {
    const s = state.value[id];
    const box = hooks.useRef(null);
    const last = hooks.useRef("");
    const [picture, setPicture] = hooks.useState("");
    const live = Boolean(s?.connected) && !editing.value;
    const source = w.source?.value ?? w.source ?? "";
    const view =
      w.view === "source" && !source ? "program" : w.view || "program";
    hooks.useEffect(() => {
      if (!live) return;
      let alive = true;
      let timer = 0;
      const every = Math.max(0.25, Number(w.every) || 1) * 1000;
      const read = async () => {
        let wait = 500;
        if (shown(box.current)) {
          wait = Math.max(every, 2000);
          const width = Math.min(
            1280,
            Math.ceil(
              (box.current.clientWidth *
                Math.min(2, window.devicePixelRatio || 1)) /
                160,
            ) * 160,
          );
          try {
            const answer = await fetch(
              `/p/${id}/shot?view=${view}&source=${encodeURIComponent(source)}&w=${width}`,
            );
            if (alive && answer.ok) {
              setPicture(URL.createObjectURL(await answer.blob()));
              wait = every;
            }
          } catch {
            wait = Math.max(every, 2000);
          }
        }
        if (alive) timer = setTimeout(read, wait);
      };
      read();
      return () => {
        alive = false;
        clearTimeout(timer);
      };
    }, [live, view, source, w.every]);
    hooks.useEffect(() => () => URL.revokeObjectURL(last.current), []);
    if (!s?.connected) return off(s, "monitor");
    if (editing.value)
      return html`<${Empty}
        icon="monitor"
        title=${t("shared.studio_monitor")}
        hint=${t("shared.studio_monitor_hint")}
      />`;
    const label =
      view === "source"
        ? source
        : t(
            view === "preview" && s.preview
              ? "shared.studio_preview"
              : "shared.studio_program",
          );
    return html` <div class="studio-monitor" ref=${box}>
      ${
        picture &&
        html`<img
          class="studio-picture"
          alt=${label}
          src=${picture}
          onLoad=${() => {
            if (last.current && last.current !== picture)
              URL.revokeObjectURL(last.current);
            last.current = picture;
          }}
        />`
      }
      <span class="studio-tag">${label}</span>
      ${s.streaming && html`<span class="studio-tag on live">${t("shared.studio_live")}</span>`}
      ${s.recording && html`<span class="studio-tag on rec">${t(s.paused ? "shared.studio_paused" : "shared.studio_recording")}</span>`}
    </div>`;
  }

  function Events() {
    return html`<${Feed}
      items=${state.value[`${id}_feed`]}
      empty=${about.feed(state.value[id])}
    />`;
  }

  registerWidget(`${id}.scenes`, Scenes);
  registerWidget(`${id}.status`, Status);
  registerWidget(`${id}.mixer`, Mixer);
  registerWidget(`${id}.events`, Events);
  if (about.monitor) registerWidget(`${id}.monitor`, Monitor);
}

window.DashHub.studio = { register };
