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

/* global setInterval, clearInterval, console */

// The polling loop. All I/O is injected, so the loop itself is unit tested.

import {
  RETURN_FLOOR_MS,
  composeWakeMessage,
  decide,
  intervalMs,
  isOpen,
  messageTitle,
  panelOpen,
} from "./decide.mjs";

// How often the watcher looks at the clock. A pass only runs when one is due,
// so this costs nothing and lets a changed setting take effect at once.
export const TICK_MS = 5_000;

export class Watcher {
  #store;
  #fetchSnapshot;
  #sendMessage;
  #now;
  #log;
  #timer = null;
  #running = false;
  #lastPassAt = 0;
  #panelSeenAt = 0;
  #openCount = 0;
  #errorStreak = 0;
  #lastError = null;
  #lastSnapshotAt = 0;

  constructor({
    store,
    fetchSnapshot,
    sendMessage,
    now = Date.now,
    log = console.error,
  }) {
    this.#store = store;
    this.#fetchSnapshot = fetchSnapshot;
    this.#sendMessage = sendMessage;
    this.#now = now;
    this.#log = log;
  }

  start(tickMs = TICK_MS) {
    if (this.#timer) return;
    this.#timer = setInterval(() => void this.tick(), tickMs);
    this.#timer.unref?.();
    void this.pass();
  }

  stop() {
    if (this.#timer) clearInterval(this.#timer);
    this.#timer = null;
  }

  // Where the watcher stands, for the panel.
  status() {
    const now = this.#now();
    const settings = this.#store.settings();
    const open = panelOpen(this.#panelSeenAt, now);
    const interval = intervalMs({
      openCount: this.#openCount,
      panelOpen: open,
      settings,
      errorStreak: this.#errorStreak,
    });
    return {
      mode: interval === settings.fast_seconds * 1000 ? "busy" : "quiet",
      interval_seconds: interval / 1000,
      last_pass_at: this.#lastPassAt || null,
      last_snapshot_at: this.#lastSnapshotAt || null,
      last_error: this.#lastError,
      open_incidents: this.#openCount,
      panel_open: open,
      wakes: this.#store.stats().wakes ?? 0,
      last_wake_at: this.#store.stats().lastWakeAt || null,
    };
  }

  // Runs a pass if one is due at the current pace.
  async tick() {
    const { interval_seconds: seconds } = this.status();
    if (this.#now() - this.#lastPassAt >= seconds * 1000) await this.pass();
  }

  // The panel says whether it is showing. Coming back to it after it was
  // away checks everything at once, unless a pass ran moments ago.
  async notePresence(visible) {
    const now = this.#now();
    const wasOpen = panelOpen(this.#panelSeenAt, now);
    this.#panelSeenAt = visible ? now : 0;
    if (visible && !wasOpen && now - this.#lastPassAt >= RETURN_FLOOR_MS) {
      await this.pass();
    }
  }

  // One look at PagerDuty, waking the bound conversation if something new is
  // there. A wake is only recorded as sent once it was; a failed send or a
  // missing conversation leaves the incident to be tried again.
  async pass() {
    if (this.#running) return;
    this.#running = true;
    const now = this.#now();
    try {
      let snapshot;
      try {
        snapshot = await this.#fetchSnapshot({ refresh: false });
      } catch (err) {
        this.#errorStreak += 1;
        this.#lastError = `Could not read PagerDuty: ${err.message}`;
        return;
      }
      this.#errorStreak = 0;
      this.#lastError = null;
      this.#lastSnapshotAt = now;
      this.#openCount = (snapshot?.incidents ?? []).filter(isOpen).length;

      const settings = this.#store.settings();
      const result = decide({
        snapshot,
        seen: this.#store.seen(),
        settings,
        now,
      });
      if (result.wakes.length === 0) {
        this.#store.setSeen(result.seen);
        return;
      }
      if (!settings.auto_wake || !settings.conversation_id) return;
      await this.#send(settings.conversation_id, result.wakes, now);
      this.#store.setSeen(result.seen);
    } catch (err) {
      this.#lastError = this.#lastError ?? err.message;
      this.#log(`pagerduty watcher: ${err.message}`);
    } finally {
      this.#lastPassAt = now;
      this.#running = false;
    }
  }

  // "Wake Agent Now" / "Investigate with Agent": sends the open incidents (or
  // one) regardless of what was sent before, and says how many went.
  async wakeNow({ incidentId = null } = {}) {
    const settings = this.#store.settings();
    if (!settings.conversation_id) {
      throw new Error("No conversation is bound. Bind one first.");
    }
    const now = this.#now();
    const snapshot = await this.#fetchSnapshot({ refresh: true });
    this.#openCount = (snapshot?.incidents ?? []).filter(isOpen).length;
    const result = decide({
      snapshot,
      seen: this.#store.seen(),
      settings,
      now,
      force: true,
      incidentId,
    });
    if (result.wakes.length === 0) return { sent: 0 };
    await this.#send(settings.conversation_id, result.wakes, now);
    this.#store.setSeen(result.seen);
    return { sent: result.wakes.length };
  }

  async #send(conversationId, wakes, now) {
    try {
      await this.#sendMessage(conversationId, composeWakeMessage(wakes), {
        title: messageTitle(wakes),
      });
    } catch (err) {
      this.#lastError = `Could not wake the conversation: ${err.message}`;
      throw err;
    }
    this.#store.recordWake(wakes.length, now);
  }
}
