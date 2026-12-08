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

/* global console */

// The watcher's memory, kept as one JSON file in the sidecar's private data
// folder so it survives restarts and plugin updates: the settings, which
// (incident, status, escalation level) wakes were already sent, and counters.

import {
  existsSync,
  mkdirSync,
  readFileSync,
  renameSync,
  writeFileSync,
} from "node:fs";
import { dirname } from "node:path";

import { cleanSettings } from "./decide.mjs";

export class Store {
  #file;
  #data;

  constructor(file) {
    this.#file = file;
    this.#data = { seen: {}, stats: { wakes: 0, lastWakeAt: 0 } };
    if (existsSync(file)) {
      try {
        const parsed = JSON.parse(readFileSync(file, "utf8"));
        if (parsed && typeof parsed === "object") {
          this.#data = {
            ...this.#data,
            ...parsed,
            seen:
              parsed.seen && typeof parsed.seen === "object" ? parsed.seen : {},
            stats: { ...this.#data.stats, ...(parsed.stats ?? {}) },
          };
        }
      } catch (err) {
        console.error(
          `pagerduty: could not read ${file}, starting empty: ${err.message}`,
        );
      }
    }
  }

  // Always valid: missing or out-of-range values fall back to defaults.
  settings() {
    return cleanSettings(this.#data.settings);
  }

  // Lays `input` over the saved settings and returns what was stored.
  updateSettings(input) {
    this.#data.settings = cleanSettings(input, this.settings());
    this.#save();
    return this.#data.settings;
  }

  // { "<incident>|<status>|<level>": <time sent> }
  seen() {
    return this.#data.seen;
  }

  setSeen(seen) {
    this.#data.seen = seen;
    this.#save();
  }

  stats() {
    return this.#data.stats;
  }

  recordWake(count, at) {
    this.#data.stats = {
      wakes: (this.#data.stats.wakes ?? 0) + count,
      lastWakeAt: at,
    };
    this.#save();
  }

  #save() {
    mkdirSync(dirname(this.#file), { recursive: true, mode: 0o700 });
    const tmp = `${this.#file}.tmp`;
    writeFileSync(tmp, JSON.stringify(this.#data, null, 2), {
      encoding: "utf8",
      mode: 0o600,
    });
    renameSync(tmp, this.#file);
  }
}
