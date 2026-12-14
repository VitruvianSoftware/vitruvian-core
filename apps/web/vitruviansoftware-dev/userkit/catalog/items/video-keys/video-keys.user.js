// ==UserScript==
// @name         Video keyboard controls
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  Control any web video from the keyboard: [ and ] change speed, \ resets it, , and . step one frame, Alt+Shift+P pops it out. Remembers your speed for each site.
// @author       Vitruvian Software
// @license      MIT
// @match        *://*/*
// @grant        GM_getValue
// @grant        GM_setValue
// @grant        GM_registerMenuCommand
// ==/UserScript==

(() => {
  "use strict";

  const STEP = 0.25;
  const MIN = 0.25;
  const MAX = 4;
  const DEFAULT_FRAME = 1 / 30;
  const speedKey = `speed:${location.hostname}`;
  const frameLength = new WeakMap(); // video -> shortest frame interval seen

  const typing = (el) =>
    !!el &&
    (el.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName));

  /** The video the keys act on: the one playing, else the biggest on screen. */
  function target() {
    if (document.pictureInPictureElement)
      return document.pictureInPictureElement;
    const videos = [...document.querySelectorAll("video")];
    const area = (v) => {
      const r = v.getBoundingClientRect();
      return Math.max(0, r.width) * Math.max(0, r.height);
    };
    return (
      videos.find((v) => !v.paused && !v.ended && area(v) > 0) ||
      videos.sort((a, b) => area(b) - area(a))[0] ||
      null
    );
  }

  // ── A small notice over the video, in the top layer so it shows in full screen.
  let toast;
  let hideTimer;
  function show(video, text) {
    if (!toast) {
      toast = document.createElement("div");
      toast.popover = "manual";
      toast.style.cssText =
        "all:initial;position:fixed;margin:0;padding:0;border:0;background:transparent;overflow:visible;pointer-events:none";
      const root = toast.attachShadow({ mode: "open" });
      root.innerHTML =
        "<style>p{margin:0;font:600 15px/1.2 system-ui,sans-serif;color:#fff;background:rgba(17,24,39,.82);" +
        "padding:8px 12px;border-radius:8px;box-shadow:0 4px 16px rgba(0,0,0,.3)}</style><p></p>";
    }
    toast.shadowRoot.querySelector("p").textContent = text;
    const r = video.getBoundingClientRect();
    toast.style.left = `${Math.max(8, r.left + 12)}px`;
    toast.style.top = `${Math.max(8, r.top + 12)}px`;
    if (!toast.isConnected) document.documentElement.append(toast);
    try {
      toast.hidePopover();
      toast.showPopover(); // again, so it sits above a newer full-screen element
    } catch {
      /* not connected yet, or popovers unsupported */
    }
    toast.dataset.text = text;
    clearTimeout(hideTimer);
    hideTimer = setTimeout(() => {
      try {
        toast.hidePopover();
      } catch {
        /* already hidden */
      }
    }, 900);
  }

  // ── Speed, remembered for this site.
  const fmt = (rate) => `${Number(rate.toFixed(2))}×`;
  function setSpeed(video, rate) {
    rate = Math.min(MAX, Math.max(MIN, Math.round(rate / STEP) * STEP));
    video.playbackRate = rate;
    GM_setValue(speedKey, rate);
    show(video, `Speed ${fmt(rate)}`);
  }
  // Sites reset the speed when a new video starts; put it back.
  document.addEventListener(
    "play",
    (e) => {
      const saved = GM_getValue(speedKey, 1);
      if (
        e.target instanceof HTMLVideoElement &&
        saved !== 1 &&
        e.target.playbackRate !== saved
      ) {
        e.target.playbackRate = saved;
      }
    },
    true,
  );

  // ── Frame steps. The frame length is measured while the video plays, where
  // the browser can tell us (requestVideoFrameCallback); 30 fps until then.
  function measure(video) {
    if (!video.requestVideoFrameCallback || video.dataset.userkitMeasuring)
      return;
    video.dataset.userkitMeasuring = "1";
    let last = null;
    const tick = (_, meta) => {
      if (last !== null) {
        const d = meta.mediaTime - last;
        if (d > 0.001 && d < 0.2)
          frameLength.set(video, Math.min(frameLength.get(video) ?? 1, d));
      }
      last = meta.mediaTime;
      video.requestVideoFrameCallback(tick);
    };
    video.requestVideoFrameCallback(tick);
  }
  document.addEventListener(
    "play",
    (e) => e.target instanceof HTMLVideoElement && measure(e.target),
    true,
  );

  function step(video, direction) {
    if (!video.paused) video.pause();
    const frame = frameLength.get(video) ?? DEFAULT_FRAME;
    const end = Number.isFinite(video.duration) ? video.duration : Infinity;
    video.currentTime = Math.min(
      end,
      Math.max(0, video.currentTime + direction * frame),
    );
    show(
      video,
      `${direction < 0 ? "◀" : "▶"} ${video.currentTime.toFixed(3)} s`,
    );
  }

  async function togglePictureInPicture(video) {
    try {
      if (document.pictureInPictureElement)
        await document.exitPictureInPicture();
      else {
        video.disablePictureInPicture = false;
        await video.requestPictureInPicture();
      }
    } catch (err) {
      show(video, `Picture-in-picture is not available here (${err.name})`);
    }
  }

  document.addEventListener("keydown", (e) => {
    if (
      e.defaultPrevented ||
      e.ctrlKey ||
      e.metaKey ||
      typing(e.composedPath()[0])
    )
      return;
    const video = target();
    if (!video) return;
    let handled = true;
    if (e.altKey && e.shiftKey && e.code === "KeyP")
      togglePictureInPicture(video);
    else if (e.altKey || e.shiftKey) handled = false;
    else if (e.key === "]") setSpeed(video, video.playbackRate + STEP);
    else if (e.key === "[") setSpeed(video, video.playbackRate - STEP);
    else if (e.key === "\\") setSpeed(video, 1);
    else if (e.key === ",") step(video, -1);
    else if (e.key === ".") step(video, 1);
    else handled = false;
    if (handled) {
      e.preventDefault();
      e.stopPropagation();
    }
  });

  GM_registerMenuCommand("Reset speed on this site", () => {
    GM_setValue(speedKey, 1);
    const video = target();
    if (video) setSpeed(video, 1);
  });
})();
