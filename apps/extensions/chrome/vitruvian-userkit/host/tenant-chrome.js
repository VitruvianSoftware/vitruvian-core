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

// Vitruvian Userkit: gives each tenant (an upstream extension built into Userkit)
// its own view of the `chrome.*` APIs, so two extensions can share one manifest,
// one service worker and one origin without seeing or clobbering each other.
//
// Loaded as a classic script in the service worker and in every tenant page.
// It defines `globalThis.__userkit.makeTenantChrome` and nothing else, and it
// never changes upstream code: every difference between "one extension" and
// "two extensions" is absorbed here. tests/tenant-chrome.test.mjs holds each
// rule below to a test.
(function (root) {
  "use strict";

  const userkit = root.__userkit || (root.__userkit = {});

  /** Ids each tenant may use in declarativeNetRequest; tenant N owns [N*SPAN+1, (N+1)*SPAN). */
  const DNR_SPAN = 1 << 24;
  /** Messages Userkit itself sends carry this key; no tenant ever sees them. */
  const HOST_KEY = "__userkit";
  /** chrome.i18n predefined messages are shared, never prefixed. */
  const isPredefinedMessage = (name) => name.startsWith("@@");

  const hasCallback = (args) => typeof args[args.length - 1] === "function";

  /** Runs `promise`, then hands the result to a trailing callback if the caller passed one. */
  function settle(promise, args) {
    if (!hasCallback(args)) return promise;
    const cb = args[args.length - 1];
    promise.then(cb, () => cb());
    return undefined;
  }

  /**
   * Wraps a chrome.events.Event. `map(...args)` returns the arguments the tenant's
   * listener should get, or null when the event belongs to someone else.
   */
  /** Objects Userkit made: their own members are Userkit's closures, not chrome's methods. */
  const OURS = new WeakSet();
  const ours = (obj) => {
    OURS.add(obj);
    return obj;
  };

  /**
   * A tenant's private view of a chrome object, all the way down.
   *
   * Reads and calls reach the real API, but a tenant's writes stay in the view:
   * Violentmonkey's service worker assigns its own wrappers onto chrome
   * (chrome.tabs.sendMessage, runtime.sendMessage, onMessage.addListener). Alone
   * that is its business; in a shared extension it rewired Stylus's messages too.
   * Members are looked up past Userkit's own objects to the real object behind
   * them, and chrome's methods are bound to that object, as chrome requires.
   */
  function makeIsolator() {
    const views = new WeakMap();
    const isolate = (obj) => {
      let view = views.get(obj);
      if (view) return view;
      const overlay = new Map();
      const bound = new Map();
      // The object a member really lives on: the first of Userkit's objects that
      // has it as its own, else the first object in the chain that isn't Userkit's.
      const holder = (k) => {
        let cur = obj;
        while (cur && OURS.has(cur)) {
          if (Object.prototype.hasOwnProperty.call(cur, k)) return cur;
          cur = Object.getPrototypeOf(cur);
        }
        return cur;
      };
      const read = (k) => {
        if (overlay.has(k)) return overlay.get(k);
        const at = holder(k);
        if (!at) return undefined;
        const value = OURS.has(at) ? at[k] : Reflect.get(at, k, at);
        if (typeof value === "function") {
          if (OURS.has(at)) return value;
          const hit = bound.get(k);
          if (hit && hit.value === value) return hit.fn;
          const fn = value.bind(at);
          bound.set(k, { value, fn });
          return fn;
        }
        return value !== null && typeof value === "object"
          ? isolate(value)
          : value;
      };
      const isOwn = (k) => {
        if (overlay.has(k)) return true;
        const at = holder(k);
        return !!at && Object.prototype.hasOwnProperty.call(at, k);
      };
      view = new Proxy(Object.create(null), {
        get: (_, k) => read(k),
        set: (_, k, value) => {
          overlay.set(k, value);
          return true;
        },
        defineProperty: (_, k, d) => {
          overlay.set(k, "value" in d ? d.value : d.get && d.get());
          return true;
        },
        deleteProperty: (_, k) => overlay.delete(k) || true,
        has: (_, k) => overlay.has(k) || k in obj,
        ownKeys: () => {
          const keys = new Set(overlay.keys());
          for (let cur = obj; cur; cur = Object.getPrototypeOf(cur)) {
            Reflect.ownKeys(cur).forEach((k) => keys.add(k));
            if (!OURS.has(cur)) break;
          }
          return [...keys];
        },
        getOwnPropertyDescriptor: (_, k) =>
          isOwn(k)
            ? {
                value: read(k),
                writable: true,
                enumerable: true,
                configurable: true,
              }
            : undefined,
        getPrototypeOf: () => Object.getPrototypeOf(obj),
      });
      views.set(obj, view);
      return view;
    };
    return isolate;
  }

  function filteredEvent(realEvent, map) {
    const wrappers = new WeakMap();
    const wrap = (listener) => {
      let w = wrappers.get(listener);
      if (!w) {
        w = function (...args) {
          const mapped = map(...args);
          return mapped ? listener.apply(this, mapped) : undefined;
        };
        wrappers.set(listener, w);
      }
      return w;
    };
    return ours({
      __proto__: realEvent,
      addListener: (listener, ...rest) =>
        realEvent.addListener(wrap(listener), ...rest),
      removeListener: (listener) => {
        const w = wrappers.get(listener);
        if (w) realEvent.removeListener(w);
      },
      hasListener: (listener) => {
        const w = wrappers.get(listener);
        return !!w && realEvent.hasListener(w);
      },
    });
  }

  /**
   * Overrides some members of a chrome namespace while inheriting the rest.
   * Defines rather than assigns: chrome's members are often getter-only accessors
   * on the prototype, and assigning over one throws.
   */
  function extend(base, overrides) {
    if (!base) return base;
    const view = ours(Object.create(base));
    for (const [k, value] of Object.entries(overrides)) {
      if (value !== undefined)
        Object.defineProperty(view, k, {
          value,
          writable: true,
          enumerable: true,
          configurable: true,
        });
    }
    return view;
  }

  // ---- storage: every key is stored as `<tenant>:<key>` -------------------

  function makeStorageArea(realArea, prefix, areaName) {
    if (!realArea) return realArea;
    const own = (key) => key.startsWith(prefix);
    const strip = (key) => key.slice(prefix.length);
    const add = (key) => prefix + key;
    const ownKeys = async () =>
      Object.keys(await realArea.get(null)).filter(own);

    async function get(keys) {
      if (keys == null) {
        const all = await realArea.get(null);
        const out = {};
        for (const k in all) if (own(k)) out[strip(k)] = all[k];
        return out;
      }
      if (typeof keys === "string") keys = [keys];
      const defaults = Array.isArray(keys) ? null : keys;
      const names = defaults ? Object.keys(defaults) : keys;
      const found = await realArea.get(names.map(add));
      const out = defaults ? { ...defaults } : {};
      for (const name of names)
        if (add(name) in found) out[name] = found[add(name)];
      return out;
    }

    const toList = (keys) => (typeof keys === "string" ? [keys] : keys);

    const area = extend(realArea, {
      onChanged:
        realArea.onChanged &&
        filteredEvent(realArea.onChanged, (changes) => {
          const mine = stripChanges(changes, own, strip);
          return mine && [mine, areaName];
        }),
      get: (...args) =>
        settle(get(typeof args[0] === "function" ? null : args[0]), args),
      set: (items, ...args) => {
        const real = {};
        for (const k in items) real[add(k)] = items[k];
        return settle(realArea.set(real), args);
      },
      remove: (keys, ...args) =>
        settle(realArea.remove(toList(keys).map(add)), args),
      clear: (...args) =>
        settle(
          ownKeys().then((keys) => realArea.remove(keys)),
          args,
        ),
      getKeys: (...args) =>
        settle(
          ownKeys().then((keys) => keys.map(strip)),
          args,
        ),
      getBytesInUse: (keys, ...args) => {
        if (typeof keys === "function") return area.getBytesInUse(null, keys);
        const names =
          keys == null ? ownKeys() : Promise.resolve(toList(keys).map(add));
        return settle(
          names.then((n) => (n.length ? realArea.getBytesInUse(n) : 0)),
          args,
        );
      },
    });
    return area;
  }

  function stripChanges(changes, own, strip) {
    let mine = null;
    for (const k in changes)
      if (own(k)) (mine || (mine = {}))[strip(k)] = changes[k];
    return mine;
  }

  function makeStorage(real, prefix) {
    if (!real.storage) return real.storage;
    const own = (key) => key.startsWith(prefix);
    const strip = (key) => key.slice(prefix.length);
    return extend(real.storage, {
      local: makeStorageArea(real.storage.local, prefix, "local"),
      session: makeStorageArea(real.storage.session, prefix, "session"),
      sync: makeStorageArea(real.storage.sync, prefix, "sync"),
      onChanged: filteredEvent(real.storage.onChanged, (changes, areaName) => {
        if (areaName === "managed") return [changes, areaName];
        const mine = stripChanges(changes, own, strip);
        return mine && [mine, areaName];
      }),
    });
  }

  // ---- declarativeNetRequest: each tenant gets its own id range ------------

  function makeDnr(realDnr, index) {
    if (!realDnr) return realDnr;
    const offset = index * DNR_SPAN;
    const toReal = (id) => {
      if (!(id > 0 && id < DNR_SPAN))
        throw new Error(`Userkit: rule id ${id} is outside 1..${DNR_SPAN - 1}`);
      return id + offset;
    };
    const mine = (id) => id > offset && id < offset + DNR_SPAN;
    const mapRules = (rules, fn) =>
      rules && rules.map((r) => ({ ...r, id: fn(r.id) }));
    const mapUpdate = (o) => ({
      ...o,
      addRules: mapRules(o.addRules, toReal),
      removeRuleIds: o.removeRuleIds && o.removeRuleIds.map(toReal),
    });
    const getter =
      (name) =>
      (filter, ...args) => {
        if (typeof filter === "function")
          return realDnr[name] && getter(name)(undefined, filter);
        const f =
          filter && filter.ruleIds
            ? { ...filter, ruleIds: filter.ruleIds.map(toReal) }
            : filter;
        const p = realDnr[name](f).then((rules) =>
          mapRules(
            rules.filter((r) => mine(r.id)),
            (id) => id - offset,
          ),
        );
        return settle(p, args);
      };
    return extend(realDnr, {
      updateDynamicRules: (o, ...args) =>
        settle(realDnr.updateDynamicRules(mapUpdate(o)), args),
      updateSessionRules: (o, ...args) =>
        settle(realDnr.updateSessionRules(mapUpdate(o)), args),
      getDynamicRules: getter("getDynamicRules"),
      getSessionRules: getter("getSessionRules"),
    });
  }

  // ---- alarms, commands, context menus: names carry the tenant prefix -----

  function makeAlarms(real, prefix) {
    if (!real) return real;
    const own = (a) => a && a.name.startsWith(prefix);
    const strip = (a) => ({ ...a, name: a.name.slice(prefix.length) });
    return extend(real, {
      create: (name, info) => {
        if (typeof name !== "string") {
          info = name;
          name = "";
        }
        return real.create(prefix + name, info);
      },
      get: (name, ...args) => {
        if (typeof name === "function")
          return real.get(prefix, (a) => name(a && strip(a)));
        return settle(
          real.get(prefix + (name || "")).then((a) => (a ? strip(a) : a)),
          args,
        );
      },
      getAll: (...args) =>
        settle(
          real.getAll().then((all) => all.filter(own).map(strip)),
          args,
        ),
      clear: (name, ...args) => {
        if (typeof name === "function")
          return settle(real.clear(prefix), [name]);
        return settle(real.clear(prefix + (name || "")), args);
      },
      clearAll: (...args) =>
        settle(
          real
            .getAll()
            .then((all) =>
              Promise.all(all.filter(own).map((a) => real.clear(a.name))).then(
                (r) => r.length > 0,
              ),
            ),
          args,
        ),
      onAlarm: filteredEvent(real.onAlarm, (a) => own(a) && [strip(a)]),
    });
  }

  function makeCommands(real, prefix) {
    if (!real) return real;
    const own = (name) => name && name.startsWith(prefix);
    return extend(real, {
      getAll: (...args) =>
        settle(
          real
            .getAll()
            .then((all) =>
              all
                .filter((c) => own(c.name))
                .map((c) => ({ ...c, name: c.name.slice(prefix.length) })),
            ),
          args,
        ),
      onCommand: filteredEvent(
        real.onCommand,
        (name, tab) => own(name) && [name.slice(prefix.length), tab],
      ),
    });
  }

  function makeContextMenus(real, prefix, registry) {
    if (!real) return real;
    const add = (id) => (id == null ? id : prefix + id);
    const own = (id) => typeof id === "string" && id.startsWith(prefix);
    const strip = (id) => (own(id) ? id.slice(prefix.length) : id);
    const mapProps = (p) => {
      if (!p) return p;
      const out = { ...p };
      if ("id" in p) out.id = add(p.id);
      if ("parentId" in p) out.parentId = add(p.parentId);
      return out;
    };
    return extend(real, {
      create: (props, cb) => {
        const id = add(props.id);
        registry.add(id);
        real.create(mapProps(props), cb);
        return props.id;
      },
      update: (id, props, ...args) =>
        settle(real.update(add(id), mapProps(props)), args),
      remove: (id, ...args) => {
        registry.delete(add(id));
        return settle(
          real.remove(add(id)).catch(() => {}),
          args,
        );
      },
      removeAll: (...args) =>
        settle(
          registry.removeAll((id) => real.remove(id).catch(() => {})),
          args,
        ),
      onClicked: filteredEvent(
        real.onClicked,
        (info, tab) =>
          own(info.menuItemId) && [
            {
              ...info,
              menuItemId: strip(info.menuItemId),
              parentMenuItemId: strip(info.parentMenuItemId),
            },
            tab,
          ],
      ),
    });
  }

  // ---- runtime, tabs and i18n ---------------------------------------------

  /**
   * Maps a tenant's own dashboard URL (e.g. /manage.html?search=x#y) into
   * Userkit's unified dashboard (/userkit/shell.html?view=dashboard&tenant=…)
   * so clicking Manage/Options inside either tenant keeps the user in Userkit.
   */
  function dashboardShellUrl(realRuntime, tenant, rawUrl) {
    const dash = tenant.views && tenant.views.dashboard;
    if (!dash || !rawUrl || typeof rawUrl !== "string") return null;
    try {
      const rootUrl = new URL(realRuntime.getURL("/"));
      const parsed = new URL(rawUrl, rootUrl);
      if (parsed.origin !== rootUrl.origin || parsed.pathname !== dash)
        return null;
      const shell = new URL(realRuntime.getURL("/userkit/shell.html"));
      shell.searchParams.set("view", "dashboard");
      shell.searchParams.set("tenant", tenant.id);
      if (parsed.search) shell.searchParams.set("params", parsed.search);
      shell.hash = parsed.hash;
      return shell.href;
    } catch {
      return null;
    }
  }

  function makeTabs(realTabs, realRuntime, tenant) {
    if (!realTabs || !tenant.views || !tenant.views.dashboard) return realTabs;
    const rewriteProps = (props) => {
      if (!props || typeof props !== "object" || !props.url) return props;
      const mapped = dashboardShellUrl(realRuntime, tenant, props.url);
      return mapped ? { ...props, url: mapped } : props;
    };
    return extend(realTabs, {
      create: (props, ...args) => realTabs.create(rewriteProps(props), ...args),
      update: (...args) => {
        // chrome.tabs.update([tabId,] updateProperties[, callback])
        if (args[0] && typeof args[0] === "object") {
          args[0] = rewriteProps(args[0]);
        } else if (args[1] && typeof args[1] === "object") {
          args[1] = rewriteProps(args[1]);
        }
        return realTabs.update(...args);
      },
    });
  }

  /**
   * @param {object} real the browser's `chrome`
   * @param {{id: string, index: number, manifest: object, optionsUrl?: string,
   *          views?: {popup?: string, dashboard?: string},
   *          ownsMessage: (msg: unknown) => boolean}} tenant
   * @param {{action?: object, offscreen?: object, menus?: object}} host
   *   shared services the service-worker host supplies; pages pass {}.
   */
  function makeTenantChrome(real, tenant, host = {}) {
    const prefix = tenant.id + ":";
    const msgPrefix = tenant.id + "_";
    const isHostMessage = (msg) =>
      !!msg && typeof msg === "object" && HOST_KEY in msg;
    const deliver = (msg) => !isHostMessage(msg) && tenant.ownsMessage(msg);

    const optionsTarget =
      tenant.views && tenant.views.dashboard
        ? `/userkit/shell.html?view=dashboard&tenant=${encodeURIComponent(tenant.id)}`
        : tenant.optionsUrl;

    const runtime = extend(real.runtime, {
      getManifest: () => JSON.parse(JSON.stringify(tenant.manifest)),
      onMessage: filteredEvent(
        real.runtime.onMessage,
        (msg, sender, respond) => deliver(msg) && [msg, sender, respond],
      ),
      onConnect: filteredEvent(real.runtime.onConnect, (port) => [port]),
      openOptionsPage: (...args) =>
        optionsTarget
          ? settle(
              real.tabs
                .create({ url: real.runtime.getURL(optionsTarget) })
                .then(() => {}),
              args,
            )
          : real.runtime.openOptionsPage(...args),
    });

    const i18n = extend(real.i18n, {
      getMessage: (name, subs, opts) =>
        real.i18n.getMessage(
          isPredefinedMessage(name) ? name : msgPrefix + name,
          subs,
          opts,
        ),
    });

    const menuRegistry = host.menus ? host.menus(prefix) : localRegistry();

    const tenantChrome = ours({
      __proto__: real,
      runtime,
      i18n,
      storage: makeStorage(real, prefix),
      declarativeNetRequest: makeDnr(real.declarativeNetRequest, tenant.index),
      alarms: makeAlarms(real.alarms, prefix),
      commands: makeCommands(real.commands, msgPrefix),
      contextMenus: makeContextMenus(real.contextMenus, prefix, menuRegistry),
    });
    if (real.tabs && tenant.views && tenant.views.dashboard) {
      tenantChrome.tabs = makeTabs(real.tabs, real.runtime, tenant);
    }
    if (host.action)
      tenantChrome.action = ours(host.action(tenant, real.action));
    if (host.offscreen)
      tenantChrome.offscreen = ours(host.offscreen(tenant, real.offscreen));
    return makeIsolator()(tenantChrome);
  }

  /** Menu ids created in this context; pages rarely create menus, so memory is enough. */
  function localRegistry() {
    const ids = new Set();
    return {
      add: (id) => ids.add(id),
      delete: (id) => ids.delete(id),
      removeAll: async (remove) => {
        await Promise.all([...ids].map(remove));
        ids.clear();
      },
    };
  }

  /**
   * Turns a tenant entry from the generated config (plain JSON) into the object
   * makeTenantChrome expects: who owns a message, and which pages are the tenant's.
   */
  function tenantFromConfig(entry) {
    const { field, present } = entry.messages;
    const pages = new Set(entry.pages);
    return {
      ...entry,
      ownsMessage: (msg) =>
        !!msg && typeof msg === "object" && field in msg === present,
      ownsUrl: (url) => {
        try {
          return pages.has(new URL(url).pathname);
        } catch {
          return false;
        }
      },
    };
  }

  userkit.tenantFromConfig = tenantFromConfig;
  userkit.makeTenantChrome = makeTenantChrome;
  userkit.filteredEvent = filteredEvent;
  userkit.DNR_SPAN = DNR_SPAN;
  userkit.HOST_KEY = HOST_KEY;
})(globalThis);
