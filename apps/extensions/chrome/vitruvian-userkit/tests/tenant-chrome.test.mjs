// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

// host/tenant-chrome.js against an in-memory `chrome`: each rule that keeps two
// tenants from seeing or clobbering each other, one test each.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const SOURCE = fs.readFileSync(
  path.join(HERE, "..", "host", "tenant-chrome.js"),
  "utf8",
);

function event() {
  const listeners = new Set();
  return {
    addListener: (fn) => listeners.add(fn),
    removeListener: (fn) => listeners.delete(fn),
    hasListener: (fn) => listeners.has(fn),
    fire: (...args) => [...listeners].map((fn) => fn(...args)),
  };
}

function storageArea(onChanged) {
  const data = {};
  const area = {
    data,
    async get(keys) {
      if (keys == null) return { ...data };
      const out = {};
      for (const k of [].concat(keys)) if (k in data) out[k] = data[k];
      return out;
    },
    async set(items) {
      const changes = {};
      for (const [k, v] of Object.entries(items)) {
        changes[k] = { oldValue: data[k], newValue: v };
        data[k] = v;
      }
      onChanged.fire(changes);
    },
    async remove(keys) {
      for (const k of [].concat(keys)) delete data[k];
    },
    async getBytesInUse(keys) {
      return [].concat(keys).length;
    },
  };
  // Like Chrome, onChanged is a getter on the prototype, not an own property.
  return Object.create(
    Object.defineProperty({ ...area }, "onChanged", { get: () => onChanged }),
  );
}

function fakeChrome() {
  const local = storageArea(event());
  const session = storageArea(event());
  const rules = { dynamic: [], session: [] };
  const dnrUpdate =
    (kind) =>
    async ({ addRules = [], removeRuleIds = [] }) => {
      rules[kind] = rules[kind]
        .filter((r) => !removeRuleIds.includes(r.id))
        .concat(addRules);
    };
  const alarmStore = new Map();
  const menus = new Map();
  return {
    rules,
    alarmStore,
    menus,
    runtime: {
      onMessage: event(),
      onConnect: event(),
      getURL: (p) => `chrome-extension://x${p}`,
    },
    i18n: { getMessage: (name) => `msg:${name}` },
    storage: { local, session, sync: storageArea(event()), onChanged: event() },
    declarativeNetRequest: {
      updateDynamicRules: dnrUpdate("dynamic"),
      updateSessionRules: dnrUpdate("session"),
      getDynamicRules: async () => rules.dynamic,
      getSessionRules: async () => rules.session,
    },
    alarms: {
      create: (name, info) => alarmStore.set(name, { name, ...info }),
      get: async (name) => alarmStore.get(name),
      getAll: async () => [...alarmStore.values()],
      clear: async (name) => alarmStore.delete(name),
      onAlarm: event(),
    },
    contextMenus: {
      create: (props) => menus.set(props.id, props),
      update: async (id, props) => {
        menus.lastUpdate = props;
        menus.set(id, { ...menus.get(id), ...props });
      },
      remove: async (id) => {
        menus.delete(id);
      },
      onClicked: event(),
    },
    commands: {
      getAll: async () => [{ name: "stylus_reload" }, { name: "vm_dashboard" }],
      onCommand: event(),
    },
  };
}

function load(real) {
  // Same realm as the test, so deepEqual compares plain objects, not cross-realm ones.
  const sandbox = {};
  new Function("globalThis", SOURCE)(sandbox);
  const userkit = sandbox.__userkit;
  const tenant = (id, index, present) =>
    userkit.makeTenantChrome(
      real,
      userkit.tenantFromConfig({
        id,
        index,
        label: id,
        messages: { field: "cmd", present },
        pages: [`/${id}.html`],
        manifest: { name: id, version: "1" },
      }),
    );
  return {
    userkit,
    stylus: tenant("stylus", 0, false),
    vm: tenant("vm", 1, true),
  };
}

