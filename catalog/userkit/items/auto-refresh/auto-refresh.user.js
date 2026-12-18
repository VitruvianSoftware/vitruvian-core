// ==UserScript==
// @name         Auto-refresh page
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  Reloads the current page on a configurable timer (default 10 s). Press Alt+Shift+R or use the menu to start, stop, or pick an interval; pauses while you type.
// @author       Vitruvian Software
// @license      MIT
// @match        *://*/*
// @grant        GM_getValue
// @grant        GM_setValue
// @grant        GM_deleteValue
// @grant        GM_registerMenuCommand
// @noframes
// ==/UserScript==

(() => {
  "use strict";

  if (window.top !== window) return;

  const DEFAULT_SECONDS = 10;
  const MIN_SECONDS = 1;
  const MAX_SECONDS = 86400;
  const PRESETS = [
    { label: "5s", seconds: 5 },
    { label: "10s", seconds: 10 },
    { label: "30s", seconds: 30 },
    { label: "60s", seconds: 60 },
    { label: "5m", seconds: 300 },
  ];

  const pageKey = () =>
    `refresh:${location.origin}${location.pathname}${location.search}`;

  function clampSeconds(raw) {
    const n = Math.round(Number(raw));
    if (!Number.isFinite(n) || n < MIN_SECONDS) return null;
    return Math.min(n, MAX_SECONDS);
  }

  function loadConfig() {
    const saved = GM_getValue(pageKey(), null);
    if (!saved || typeof saved !== "object") {
      return { enabled: false, seconds: DEFAULT_SECONDS };
    }
    return {
      enabled: Boolean(saved.enabled),
      seconds: clampSeconds(saved.seconds) ?? DEFAULT_SECONDS,
    };
  }

  function saveConfig(cfg) {
    if (!cfg.enabled && cfg.seconds === DEFAULT_SECONDS) {
      GM_deleteValue(pageKey());
    } else {
      GM_setValue(pageKey(), { enabled: cfg.enabled, seconds: cfg.seconds });
    }
  }

  function formatTime(sec) {
    const s = Math.max(0, Math.ceil(sec));
    if (s < 60) return `${s}s`;
    const m = Math.floor(s / 60);
    const rem = s % 60;
    if (m < 60) return rem ? `${m}m ${rem}s` : `${m}m`;
    const h = Math.floor(m / 60);
    const remM = m % 60;
    return remM ? `${h}h ${remM}m` : `${h}h`;
  }

  function isEditable(el) {
    if (!el || el.nodeType !== 1) return false;
    if (el.isContentEditable) return true;
    const tag = el.tagName;
    return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT";
  }

  let config = loadConfig();
  let remainingMs = config.seconds * 1000;
  let lastTickAt = Date.now();
  let manualPaused = false;
  let panelOpen = false;
  let timerId = null;
  let host = null;
  let root = null;

  function isTyping() {
    const active = document.activeElement;
    if (!active || active === host) return false;
    return isEditable(active);
  }

  function ensureUi() {
    if (host) return;
    host = document.createElement("div");
    host.dataset.userkitAutoRefresh = "";
    host.style.cssText =
      "all:initial;position:fixed;right:14px;bottom:14px;z-index:2147483647;font-family:system-ui,-apple-system,sans-serif;";
    root = host.attachShadow({ mode: "open" });
    root.innerHTML = `<style>
      :host { all: initial; }
      .wrap { position: relative; display: flex; flex-direction: column; align-items: flex-end; gap: 6px;
        font: 12px/1.35 system-ui, -apple-system, sans-serif; color: #e7e4dd; }
      .pill { display: inline-flex; align-items: center; gap: 6px; padding: 5px 10px;
        background: #141b20; color: #e7e4dd; border: 1px solid #3a4650; border-radius: 999px;
        box-shadow: 0 4px 16px rgba(0,0,0,.35); cursor: pointer; font: inherit; font-weight: 600;
        font-variant-numeric: tabular-nums; }
      .pill:hover { border-color: #5980a6; }
      .pill.paused { border-color: #c89a3c; color: #f0d799; }
      .panel { width: 224px; padding: 10px; background: #141b20; color: #e7e4dd;
        border: 1px solid #3a4650; border-radius: 8px; box-shadow: 0 10px 28px rgba(0,0,0,.45);
        display: flex; flex-direction: column; gap: 8px; }
      .panel[hidden] { display: none; }
      .head { display: flex; align-items: center; justify-content: space-between; font-weight: 600; font-size: 12px; }
      .sub { font-size: 11px; color: #9aa3a9; margin: 0; }
      .presets { display: flex; flex-wrap: wrap; gap: 4px; }
      .custom { display: flex; align-items: center; gap: 5px; }
      .custom input { width: 72px; padding: 4px 6px; border: 1px solid #3a4650; border-radius: 5px;
        background: #0e1317; color: #e7e4dd; font: inherit; font-variant-numeric: tabular-nums; }
      .actions { display: flex; gap: 6px; padding-top: 4px; border-top: 1px solid #26313a; }
      button.b { font: inherit; padding: 4px 8px; border-radius: 5px; border: 1px solid #3a4650;
        background: #1b2429; color: #e7e4dd; cursor: pointer; }
      button.b:hover { border-color: #5980a6; }
      button.b.active { background: #5980a6; border-color: #5980a6; color: #0e1317; font-weight: 600; }
      button.b.stop { margin-left: auto; border-color: #b4553c; color: #e5b8a8; }
      button.b.stop:hover { background: #b4553c; color: #fff; }
      @media (prefers-color-scheme: light) {
        .pill, .panel { background: #fff; color: #1f2328; border-color: #cfd7de; box-shadow: 0 6px 20px rgba(0,0,0,.14); }
        .pill.paused { border-color: #b5851f; color: #7a5800; }
        .sub { color: #59636e; }
        .custom input { background: #f6f8fa; color: #1f2328; border-color: #cfd7de; }
        .actions { border-top-color: #e5eaef; }
        button.b { background: #f6f8fa; color: #1f2328; border-color: #cfd7de; }
        button.b.active { background: #5980a6; color: #fff; border-color: #5980a6; }
        button.b.stop { color: #9c3d26; border-color: #c76b53; }
        button.b.stop:hover { background: #b4553c; color: #fff; }
      }
    </style>
    <div class="wrap">
      <div class="panel" role="dialog" aria-label="Auto-refresh settings" hidden>
        <div class="head">
          <span>Auto-refresh page</span>
          <button type="button" class="b close" aria-label="Close">✕</button>
        </div>
        <p class="sub">Applies to this page only. Pauses while typing.</p>
        <div class="presets"></div>
        <form class="custom">
          <input type="number" class="sec" min="${MIN_SECONDS}" max="${MAX_SECONDS}" step="1" aria-label="Interval in seconds">
          <span>sec</span>
          <button type="submit" class="b apply">Set</button>
        </form>
        <div class="actions">
          <button type="button" class="b pause-btn">Pause</button>
          <button type="button" class="b stop">Stop</button>
        </div>
      </div>
      <button type="button" class="pill" title="Click to configure auto-refresh (Alt+Shift+R to toggle)"></button>
    </div>`;

    const presetsEl = root.querySelector(".presets");
    for (const p of PRESETS) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "b preset";
      btn.dataset.seconds = String(p.seconds);
      btn.textContent = p.label;
      btn.addEventListener("click", () => setIntervalSeconds(p.seconds));
      presetsEl.append(btn);
    }

    root.querySelector(".pill").addEventListener("click", () => {
      panelOpen = !panelOpen;
      render();
      if (panelOpen) root.querySelector(".sec").focus();
    });
    root.querySelector(".close").addEventListener("click", () => {
      panelOpen = false;
      render();
    });
    root.querySelector(".custom").addEventListener("submit", (e) => {
      e.preventDefault();
      const val = clampSeconds(root.querySelector(".sec").value);
      if (val != null) {
        setIntervalSeconds(val);
        panelOpen = false;
        render();
      }
    });
    root.querySelector(".pause-btn").addEventListener("click", () => {
      manualPaused = !manualPaused;
      lastTickAt = Date.now();
      render();
    });
    root.querySelector(".stop").addEventListener("click", () => stop());

    (document.body || document.documentElement).append(host);
  }

  function removeUi() {
    if (host) {
      host.remove();
      host = null;
      root = null;
    }
    panelOpen = false;
  }

  function render() {
    if (!config.enabled) {
      removeUi();
      return;
    }
    ensureUi();
    const typing = isTyping();
    const paused = manualPaused || typing || panelOpen;
    const pill = root.querySelector(".pill");
    const prefix = typing ? "⏸ typing" : manualPaused ? "⏸" : "↻";
    pill.textContent = typing
      ? `⏸ typing (${formatTime(remainingMs / 1000)})`
      : `${prefix} ${formatTime(remainingMs / 1000)}`;
    pill.classList.toggle("paused", paused);
    pill.dataset.state = typing
      ? "typing"
      : manualPaused
        ? "paused"
        : panelOpen
          ? "editing"
          : "running";
    pill.dataset.seconds = String(config.seconds);

    const panel = root.querySelector(".panel");
    panel.hidden = !panelOpen;
    if (panelOpen) {
      const input = root.querySelector(".sec");
      if (root.activeElement !== input) input.value = String(config.seconds);
      for (const b of root.querySelectorAll(".preset")) {
        b.classList.toggle("active", Number(b.dataset.seconds) === config.seconds);
      }
      root.querySelector(".pause-btn").textContent = manualPaused
        ? "Resume"
        : "Pause";
    }
  }

  function tick() {
    if (!config.enabled) return;
    const now = Date.now();
    const dt = now - lastTickAt;
    lastTickAt = now;
    if (!manualPaused && !panelOpen && !isTyping()) {
      remainingMs -= dt;
      if (remainingMs <= 0) {
        clearInterval(timerId);
        timerId = null;
        location.reload();
        return;
      }
    }
    render();
  }

  function start({ openPanel = false } = {}) {
    config.enabled = true;
    saveConfig(config);
    remainingMs = config.seconds * 1000;
    manualPaused = false;
    panelOpen = openPanel;
    lastTickAt = Date.now();
    if (!timerId) timerId = setInterval(tick, 250);
    render();
  }

  function stop() {
    config.enabled = false;
    saveConfig(config);
    manualPaused = false;
    if (timerId) {
      clearInterval(timerId);
      timerId = null;
    }
    removeUi();
  }

  function setIntervalSeconds(sec) {
    const valid = clampSeconds(sec);
    if (valid == null) return;
    config.seconds = valid;
    config.enabled = true;
    saveConfig(config);
    remainingMs = valid * 1000;
    lastTickAt = Date.now();
    if (!timerId) timerId = setInterval(tick, 250);
    render();
  }

  function toggle() {
    if (config.enabled) stop();
    else start();
  }

  window.addEventListener(
    "keydown",
    (e) => {
      if (
        e.altKey &&
        e.shiftKey &&
        !e.ctrlKey &&
        !e.metaKey &&
        e.code === "KeyR"
      ) {
        e.preventDefault();
        e.stopImmediatePropagation();
        toggle();
      } else if (e.key === "Escape" && panelOpen) {
        panelOpen = false;
        render();
      }
    },
    true,
  );

  // Immediately reflect typing pause/resume on focus changes.
  document.addEventListener("focusin", () => config.enabled && render(), true);
  document.addEventListener(
    "focusout",
    () => {
      if (!config.enabled) return;
      lastTickAt = Date.now();
      render();
    },
    true,
  );

  GM_registerMenuCommand("Auto-refresh: Toggle on this page (Alt+Shift+R)", toggle);
  GM_registerMenuCommand("Auto-refresh: Set interval…", () =>
    start({ openPanel: true }),
  );

  if (config.enabled) start();
})();