test("storage: the same key is a different value for each tenant", async () => {
  const real = fakeChrome();
  const { stylus, vm } = load(real);
  await stylus.storage.session.set({ init: true });
  await vm.storage.session.set({ init: 1 });
  assert.deepEqual(await stylus.storage.session.get("init"), { init: true });
  assert.deepEqual(await vm.storage.session.get("init"), { init: 1 });
  assert.deepEqual(Object.keys(real.storage.session.data).sort(), [
    "stylus:init",
    "vm:init",
  ]);
});

test("storage: get(null) and clear() only touch the tenant's own keys", async () => {
  const real = fakeChrome();
  const { stylus, vm } = load(real);
  await stylus.storage.local.set({ a: 1, b: 2 });
  await vm.storage.local.set({ a: "vm" });
  assert.deepEqual(await stylus.storage.local.get(null), { a: 1, b: 2 });
  await stylus.storage.local.clear();
  assert.deepEqual(await stylus.storage.local.get(null), {});
  assert.deepEqual(await vm.storage.local.get(null), { a: "vm" });
});

test("storage: defaults are filled in and onChanged reports only the tenant's keys", async () => {
  const real = fakeChrome();
  const { stylus, vm } = load(real);
  assert.deepEqual(await stylus.storage.local.get({ theme: "dark" }), {
    theme: "dark",
  });
  const seen = [];
  stylus.storage.local.onChanged.addListener((changes) =>
    seen.push(Object.keys(changes)),
  );
  await vm.storage.local.set({ theme: "light" });
  await stylus.storage.local.set({ theme: "blue" });
  assert.deepEqual(seen, [["theme"]]);
});

test("network rules: ids are offset per tenant and each sees only its own", async () => {
  const real = fakeChrome();
  const { userkit, stylus, vm } = load(real);
  await vm.declarativeNetRequest.updateSessionRules({
    addRules: [{ id: 100, action: {} }],
  });
  await stylus.declarativeNetRequest.updateSessionRules({
    addRules: [{ id: 100, action: {} }],
  });
  // Stylus clears every rule it can see on startup; that must not reach Violentmonkey's.
  const visible = await stylus.declarativeNetRequest.getSessionRules();
  await stylus.declarativeNetRequest.updateSessionRules({
    removeRuleIds: visible.map((r) => r.id),
  });
  assert.deepEqual(
    real.rules.session.map((r) => r.id),
    [userkit.DNR_SPAN + 100],
  );
  assert.deepEqual(
    (await vm.declarativeNetRequest.getSessionRules()).map((r) => r.id),
    [100],
  );
});

test("network rules: an id outside the tenant's range is refused", () => {
  const { userkit, stylus } = load(fakeChrome());
  assert.throws(
    () =>
      stylus.declarativeNetRequest.updateDynamicRules({
        addRules: [{ id: userkit.DNR_SPAN }],
      }),
    /outside/,
  );
});

test("messages: each tenant's listeners get only its own messages, never Userkit's", () => {
  const real = fakeChrome();
  const { stylus, vm } = load(real);
  const got = { stylus: [], vm: [] };
  stylus.runtime.onMessage.addListener((m) => got.stylus.push(m));
  vm.runtime.onMessage.addListener((m) => got.vm.push(m));
  real.runtime.onMessage.fire({ data: { method: "x" } }, {}, () => {});
  real.runtime.onMessage.fire({ cmd: "ParseScript", data: {} }, {}, () => {});
  real.runtime.onMessage.fire(
    { __userkit: "offscreen-open", url: "/a" },
    {},
    () => {},
  );
  assert.deepEqual(got.stylus, [{ data: { method: "x" } }]);
  assert.deepEqual(got.vm, [{ cmd: "ParseScript", data: {} }]);
});

test("messages: removeListener removes the wrapped listener", () => {
  const real = fakeChrome();
  const { vm } = load(real);
  const fn = () => {};
  vm.runtime.onMessage.addListener(fn);
  assert.equal(vm.runtime.onMessage.hasListener(fn), true);
  vm.runtime.onMessage.removeListener(fn);
  assert.equal(vm.runtime.onMessage.hasListener(fn), false);
});

test("alarms: names are private and onAlarm fires only for the owner", async () => {
  const real = fakeChrome();
  const { stylus, vm } = load(real);
  stylus.alarms.create("update", { periodInMinutes: 60 });
  vm.alarms.create("update", { periodInMinutes: 30 });
  assert.deepEqual([...real.alarmStore.keys()].sort(), [
    "stylus:update",
    "vm:update",
  ]);
  assert.deepEqual(
    (await vm.alarms.getAll()).map((a) => a.name),
    ["update"],
  );
  const fired = [];
  stylus.alarms.onAlarm.addListener((a) => fired.push(a.name));
  real.alarms.onAlarm.fire({ name: "vm:update" });
  real.alarms.onAlarm.fire({ name: "stylus:update" });
  assert.deepEqual(fired, ["update"]);
});

test("context menus: ids are private; update() never adds an id the caller didn't pass", async () => {
  const real = fakeChrome();
  const { stylus, vm } = load(real);
  stylus.contextMenus.create({ id: "open", title: "Open" });
  vm.contextMenus.create({ id: "open", title: "Open", parentId: "root" });
  assert.deepEqual(
    [...real.menus.keys()].filter((k) => k !== "lastUpdate").sort(),
    ["stylus:open", "vm:open"],
  );
  assert.equal(real.menus.get("vm:open").parentId, "vm:root");
  await vm.contextMenus.update("open", { title: "Opened" });
  assert.equal(real.menus.get("vm:open").title, "Opened");
  assert.deepEqual(real.menus.lastUpdate, { title: "Opened" });
  await stylus.contextMenus.removeAll();
  assert.deepEqual(
    [...real.menus.keys()].filter((k) => k !== "lastUpdate"),
    ["vm:open"],
  );
});

test("commands: each tenant sees its own commands under their own names", async () => {
  const real = fakeChrome();
  const { stylus, vm } = load(real);
  assert.deepEqual(
    (await stylus.commands.getAll()).map((c) => c.name),
    ["reload"],
  );
  const got = [];
  vm.commands.onCommand.addListener((name) => got.push(name));
  real.commands.onCommand.fire("stylus_reload");
  real.commands.onCommand.fire("vm_dashboard");
  assert.deepEqual(got, ["dashboard"]);
});

test("i18n and manifest: a tenant reads its own messages and its own manifest", () => {
  const { stylus, vm } = load(fakeChrome());
  assert.equal(stylus.i18n.getMessage("extName"), "msg:stylus_extName");
  assert.equal(vm.i18n.getMessage("@@ui_locale"), "msg:@@ui_locale");
  assert.equal(vm.runtime.getManifest().name, "vm");
});

test("writes: a tenant patching chrome changes only its own view", async () => {
  const real = fakeChrome();
  const original = async function (tabId, msg) {
    assert.equal(
      this,
      real.tabs,
      "chrome's methods run against the real object",
    );
    return { tabId, msg };
  };
  real.tabs = { sendMessage: original };
  const { stylus, vm } = load(real);
  // What Violentmonkey's service worker does on start (src/common/browser.js).
  const wrapped = vm.tabs.sendMessage;
  vm.tabs.sendMessage = (...args) =>
    wrapped(...args).then((r) => ["vm-format", r]);
  vm.runtime.onMessage.addListener = () => "vm";
  assert.equal(real.tabs.sendMessage, original, "the real API is untouched");
  assert.deepEqual(await stylus.tabs.sendMessage(1, "ping"), {
    tabId: 1,
    msg: "ping",
  });
  assert.deepEqual(await vm.tabs.sendMessage(1, "ping"), [
    "vm-format",
    { tabId: 1, msg: "ping" },
  ]);
  assert.notEqual(
    stylus.runtime.onMessage.addListener,
    vm.runtime.onMessage.addListener,
  );
});

test("writes: a tenant's view reports chrome's own members as chrome does", () => {
  const real = fakeChrome();
  const proto = {
    hasListeners() {
      return true;
    },
  };
  real.tabs = {
    onUpdated: Object.assign(Object.create(proto), { addListener() {} }),
    query() {},
  };
  const { vm } = load(real);
  const own = (o, k) => Object.prototype.hasOwnProperty.call(o, k);
  // Violentmonkey decides how to wrap a member by whether it is the object's own.
  assert.equal(own(vm.tabs, "query"), true);
  assert.equal(own(vm.tabs.onUpdated, "addListener"), true);
  assert.equal(own(vm.tabs.onUpdated, "hasListeners"), false);
  assert.equal(vm.tabs.onUpdated.hasListeners(), true);
  assert.equal(vm.tabs, vm.tabs, "the same view every time");
});

test("pages: a tenant owns exactly the pages listed for it", () => {
  const { userkit } = load(fakeChrome());
  const t = userkit.tenantFromConfig({
    id: "vm",
    messages: { field: "cmd", present: true },
    pages: ["/popup/index.html"],
  });
  assert.equal(t.ownsUrl("chrome-extension://x/popup/index.html?tab=1"), true);
  assert.equal(t.ownsUrl("chrome-extension://x/popup.html"), false);
});

test("dashboard: openOptionsPage and dashboard tabs.create/update route into Userkit's shell", async () => {
  const real = fakeChrome();
  const created = [];
  const updated = [];
  real.tabs = {
    async create(props) {
      created.push(props);
      return { id: created.length, ...props };
    },
    async update(id, props) {
      updated.push([id, props]);
      return { id, ...props };
    },
  };
  const sandbox = {};
  new Function("globalThis", SOURCE)(sandbox);
  const { makeTenantChrome, tenantFromConfig } = sandbox.__userkit;
  const stylus = makeTenantChrome(
    real,
    tenantFromConfig({
      id: "stylus",
      index: 0,
      label: "Stylus",
      messages: { field: "cmd", present: false },
      views: { popup: "/popup.html", dashboard: "/manage.html" },
      optionsUrl: "/manage.html",
      pages: ["/manage.html"],
      manifest: { name: "Stylus", version: "1" },
    }),
  );
  const vm = makeTenantChrome(
    real,
    tenantFromConfig({
      id: "vm",
      index: 1,
      label: "Violentmonkey",
      messages: { field: "cmd", present: true },
      views: { popup: "/popup/index.html", dashboard: "/options/index.html" },
      optionsUrl: "/options/index.html",
      pages: ["/options/index.html"],
      manifest: { name: "VM", version: "1" },
    }),
  );

  await stylus.runtime.openOptionsPage();
  await stylus.tabs.create({
    url: "chrome-extension://x/manage.html?search=example",
  });
  await vm.tabs.create({
    url: "chrome-extension://x/options/index.html#scripts/1",
  });
  await vm.tabs.create({
    url: "chrome-extension://x/confirm/index.html",
  });
  await vm.tabs.create({ url: "https://example.com/" });
  await vm.tabs.update(7, {
    url: "chrome-extension://x/options/index.html#settings",
  });
  await vm.tabs.update(null, {
    url: "chrome-extension://x/options/index.html#about",
  });

  assert.deepEqual(
    created.map((c) => c.url),
    [
      "chrome-extension://x/userkit/shell.html?view=dashboard&tenant=stylus",
      "chrome-extension://x/userkit/shell.html?view=dashboard&tenant=stylus&params=%3Fsearch%3Dexample",
      "chrome-extension://x/userkit/shell.html?view=dashboard&tenant=vm#scripts/1",
      "chrome-extension://x/confirm/index.html",
      "https://example.com/",
    ],
  );
  assert.deepEqual(updated, [
    [
      7,
      {
        url: "chrome-extension://x/userkit/shell.html?view=dashboard&tenant=vm#settings",
      },
    ],
    [
      null,
      {
        url: "chrome-extension://x/userkit/shell.html?view=dashboard&tenant=vm#about",
      },
    ],
  ]);
});
